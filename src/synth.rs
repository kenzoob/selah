//! Les sons fournis avec le logiciel : calculés, donc rien à télécharger ni à charger.
//! Un piano échantillonné sonne plus vrai ; pour ça il y a les SoundFont et les VST.

use crate::audio_file::Frame;
use crate::engine::Plug;
use crate::model::SRF;

const VOICES: usize = 28;
/// Partiels par voix : 32 harmoniques sur deux cordes.
const N: usize = 64;
const FS: f32 = SRF as f32;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Timbre {
    Piano,
    Electrique,
    Orgue,
    Fanfare,
    Cordes,
    Choeur,
    Cloches,
    Basse,
    Brillant,
    Cristal,
    Lofi,
    Feutre,
    Nappe,
    Cuivres,
    Guitare,
    Kalimba,
}

impl Timbre {
    pub const ALL: [(Timbre, &'static str, &'static str); 16] = [
        (Timbre::Piano, "piano", "Grand piano"),
        (Timbre::Electrique, "electrique", "Piano électrique"),
        (Timbre::Orgue, "orgue", "Orgue"),
        (Timbre::Fanfare, "fanfare", "Fanfare"),
        (Timbre::Cordes, "cordes", "Cordes"),
        (Timbre::Choeur, "choeur", "Chœur"),
        (Timbre::Cloches, "cloches", "Cloches"),
        (Timbre::Basse, "basse", "Basse"),
        (Timbre::Brillant, "brillant", "Piano brillant"),
        (Timbre::Cristal, "cristal", "Piano cristal"),
        (Timbre::Lofi, "lofi", "Rhodes lofi"),
        (Timbre::Feutre, "feutre", "Piano feutré lofi"),
        (Timbre::Nappe, "nappe", "Nappe chaude"),
        (Timbre::Cuivres, "cuivres", "Cuivres synthé"),
        (Timbre::Guitare, "guitare", "Guitare claire"),
        (Timbre::Kalimba, "kalimba", "Kalimba"),
    ];
    pub fn find(id: &str) -> Option<Timbre> {
        Self::ALL.iter().find(|t| t.1 == id).map(|t| t.0)
    }
    /// Sons entretenus à dents de scie ; les autres sont des sommes de partiels.
    fn blown(self) -> bool {
        matches!(self, Timbre::Fanfare | Timbre::Cordes | Timbre::Choeur | Timbre::Basse | Timbre::Nappe | Timbre::Cuivres)
    }
    /// Bande usée : pleurage, aigu coupé, souffle.
    fn worn(self) -> bool {
        matches!(self, Timbre::Lofi | Timbre::Feutre)
    }
    /// Pour que passer d'un son à l'autre ne fasse pas sursauter la salle.
    fn level(self) -> f32 {
        match self {
            Timbre::Piano => 1.3,
            Timbre::Electrique => 1.0,
            Timbre::Orgue => 0.62,
            Timbre::Fanfare => 0.85,
            Timbre::Cordes => 1.3,
            Timbre::Choeur => 0.8,
            Timbre::Cloches => 0.8,
            Timbre::Basse => 1.35,
            Timbre::Brillant => 1.15,
            Timbre::Cristal => 1.35,
            Timbre::Lofi => 0.8,
            Timbre::Feutre => 1.48,
            Timbre::Nappe => 1.28,
            Timbre::Cuivres => 0.9,
            Timbre::Guitare => 1.25,
            Timbre::Kalimba => 1.05,
        }
    }
}

struct Voice {
    live: bool,
    key: u8,
    down: bool,
    age: u64,
    env: f32,
    /// Multiplicateur de l'enveloppe à chaque échantillon une fois la note lâchée.
    release: f32,
    released: bool,
    left: u32,
    // Partiels : chacun est un point qui tourne en se rapprochant du centre.
    n: usize,
    s: [f32; N],
    c: [f32; N],
    rs: [f32; N],
    rc: [f32; N],
    w: [f32; N],
    d: [f32; N],
    gl: [f32; N],
    gr: [f32; N],
    // Dents de scie.
    ph: [f32; 6],
    inc: [f32; 6],
    lfo: f32,
    open: f32,
    vel: f32,
    lp: [[f32; 2]; 2],
    // Coup de marteau.
    knock: f32,
    knock_d: f32,
    knock_lp: f32,
}

impl Voice {
    fn new() -> Self {
        Self {
            live: false,
            key: 0,
            down: false,
            age: 0,
            env: 0.0,
            release: 0.999,
            released: false,
            left: 0,
            n: 0,
            s: [0.0; N],
            c: [0.0; N],
            rs: [0.0; N],
            rc: [0.0; N],
            w: [0.0; N],
            d: [0.0; N],
            gl: [0.0; N],
            gr: [0.0; N],
            ph: [0.0; 6],
            inc: [0.0; 6],
            lfo: 0.0,
            open: 0.0,
            vel: 0.0,
            lp: [[0.0; 2]; 2],
            knock: 0.0,
            knock_d: 0.0,
            knock_lp: 0.0,
        }
    }

    /// `t60` : temps pour perdre 60 dB.
    fn partial(&mut self, hz: f32, amp: f32, t60: f32, pan: f32, bend: f32) {
        if self.n >= N || hz > 15_000.0 || amp.abs() < 1e-5 {
            return;
        }
        let i = self.n;
        self.n += 1;
        self.w[i] = std::f32::consts::TAU * hz / FS;
        self.d[i] = (-6.9078 / (t60 * FS)).exp();
        self.s[i] = 0.0;
        self.c[i] = 1.0;
        self.gl[i] = amp * (1.0 - pan * 0.5);
        self.gr[i] = amp * (1.0 + pan * 0.5);
        self.turn(i, bend);
    }

    fn turn(&mut self, i: usize, bend: f32) {
        let (s, c) = (self.w[i] * bend).sin_cos();
        self.rs[i] = s * self.d[i];
        self.rc[i] = c * self.d[i];
    }

    fn quiet(&mut self) {
        self.n = 0;
        self.gl = [0.0; N];
        self.gr = [0.0; N];
        self.s = [0.0; N];
        self.c = [0.0; N];
        self.rs = [0.0; N];
        self.rc = [0.0; N];
    }
}

/// Arrondit les seules pointes : rien ne change sous 0,5, rien ne dépasse 1.
/// Sans ça, un accord frappé fort ferait baisser toute la louange par le limiteur.
fn soft(x: f32) -> f32 {
    const K: f32 = 0.5;
    let a = x.abs();
    if a <= K { x } else { x.signum() * (K + (1.0 - K) * ((a - K) / (1.0 - K)).tanh()) }
}

fn t60(sec: f32) -> f32 {
    (-6.9078 / (sec * FS)).exp()
}

pub struct Synth {
    timbre: Timbre,
    voices: Box<[Voice]>,
    count: u64,
    pedal: bool,
    soft: bool,
    bend: f32,
    /// Position de la molette, −1 à 1, son amplitude en demi-tons et l'accordage.
    pitch: f32,
    range: f32,
    cents: f32,
    wheel: f32,
    volume: f32,
    express: f32,
    gain: f32,
    seed: u32,
    turn: f32,
    /// Formants du chœur, communs à toutes les voix.
    vowel: [[Band; 4]; 2],
    /// Élargissement des sons entretenus.
    line: Box<[Frame; 2048]>,
    at: usize,
    tail: u32,
    /// Coupe-aigu et souffle des sons lofi.
    worn: [[f32; 2]; 2],
    hiss: f32,
    crack: f32,
    slow: f32,
}

#[derive(Clone, Copy, Default)]
struct Band {
    b0: f32,
    a1: f32,
    a2: f32,
    x: [f32; 2],
    y: [f32; 2],
    g: f32,
}
impl Band {
    fn new(hz: f32, width: f32, g: f32) -> Self {
        let r = (-std::f32::consts::PI * width / FS).exp();
        let w = std::f32::consts::TAU * hz / FS;
        Band { b0: (1.0 - r * r) * 0.5, a1: 2.0 * r * w.cos(), a2: -r * r, g, ..Default::default() }
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * (x - self.x[1]) + self.a1 * self.y[0] + self.a2 * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y * self.g
    }
}

impl Synth {
    pub fn new(timbre: Timbre) -> Self {
        let v = [Band::new(620.0, 90.0, 5.0), Band::new(1080.0, 110.0, 3.4), Band::new(2650.0, 170.0, 1.5), Band::new(3300.0, 220.0, 0.9)];
        Self {
            timbre,
            voices: (0..VOICES).map(|_| Voice::new()).collect(),
            count: 0,
            pedal: false,
            soft: false,
            bend: 1.0,
            pitch: 0.0,
            range: 2.0,
            cents: 0.0,
            wheel: 0.0,
            volume: 1.0,
            express: 1.0,
            gain: 1.0,
            seed: 0x1234_5678,
            turn: 0.0,
            vowel: [v; 2],
            line: Box::new([[0.0; 2]; 2048]),
            at: 0,
            tail: 0,
            worn: [[0.0; 2]; 2],
            hiss: 0.0,
            crack: 0.0,
            slow: 0.0,
        }
    }

    fn noise(seed: &mut u32) -> f32 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        *seed as i32 as f32 / i32::MAX as f32
    }

    fn start(&mut self, key: u8, vel: u8) {
        self.count += 1;
        // La même touche rejouée : l'ancienne s'éteint vite, sans claquer.
        for v in self.voices.iter_mut().filter(|v| v.live && v.key == key && !v.released) {
            v.down = false;
            v.released = true;
            v.release = t60(0.12);
        }
        let i = self.voices.iter().position(|v| !v.live).unwrap_or_else(|| {
            let score = |v: &Voice| (if v.released { 0 } else if !v.down { 1 } else { 2 }, v.age);
            (0..VOICES).min_by_key(|i| score(&self.voices[*i])).unwrap_or(0)
        });
        let (b, timbre) = (self.bend, self.timbre);
        let v = &mut self.voices[i];
        v.quiet();
        v.live = true;
        v.key = key;
        v.down = true;
        v.released = false;
        v.age = self.count;
        v.vel = vel as f32 / 127.0;
        v.lfo = 0.0;
        v.open = 0.0;
        v.lp = [[0.0; 2]; 2];
        v.knock = 0.0;
        v.left = (FS * 40.0) as u32;
        let hz = 440.0 * 2f32.powf((key as f32 - 69.0) / 12.0);
        let k = key as f32;
        let hit = v.vel;
        if timbre.blown() {
            v.env = 0.0;
            let mut r = || Self::noise(&mut self.seed);
            let set: [f32; 6] = match timbre {
                Timbre::Fanfare => [1.0, 1.0035, 0.9968, 0.5, 0.5012, 0.0],
                Timbre::Cordes => [1.0, 1.0045, 0.9956, 1.0021, 2.003, 0.4992],
                Timbre::Choeur => [1.0, 1.006, 0.9942, 1.0024, 0.9979, 0.0],
                Timbre::Nappe => [1.0, 1.0065, 0.9935, 0.5, 1.4983, 0.5008],
                Timbre::Cuivres => [1.0, 1.0055, 0.9945, 0.5, 2.004, 0.0],
                _ => [1.0, 1.002, 0.5, 0.0, 0.0, 0.0],
            };
            for (j, m) in set.into_iter().enumerate() {
                v.inc[j] = hz * m / FS;
                v.ph[j] = r() * 0.5 + 0.5;
            }
            v.release = t60(match timbre {
                Timbre::Fanfare => 0.35,
                Timbre::Cordes => 1.1,
                Timbre::Choeur => 1.3,
                Timbre::Nappe => 2.6,
                Timbre::Cuivres => 0.3,
                _ => 0.18,
            });
            return;
        }
        v.env = 1.0;
        let side = ((k - 60.0) / 40.0).clamp(-0.7, 0.7);
        match timbre {
            Timbre::Piano | Timbre::Brillant | Timbre::Feutre => {
                // Cordes un peu raides : les harmoniques montent plus haut que la théorie.
                let stiff = 0.00022 * 2f32.powf((k - 40.0).max(0.0) / 9.5) + 0.00012 * 2f32.powf((36.0 - k).max(0.0) / 12.0);
                let long = 17.0 * 2f32.powf(-(k - 33.0) / 15.0);
                // Plus on frappe fort, plus le son est brillant.
                let dark = (0.34 - 0.25 * hit) * (1.0 + (k - 60.0).max(0.0) / 22.0) + 0.028;
                let (dark, thud) = match timbre {
                    Timbre::Brillant => (dark * 0.5, 1.2),
                    // Une bande de feutre entre marteaux et cordes.
                    Timbre::Feutre => (dark * 2.2 + 0.12, 2.6),
                    _ => (dark, 1.0),
                };
                let amp = 0.30 * (0.12 + 0.88 * hit.powf(1.5)) * 2f32.powf(-(k - 60.0) / 60.0);
                for p in 1..=32 {
                    let p = p as f32;
                    let f = hz * p * (1.0 + stiff * p * p).sqrt() / (1.0 + stiff).sqrt();
                    let strike = (std::f32::consts::PI * p * 0.121).sin().abs() + 0.06;
                    // Une table d'harmonie rend mal les fondamentales très graves.
                    let board = 1.0 / (1.0 + (62.0 / f).powi(3));
                    // Un harmonique sur deux part à l'envers (suite de Rudin-Shapiro) : même timbre,
                    // sans la pointe qui naît quand tous partent ensemble.
                    let k2 = p as u32 - 1;
                    let sign = if (k2 & (k2 >> 1)).count_ones() % 2 == 0 { 1.0 } else { -1.0 };
                    let a = amp * strike * (-dark * (p - 1.0)).exp() / p.powf(0.55) * board;
                    let t = long / (1.0 + 0.09 * (p - 1.0) + (f / 5200.0).powi(2) * 3.0);
                    let pan = side + 0.5 * (p * 2.4 + k).sin();
                    // Deux cordes à peine désaccordées : l'attaque tombe vite, la fin s'étire.
                    v.partial(f * 0.99985, a * 1.25 * sign, (t * 0.28).max(0.05), pan, b);
                    v.partial(f * 1.00022, a * 0.62 * sign, t.max(0.08), -pan, b);
                }
                v.knock = (0.10 * hit * hit + 0.012) * thud;
                v.knock_d = t60(0.045);
                v.knock_lp = 0.0;
                // Tout en haut du clavier, il n'y a pas d'étouffoir.
                v.release = t60(if key > 88 { 2.5 } else { 0.28 + 0.25 * ((60.0 - k) / 40.0).max(0.0) });
            }
            Timbre::Electrique | Timbre::Lofi => {
                let amp = 0.30 * (0.15 + 0.85 * hit.powf(1.2)) * 2f32.powf(-(k - 60.0) / 70.0);
                let long = 9.0 * 2f32.powf(-(k - 40.0) / 24.0);
                let bark = hit * hit;
                for (m, a, t) in [
                    (1.0, 1.0, 1.0),
                    (2.0, 0.10 + 0.42 * bark, 0.55),
                    (3.0, 0.03 + 0.22 * bark, 0.35),
                    (4.0, 0.12 * bark, 0.25),
                    (5.0, 0.07 * bark, 0.2),
                    (7.02, 0.05 + 0.10 * hit, 0.07),
                    (11.3, 0.02 + 0.06 * hit, 0.035),
                ] {
                    v.partial(hz * m * 0.9995, amp * a * 0.6, long * t, side * 0.5 + 0.3, b);
                    v.partial(hz * m * 1.0006, amp * a * 0.6, long * t, side * 0.5 - 0.3, b);
                }
                v.release = t60(0.35);
            }
            Timbre::Orgue => {
                let amp = 0.085;
                for (m, a) in [(0.5, 0.75), (1.0, 1.0), (1.4983, 0.5), (2.0, 0.8), (2.9966, 0.42), (4.0, 0.42), (5.0397, 0.16), (5.9932, 0.18), (8.0, 0.24)] {
                    // Les tirettes aiguës se replient, comme sur un vrai orgue à roues.
                    let mut f = hz * m;
                    while f > 6000.0 {
                        f *= 0.5;
                    }
                    v.partial(f, amp * a, 1e6, 0.35 * (m * 3.0).sin(), b);
                    v.partial(f * 1.0011, amp * a * 0.35, 1e6, -0.5 * (m * 3.0).sin(), b);
                }
                v.env = 0.0;
                v.knock = 0.02;
                v.knock_d = t60(0.012);
                v.release = t60(0.07);
            }
            Timbre::Cristal => {
                let amp = 0.26 * (0.15 + 0.85 * hit.powf(1.2)) * 2f32.powf(-(k - 60.0) / 70.0);
                let long = 8.0 * 2f32.powf(-(k - 40.0) / 24.0);
                for (m, a, t) in [
                    (1.0, 1.0, 1.0),
                    (2.0, 0.16 + 0.2 * hit, 0.7),
                    (3.0, 0.10 + 0.3 * hit * hit, 0.5),
                    (4.0, 0.05 + 0.12 * hit, 0.4),
                    (6.0, 0.08 * hit, 0.25),
                    (13.0, 0.05 + 0.08 * hit, 0.10),
                    (14.0, 0.06 + 0.12 * hit, 0.12),
                    (15.0, 0.04 + 0.07 * hit, 0.09),
                ] {
                    v.partial(hz * m * 0.9991, amp * a * 0.6, long * t, side * 0.4 + 0.5, b);
                    v.partial(hz * m * 1.0010, amp * a * 0.6, long * t, side * 0.4 - 0.5, b);
                }
                v.release = t60(0.45);
            }
            Timbre::Guitare => {
                let amp = 0.42 * (0.15 + 0.85 * hit.powf(1.3)) * 2f32.powf(-(k - 60.0) / 60.0);
                let long = 5.5 * 2f32.powf(-(k - 45.0) / 20.0);
                for p in 1..=22 {
                    let p = p as f32;
                    let f = hz * p * (1.0 + 0.00006 * p * p).sqrt();
                    // Corde pincée près du chevalet, entendue par un micro.
                    let a = amp * ((std::f32::consts::PI * p * 0.17).sin().abs() + 0.03) * (-(0.16 - 0.09 * hit) * (p - 1.0)).exp() / p.powf(0.8);
                    let t = (long / (1.0 + 0.22 * (p - 1.0))).max(0.06);
                    v.partial(f, a, t, side * 0.3 + 0.25 * (p * 1.7).sin(), b);
                }
                v.knock = 0.07 * hit + 0.01;
                v.knock_d = t60(0.018);
                v.release = t60(0.11);
            }
            Timbre::Kalimba => {
                let amp = 0.40 * (0.15 + 0.85 * hit.powf(1.2));
                let long = 2.6 * 2f32.powf(-(k - 60.0) / 24.0);
                for (m, a, t) in [(1.0, 1.0, 1.0), (2.0, 0.10, 0.5), (5.42, 0.16 * hit + 0.04, 0.16), (8.2, 0.10 * hit, 0.07), (12.6, 0.05 * hit, 0.04)] {
                    v.partial(hz * m, amp * a, long * t, side + 0.3 * (m * 2.0).sin(), b);
                }
                v.knock = 0.12 * hit + 0.02;
                v.knock_d = t60(0.03);
                v.release = t60(0.9);
            }
            _ => {
                let amp = 0.24 * (0.15 + 0.85 * hit.powf(1.3));
                let long = 6.5 * 2f32.powf(-(k - 60.0) / 26.0);
                for (m, a, t) in [(0.5, 0.18, 1.0), (1.0, 1.0, 1.0), (2.0, 0.32, 0.7), (2.76, 0.42, 0.5), (5.4, 0.26, 0.28), (8.93, 0.14, 0.14)] {
                    v.partial(hz * m, amp * a, long * t, side + 0.4 * (m * 5.0).sin(), b);
                    v.partial(hz * m * 1.0009, amp * a * 0.4, long * t, side - 0.4 * (m * 5.0).sin(), b);
                }
                v.release = t60(1.6);
            }
        }
    }

    fn stop(&mut self, key: u8) {
        let pedal = self.pedal;
        for v in self.voices.iter_mut().filter(|v| v.live && v.key == key && v.down) {
            v.down = false;
            v.released = !pedal;
        }
    }

    /// Partiels d'une voix, ajoutés à `out`.
    fn ring(v: &mut Voice, out: &mut [Frame], seed: &mut u32) {
        // Par paquets de huit : le compilateur les calcule quatre par quatre.
        let n = v.n.next_multiple_of(8).min(N);
        for f in out.iter_mut() {
            let (mut l, mut r) = ([0f32; 8], [0f32; 8]);
            for g in (0..n).step_by(8) {
                let (s, c): (&mut [f32; 8], &mut [f32; 8]) =
                    ((&mut v.s[g..g + 8]).try_into().unwrap(), (&mut v.c[g..g + 8]).try_into().unwrap());
                let (rs, rc): (&[f32; 8], &[f32; 8]) = ((&v.rs[g..g + 8]).try_into().unwrap(), (&v.rc[g..g + 8]).try_into().unwrap());
                let (gl, gr): (&[f32; 8], &[f32; 8]) = ((&v.gl[g..g + 8]).try_into().unwrap(), (&v.gr[g..g + 8]).try_into().unwrap());
                for i in 0..8 {
                    let a = s[i] * rc[i] + c[i] * rs[i];
                    c[i] = c[i] * rc[i] - s[i] * rs[i];
                    s[i] = a;
                    l[i] += a * gl[i];
                    r[i] += a * gr[i];
                }
            }
            if v.released {
                v.env *= v.release;
            } else if v.env < 1.0 {
                v.env = (v.env + 1.0 / (0.004 * FS)).min(1.0);
            }
            let mut k = 0.0;
            if v.knock > 1e-4 {
                v.knock_lp += 0.16 * (Self::noise(seed) - v.knock_lp);
                k = v.knock_lp * v.knock;
                v.knock *= v.knock_d;
            }
            f[0] += (l.iter().sum::<f32>() + k) * v.env;
            f[1] += (r.iter().sum::<f32>() + k) * v.env;
        }
        let power: f32 = (0..n).map(|i| (v.s[i] * v.s[i] + v.c[i] * v.c[i]) * (v.gl[i] * v.gl[i] + v.gr[i] * v.gr[i])).sum();
        if power * v.env * v.env < 1e-11 && (v.released || v.env >= 1.0) {
            v.live = false;
        }
    }

    /// Dents de scie filtrées d'une voix.
    fn blow(v: &mut Voice, out: &mut [Frame], timbre: Timbre, bend: f32, wheel: f32) {
        let n = out.len() as f32;
        let hz = v.inc[0] * FS;
        let (rise, vib_after, vib_deep) = match timbre {
            Timbre::Fanfare => (0.028 - 0.012 * v.vel, 0.45, 0.0022),
            Timbre::Cordes => (0.22 - 0.13 * v.vel, 0.3, 0.0020),
            Timbre::Choeur => (0.20, 0.35, 0.0032),
            Timbre::Nappe => (0.75 - 0.35 * v.vel, 1.0, 0.0012),
            Timbre::Cuivres => (0.018, 0.6, 0.0015),
            _ => (0.004, 9e9, 0.0),
        };
        // Vibrato et ouverture du timbre, une valeur par bloc.
        let age = v.lfo;
        v.lfo += n / FS;
        let deep = vib_deep * ((age - vib_after) / 0.6).clamp(0.0, 1.0) + wheel * 0.006;
        let speed = 5.1 + (v.key % 5) as f32 * 0.13;
        let mut pitch = bend * (1.0 + deep * (std::f32::consts::TAU * speed * age).sin());
        let cut = match timbre {
            Timbre::Fanfare => {
                // Le cuivre part un peu bas et s'ouvre avec le souffle.
                pitch *= 1.0 - 0.018 * (-age / 0.03).exp();
                let blow = (1.0 - (-age / 0.045).exp()) * (0.62 + 0.38 * (-age / 0.35).exp());
                hz * 1.2 + (500.0 + 5200.0 * v.vel * v.vel) * blow
            }
            Timbre::Cordes => 900.0 + hz * 2.2 + 2600.0 * v.vel * (age / 0.3).min(1.0),
            Timbre::Choeur => 5200.0,
            // La nappe respire : le filtre s'ouvre puis va et vient lentement.
            Timbre::Nappe => 380.0 + hz * 1.3 + (900.0 + 1500.0 * v.vel) * (age / 1.6).min(1.0) * (0.72 + 0.28 * (age * 0.9 + v.key as f32).sin()),
            Timbre::Cuivres => {
                let rise = 1.0 - (-age / 0.03).exp();
                hz * 1.5 + (900.0 + 5200.0 * v.vel) * rise * (0.45 + 0.55 * (-age / 0.28).exp())
            }
            _ => hz * 1.5 + (300.0 + 2600.0 * v.vel) * (-age / 0.16).exp() + 180.0,
        }
        .min(12_000.0);
        let from = if v.open == 0.0 { cut } else { v.open };
        v.open = cut;
        let q = if timbre == Timbre::Fanfare { 1.05 } else { 1.35 };
        let (mix, amp): ([f32; 6], f32) = match timbre {
            Timbre::Fanfare => ([0.9, 0.8, 0.8, 0.5, 0.4, 0.0], 0.13),
            Timbre::Cordes => ([0.7, 0.7, 0.7, 0.6, 0.25, 0.3], 0.10),
            Timbre::Choeur => ([0.7, 0.7, 0.7, 0.6, 0.6, 0.0], 0.10),
            Timbre::Nappe => ([0.7, 0.7, 0.7, 0.35, 0.12, 0.35], 0.12),
            Timbre::Cuivres => ([0.8, 0.8, 0.8, 0.45, 0.25, 0.0], 0.13),
            _ => ([1.0, 0.7, 0.9, 0.0, 0.0, 0.0], 0.22),
        };
        let amp = amp * (0.3 + 0.7 * v.vel);
        let pan = [0.0, 0.7, -0.7, 0.35, -0.35, 0.0];
        let step = 1.0 / (rise * FS);
        let fall = if timbre == Timbre::Basse { t60(6.0) } else { 1.0 };
        let mut full = v.env >= 0.999 || timbre == Timbre::Basse && age > rise * 1.5;
        for (i, f) in out.iter_mut().enumerate() {
            let (mut l, mut r) = (0.0, 0.0);
            for j in 0..6 {
                if mix[j] == 0.0 {
                    continue;
                }
                let d = v.inc[j] * pitch;
                let mut p = v.ph[j] + d;
                if p >= 1.0 {
                    p -= 1.0;
                }
                v.ph[j] = p;
                let mut y = 2.0 * p - 1.0;
                // Arrondit le saut de la dent de scie : pas de sifflement dans l'aigu.
                if p < d {
                    let t = p / d;
                    y -= t + t - t * t - 1.0;
                } else if p > 1.0 - d {
                    let t = (p - 1.0) / d;
                    y -= t * t + t + t + 1.0;
                }
                y *= mix[j];
                l += y * (1.0 - pan[j]);
                r += y * (1.0 + pan[j]);
            }
            let fc = from + (cut - from) * (i as f32 / n);
            let g = 2.0 * (std::f32::consts::PI * (fc / FS).min(0.24)).sin();
            for (c, x) in [l, r].into_iter().enumerate() {
                let z = &mut v.lp[c];
                // Deux passages : stable même quand le filtre est grand ouvert.
                let h = g * 0.5;
                for _ in 0..2 {
                    z[0] += h * z[1];
                    z[1] += h * (x - z[0] - q * z[1]);
                }
            }
            if v.released {
                v.env *= v.release;
            } else if !full {
                v.env += step;
                if v.env >= 1.0 {
                    v.env = 1.0;
                    full = true;
                }
            } else {
                v.env *= fall;
            }
            let e = v.env * v.env * amp;
            f[0] += v.lp[0][0] * e;
            f[1] += v.lp[1][0] * e;
        }
        if v.env < 2e-3 && (v.released || full) {
            v.live = false;
        }
    }
}

impl Synth {
    /// Reporte la molette et l'accordage sur les notes qui sonnent.
    fn turn(&mut self) {
        let b = 2f32.powf((self.pitch * self.range + self.cents / 100.0) / 12.0);
        self.bend = b;
        for v in self.voices.iter_mut().filter(|v| v.live) {
            (0..v.n).for_each(|i| v.turn(i, b));
        }
    }
}

impl Plug for Synth {
    fn tune(&mut self, range: f32, cents: f32) {
        (self.range, self.cents) = (range, cents);
        self.turn();
    }
    fn midi(&mut self, m: [u8; 3]) {
        match m[0] & 0xF0 {
            0x90 if m[2] > 0 => self.start(m[1] & 127, crate::engine::hush(m[2], self.soft)),
            0x80 | 0x90 => self.stop(m[1] & 127),
            0xB0 => match m[1] {
                1 => self.wheel = m[2] as f32 / 127.0,
                7 => self.volume = (m[2] as f32 / 100.0).powi(2).min(1.6),
                11 => self.express = (m[2] as f32 / 127.0).powi(2),
                64 => {
                    self.pedal = m[2] >= 64;
                    if !self.pedal {
                        self.voices.iter_mut().filter(|v| v.live && !v.down).for_each(|v| v.released = true);
                    }
                }
                67 => self.soft = m[2] >= 64,
                120 => {
                    self.voices.iter_mut().for_each(|v| v.live = false);
                    *self.line = [[0.0; 2]; 2048];
                }
                121 => {
                    (self.wheel, self.volume, self.express, self.pitch) = (0.0, 1.0, 1.0, 0.0);
                    self.turn();
                }
                123 => self.voices.iter_mut().for_each(|v| (v.down, v.released) = (false, true)),
                _ => {}
            },
            0xE0 => {
                self.pitch = ((m[1] as i32 | (m[2] as i32) << 7) - 8192) as f32 / 8192.0;
                self.turn();
            }
            _ => {}
        }
    }

    fn transport(&mut self, _: f64, _: f64, _: (i32, i32), _: bool) {}

    fn process(&mut self, out: &mut [Frame]) -> bool {
        let active = self.voices.iter().any(|v| v.live);
        if active {
            self.tail = FS as u32 / 4;
        } else if self.tail == 0 {
            // Rien à jouer : l'instrument ne coûte rien.
            self.gain = self.volume * self.express;
            return false;
        }
        self.tail = self.tail.saturating_sub(out.len() as u32);
        let t = self.timbre;
        for v in self.voices.iter_mut().filter(|v| v.live) {
            if t.blown() {
                Self::blow(v, out, t, self.bend, self.wheel);
            } else {
                Self::ring(v, out, &mut self.seed);
            }
        }
        let (from, to) = (self.gain, self.volume * self.express);
        self.gain = to;
        let n = out.len() as f32;
        let level = t.level();
        // Cabine tournante de l'orgue, tremolo du piano électrique, chœur des cordes.
        let hz = match t {
            Timbre::Orgue => 0.8 + 5.6 * self.wheel,
            Timbre::Electrique => 4.6,
            Timbre::Lofi | Timbre::Feutre => 0.7,
            _ => 0.55,
        };
        for (i, f) in out.iter_mut().enumerate() {
            self.turn += hz / FS;
            if self.turn >= 1.0 {
                self.turn -= 1.0;
            }
            if t == Timbre::Choeur {
                for c in 0..2 {
                    let x = f[c];
                    f[c] = self.vowel[c].iter_mut().map(|b| b.run(x)).sum::<f32>() + x * 0.08;
                }
            }
            let (s, c) = (std::f32::consts::TAU * self.turn).sin_cos();
            match t {
                Timbre::Orgue => {
                    f[0] *= 1.0 + 0.16 * s;
                    f[1] *= 1.0 - 0.16 * s;
                }
                Timbre::Electrique => {
                    let d = 0.10 + 0.25 * self.wheel;
                    f[0] *= 1.0 + d * s;
                    f[1] *= 1.0 - d * s;
                }
                _ => {}
            }
            if t.worn() {
                // Bande magnétique : la hauteur flotte, l'aigu manque, un souffle derrière.
                self.slow += 6.3 / FS;
                if self.slow >= 1.0 {
                    self.slow -= 1.0;
                }
                let h = if active { 1.0 } else { 0.0 };
                self.hiss += (h - self.hiss) * 0.0006;
                let n = Self::noise(&mut self.seed);
                if n > 0.99994 {
                    self.crack = 0.05 * Self::noise(&mut self.seed);
                }
                self.crack *= 0.93;
                self.line[self.at] = *f;
                let d = 420.0 + 95.0 * s + 9.0 * (std::f32::consts::TAU * self.slow).sin();
                let (a, z) = (d as usize, d.fract());
                for ch in 0..2 {
                    let p = |k: usize| self.line[(self.at + 2048 - k) & 2047][ch];
                    let x = (p(a) * (1.0 - z) + p(a + 1) * z) * 1.6;
                    let x = x / (1.0 + x.abs() * 0.55) + (n * 0.0016 + self.crack * 0.25) * self.hiss;
                    let w = &mut self.worn[ch];
                    w[0] += 0.34 * (x - w[0]);
                    w[1] += 0.34 * (w[0] - w[1]);
                    f[ch] = w[1];
                }
                self.at = (self.at + 1) & 2047;
            }
            if matches!(t, Timbre::Orgue | Timbre::Cordes | Timbre::Choeur | Timbre::Fanfare | Timbre::Nappe | Timbre::Cuivres | Timbre::Cristal | Timbre::Guitare) {
                self.line[self.at] = *f;
                let deep = if matches!(t, Timbre::Fanfare | Timbre::Guitare) { 0.25 } else { 0.45 };
                for (ch, m) in [(0, s), (1, c)] {
                    let d = 620.0 + 190.0 * m;
                    let (a, z) = (d as usize, d.fract());
                    let p = |k: usize| self.line[(self.at + 2048 - k) & 2047][ch];
                    f[ch] = f[ch] * (1.0 - deep * 0.4) + (p(a) * (1.0 - z) + p(a + 1) * z) * deep;
                }
                self.at = (self.at + 1) & 2047;
            }
            let g = level * (from + (to - from) * (i as f32 / n));
            f[0] = soft(f[0] * g);
            f[1] = soft(f[1] * g);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::BLOCK;

    fn play(s: &mut Synth, sec: f32) -> Vec<Frame> {
        let mut all = vec![];
        for _ in 0..(sec * FS) as usize / BLOCK {
            let mut b = [[0f32; 2]; BLOCK];
            if !s.process(&mut b) {
                b = [[0.0; 2]; BLOCK];
            }
            all.extend(b);
        }
        all
    }
    fn rms(b: &[Frame]) -> f32 {
        (b.iter().map(|f| (f[0] * f[0] + f[1] * f[1]) / 2.0).sum::<f32>() / b.len() as f32).sqrt()
    }
    fn peak(b: &[Frame]) -> f32 {
        b.iter().fold(0.0, |m, f| m.max(f[0].abs()).max(f[1].abs()))
    }
    /// Force d'une fréquence, en supposant la fondamentale présente.
    fn at(b: &[Frame], hz: f32) -> f32 {
        let (mut re, mut im) = (0f64, 0f64);
        for (i, f) in b.iter().enumerate() {
            let a = std::f64::consts::TAU * hz as f64 * i as f64 / SRF;
            re += (f[0] + f[1]) as f64 * a.cos();
            im += (f[0] + f[1]) as f64 * a.sin();
        }
        ((re * re + im * im).sqrt() / b.len() as f64) as f32
    }

    #[test]
    fn chaque_son_joue_juste_se_tait_et_garde_le_meme_niveau() {
        let mut levels = vec![];
        for (t, _, name) in Timbre::ALL {
            let mut s = Synth::new(t);
            assert!(!s.process(&mut [[0.0; 2]; BLOCK]), "{name} : coûte alors que rien ne joue");
            let low = if t == Timbre::Basse { 24 } else { 0 };
            for n in [60, 64, 67, 72] {
                s.midi([0x90, n - low, 96]);
            }
            let b = play(&mut s, 1.5);
            let (r, p) = (rms(&b), peak(&b));
            let hz = 440.0 * 2f32.powf((60.0 - low as f32 - 69.0) / 12.0);
            let (right, wrong) = (at(&b[4800..], hz), at(&b[4800..], hz * 1.03));
            let over = b.iter().filter(|f| f[0].abs() > 0.5).count() as f32 / b.len() as f32 * 100.0;
            println!("{name:18} rms {r:.3} crête {p:.3} arrondi {over:.1} % juste {:.0}x", right / wrong);
            assert!(right > wrong * 5.0, "{name} faux");
            for n in [60, 64, 67, 72] {
                s.midi([0x80, n - low, 0]);
            }
            play(&mut s, 5.0);
            assert_eq!(peak(&play(&mut s, 0.2)), 0.0, "{name} ne s'arrête pas");
            levels.push((name, r));
        }
        let (min, max) = levels.iter().fold((9f32, 0f32), |(a, b), l| (a.min(l.1), b.max(l.1)));
        assert!(max / min < 1.5, "niveaux trop différents : {levels:?}");
    }

    #[test]
    fn pitch_et_accordage() {
        for t in [Timbre::Orgue, Timbre::Cordes] {
            let mut s = Synth::new(t);
            s.midi([0x90, 57, 100]);
            let hz = |s: &mut Synth, right: f32, wrong: f32| {
                play(s, 0.3);
                let b = play(s, 0.5);
                (at(&b, right), at(&b, wrong))
            };
            // Une quinte plutôt qu'une octave : l'orgue sonne déjà aux octaves de sa note.
            s.tune(7.0, 0.0);
            s.midi([0xE0, 127, 127]);
            let (a, b) = hz(&mut s, 329.63, 220.0);
            assert!(a > b * 3.0, "une quinte : {a} contre {b}");
            s.midi([0xE0, 0, 64]);
            s.tune(2.0, 50.0);
            let (a, b) = hz(&mut s, 220.0 * 2f32.powf(0.5 / 12.0), 220.0);
            assert!(a > b * 3.0, "un quart de ton : {a} contre {b}");
        }
    }

    #[test]
    fn la_pedale_tient_et_lache() {
        let mut s = Synth::new(Timbre::Orgue);
        s.midi([0xB0, 64, 127]);
        s.midi([0x90, 60, 100]);
        play(&mut s, 0.2);
        s.midi([0x80, 60, 0]);
        assert!(rms(&play(&mut s, 0.5)) > 0.01);
        s.midi([0xB0, 64, 0]);
        play(&mut s, 0.6);
        assert_eq!(peak(&play(&mut s, 0.2)), 0.0);
    }

    /// Toutes les voix à la fois, pédale enfoncée : le pire cas.
    #[test]
    #[ignore]
    fn charge() {
        for (t, _, name) in Timbre::ALL {
            let mut s = Synth::new(t);
            s.midi([0xB0, 64, 127]);
            (30..30 + VOICES as u8).for_each(|n| s.midi([0x90, n, 110]));
            let clock = std::time::Instant::now();
            play(&mut s, 2.0);
            println!("{name:18} {:.1} % d'un cœur, {VOICES} notes", clock.elapsed().as_secs_f32() / 2.0 * 100.0);
        }
    }
}
