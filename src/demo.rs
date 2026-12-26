//! Sons de démonstration, fabriqués par le logiciel pour jouer dès le premier lancement.

use crate::audio_file::{self, Frame};
use crate::model::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Groove {
    /// 4/4 posé, 2 mesures.
    Lent,
    /// 4/4 qui avance, 2 mesures.
    Louange,
    /// 12/8 à la cloche, 2 mesures.
    Cloche,
    /// 6/8 de ballade, 2 mesures (4 temps ternaires).
    Ballade,
    /// Compas (konpa) direct, 2 mesures.
    Compas,
    /// Compas love, plus lent et plus nu, 2 mesures.
    CompasDoux,
    /// Batterie lofi traînante, étouffée, avec un peu de poussière, 2 mesures.
    Lofi,
    /// Lofi plus vif, façon boom bap, 2 mesures.
    LofiVif,
}

struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

const SRF32: f32 = SR as f32;

/// Pose un son à un endroit ; ce qui dépasse revient au début (la boucle reste sans trou).
fn put(out: &mut [Frame], at: f64, gain: f32, pan: f32, s: &[f32]) {
    let n = out.len();
    let p = (at * SRF).round() as usize;
    let (l, r) = ((1.0 - pan).min(1.0) * gain, (1.0 + pan).min(1.0) * gain);
    for (i, v) in s.iter().enumerate() {
        let f = &mut out[(p + i) % n];
        f[0] += v * l;
        f[1] += v * r;
    }
}

fn make(sec: f32, mut f: impl FnMut(f32, usize) -> f32) -> Vec<f32> {
    let n = (sec * SRF32) as usize;
    (0..n).map(|i| f(i as f32 / SRF32, i) * ((n - i) as f32 / 400.0).min(1.0)).collect()
}

fn kick() -> Vec<f32> {
    let mut ph = 0f32;
    make(0.42, |t, _| {
        ph += (48.0 + 110.0 * (-t * 38.0).exp()) / SRF32;
        let body = (ph * std::f32::consts::TAU).sin() * (-t * 9.0).exp();
        let tick = (t * 2400.0 * std::f32::consts::TAU).sin() * (-t * 420.0).exp() * 0.35;
        ((body + tick) * 1.5).tanh() * 0.8
    })
}

fn snare(r: &mut Rng) -> Vec<f32> {
    let (mut lp, mut hp) = (0f32, 0f32);
    make(0.32, |t, _| {
        let n = r.next();
        lp += 0.55 * (n - lp);
        hp += 0.12 * (lp - hp);
        let wires = (lp - hp) * (-t * 17.0).exp() * 0.8;
        let skin = ((t * 188.0 * std::f32::consts::TAU).sin() + 0.5 * (t * 331.0 * std::f32::consts::TAU).sin())
            * (-t * 26.0).exp()
            * 0.42;
        ((wires + skin) * 1.3).tanh() * 0.62
    })
}

fn rim() -> Vec<f32> {
    make(0.09, |t, _| {
        ((t * 1720.0 * std::f32::consts::TAU).sin() + 0.6 * (t * 2630.0 * std::f32::consts::TAU).sin())
            * (-t * 85.0).exp()
            * 0.4
    })
}

fn hat(r: &mut Rng, len: f32) -> Vec<f32> {
    let (mut a, mut b) = (0f32, 0f32);
    make(len * 5.0, |t, _| {
        let n = r.next();
        a += 0.62 * (n - a);
        let x = n - a;
        b += 0.5 * (x - b);
        (x - b * 0.5) * (-t / len).exp() * 0.42
    })
}

fn shaker(r: &mut Rng, len: f32) -> Vec<f32> {
    let (mut a, mut b) = (0f32, 0f32);
    make(len, |t, _| {
        a += 0.45 * (r.next() - a);
        b += 0.3 * (a - b);
        let x = t / len;
        (a - b) * (x * std::f32::consts::PI).sin().powi(2) * 0.6
    })
}

/// Cloche de fer, comme le gankogui : deux partiels qui ne sont pas des harmoniques.
fn bell(hz: f32) -> Vec<f32> {
    make(0.3, |t, _| {
        let s = |k: f32, a: f32, d: f32| (t * hz * k * std::f32::consts::TAU).sin() * a * (-t * d).exp();
        (s(1.0, 0.5, 15.0) + s(1.504, 0.36, 20.0) + s(2.71, 0.18, 34.0) + s(4.23, 0.1, 60.0)) * 0.5
    })
}

fn drum(hz: f32, slap: f32, r: &mut Rng) -> Vec<f32> {
    let mut ph = 0f32;
    let mut lp = 0f32;
    make(0.35, |t, _| {
        ph += hz * (1.0 + 0.5 * (-t * 55.0).exp()) / SRF32;
        lp += 0.3 * (r.next() - lp);
        (ph * std::f32::consts::TAU).sin() * (-t * 13.0).exp() * 0.5 + lp * (-t * 110.0).exp() * slap
    })
}

fn bass(semi: i32, len: f32) -> Vec<f32> {
    let hz = 440.0 * 2f32.powf((semi - 69) as f32 / 12.0);
    make(len, |t, _| {
        let w = t * hz * std::f32::consts::TAU;
        let env = (t * 220.0).min(1.0) * (-t * 1.9).exp() * ((len - t) * 40.0).clamp(0.0, 1.0);
        (w.sin() + 0.42 * (2.0 * w).sin() * (-t * 5.0).exp() + 0.16 * (3.0 * w).sin() * (-t * 11.0).exp()) * env * 0.42
    })
}

/// Corde de guitare étouffée de la paume, comme les coups secs du compas.
fn pluck(semi: i32, len: f32, bright: f32, r: &mut Rng) -> Vec<f32> {
    let hz = 440.0 * 2f32.powf((semi - 69) as f32 / 12.0);
    let period = SRF32 / hz;
    let n = period as usize;
    let mut line: Vec<f32> = (0..n + 2).map(|_| r.next()).collect();
    let (mut at, mut lp) = (0usize, 0f32);
    let frac = period - n as f32;
    let mut soft = 0f32;
    make(len, |t, _| {
        let (a, b) = (line[at % (n + 1)], line[(at + 1) % (n + 1)]);
        let x = b + (a - b) * frac;
        lp += bright * (x - lp);
        line[at % (n + 1)] = lp * 0.996;
        at += 1;
        soft += 0.45 * (x - soft);
        soft * ((len - t) * 60.0).clamp(0.0, 1.0) * 0.34
    })
}

/// Piano électrique : une porteuse et sa petite cloche.
fn keys(semi: i32, len: f32) -> Vec<f32> {
    let hz = 440.0 * 2f32.powf((semi - 69) as f32 / 12.0);
    make(len, |t, _| {
        let w = t * hz * std::f32::consts::TAU;
        let m = (w * 1.0).sin() * 1.1 * (-t * 3.2).exp() + (w * 14.0).sin() * 0.12 * (-t * 16.0).exp();
        (w + m).sin() * (t * 500.0).min(1.0) * (-t * 1.35).exp() * ((len - t) * 18.0).clamp(0.0, 1.0) * 0.16
    })
}

fn empty(beats: f64, bpm: f64) -> Vec<Frame> {
    vec![[0.0; 2]; (beats * 60.0 / bpm * SRF).round() as usize]
}

/// Petite salle, calculée en rond pour que la boucle se referme.
fn room(d: &mut [Frame], amount: f32) {
    let src: Vec<Frame> = d.to_vec();
    let n = d.len();
    let mut r = Rng(77);
    for k in 1..26 {
        let t = 0.007 + 0.011 * k as f32 + 0.003 * r.next();
        let g = amount * (-(k as f32) / 7.0).exp() * if k % 2 == 0 { -1.0 } else { 1.0 };
        let (dl, dr) = ((t * SRF32) as usize, ((t * 1.09 + 0.002) * SRF32) as usize);
        for i in 0..n {
            d[i][0] += src[(i + n - dl % n) % n][0] * g;
            d[i][1] += src[(i + n - dr % n) % n][1] * g;
        }
    }
}

pub fn beats(g: Groove) -> f64 {
    if g == Groove::Ballade { 4.0 } else { 8.0 }
}

pub fn groove(g: Groove, bpm: f64) -> Vec<Frame> {
    let n = beats(g);
    let mut o = empty(n, bpm);
    let q = 60.0 / bpm;
    let mut r = Rng(0x2545F491);
    let (k, s, rs) = (kick(), snare(&mut r), rim());
    // Légers écarts de force et de place : une main, pas une machine.
    let mut h = Rng(99);
    let mut hu = move |v: f32| (v * (1.0 + 0.09 * h.next()), 0.0022 * h.next() as f64);
    macro_rules! hit {
        ($b:expr, $g:expr, $p:expr, $s:expr) => {{
            let (g, d) = hu($g);
            put(&mut o, (($b) * q + d).max(0.0), g, $p, $s);
        }};
    }
    match g {
        Groove::Lent => {
            for b in [0.0, 2.5, 4.0, 5.75, 6.5] {
                hit!(b, 0.9, 0.0, &k);
            }
            for b in [1.0, 3.0, 5.0, 7.0] {
                hit!(b, 0.8, 0.02, &s);
            }
            for i in 0..16 {
                let v = if i % 2 == 0 { 0.42 } else { 0.24 };
                let open = i == 15;
                let hh = hat(&mut r, if open { 0.11 } else { 0.028 });
                hit!(i as f64 * 0.5, v, 0.25, &hh);
            }
            hit!(3.75, 0.2, 0.02, &s);
        }
        Groove::Louange => {
            for b in 0..8 {
                hit!(b as f64, 0.88, 0.0, &k);
            }
            hit!(3.5, 0.6, 0.0, &k);
            for b in [1.0, 3.0, 5.0, 7.0] {
                hit!(b, 0.78, 0.02, &s);
            }
            for i in 0..16 {
                let hh = hat(&mut r, if i % 2 == 1 { 0.065 } else { 0.022 });
                hit!(i as f64 * 0.5, if i % 2 == 1 { 0.44 } else { 0.28 }, 0.25, &hh);
            }
            for i in 0..32 {
                let sh = shaker(&mut r, 0.075);
                hit!(i as f64 * 0.25, [0.5, 0.2, 0.36, 0.24][i % 4], -0.4, &sh);
            }
        }
        Groove::Cloche => {
            // Le motif de cloche 12/8 d'Afrique de l'Ouest : 2 2 1 2 2 2 1.
            let (lo, hi) = (bell(560.0), bell(840.0));
            for m in 0..2 {
                let base = m as f64 * 4.0;
                for (i, p) in [0, 2, 4, 5, 7, 9, 11].iter().enumerate() {
                    hit!(base + *p as f64 / 3.0, if i == 0 { 0.6 } else { 0.42 }, 0.3, if i == 0 { &lo } else { &hi });
                }
                for b in [0.0, 2.0] {
                    hit!(base + b, 0.85, 0.0, &k);
                }
                hit!(base + 3.0 + 2.0 / 3.0, 0.5, 0.0, &k);
                let (t1, t2) = (drum(196.0, 0.3, &mut r), drum(262.0, 0.5, &mut r));
                for (p, v, high) in
                    [(2, 0.4, true), (3, 0.6, false), (5, 0.35, true), (6, 0.4, true), (8, 0.55, false), (9, 0.6, false), (11, 0.45, true)]
                {
                    hit!(base + p as f64 / 3.0, v, if high { -0.3 } else { -0.15 }, if high { &t2 } else { &t1 });
                }
                for i in 0..12 {
                    let sh = shaker(&mut r, 0.085);
                    hit!(base + i as f64 / 3.0, if i % 3 == 0 { 0.55 } else { 0.28 }, 0.45, &sh);
                }
            }
        }
        Groove::Ballade => {
            for b in [0.0, 2.0, 2.0 + 2.0 / 3.0] {
                hit!(b, 0.85, 0.0, &k);
            }
            for b in [1.0, 3.0] {
                hit!(b, 0.6, 0.05, &rs);
                hit!(b, 0.3, 0.02, &s);
            }
            for i in 0..12 {
                let hh = hat(&mut r, 0.026);
                hit!(i as f64 / 3.0, if i % 3 == 0 { 0.4 } else { 0.22 }, 0.25, &hh);
            }
        }
        Groove::Compas => {
            let (cow, high) = (bell(560.0), bell(590.0));
            let (open, low, slap) = (drum(262.0, 0.25, &mut r), drum(188.0, 0.2, &mut r), drum(330.0, 0.9, &mut r));
            for m in 0..2 {
                let b = m as f64 * 4.0;
                // Le pied sur 1 et 3, un rappel après le 2.
                for (p, v) in [(0.0, 0.92), (1.5, 0.5), (2.0, 0.88)] {
                    hit!(b + p, v, 0.0, &k);
                }
                for (p, v) in [(1.0, 0.7), (1.75, 0.2), (3.0, 0.74)] {
                    hit!(b + p, v, 0.02, &s);
                }
                // La cloche tient la mesure, comme le « tambour-cloche » du compas direct.
                for (p, v, hi) in [(0.0, 0.46, false), (1.0, 0.3, true), (1.5, 0.34, true), (2.0, 0.42, false), (3.0, 0.3, true), (3.5, 0.34, true)] {
                    hit!(b + p, v, 0.35, if hi { &high } else { &cow });
                }
                for i in 0..16 {
                    // Doubles croches à peine balancées.
                    let at = i as f64 * 0.25 + if i % 2 == 1 { 0.018 } else { 0.0 };
                    let v = [0.42, 0.14, 0.26, 0.16][i % 4] * if i % 8 == 0 { 1.15 } else { 1.0 };
                    let hh = hat(&mut r, if i == 14 && m == 1 { 0.13 } else { 0.022 });
                    hit!(b + at, v, 0.22, &hh);
                    let sh = shaker(&mut r, 0.06);
                    hit!(b + at, [0.22, 0.1, 0.3, 0.12][i % 4], -0.45, &sh);
                }
                // Congas : les réponses entre les temps, la dernière mesure en dit un peu plus.
                for (p, v, d) in [(0.5, 0.36, &slap), (1.5, 0.5, &open), (1.75, 0.42, &open), (2.5, 0.34, &slap), (3.5, 0.52, &low), (3.75, 0.44, &low)] {
                    hit!(b + p, v, -0.28, d);
                }
                if m == 1 {
                    hit!(b + 3.25, 0.34, -0.2, &open);
                }
            }
        }
        Groove::CompasDoux => {
            let (open, low) = (drum(247.0, 0.2, &mut r), drum(180.0, 0.15, &mut r));
            for m in 0..2 {
                let b = m as f64 * 4.0;
                for (p, v) in [(0.0, 0.85), (2.0, 0.75), (3.5, 0.36)] {
                    hit!(b + p, v, 0.0, &k);
                }
                // Baguette sur le cercle : 3 + 3 + 2, le balancement du compas love.
                for (p, v) in [(0.75, 0.5), (1.5, 0.62), (2.75, 0.48), (3.5, 0.6)] {
                    hit!(b + p, v, 0.12, &rs);
                }
                hit!(b + 3.0, 0.34, 0.02, &s);
                for i in 0..16 {
                    let at = i as f64 * 0.25 + if i % 2 == 1 { 0.02 } else { 0.0 };
                    let hh = hat(&mut r, 0.02);
                    hit!(b + at, [0.34, 0.12, 0.22, 0.13][i % 4], 0.24, &hh);
                    if i % 2 == 0 {
                        let sh = shaker(&mut r, 0.08);
                        hit!(b + at, 0.24, -0.4, &sh);
                    }
                }
                for (p, v, d) in [(1.0, 0.3, &open), (1.25, 0.24, &open), (2.5, 0.4, &low), (3.25, 0.3, &open), (3.75, 0.42, &low)] {
                    hit!(b + p, v, -0.3, d);
                }
            }
        }
        Groove::Lofi | Groove::LofiVif => {
            let vif = g == Groove::LofiVif;
            // Contretemps en retard et caisse claire un peu derrière : tout le caractère est là.
            let swing = if vif { 0.05 } else { 0.075 };
            let place = |p: f64| if ((p * 4.0).round() as i64) % 2 == 1 { p + swing } else { p };
            let kicks: &[(f64, f32)] = if vif {
                &[(0.0, 0.95), (0.75, 0.55), (2.5, 0.8), (4.0, 0.92), (5.75, 0.6), (6.5, 0.82), (6.75, 0.4)]
            } else {
                &[(0.0, 0.92), (1.75, 0.5), (2.5, 0.76), (4.0, 0.9), (6.25, 0.55), (6.5, 0.74)]
            };
            for (p, v) in kicks {
                hit!(place(*p), *v, 0.0, &k);
            }
            for p in [1.0, 3.0, 5.0, 7.0] {
                hit!(p + 0.022, 0.62, 0.03, &s);
                hit!(p + 0.03, 0.3, 0.1, &rs);
            }
            hit!(place(3.75), 0.13, 0.03, &s);
            hit!(place(7.25), 0.12, 0.03, &s);
            for i in 0..16 {
                let p = i as f64 * 0.5 + if i % 2 == 1 { swing * 0.8 } else { 0.0 };
                let hh = hat(&mut r, if i == 11 { 0.12 } else { 0.03 });
                hit!(p, if i % 2 == 0 { 0.34 } else { 0.2 }, 0.2, &hh);
            }
            hit!(place(5.25), 0.12, 0.2, &hat(&mut Rng(3), 0.02));
        }
    }
    room(&mut o, if matches!(g, Groove::Lofi | Groove::LofiVif) { 0.05 } else { 0.10 });
    if matches!(g, Groove::Lofi | Groove::LofiVif) {
        dust(&mut o, 5200.0, 0.0035);
    }
    level(&mut o, 0.62);
    o
}

/// Vieux magnétophone : aigus étouffés, crêtes arrondies, souffle et poussière de disque.
fn dust(o: &mut [Frame], hz: f32, noise: f32) {
    let top = o.iter().flat_map(|f| f.iter()).fold(1e-6f32, |m, v| m.max(v.abs()));
    let mut r = Rng(1977);
    let k = 1.0 - (-std::f32::consts::TAU * hz / SRF32).exp();
    let mut lp = [[0f32; 2]; 2];
    let n = o.len();
    // Deux tours : le filtre arrive au début de la boucle dans l'état où elle finit.
    for pass in 0..2 {
        for f in o.iter_mut() {
            for c in 0..2 {
                let x = (f[c] / top * 1.7).tanh() * 0.72;
                lp[0][c] += k * (x - lp[0][c]);
                lp[1][c] += k * (lp[0][c] - lp[1][c]);
                if pass == 1 {
                    f[c] = lp[1][c] + r.next() * noise;
                }
            }
        }
    }
    for _ in 0..(n as f32 / SRF32 * 7.0) as usize {
        let at = (r.next().abs() * n as f32) as f64 / SRF;
        let g = 0.02 + 0.06 * r.next().powi(4);
        let tick = make(0.004, |t, _| (-t * 1500.0).exp());
        put(o, at, g, r.next() * 0.7, &tick);
    }
}

fn level(o: &mut [Frame], top: f32) {
    let p = o.iter().flat_map(|f| f.iter()).fold(1e-6f32, |m, v| m.max(v.abs()));
    o.iter_mut().for_each(|f| {
        f[0] *= top / p;
        f[1] *= top / p;
    });
}

/// Suite en Do : Do, Sol, La mineur, Fa. Deux temps ternaires ou quatre binaires par accord.
pub fn chords(kind: u8, bpm: f64, ternary: bool) -> Vec<Frame> {
    let bar = if ternary { 2.0 } else { 4.0 };
    let mut o = empty(bar * 4.0, bpm);
    let q = 60.0 / bpm;
    let prog = [(36, [60, 64, 67, 71]), (43, [59, 62, 67, 69]), (45, [60, 64, 67, 69]), (41, [60, 65, 67, 69])];
    for (m, (root, notes)) in prog.iter().enumerate() {
        let b = m as f64 * bar;
        if kind == 0 {
            let steps: &[(f64, f64)] =
                if ternary { &[(0.0, 1.0), (1.0, 0.62), (1.667, 0.33)] } else { &[(0.0, 1.4), (1.5, 0.5), (2.0, 1.4), (3.5, 0.5)] };
            for (p, l) in steps {
                put(&mut o, (b + p) * q, 0.9, 0.0, &bass(*root, (l * q) as f32));
            }
        } else {
            for (k, n) in notes.iter().enumerate() {
                put(&mut o, b * q + k as f64 * 0.012, 0.9, -0.3 + 0.2 * k as f32, &keys(*n, (bar * q * 0.98) as f32));
            }
            let up: &[f64] = if ternary { &[0.667, 1.0, 1.333] } else { &[1.5, 2.5, 3.0] };
            for (k, p) in up.iter().enumerate() {
                put(&mut o, (b + p) * q, 0.5, 0.3 - 0.3 * k as f32, &keys(notes[(k + 1) % 4] + 12, (q * 1.2) as f32));
            }
        }
    }
    room(&mut o, if kind == 0 { 0.02 } else { 0.12 });
    level(&mut o, 0.45);
    o
}

/// Compas en Do : la basse syncopée (0) ou la guitare en coups secs (1), 4 mesures.
fn compas(kind: u8, bpm: f64) -> Vec<Frame> {
    let mut o = empty(16.0, bpm);
    let q = 60.0 / bpm;
    let mut r = Rng(1955);
    let prog = [(36, [64, 67, 71]), (45, [64, 67, 72]), (38, [65, 69, 72]), (43, [65, 67, 71])];
    for (m, (root, notes)) in prog.iter().enumerate() {
        let b = m as f64 * 4.0;
        if kind == 0 {
            // Tonique avec le pied, quinte et octave entre les temps.
            for (p, l, up) in [(0.0, 0.7, 0), (1.5, 0.42, 7), (2.0, 0.7, 0), (3.0, 0.3, 7), (3.5, 0.42, 12)] {
                put(&mut o, (b + p) * q, if up == 0 { 0.95 } else { 0.72 }, 0.0, &bass(root + up, (l * q) as f32));
            }
        } else {
            for (p, v, l) in [(0.5, 0.9, 0.2), (1.25, 0.45, 0.12), (1.5, 0.75, 0.2), (2.5, 0.9, 0.2), (3.25, 0.45, 0.12), (3.5, 0.8, 0.28)] {
                for (k, n) in notes.iter().enumerate() {
                    let s = pluck(*n, (l * q * 1.6) as f32, 0.62, &mut r);
                    put(&mut o, (b + p) * q + k as f64 * 0.006, v, 0.25, &s);
                }
            }
        }
    }
    room(&mut o, if kind == 0 { 0.02 } else { 0.14 });
    level(&mut o, 0.45);
    o
}

/// Lofi en Do : basse ronde (0) ou accords de septième un peu passés (1), 4 mesures.
fn lofi(kind: u8, bpm: f64) -> Vec<Frame> {
    let mut o = empty(16.0, bpm);
    let q = 60.0 / bpm;
    let prog = [(41, [57, 60, 64, 67]), (40, [55, 59, 62, 67]), (38, [57, 60, 64, 65]), (36, [55, 59, 62, 64])];
    for (m, (root, notes)) in prog.iter().enumerate() {
        let b = m as f64 * 4.0;
        if kind == 0 {
            for (p, l, up) in [(0.0, 1.5, 0), (1.82, 0.5, 0), (2.5, 1.2, 7)] {
                put(&mut o, (b + p) * q, 0.9, 0.0, &bass(root + up, (l * q) as f32));
            }
        } else {
            for (p, v, l) in [(0.0, 0.95, 2.4), (2.57, 0.6, 1.3)] {
                for (k, n) in notes.iter().enumerate() {
                    put(&mut o, (b + p) * q + k as f64 * 0.021, v, -0.24 + 0.16 * k as f32, &keys(*n, (l * q) as f32));
                }
            }
            put(&mut o, (b + 3.57) * q, 0.4, 0.3, &keys(notes[3] + 12, q as f32));
        }
    }
    room(&mut o, if kind == 0 { 0.01 } else { 0.1 });
    if kind == 1 {
        dust(&mut o, 2600.0, 0.002);
    }
    level(&mut o, 0.45);
    o
}

pub fn riser() -> Vec<Frame> {
    let mut r = Rng(5);
    let n = (4.0 * SRF32) as usize;
    let mut s = [[0f32; 2]; 2];
    let mut o: Vec<Frame> = (0..n)
        .map(|i| {
            let x = i as f32 / n as f32;
            let g = (std::f32::consts::PI * (250.0 * 28f32.powf(x)) / SRF32).tan();
            let mut f = [0f32; 2];
            for c in 0..2 {
                let v = r.next();
                let h = (v - (0.5 + g) * s[c][0] - s[c][1]) / (1.0 + 0.5 * g + g * g);
                let b = g * h + s[c][0];
                s[c][0] = g * h + b;
                let l = g * b + s[c][1];
                s[c][1] = g * b + l;
                f[c] = b * x * x;
            }
            f
        })
        .collect();
    level(&mut o, 0.5);
    o
}

fn cymbal(reverse: bool) -> Vec<Frame> {
    let mut r = Rng(31);
    let n = (3.2 * SRF32) as usize;
    let part = [2.0f32, 3.0, 4.16, 5.43, 6.79, 8.21, 9.67, 11.3];
    let (mut a, mut b) = ([0f32; 2], [0f32; 2]);
    let mut o: Vec<Frame> = (0..n)
        .map(|i| {
            let t = i as f32 / SRF32;
            let metal: f32 = part.iter().map(|p| (t * 391.0 * p * std::f32::consts::TAU + p).sin().signum()).sum::<f32>() / 8.0;
            let mut f = [0f32; 2];
            for c in 0..2 {
                let v = metal * 0.35 + r.next() * 0.65;
                a[c] += 0.4 * (v - a[c]);
                b[c] += (0.75 - 0.18 * t).max(0.2) * ((v - a[c]) - b[c]);
                f[c] = b[c] * ((-t * 1.5).exp() + 0.6 * (-t * 22.0).exp()) * ((n - i) as f32 / 9000.0).min(1.0);
            }
            f
        })
        .collect();
    if reverse {
        o.reverse();
    }
    level(&mut o, 0.5);
    o
}

fn impact() -> Vec<Frame> {
    let mut r = Rng(8);
    let n = (3.0 * SRF32) as usize;
    let (mut ph, mut lp) = (0f32, [0f32; 2]);
    let mut o: Vec<Frame> = (0..n)
        .map(|i| {
            let t = i as f32 / SRF32;
            ph += (34.0 + 70.0 * (-t * 9.0).exp()) / SRF32;
            let sub = (ph * std::f32::consts::TAU).sin() * (-t * 1.9).exp();
            let mut f = [0f32; 2];
            for c in 0..2 {
                lp[c] += (0.35 * (-t * 5.0).exp() + 0.012) * (r.next() - lp[c]);
                f[c] = (sub + lp[c] * (-t * 2.2).exp() * 1.4) * ((n - i) as f32 / 9000.0).min(1.0);
            }
            f
        })
        .collect();
    level(&mut o, 0.8);
    o
}

fn chimes() -> Vec<Frame> {
    let mut o = vec![[0f32; 2]; (4.5 * SRF32) as usize];
    let mut r = Rng(12);
    for k in 0..22 {
        let hz = 5200.0 * 2f32.powf(-(k as f32) / 14.0) * (1.0 + 0.01 * r.next());
        let s = make(2.4, |t, _| {
            let w = t * hz * std::f32::consts::TAU;
            (w.sin() + 0.4 * (w * 2.76).sin() * (-t * 6.0).exp()) * (-t * 2.6).exp() * 0.12
        });
        let at = 0.075 * k as f64 + 0.012 * r.next() as f64 + 0.02;
        put(&mut o, at, 1.0, -0.6 + 1.2 * k as f32 / 21.0, &s);
    }
    level(&mut o, 0.4);
    o
}

/// Souffle lointain qui bouge lentement.
pub fn air() -> Vec<Frame> {
    let mut r = Rng(404);
    let n = (24.0 * SRF32) as usize;
    let mut s = [[0f32; 2]; 2];
    let mut o: Vec<Frame> = (0..n)
        .map(|i| {
            let x = i as f32 / n as f32 * std::f32::consts::TAU;
            let mut f = [0f32; 2];
            for c in 0..2 {
                let hz = 700.0 + 420.0 * (x * 3.0 + c as f32).sin() + 180.0 * (x * 7.0).sin();
                let g = (std::f32::consts::PI * hz / SRF32).tan();
                let h = (r.next() - (0.7 + g) * s[c][0] - s[c][1]) / (1.0 + 0.7 * g + g * g);
                let b = g * h + s[c][0];
                s[c][0] = g * h + b;
                let l = g * b + s[c][1];
                s[c][1] = g * b + l;
                f[c] = l * (0.65 + 0.35 * (x * 5.0 + c as f32 * 1.7).sin());
            }
            f
        })
        .collect();
    level(&mut o, 0.3);
    o
}

type Make = fn() -> Vec<Frame>;

/// Tout ce que le logiciel sait fabriquer : nom, sorte, temps, dans une tonalité, recette.
const PACK: [(&str, Kind, f64, bool, Make); 22] = {
    use Kind::*;
    [
        ("Batterie lente 76 bpm", Boucle, 8.0, false, || groove(Groove::Lent, 76.0)),
        ("Batterie louange 118 bpm", Boucle, 8.0, false, || groove(Groove::Louange, 118.0)),
        ("Cloche et tambours 104 bpm", Boucle, 8.0, false, || groove(Groove::Cloche, 104.0)),
        ("Batterie six-huit 58 bpm", Boucle, 4.0, false, || groove(Groove::Ballade, 58.0)),
        ("Basse Do 100 bpm", Boucle, 16.0, true, || chords(0, 100.0, false)),
        ("Clavier Do 100 bpm", Boucle, 16.0, true, || chords(1, 100.0, false)),
        ("Basse ternaire Do 58 bpm", Boucle, 8.0, true, || chords(0, 58.0, true)),
        ("Clavier ternaire Do 58 bpm", Boucle, 8.0, true, || chords(1, 58.0, true)),
        ("Compas 118 bpm", Boucle, 8.0, false, || groove(Groove::Compas, 118.0)),
        ("Compas love 92 bpm", Boucle, 8.0, false, || groove(Groove::CompasDoux, 92.0)),
        ("Basse compas Do 118 bpm", Boucle, 16.0, true, || compas(0, 118.0)),
        ("Guitare compas Do 118 bpm", Boucle, 16.0, true, || compas(1, 118.0)),
        ("Lofi 76 bpm", Boucle, 8.0, false, || groove(Groove::Lofi, 76.0)),
        ("Lofi vif 88 bpm", Boucle, 8.0, false, || groove(Groove::LofiVif, 88.0)),
        ("Basse lofi Do 76 bpm", Boucle, 16.0, true, || lofi(0, 76.0)),
        ("Clavier lofi Do 76 bpm", Boucle, 16.0, true, || lofi(1, 76.0)),
        ("Souffle", Fond, 0.0, false, air),
        ("Montée", Effet, 0.0, false, riser),
        ("Cymbale", Effet, 0.0, false, || cymbal(false)),
        ("Cymbale à l'envers", Effet, 0.0, false, || cymbal(true)),
        ("Impact", Effet, 0.0, false, impact),
        ("Carillon", Effet, 0.0, false, chimes),
    ]
};

/// Le tempo et la tonalité sont affichés à part : le nom s'arrête avant.
fn short(name: &str) -> &str {
    let n = name.find(|c: char| c.is_ascii_digit()).map_or(name, |i| name[..i].trim_end());
    n.strip_suffix(" Do").unwrap_or(n)
}

/// Ajoute au projet les sons de Selah qui n'y sont pas. Renvoie combien.
pub fn fill(p: &mut Project, store: &Store) -> Result<usize, String> {
    let mut n = 0;
    for (name, kind, beats, tonal, make) in PACK {
        let file = format!("{name}.wav");
        if p.sounds.iter().any(|s| s.file == file) {
            continue;
        }
        let data = make();
        audio_file::write_wav(&store.sounds().join(&file), &data)?;
        let id = p.new_id();
        let key = if tonal { Some(0) } else { None };
        p.sounds.push(Sound { id, name: short(name).into(), file, kind, beats, tonal, key, length: data.len() as f64 / SRF, ..Default::default() });
        n += 1;
    }
    Ok(n)
}

/// Projet du premier lancement : des sons d'essai et huit louanges à rejouer ou à écraser.
pub fn project(store: &Store) -> Result<Project, String> {
    let mut p = Project::default();
    p.repair();
    p.banks[0].name = "Page 1".into();
    fill(&mut p, store)?;
    let id = |name: &str| p.sounds.iter().find(|s| s.name == short(name)).map(|s| s.id);
    let shots = ["Montée", "Cymbale", "Cymbale à l'envers", "Impact", "Carillon"].map(id);
    let base = |name: &str, note: &str, bpm: f64, m: usize, key: u8, tracks: &[(&str, f32)]| {
        let mut q = Preset { name: name.into(), note: note.into(), bpm, meter: Meter::ALL[m].0, key, ..Default::default() };
        for (i, (s, g)) in tracks.iter().enumerate() {
            q.tracks[i] = Track { sound: id(s), gain_db: *g, on: true };
        }
        for (i, s) in shots.iter().enumerate() {
            q.shots[i] = *s;
        }
        q
    };
    let mut priere = base("Prière", "Nappe seule, sans rythme", 70.0, 0, 2, &[("Souffle", -14.0)]);
    priere.pad = Pad { on: true, timbre: 0, gain_db: -6.0 };
    priere.autostart = false;
    let lent = [("Batterie lente 76 bpm", -4.0), ("Basse Do 100 bpm", -3.0), ("Clavier Do 100 bpm", -6.0), ("Souffle", -18.0)];
    let mut ado = base("Adoration lente", "", 72.0, 0, 7, &lent);
    ado.pad = Pad { on: true, timbre: 0, gain_db: -10.0 };
    ado.fx.reverb = 0.35;
    let mut lou = base("Louange", "", 118.0, 0, 9, &[("Batterie louange 118 bpm", -3.0), ("Basse Do 100 bpm", -3.0), ("Clavier Do 100 bpm", -7.0)]);
    lou.pad = Pad { on: true, timbre: 1, gain_db: -16.0 };
    let clo = base("Louange à la cloche", "", 104.0, 4, 5, &[("Cloche et tambours 104 bpm", -3.0)]);
    let com = base("Compas", "", 118.0, 0, 0, &[("Compas 118 bpm", -3.0), ("Basse compas Do 118 bpm", -3.0), ("Guitare compas Do 118 bpm", -8.0)]);
    let mut love = base("Compas love", "", 92.0, 0, 5, &[("Compas love 92 bpm", -3.0), ("Basse compas Do 118 bpm", -4.0)]);
    love.pad = Pad { on: true, timbre: 0, gain_db: -14.0 };
    let mut lof = base("Lofi", "", 76.0, 0, 0, &[("Lofi 76 bpm", -3.0), ("Basse lofi Do 76 bpm", -4.0), ("Clavier lofi Do 76 bpm", -7.0)]);
    lof.fx.reverb = 0.15;
    let six = [("Batterie six-huit 58 bpm", -4.0), ("Basse ternaire Do 58 bpm", -3.0), ("Clavier ternaire Do 58 bpm", -6.0)];
    let mut six = base("Ballade six-huit", "", 58.0, 3, 0, &six);
    six.pad = Pad { on: true, timbre: 0, gain_db: -12.0 };
    six.fx.reverb = 0.3;
    for (i, q) in [priere, ado, lou, clo, com, love, lof, six].into_iter().enumerate() {
        p.banks[0].presets[i] = Some(q);
    }
    p.repair();
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chaque rythme fait la bonne longueur, ne sature pas, et se referme sans claquement.
    #[test]
    fn les_loops_se_referment() {
        for (name, kind, beats, _, make) in PACK.iter().filter(|p| p.1 == Kind::Boucle) {
            let d = make();
            let bpm: f64 = name.split(' ').rev().nth(1).unwrap().parse().unwrap();
            assert_eq!(d.len(), (beats * 60.0 / bpm * SRF).round() as usize, "{name}");
            let top = d.iter().flat_map(|f| f.iter()).fold(0f32, |m, v| m.max(v.abs()));
            let rms = (d.iter().map(|f| f[0] * f[0] + f[1] * f[1]).sum::<f32>() / d.len() as f32 / 2.0).sqrt();
            // La couture : le saut de fin à début comparé aux 20 ms avant la fin.
            let tail = d[d.len() - 960..].windows(2).fold(0f32, |m, w| m.max((w[1][0] - w[0][0]).abs()));
            let seam = (d[0][0] - d[d.len() - 1][0]).abs();
            println!("{name:<28} crête {top:.2} rms {rms:.3} couture {seam:.4} (avant {tail:.4}) {kind:?}");
            assert!(top <= 0.7 && rms > 0.02 && d.iter().flatten().all(|v| v.is_finite()));
            assert!(seam < 0.05, "{name} : {seam}");
        }
        if let Ok(dir) = std::env::var("SELAH_ECOUTE") {
            for (name, _, _, _, make) in PACK {
                crate::audio_file::write_wav(&std::path::Path::new(&dir).join(format!("{name}.wav")), &make()).unwrap();
            }
        }
    }
}
