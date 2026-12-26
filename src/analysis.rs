//! Trouver le tempo, le premier temps et la tonalité d'un son.

use crate::audio_file::Frame;
use crate::model::SRF;
use rustfft::{FftPlanner, num_complex::Complex};

const HOP: usize = 120; // à 24 kHz : 200 images par seconde
const RATE: f64 = 24_000.0 / HOP as f64;

#[derive(Clone, Debug, PartialEq)]
pub struct Tempo {
    pub bpm: f64,
    /// Autres lectures possibles (moitié, double, ternaire), de la plus à la moins probable.
    pub others: Vec<f64>,
    /// 0 à 1.
    pub sure: f32,
    /// Premier temps, en secondes depuis le début.
    pub first: f64,
}

fn mono24(data: &[Frame]) -> Vec<f32> {
    data.chunks_exact(2).map(|c| (c[0][0] + c[0][1] + c[1][0] + c[1][1]) * 0.25).collect()
}

/// Énergie des attaques, 200 fois par seconde.
fn flux(x: &[f32]) -> Vec<f32> {
    const N: usize = 1024;
    let fft = FftPlanner::<f32>::new().plan_fft_forward(N);
    let win: Vec<f32> =
        (0..N).map(|i| 0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / N as f32).cos()).collect();
    let frames = x.len() / HOP;
    let mut prev = vec![0f32; N / 2];
    let mut buf = vec![Complex::new(0f32, 0.0); N];
    let mut scratch = vec![Complex::new(0f32, 0.0); fft.get_inplace_scratch_len()];
    let mut out = Vec::with_capacity(frames);
    for f in 0..frames {
        // Fenêtre centrée sur l'image, pour que l'attaque tombe au bon endroit.
        let start = (f * HOP) as i64 - N as i64 / 2;
        for i in 0..N {
            let j = start + i as i64;
            let v = if j >= 0 && (j as usize) < x.len() { x[j as usize] } else { 0.0 };
            buf[i] = Complex::new(v * win[i], 0.0);
        }
        fft.process_with_scratch(&mut buf, &mut scratch);
        let mut s = 0.0;
        for b in 1..N / 2 {
            let m = (1.0 + 30.0 * buf[b].norm()).ln();
            s += (m - prev[b]).max(0.0);
            prev[b] = m;
        }
        out.push(if f == 0 { 0.0 } else { s });
    }
    // On retire la moyenne locale (une demi-seconde de part et d'autre).
    let w = (RATE * 0.5) as usize;
    let mut acc = vec![0f64; out.len() + 1];
    for (i, v) in out.iter().enumerate() {
        acc[i + 1] = acc[i] + *v as f64;
    }
    (0..out.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(w), (i + w).min(out.len()));
            (out[i] - ((acc[b] - acc[a]) / (b - a) as f64) as f32).max(0.0)
        })
        .collect()
}

fn at(v: &[f64], x: f64) -> f64 {
    let i = x.floor() as usize;
    if i + 1 >= v.len() {
        return 0.0;
    }
    let f = x - i as f64;
    v[i] * (1.0 - f) + v[i + 1] * f
}

/// Force d'une pulsation régulière à `bpm` sur toute la durée.
fn pulse(env: &[f32], bpm: f64) -> (f64, f64) {
    let w = std::f64::consts::TAU * bpm / 60.0 / RATE;
    let (mut re, mut im) = (0.0, 0.0);
    for (i, e) in env.iter().enumerate() {
        let (s, c) = (w * i as f64).sin_cos();
        re += *e as f64 * c;
        im += *e as f64 * s;
    }
    ((re * re + im * im).sqrt(), im.atan2(re))
}

pub fn tempo(data: &[Frame]) -> Option<Tempo> {
    // Une minute et demie au milieu du morceau suffit.
    let max = (90.0 * SRF) as usize;
    let skip = if data.len() > max { (data.len() - max) / 2 } else { 0 };
    let part = &data[skip..(skip + max).min(data.len())];
    if (part.len() as f64) < SRF * 1.5 {
        return None;
    }
    let env = flux(&mono24(part));
    let energy: f64 = env.iter().map(|v| (*v as f64).powi(2)).sum();
    if energy < 1e-3 {
        return None;
    }
    let longest = ((RATE * 60.0 / 50.0 * 4.0) as usize + 2).min(env.len() * 3 / 4);
    let ac: Vec<f64> = (0..longest)
        .map(|l| {
            let n = env.len() - l;
            let s: f64 = (0..n).map(|i| env[i] as f64 * env[i + l] as f64).sum();
            s / n as f64 * env.len() as f64 / energy
        })
        .collect();
    let score = |bpm: f64| {
        let lag = RATE * 60.0 / bpm;
        let mut s = 0.0;
        let mut w = 0.0;
        for (k, c) in [(1.0, 1.0), (2.0, 0.8), (3.0, 0.4), (4.0, 0.7)] {
            if lag * k < longest as f64 - 1.0 {
                s += c * at(&ac, lag * k);
                w += c;
            }
        }
        if w == 0.0 {
            return 0.0;
        }
        // Les tempos de chant tournent autour de 95 ; léger avantage, pas une règle.
        let d = (bpm / 95.0).log2() / 0.9;
        s / w * (-0.5 * d * d).exp()
    };
    let mut best = (0.0, 0.0);
    let mut all = vec![];
    let mut b = 50.0;
    while b <= 200.0 {
        let s = score(b);
        all.push((b, s));
        if s > best.1 {
            best = (b, s);
        }
        b *= 1.003;
    }
    if best.1 <= 0.0 {
        return None;
    }
    let refine = |b0: f64| {
        let strength = |b: f64| pulse(&env, b).0 + 0.7 * pulse(&env, b * 2.0).0 + 0.4 * pulse(&env, b * 4.0).0;
        let mut c = (b0, strength(b0));
        let mut width = 0.025;
        while width > 0.0001 {
            let center = c.0;
            for k in -5..=5 {
                let b = center * (1.0 + width * k as f64 / 5.0);
                let s = strength(b);
                if s > c.1 {
                    c = (b, s);
                }
            }
            width /= 3.0;
        }
        c.0
    };
    let bpm = refine(best.0);
    // Un tempo joué à la machine tombe presque toujours sur un entier.
    let bpm = if (bpm - bpm.round()).abs() < 0.12 { bpm.round() } else { (bpm * 10.0).round() / 10.0 };

    let mut others: Vec<(f64, f64)> = [0.5, 2.0, 2.0 / 3.0, 1.5, 0.75, 4.0 / 3.0]
        .iter()
        .map(|r| bpm * r)
        .filter(|b| (45.0..=210.0).contains(b))
        .map(|b| (b, score(b)))
        .collect();
    others.sort_by(|a, b| b.1.total_cmp(&a.1));

    // Premier temps : le décalage où les coups tombent le mieux.
    let lag = RATE * 60.0 / bpm;
    let steps = 96;
    let (mut off, mut top) = (0.0, -1.0);
    for k in 0..steps {
        let o = lag * k as f64 / steps as f64;
        let mut s = 0.0;
        let mut p = o;
        while p < env.len() as f64 - 2.0 {
            let i = p.round() as usize;
            s += env[i] as f64 + 0.5 * env[(i + 1).min(env.len() - 1)] as f64 + 0.5 * env[i.saturating_sub(1)] as f64;
            p += lag;
        }
        if s > top {
            top = s;
            off = o;
        }
    }
    let beat = 60.0 / bpm;
    let first = (skip as f64 / SRF + off / RATE).rem_euclid(beat);
    let mean = all.iter().map(|a| a.1).sum::<f64>() / all.len() as f64;
    let sure = ((best.1 / mean.max(1e-9) - 1.0) / 2.5).clamp(0.0, 1.0) as f32;
    // Mesuré : un bruit donne une confiance sous 0,19, un son tenu un pic sous 0,01 ;
    // une batterie ou des accords rythmés passent 0,9 et 0,4.
    if sure < 0.2 || best.1 < 0.1 {
        return None;
    }
    Some(Tempo { bpm, others: others.into_iter().map(|o| (o.0 * 10.0).round() / 10.0).collect(), sure, first })
}

/// « Drums_Lent 76bpm.wav » → 76. Le nom fait foi quand il le dit.
pub fn bpm_in_name(name: &str) -> Option<f64> {
    let low = name.to_lowercase();
    let i = low.find("bpm")?;
    let clean = |c: char| c == ' ' || c == '_' || c == '-';
    let before = low[..i].trim_end_matches(clean);
    let digits: String =
        before.chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<Vec<_>>().into_iter().rev().collect();
    let after: String = low[i + 3..].trim_start_matches(clean).chars().take_while(|c| c.is_ascii_digit()).collect();
    [digits, after].iter().filter_map(|s| s.trim_matches('.').parse::<f64>().ok()).find(|v| (40.0..=240.0).contains(v))
}

/// Nombre de temps d'une boucle coupée juste.
pub fn loop_beats(span: f64, name_bpm: Option<f64>, found: Option<f64>) -> f64 {
    if let Some(b) = name_bpm {
        let n = span * b / 60.0;
        if (n - n.round()).abs() < 0.12 && n >= 0.9 {
            return n.round();
        }
    }
    let mut best = (4.0, f64::MAX);
    for n in [1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0, 96.0, 128.0f64] {
        let bpm = n * 60.0 / span;
        if !(45.0..=200.0).contains(&bpm) {
            continue;
        }
        let mut cost = (bpm / 95.0).log2().abs() * 0.25;
        if let Some(t) = found.or(name_bpm) {
            // Écart au tempo détecté, moitié et double pardonnés à moitié.
            let d = (bpm / t).log2();
            cost += (d - d.round()).abs() * 6.0 + d.round().abs() * 0.12;
        }
        if (n.log2() - n.log2().round()).abs() > 0.01 {
            cost += 0.15;
        }
        if cost < best.1 {
            best = (n, cost);
        }
    }
    best.0
}

/// Tonalité probable : (note, mineur, assurance 0-1).
pub fn key(data: &[Frame]) -> Option<(u8, bool, f32)> {
    const N: usize = 8192;
    let max = (60.0 * SRF) as usize;
    let skip = if data.len() > max { (data.len() - max) / 2 } else { 0 };
    let x = mono24(&data[skip..(skip + max).min(data.len())]);
    if x.len() < N {
        return None;
    }
    let fft = FftPlanner::<f32>::new().plan_fft_forward(N);
    let mut chroma = [0f64; 12];
    let mut buf = vec![Complex::new(0f32, 0.0); N];
    let mut p = 0;
    while p + N <= x.len() {
        for i in 0..N {
            let w = 0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / N as f32).cos();
            buf[i] = Complex::new(x[p + i] * w, 0.0);
        }
        fft.process(&mut buf);
        let mag: Vec<f32> = buf[..N / 2].iter().map(|c| c.norm()).collect();
        for b in 20..680 {
            // Seuls les sommets comptent, pour ne pas ramasser la batterie.
            if mag[b] > mag[b - 1] && mag[b] > mag[b + 1] {
                let f = b as f64 * 24_000.0 / N as f64;
                let midi = 69.0 + 12.0 * (f / 440.0).log2();
                if (midi - midi.round()).abs() < 0.35 {
                    chroma[(midi.round() as i64).rem_euclid(12) as usize] += (mag[b] as f64).sqrt();
                }
            }
        }
        p += N / 2;
    }
    let maj = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
    let min = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
    let corr = |prof: &[f64; 12], root: usize| {
        let mp = prof.iter().sum::<f64>() / 12.0;
        let mc = chroma.iter().sum::<f64>() / 12.0;
        let (mut n, mut a, mut b) = (0.0, 0.0, 0.0);
        for i in 0..12 {
            let (x, y) = (chroma[(root + i) % 12] - mc, prof[i] - mp);
            n += x * y;
            a += x * x;
            b += y * y;
        }
        if a <= 0.0 { 0.0 } else { n / (a * b).sqrt() }
    };
    let mut all: Vec<(u8, bool, f64)> =
        (0..12).flat_map(|r| [(r as u8, false, corr(&maj, r)), (r as u8, true, corr(&min, r))]).collect();
    all.sort_by(|a, b| b.2.total_cmp(&a.2));
    if all[0].2 < 0.35 {
        return None;
    }
    Some((all[0].0, all[0].1, (((all[0].2 - all[1].2) * 6.0 + (all[0].2 - 0.5)) as f32).clamp(0.05, 1.0)))
}

/// Tempo tapé à la main.
#[derive(Default)]
pub struct Tap {
    times: Vec<f64>,
}
impl Tap {
    /// `now` en secondes. Rend le tempo dès le deuxième coup.
    pub fn hit(&mut self, now: f64) -> Option<f64> {
        if let Some(l) = self.times.last() {
            let gap = now - l;
            let mean = self.mean();
            if gap > 2.0 || mean.map(|m| gap > m * 1.8 || gap < m * 0.5).unwrap_or(false) {
                self.times.clear();
            }
        }
        self.times.push(now);
        if self.times.len() > 12 {
            self.times.remove(0);
        }
        self.mean().map(|m| ((60.0 / m) * 2.0).round() / 2.0).filter(|b| (30.0..=260.0).contains(b))
    }
    pub fn count(&self) -> usize {
        self.times.len()
    }
    fn mean(&self) -> Option<f64> {
        let n = self.times.len();
        if n < 2 {
            return None;
        }
        // Droite des moindres carrés : un coup de travers pèse peu.
        let nf = n as f64;
        let mx = (nf - 1.0) / 2.0;
        let my = self.times.iter().sum::<f64>() / nf;
        let (mut a, mut b) = (0.0, 0.0);
        for (i, t) in self.times.iter().enumerate() {
            a += (i as f64 - mx) * (t - my);
            b += (i as f64 - mx).powi(2);
        }
        Some(a / b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;

    #[test]
    fn nom_de_fichier() {
        assert_eq!(bpm_in_name("Drums_Lent 76bpm.wav"), Some(76.0));
        assert_eq!(bpm_in_name("loop 120 BPM Ré"), Some(120.0));
        assert_eq!(bpm_in_name("BPM_92_shaker"), Some(92.0));
        assert_eq!(bpm_in_name("shaker 3"), None);
    }

    #[test]
    fn temps_d_une_boucle() {
        assert_eq!(loop_beats(4.0 * 60.0 / 76.0, Some(76.0), None), 4.0);
        assert_eq!(loop_beats(8.0 * 60.0 / 110.0, None, Some(110.0)), 8.0);
        assert_eq!(loop_beats(16.0 * 60.0 / 84.0, None, Some(168.0)), 16.0);
    }

    #[test]
    fn tape_le_tempo() {
        let mut t = Tap::default();
        let mut r = None;
        for i in 0..8 {
            let jitter = [0.0, 0.012, -0.01, 0.008, -0.014, 0.01, 0.0, -0.006][i];
            r = t.hit(10.0 + i as f64 * 60.0 / 84.0 + jitter);
        }
        assert!((r.unwrap() - 84.0).abs() <= 1.0, "{r:?}");
    }

    /// Batteries de démonstration rejouées à des tempos connus.
    #[test]
    fn retrouve_le_tempo_des_batteries() {
        let mut wrong = vec![];
        for bpm in [66.0, 74.0, 88.0, 97.0, 112.0, 124.0, 138.0] {
            let one = demo::groove(demo::Groove::Louange, bpm);
            let mut song = vec![];
            for _ in 0..6 {
                song.extend_from_slice(&one);
            }
            let t = tempo(&song).unwrap();
            let oct = (t.bpm / bpm).log2();
            println!("vrai {bpm} trouvé {} (sûr {:.2}) autres {:?} premier {:.3}", t.bpm, t.sure, t.others, t.first);
            assert!((oct - oct.round()).abs() < 0.01, "{bpm} -> {}", t.bpm);
            if oct.round() != 0.0 {
                wrong.push(bpm);
            }
            let beat = 60.0 / t.bpm;
            let d = t.first.min((beat - t.first).abs());
            assert!(d < 0.03 || (d - beat / 2.0).abs() < 0.03, "premier temps {:.3}", t.first);
        }
        assert!(wrong.len() <= 1, "moitié ou double sur {wrong:?}");
    }

    /// Un souffle, une cymbale, un accord tenu n'ont pas de tempo.
    #[test]
    fn pas_de_tempo_sans_rythme() {
        let mut x = 7u32;
        let mut noise = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as f32 / u32::MAX as f32 - 0.5
        };
        let white: Vec<Frame> = (0..SRF as usize * 20).map(|_| [noise() * 0.3; 2]).collect();
        let hold: Vec<Frame> = (0..SRF as usize * 20).map(|i| [(i as f64 * 0.03).sin() as f32 * 0.2; 2]).collect();
        let mut soft = 0.0;
        let wind: Vec<Frame> = (0..SRF as usize * 20)
            .map(|i| {
                soft += (noise() - soft) * 0.05;
                [soft * (1.0 + 0.6 * (i as f32 * 0.00003).sin()); 2]
            })
            .collect();
        let (air, rise) = (demo::air(), demo::riser());
        let mut faint = vec![];
        for _ in 0..5 {
            faint.extend(demo::groove(demo::Groove::Louange, 88.0));
        }
        let faint: Vec<Frame> = faint.iter().enumerate().map(|(i, f)| [f[0] * 0.4 + white[i % white.len()][0] * 0.3 + hold[i % hold.len()][0]; 2]).collect();
        let chords: Vec<Frame> = (0..4).flat_map(|_| demo::chords(0, 80.0, false)).collect();
        for (n, s) in [("blanc", &white), ("tenu", &hold), ("vent", &wind), ("souffle", &air), ("montée", &rise)] {
            let t = tempo(s).map(|t| (t.bpm, t.sure));
            println!("{n} : {t:?}");
            assert!(t.is_none(), "{n}");
        }
        assert_eq!(tempo(&chords).unwrap().bpm, 80.0);
        assert_eq!(tempo(&faint).unwrap().bpm, 88.0);
    }

    #[test]
    fn trouve_la_tonalite() {
        // Do Fa Sol Do, puis la même chose en La.
        for root in [0usize, 9, 4] {
            let mut song: Vec<Frame> = vec![];
            for chord in [[0, 4, 7], [5, 9, 12], [7, 11, 14], [0, 4, 7]] {
                for i in 0..SRF as usize {
                    let mut v = 0.0;
                    for n in chord {
                        let f = 440.0 * 2f64.powf((48 + root as i32 + n - 69) as f64 / 12.0);
                        for h in 1..5 {
                            v += (i as f64 * f * h as f64 * std::f64::consts::TAU / SRF).sin() / (h * h) as f64;
                        }
                    }
                    song.push([v as f32 * 0.1; 2]);
                }
            }
            let k = key(&song).unwrap();
            assert_eq!((k.0 as usize, k.1), (root, false));
        }
    }
}
