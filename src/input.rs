//! L'entrée de la carte son (micro, guitare) vue par le moteur.
//! La carte d'entrée et celle de sortie n'ont pas la même horloge : on lit un tout petit peu
//! plus vite ou plus lentement pour garder un retour court sans jamais manquer de son.

use crate::audio_file::Frame;
use crate::fx::Smooth;
use crate::model::SRF;

/// Réserve minimale visée, en échantillons de la carte d'entrée.
const MARGIN: f32 = 96.0;
const WINDOW: u32 = 24_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct InputSet {
    /// Entendu dans les enceintes. L'enregistrement, lui, le prend toujours.
    pub heard: bool,
    pub gain: f32,
    pub reverb: f32,
    /// Coupe les graves et resserre les écarts : bien pour une voix, inutile pour une guitare.
    pub voice: bool,
}

pub struct Input {
    ring: rtrb::Consumer<f32>,
    rate: f64,
    frac: f64,
    hist: [f32; 4],
    /// Faux tant que la réserve de départ n'est pas faite.
    ready: bool,
    start: f32,
    least: f32,
    /// Somme des réserves vues dans la fenêtre, pour le retard moyen.
    sum: f32,
    seen: u32,
    fix: f64,
    set: InputSet,
    gain: Smooth,
    heard: Smooth,
    send: Smooth,
    cut: [f32; 4],
    env: f32,
    pub peak: f32,
    pub gaps: u32,
    pub delay: f32,
}

impl Input {
    pub fn new(ring: rtrb::Consumer<f32>, rate: u32, set: InputSet) -> Self {
        Self {
            ring,
            rate: rate as f64,
            frac: 0.0,
            hist: [0.0; 4],
            ready: false,
            start: MARGIN * 5.0,
            least: f32::MAX,
            sum: 0.0,
            seen: 0,
            fix: 0.0,
            set,
            gain: Smooth::new(set.gain),
            heard: Smooth::new(if set.heard { 1.0 } else { 0.0 }),
            send: Smooth::new(set.reverb),
            cut: [0.0; 4],
            env: 0.0,
            peak: 0.0,
            gaps: 0,
            delay: 0.0,
        }
    }

    pub fn set(&mut self, s: InputSet) {
        self.set = s;
        self.gain.go(s.gain, 0.03);
        self.heard.go(if s.heard { 1.0 } else { 0.0 }, 0.02);
        self.send.go(s.reverb, 0.05);
    }

    /// `voice` : ce qui sera enregistré. `out` et `rev` : ce qui part aux enceintes.
    pub fn run(&mut self, voice: &mut [Frame], out: &mut [Frame], rev: &mut [Frame]) {
        let have = self.ring.slots() as f32;
        if !self.ready {
            // On attend d'avoir de quoi tenir : la réserve et un paquet de la carte.
            if have < self.start {
                self.peak *= 0.9;
                return;
            }
            self.ready = true;
            self.least = f32::MAX;
            self.sum = 0.0;
            self.seen = 0;
        }
        // Ce qui restera une fois ce bloc servi.
        self.least = self.least.min(have - voice.len() as f32 * (self.rate / SRF) as f32);
        self.sum += have * voice.len() as f32;
        self.seen += voice.len() as u32;
        if self.seen >= WINDOW {
            let over = self.least - MARGIN;
            if over > self.rate as f32 * 0.03 {
                // Trop de retard (la machine a hoqueté) : on saute au présent.
                for _ in 0..over as usize {
                    let _ = self.ring.pop();
                }
                self.fix = 0.0;
            } else {
                self.fix = (over as f64 / (WINDOW as f64 * 2.0)).clamp(-0.003, 0.003);
            }
            self.delay = self.sum / self.seen as f32 / self.rate as f32;
            self.least = f32::MAX;
            self.sum = 0.0;
            self.seen = 0;
        }
        let step = self.rate / SRF * (1.0 + self.fix);
        let mut top = 0f32;
        for i in 0..voice.len() {
            self.frac += step;
            while self.frac >= 1.0 {
                self.frac -= 1.0;
                let Ok(x) = self.ring.pop() else {
                    // Plus rien à lire : on refait une réserve un peu plus grande.
                    self.gaps += 1;
                    self.ready = false;
                    self.start = (self.start * 1.4).min(self.rate as f32 * 0.05);
                    self.hist = [0.0; 4];
                    self.frac = 0.0;
                    return;
                };
                self.hist.rotate_left(1);
                self.hist[3] = if x.is_finite() { x } else { 0.0 };
            }
            let h = &self.hist;
            let x = crate::engine::hermite(h[0], h[1], h[2], h[3], self.frac as f32) * self.gain.next();
            top = top.max(x.abs());
            let x = if self.set.voice { self.strip(x) } else { x };
            let (g, s) = (self.heard.next(), self.send.next());
            for c in 0..2 {
                voice[i][c] = x;
                out[i][c] += x * g;
                rev[i][c] += x * g * s * s;
            }
        }
        self.peak = top.max(self.peak * 0.985);
    }

    /// Coupe sous 90 Hz (bruits de main, souffle), puis compresseur doux 3:1.
    fn strip(&mut self, x: f32) -> f32 {
        let k = 0.011_78;
        self.cut[0] += k * (x - self.cut[0]);
        let a = x - self.cut[0];
        self.cut[1] += k * (a - self.cut[1]);
        let y = a - self.cut[1];
        let l = y.abs();
        self.env += (l - self.env) * if l > self.env { 0.006 } else { 0.000_15 };
        let limit = 0.16;
        let g = if self.env > limit { (self.env / limit).powf(-0.66) } else { 1.0 };
        y * g * 1.35
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une carte d'entrée à 44,1 kHz qui avance un peu vite : pas de trou, retard court et stable.
    #[test]
    fn l_entree_suit_une_horloge_differente() {
        let (mut tx, rx) = rtrb::RingBuffer::new(8192);
        let mut inp = Input::new(rx, 44_100, InputSet { heard: true, gain: 1.0, reverb: 0.0, voice: false });
        let (mut sent, mut due, mut all) = (0u64, 0.0, vec![]);
        for _ in 0..375 * 20 {
            due += 128.0 * 44_100.0 * 1.0003 / 48_000.0;
            // La carte livre par paquets de 441.
            while sent as f64 + 441.0 <= due {
                for _ in 0..441 {
                    tx.push((sent as f32 * std::f32::consts::TAU * 441.0 / 44_100.0).sin() * 0.5).unwrap();
                    sent += 1;
                }
            }
            let (mut v, mut o, mut r) = ([[0f32; 2]; 128], [[0f32; 2]; 128], [[0f32; 2]; 128]);
            inp.run(&mut v, &mut o, &mut r);
            all.extend(o.iter().map(|f| f[0]));
        }
        let late = &all[48_000 * 5..];
        let jump = late.windows(2).fold(0f32, |m, w| m.max((w[1] - w[0]).abs()));
        println!("coupures {} ; retard {:.1} ms ; plus grand saut {jump:.4}", inp.gaps, inp.delay * 1000.0);
        assert!(inp.gaps <= 1 && inp.delay < 0.013);
        assert!(jump < 0.04, "saut {jump}");
    }
}
