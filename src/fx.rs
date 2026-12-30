//! Effets intégrés : filtre, réverbération, écho calé au tempo, limiteur.

use crate::model::SRF;

#[derive(Clone, Copy)]
pub struct Smooth {
    pub v: f32,
    pub to: f32,
    pub step: f32,
}
impl Smooth {
    pub fn new(v: f32) -> Self {
        Self { v, to: v, step: 1.0 }
    }
    /// Va vers `to` en `sec` secondes.
    pub fn go(&mut self, to: f32, sec: f32) {
        self.to = to;
        self.step = ((to - self.v).abs() / (sec.max(0.0005) * SRF as f32)).max(1e-9);
    }
    #[inline]
    pub fn next(&mut self) -> f32 {
        if self.v < self.to {
            self.v = (self.v + self.step).min(self.to);
        } else if self.v > self.to {
            self.v = (self.v - self.step).max(self.to);
        }
        self.v
    }
    pub fn idle(&self) -> bool {
        self.v == 0.0 && self.to == 0.0
    }
}

/// Un seul bouton : à gauche on assourdit, à droite on amincit.
pub struct Filter {
    s: [[f32; 2]; 2],
    knob: f32,
    pub to: f32,
}
impl Filter {
    pub fn new() -> Self {
        Self { s: [[0.0; 2]; 2], knob: 0.0, to: 0.0 }
    }
    pub fn run(&mut self, buf: &mut [[f32; 2]]) {
        for chunk in buf.chunks_mut(16) {
            self.knob += (self.to - self.knob) * 0.02;
            if (self.to - self.knob).abs() < 0.0005 {
                self.knob = self.to;
            }
            let k = self.knob;
            let mix = (k.abs() * 20.0).min(1.0);
            if mix == 0.0 {
                self.s = [[0.0; 2]; 2];
                continue;
            }
            let hz = if k < 0.0 { 18_000.0 * (140.0f32 / 18_000.0).powf(-k) } else { 20.0 * (4000.0f32 / 20.0).powf(k) };
            let g = (std::f32::consts::PI * hz / SRF as f32).tan();
            let r = 1.1;
            let h = 1.0 / (1.0 + r * g + g * g);
            for f in chunk {
                for c in 0..2 {
                    let s = &mut self.s[c];
                    let hp = (f[c] - (r + g) * s[0] - s[1]) * h;
                    let v1 = g * hp;
                    let bp = v1 + s[0];
                    s[0] = v1 + bp;
                    let v2 = g * bp;
                    let lp = v2 + s[1];
                    s[1] = v2 + lp;
                    let wet = if k < 0.0 { lp } else { hp };
                    f[c] += (wet - f[c]) * mix;
                }
            }
        }
    }
}

/// Les molettes Cutoff et Résonance d'un clavier, pour n'importe quel son. Au milieu, rien ne
/// change ; vers la gauche le son s'assourdit, vers la droite il s'éclaircit.
pub struct Tone {
    low: [[f32; 2]; 2],
    peak: [[f32; 2]; 2],
    air: [f32; 2],
    cut: f32,
    res: f32,
    /// −1 à 1.
    pub cut_to: f32,
    /// 0 à 1.
    pub res_to: f32,
}
impl Tone {
    pub fn new() -> Self {
        Self { low: [[0.0; 2]; 2], peak: [[0.0; 2]; 2], air: [0.0; 2], cut: 0.0, res: 0.0, cut_to: 0.0, res_to: 0.0 }
    }
    pub fn run(&mut self, buf: &mut [[f32; 2]]) {
        let warp = |hz: f32| (std::f32::consts::PI * hz / SRF as f32).tan();
        for chunk in buf.chunks_mut(16) {
            for (v, to) in [(&mut self.cut, self.cut_to), (&mut self.res, self.res_to)] {
                *v += (to - *v) * 0.02;
                if (to - *v).abs() < 0.0005 {
                    *v = to;
                }
            }
            let (k, res) = (self.cut, self.res);
            if k == 0.0 && res == 0.0 {
                self.low = [[0.0; 2]; 2];
                self.peak = [[0.0; 2]; 2];
                self.air = [0.0; 2];
                continue;
            }
            let hz = 18_000.0 * (180.0f32 / 18_000.0).powf((-k).max(0.0));
            let dull = (-k * 20.0).clamp(0.0, 1.0);
            let (g, r) = (warp(hz), 1.41);
            let h = 1.0 / (1.0 + r * g + g * g);
            // La bosse suit la coupure, et reste dans l'oreille quand tout est ouvert.
            let (pg, pr) = (warp(hz.min(4500.0 * (1.0 + k.max(0.0)))), 0.3);
            let ph = 1.0 / (1.0 + pr * pg + pg * pg);
            let bump = res * 2.2 * pr;
            let air = 10f32.powf(k.max(0.0) * 9.0 / 20.0) - 1.0;
            let a = 1.0 - (-std::f32::consts::TAU * 2800.0 / SRF as f32).exp();
            for f in chunk {
                for c in 0..2 {
                    let s = &mut self.low[c];
                    let hp = (f[c] - (r + g) * s[0] - s[1]) * h;
                    let bp = g * hp + s[0];
                    s[0] = g * hp + bp;
                    let lp = g * bp + s[1];
                    s[1] = g * bp + lp;
                    let x = f[c] + (lp - f[c]) * dull;
                    let s = &mut self.peak[c];
                    let hp = (x - (pr + pg) * s[0] - s[1]) * ph;
                    let bp = pg * hp + s[0];
                    s[0] = pg * hp + bp;
                    s[1] += 2.0 * pg * bp;
                    let x = x + bp * bump;
                    self.air[c] += (x - self.air[c]) * a;
                    f[c] = x + (x - self.air[c]) * air;
                }
            }
        }
    }
}

const LINES: usize = 8;

/// Grande salle : huit lignes à retard croisées.
pub struct Reverb {
    lines: [Vec<f32>; LINES],
    pos: [usize; LINES],
    low: [f32; LINES],
    pre: Vec<[f32; 2]>,
    pre_pos: usize,
    diff: [Vec<f32>; 4],
    diff_pos: [usize; 4],
    hp: [f32; 2],
}
impl Reverb {
    pub fn new() -> Self {
        let len = [1687, 2053, 2389, 2711, 3067, 3433, 3823, 4217];
        Self {
            lines: len.map(|l| vec![0.0; l]),
            pos: [0; LINES],
            low: [0.0; LINES],
            pre: vec![[0.0; 2]; (0.028 * SRF) as usize],
            pre_pos: 0,
            diff: [211, 317, 263, 389].map(|l| vec![0.0; l]),
            diff_pos: [0; 4],
            hp: [0.0; 2],
        }
    }
    pub fn clear(&mut self) {
        self.lines.iter_mut().chain(self.diff.iter_mut()).for_each(|l| l.fill(0.0));
        self.pre.fill([0.0; 2]);
        self.low = [0.0; LINES];
    }
    /// `inp` : ce qui est envoyé. Ajoute la réverbération seule dans `out`.
    pub fn run(&mut self, inp: &[[f32; 2]], out: &mut [[f32; 2]]) {
        for (i, o) in inp.iter().zip(out) {
            let mut x = self.pre[self.pre_pos];
            self.pre[self.pre_pos] = *i;
            self.pre_pos = (self.pre_pos + 1) % self.pre.len();
            for c in 0..2 {
                // Pas de grave dans la réverbération : le mix reste propre.
                self.hp[c] += 0.022 * (x[c] - self.hp[c]);
                x[c] -= self.hp[c];
                for d in [c, c + 2] {
                    let p = self.diff_pos[d];
                    let z = self.diff[d][p];
                    let v = x[c] - 0.6 * z;
                    self.diff[d][p] = v;
                    x[c] = z + 0.6 * v;
                    self.diff_pos[d] = (p + 1) % self.diff[d].len();
                }
            }
            let mut v = [0f32; LINES];
            for k in 0..LINES {
                let y = self.lines[k][self.pos[k]];
                self.low[k] += 0.42 * (y - self.low[k]);
                // Environ 2,8 s de queue, plus courte dans l'aigu.
                let g = 10f32.powf(-3.0 * self.lines[k].len() as f32 / (2.8 * SRF as f32));
                v[k] = self.low[k] * g;
            }
            o[0] += (v[0] - v[2] + v[4] - v[6]) * 0.55;
            o[1] += (v[1] - v[3] + v[5] - v[7]) * 0.55;
            let s = v.iter().sum::<f32>() * (2.0 / LINES as f32);
            for k in 0..LINES {
                let w = v[k] - s + x[k % 2] * 0.35;
                self.lines[k][self.pos[k]] = if w.abs() < 1e-15 { 0.0 } else { w };
                self.pos[k] = (self.pos[k] + 1) % self.lines[k].len();
            }
        }
    }
}

/// Écho gauche-droite à la croche pointée.
pub struct Echo {
    buf: Vec<[f32; 2]>,
    pos: usize,
    delay: f32,
    pub to: f32,
    low: [f32; 2],
}
impl Echo {
    pub fn new() -> Self {
        Self { buf: vec![[0.0; 2]; SRF as usize * 3], pos: 0, delay: 24_000.0, to: 24_000.0, low: [0.0; 2] }
    }
    pub fn clear(&mut self) {
        self.buf.fill([0.0; 2]);
    }
    pub fn tempo(&mut self, bpm: f64, compound: bool) {
        // Binaire : croche pointée. Ternaire : deux croches sur trois.
        let part = if compound { 2.0 / 3.0 } else { 0.75 };
        self.to = (60.0 / bpm.max(20.0) * part * SRF).min(SRF * 2.9) as f32;
    }
    pub fn run(&mut self, inp: &[[f32; 2]], out: &mut [[f32; 2]]) {
        let n = self.buf.len();
        for (i, o) in inp.iter().zip(out) {
            self.delay += (self.to - self.delay) * 0.0004;
            let p = self.pos as f32 + n as f32 - self.delay;
            let k = p as usize;
            let f = p - k as f32;
            let (a, b) = (self.buf[k % n], self.buf[(k + 1) % n]);
            let y = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
            for c in 0..2 {
                self.low[c] += 0.35 * (y[c] - self.low[c]);
                o[c] += self.low[c];
            }
            let m = (i[0] + i[1]) * 0.5;
            self.buf[self.pos] = [m + self.low[1] * 0.45, self.low[0] * 0.75];
            self.pos = (self.pos + 1) % n;
        }
    }
}

const LOOK: usize = 96;

/// Empêche toute saturation : il voit 2 ms en avance et baisse à temps.
pub struct Limiter {
    delay: [[f32; 2]; LOOK],
    need: [f32; LOOK],
    avg: [f32; LOOK],
    sum: f64,
    pos: usize,
    env: f32,
    pub least: f32,
}
impl Limiter {
    pub const CEIL: f32 = 0.97;
    /// Retard qu'il ajoute, en échantillons.
    pub const DELAY: usize = LOOK - 1;
    pub fn new() -> Self {
        Self {
            delay: [[0.0; 2]; LOOK],
            need: [1.0; LOOK],
            avg: [1.0; LOOK],
            sum: LOOK as f64,
            pos: 0,
            env: 1.0,
            least: 1.0,
        }
    }
    pub fn run(&mut self, buf: &mut [[f32; 2]]) {
        self.least = 1.0;
        for f in buf {
            for s in f.iter_mut() {
                if !s.is_finite() {
                    *s = 0.0;
                }
            }
            let peak = f[0].abs().max(f[1].abs());
            self.need[self.pos] = if peak > Self::CEIL { Self::CEIL / peak } else { 1.0 };
            let low = self.need.iter().copied().fold(1.0, f32::min);
            // Remonte en 120 ms environ, descend tout de suite.
            self.env = if low < self.env { low } else { self.env + (low - self.env) * 0.00018 };
            self.sum += self.env as f64 - self.avg[self.pos] as f64;
            self.avg[self.pos] = self.env;
            let g = ((self.sum / LOOK as f64) as f32).min(1.0);
            self.least = self.least.min(g);
            let next = (self.pos + 1) % LOOK;
            let d = self.delay[next];
            self.delay[self.pos] = *f;
            self.pos = next;
            *f = [(d[0] * g).clamp(-1.0, 1.0), (d[1] * g).clamp(-1.0, 1.0)];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_limiteur_ne_depasse_jamais() {
        let mut l = Limiter::new();
        let mut b: Vec<[f32; 2]> = (0..48_000)
            .map(|i| {
                let a = if (i / 6000) % 2 == 0 { 0.4 } else { 5.0 };
                [(i as f32 * 0.07).sin() * a, (i as f32 * 0.031).cos() * a]
            })
            .collect();
        l.run(&mut b);
        let top = b.iter().flat_map(|f| f.iter()).fold(0f32, |m, v| m.max(v.abs()));
        assert!(top <= Limiter::CEIL + 0.002, "{top}");
        // Et il ne touche pas à ce qui passe déjà.
        let mut l = Limiter::new();
        let src: Vec<[f32; 2]> = (0..4800).map(|i| [(i as f32 * 0.07).sin() * 0.9; 2]).collect();
        let mut b = src.clone();
        l.run(&mut b);
        assert!((LOOK..4800).all(|i| (b[i][0] - src[i - LOOK + 1][0]).abs() < 1e-5));
    }

    #[test]
    fn la_reverberation_s_eteint() {
        let mut r = Reverb::new();
        let mut inp = vec![[0f32; 2]; 48_000 * 8];
        inp[0] = [1.0; 2];
        let mut out = vec![[0f32; 2]; inp.len()];
        r.run(&inp, &mut out);
        let e = |a: usize, b: usize| out[a..b].iter().map(|f| f[0] * f[0]).sum::<f32>();
        assert!(e(2000, 48_000) > 1e-3);
        assert!(e(48_000 * 6, 48_000 * 7) < e(2000, 48_000) * 1e-5);
    }

    #[test]
    fn filtre_neutre_transparent() {
        let mut f = Filter::new();
        let src: Vec<[f32; 2]> = (0..512).map(|i| [(i as f32 * 0.3).sin(); 2]).collect();
        let mut b = src.clone();
        f.run(&mut b);
        assert_eq!(b, src);
    }
}
