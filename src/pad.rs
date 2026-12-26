//! Nappe intégrée : fondamentale, quinte, octave et neuvième douce, tenues sans fin.
//! Les trois premiers timbres sont calculés, les suivants jouent une banque échantillonnée.

use crate::audio_file::Frame;
use crate::engine::{BLOCK, Plug};
use crate::luxe::PADS;
use crate::model::SRF;
use crate::sf2::Font;

const SIZE: usize = 2048;
const NOTES: usize = 6;
const OSC: usize = 3;
/// Timbres calculés, avant ceux des banques.
const MADE: usize = 3;
const CHORD: [(i32, f32); NOTES] = [(0, 0.75), (12, 0.9), (19, 0.6), (24, 0.55), (31, 0.28), (38, 0.16)];
/// Amène une banque au volume des timbres calculés.
const EVEN: f32 = 1.0;

/// Une banque prête à tenir la nappe : un lecteur par couche, pour croiser deux tons.
pub type Drone = Box<[Font; 3]>;

#[derive(Clone, Copy, Default)]
struct Osc {
    phase: f32,
    step: f32,
    l: f32,
    r: f32,
    swell: f32,
    swell_step: f32,
}

struct Layer {
    osc: [Osc; NOTES * OSC],
    level: f32,
    target: f32,
    step: f32,
    timbre: usize,
    key: u8,
    lp: [f32; 4],
    /// Banque qui joue cette couche ; sinon elle est calculée.
    font: Option<usize>,
}

impl Layer {
    /// Avance le fondu d'une valeur. Courbe douce : à mi-chemin d'un croisement le volume ne
    /// creuse pas.
    fn advance(&mut self) -> f32 {
        if self.level < self.target {
            self.level = (self.level + self.step).min(self.target);
        } else if self.level > self.target {
            self.level = (self.level - self.step).max(self.target);
        }
        (self.level * std::f32::consts::FRAC_PI_2).sin()
    }
}

pub struct Pad {
    tables: [Vec<f32>; 3],
    layers: [Layer; 3],
    cur: Option<usize>,
    drones: [Option<Drone>; PADS.len()],
}

impl Pad {
    pub fn new() -> Self {
        let table = |harm: &dyn Fn(usize) -> f32| {
            let mut t = vec![0f32; SIZE + 1];
            for h in 1..=20 {
                let a = harm(h);
                if a == 0.0 {
                    continue;
                }
                let ph = (h * h) as f32 * 0.7;
                for (i, v) in t.iter_mut().enumerate() {
                    *v += a * (i as f32 * h as f32 * std::f32::consts::TAU / SIZE as f32 + ph).sin();
                }
            }
            let rms = (t.iter().map(|v| v * v).sum::<f32>() / t.len() as f32).sqrt();
            t.iter_mut().for_each(|v| *v *= 0.25 / rms);
            t
        };
        let chaud = table(&|h| 1.0 / (h as f32).powf(1.9));
        let clair = table(&|h| if h > 14 { 0.0 } else { 1.0 / (h as f32).powf(1.15) });
        let orgue = table(&|h| match h {
            1 => 1.0,
            2 => 0.7,
            3 => 0.45,
            4 => 0.35,
            6 => 0.18,
            8 => 0.14,
            _ => 0.0,
        });
        let layer = || Layer {
            osc: [Osc::default(); NOTES * OSC],
            level: 0.0,
            target: 0.0,
            step: 0.0,
            timbre: 0,
            key: 0,
            lp: [0.0; 4],
            font: None,
        };
        Self { tables: [chaud, clair, orgue], layers: [layer(), layer(), layer()], cur: None, drones: Default::default() }
    }

    pub fn active(&self) -> bool {
        self.layers.iter().any(|l| l.level > 0.0 || l.target > 0.0)
    }

    /// Une banque vient d'arriver : la nappe qui l'attendait passe dessus en douceur.
    /// Rend la banque si elle était déjà là.
    pub fn load(&mut self, n: usize, d: Drone, seconds: f32) -> Option<Drone> {
        if self.drones.get(n).is_none_or(|x| x.is_some()) {
            return Some(d);
        }
        self.drones[n] = Some(d);
        if let Some(c) = self.cur
            && self.layers[c].timbre == n + MADE
        {
            let key = self.layers[c].key;
            self.set(true, key, (n + MADE) as u8, seconds);
        }
        None
    }

    /// Nouvelle note ou nouveau timbre : l'ancienne nappe s'efface pendant que l'autre arrive.
    pub fn set(&mut self, on: bool, key: u8, timbre: u8, seconds: f32) {
        let step = 1.0 / (seconds.max(0.02) * SRF as f32);
        let timbre = (timbre as usize).min(MADE + PADS.len() - 1);
        let font = timbre.checked_sub(MADE).filter(|n| self.drones[*n].is_some());
        if on
            && let Some(c) = self.cur
            && self.layers[c].key == key
            && self.layers[c].timbre == timbre
            && self.layers[c].font == font
        {
            self.layers[c].target = 1.0;
            self.layers[c].step = step;
            return;
        }
        if let Some(c) = self.cur.take() {
            self.layers[c].target = 0.0;
            self.layers[c].step = step;
        }
        if !on {
            return;
        }
        let i = (0..3).min_by(|a, b| self.layers[*a].level.total_cmp(&self.layers[*b].level)).unwrap();
        self.hush(i);
        let l = &mut self.layers[i];
        l.font = font;
        l.level = 0.0;
        l.target = 1.0;
        l.step = step;
        l.key = key;
        l.timbre = timbre;
        l.lp = [0.0; 4];
        // Grave entre Fa1 et Mi2, quel que soit le ton : jamais boueux, jamais criard.
        let root = 36 + key as i32 - if key > 4 { 12 } else { 0 };
        self.cur = Some(i);
        if let Some(d) = font.and_then(|n| self.drones[n].as_mut()) {
            for (semi, amp) in CHORD {
                d[i].midi([0x90, (root + semi) as u8, (30.0 + 80.0 * amp) as u8]);
            }
            return;
        }
        for (n, (semi, amp)) in CHORD.iter().enumerate() {
            let f = 440.0 * 2f64.powf((root + semi - 69) as f64 / 12.0);
            for o in 0..OSC {
                let cents = [-5.0, 0.0, 5.5][o] * if *semi == 0 { 0.4 } else { 1.0 };
                let pan = [0.15, 0.5, 0.85][o] as f32;
                let pan = if *semi == 0 { 0.5 } else { pan };
                let k = n * OSC + o;
                l.osc[k] = Osc {
                    phase: (k as f32 * 0.377) % 1.0,
                    step: (f * 2f64.powf(cents / 1200.0) / SRF) as f32,
                    l: amp * (1.0 - pan).sqrt() * 0.42,
                    r: amp * pan.sqrt() * 0.42,
                    swell: k as f32 * 0.219,
                    swell_step: (0.05 + 0.013 * (k % 7) as f32) / SRF as f32,
                };
            }
        }
    }

    /// Coupe net la banque d'une couche devenue muette.
    fn hush(&mut self, i: usize) {
        if let Some(d) = self.layers[i].font.take().and_then(|n| self.drones[n].as_mut()) {
            d[i].midi([0xB0, 120, 0]);
        }
    }

    pub fn scale(&mut self, g: f32) {
        self.layers.iter_mut().for_each(|l| l.level *= g);
    }

    /// Ajoute la nappe dans `out`.
    pub fn render(&mut self, out: &mut [[f32; 2]], gain: f32) {
        for i in 0..self.layers.len() {
            let l = &mut self.layers[i];
            if l.level <= 0.0 && l.target <= 0.0 {
                self.hush(i);
                continue;
            }
            if let Some(d) = l.font.and_then(|n| self.drones[n].as_mut()) {
                let mut tmp = [[0f32; 2]; BLOCK];
                for b in out.chunks_mut(BLOCK) {
                    let tmp: &mut [Frame] = &mut tmp[..b.len()];
                    tmp.fill([0.0; 2]);
                    d[i].process(tmp);
                    for (f, t) in b.iter_mut().zip(tmp) {
                        let g = l.advance() * gain * EVEN;
                        f[0] += t[0] * g;
                        f[1] += t[1] * g;
                    }
                }
                continue;
            }
            // En attendant une banque : le timbre calculé le plus proche.
            let made = [0, 1, 2, 0, 1, 1, 0, 0, 0][l.timbre];
            let t = &self.tables[made];
            let cut = [0.10f32, 0.42, 0.30][made];
            // Respiration lente, calculée une fois par bloc.
            let n = out.len() as f32;
            let mut amp = [0f32; NOTES * OSC];
            for (a, o) in amp.iter_mut().zip(&mut l.osc) {
                o.swell = (o.swell + o.swell_step * n) % 1.0;
                *a = 0.8 + 0.2 * (o.swell * std::f32::consts::TAU).sin();
            }
            for f in out.iter_mut() {
                let (mut a, mut b) = (0f32, 0f32);
                for (o, m) in l.osc.iter_mut().zip(&amp) {
                    let p = o.phase * SIZE as f32;
                    let i = p as usize;
                    let v = (t[i] + (t[i + 1] - t[i]) * (p - i as f32)) * m;
                    a += v * o.l;
                    b += v * o.r;
                    o.phase += o.step;
                    if o.phase >= 1.0 {
                        o.phase -= 1.0;
                    }
                }
                l.lp[0] += cut * (a - l.lp[0]);
                l.lp[1] += cut * (b - l.lp[1]);
                l.lp[2] += cut * (l.lp[0] - l.lp[2]);
                l.lp[3] += cut * (l.lp[1] - l.lp[3]);
                let g = l.advance() * gain;
                f[0] += l.lp[2] * g;
                f[1] += l.lp[3] * g;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{SR, TIMBRES};

    fn run(p: &mut Pad, sec: f32) -> (f32, f32) {
        let (mut sum, mut n, mut low) = (0f32, 0usize, f32::MAX);
        for _ in 0..(sec * 4.0) as usize {
            let mut b = vec![[0f32; 2]; SR as usize / 4];
            b.chunks_mut(BLOCK).for_each(|c| p.render(c, 1.0));
            let e = b.iter().map(|f| f[0] * f[0] + f[1] * f[1]).sum::<f32>();
            (sum, n, low) = (sum + e, n + b.len() * 2, low.min(e / b.len() as f32 / 2.0));
        }
        (10.0 * (sum / n as f32).log10(), 10.0 * low.log10())
    }

    /// Volume des timbres, creux pendant un changement de ton, silence à la fin.
    /// SELAH_LIVRAISON=dossier
    #[test]
    #[ignore]
    fn nappes_des_banques() {
        let dir = std::path::PathBuf::from(std::env::var("SELAH_LIVRAISON").unwrap()).join("Banques");
        let mut p = Pad::new();
        for (t, name) in TIMBRES.iter().enumerate() {
            if let Some(n) = t.checked_sub(MADE) {
                let f = || crate::sf2::plug(&dir.join(format!("{}.sf2", PADS[n])), Some("0:0")).unwrap();
                p.load(n, Box::new([f(), f(), f()]), 2.0);
            }
            p.set(true, 2, t as u8, 2.0);
            run(&mut p, 4.0);
            let (db, low) = run(&mut p, 12.0);
            p.set(true, 7, t as u8, 2.0);
            let (_, dip) = run(&mut p, 3.0);
            p.set(false, 0, 0, 1.0);
            run(&mut p, 1.5);
            println!("{name:<16} {db:+.1} dB, minimum {low:+.1}, pendant le changement {dip:+.1}");
            assert!(!p.active() && dip > db - 9.0, "{name}");
        }
    }
}
