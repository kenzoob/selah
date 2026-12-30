//! Les rythmes qu'on écrit coup par coup : talking drum, cloche, shekere, batterie.
//!
//! Un rythme se calcule au tempo exact de la louange. Rien n'est étiré : les frappes
//! gardent leur attaque et leur glissé à n'importe quelle vitesse.

use crate::audio_file::Frame;
use crate::engine::Plug;
use crate::model::SR;
use crate::sf2;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Les frappes de la banque `tambours`, rangées comme on les cherche.
pub const VOICES: [(&str, &[(u8, &str)]); 5] = [
    (
        "Talking drum",
        &[
            (50, "Talking drum aigu"),
            (49, "Talking drum moyen"),
            (48, "Talking drum grave"),
            (51, "Talking drum monte"),
            (52, "Talking drum descend"),
            (54, "Talking drum parle"),
            (53, "Talking drum étouffé"),
        ],
    ),
    (
        "Tambours d'Afrique",
        &[
            (55, "Gudugudu"),
            (56, "Batá ouvert"),
            (57, "Batá claqué"),
            (58, "Batá grave"),
            (59, "Djembé grave"),
            (60, "Djembé ton"),
            (61, "Djembé claqué"),
            (76, "Grand tambour"),
            (77, "Tambour main"),
        ],
    ),
    (
        "Cloches et shekere",
        &[
            (66, "Agogo grave"),
            (67, "Agogo aigu"),
            (72, "Cloche"),
            (68, "Shekere"),
            (69, "Shekere fort"),
            (70, "Shaker"),
            (71, "Shaker accent"),
            (46, "Tambourin"),
            (47, "Guiro"),
            (73, "Bloc de bois"),
        ],
    ),
    (
        "Congas et bongos",
        &[
            (62, "Conga ouverte"),
            (63, "Conga étouffée"),
            (64, "Bongo grave"),
            (65, "Bongo aigu"),
            (44, "Cajon grave"),
            (45, "Cajon claqué"),
            (74, "Darbuka grave"),
            (75, "Darbuka claqué"),
        ],
    ),
    (
        "Batterie",
        &[
            (36, "Grosse caisse"),
            (38, "Caisse claire"),
            (37, "Baguette"),
            (39, "Mains"),
            (40, "Charley fermé"),
            (41, "Charley ouvert"),
            (42, "Ride"),
            (43, "Crash"),
        ],
    ),
];

pub fn voice(note: u8) -> &'static str {
    VOICES.iter().flat_map(|g| g.1).find(|v| v.0 == note).map_or("Percussion", |v| v.1)
}

/// Les frappes d'un même tambour se coupent l'une l'autre, comme sous la main.
fn group(note: u8) -> u8 {
    match note {
        48..=54 => 1,
        40 | 41 => 2,
        _ => 0,
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Line {
    pub voice: u8,
    pub gain_db: f32,
    /// Accord en demi-tons : deux talking drums ne sont pas à la même hauteur.
    pub tune: i8,
    pub on: bool,
    /// Un nombre par case : 0 rien, 1 léger, 2 normal, 3 accent.
    pub hits: Vec<u8>,
}

impl Default for Line {
    fn default() -> Self {
        Self { voice: 50, gain_db: 0.0, tune: 0, on: true, hits: vec![] }
    }
}

impl Line {
    pub fn name(&self) -> String {
        match self.tune {
            0 => voice(self.voice).into(),
            t => format!("{} {t:+}", voice(self.voice)),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Rhythm {
    /// Cases par temps : 4 en binaire, 3 en ternaire (12/8).
    pub steps: u8,
    pub bars: u8,
    /// Tempo d'écoute, quand on l'essaie hors d'une louange.
    pub bpm: f64,
    /// Retard des contretemps, 0 à 1. Sans effet en ternaire.
    pub swing: f32,
    /// Petites irrégularités de main, 0 à 1.
    pub human: f32,
    pub lines: Vec<Line>,
}

impl Default for Rhythm {
    fn default() -> Self {
        Self { steps: 4, bars: 1, bpm: 110.0, swing: 0.0, human: 0.35, lines: vec![] }
    }
}

impl Rhythm {
    pub fn beats(&self) -> f64 {
        self.bars.max(1) as f64 * 4.0
    }
    pub fn cells(&self) -> usize {
        self.steps.clamp(1, 8) as usize * 4 * self.bars.clamp(1, 8) as usize
    }
    /// Remet chaque ligne à la bonne longueur, avec des valeurs jouables.
    pub fn repair(&mut self) {
        self.steps = if self.steps == 3 { 3 } else { 4 };
        self.bars = self.bars.clamp(1, 8);
        self.bpm = if self.bpm.is_finite() { self.bpm.clamp(40.0, 240.0) } else { 110.0 };
        let n = self.cells();
        for l in &mut self.lines {
            l.hits.resize(n, 0);
            l.hits.iter_mut().for_each(|h| *h = (*h).min(3));
            l.tune = l.tune.clamp(-12, 12);
        }
    }
    /// Change la longueur ; ce qu'on ajoute répète ce qui existe.
    pub fn set_bars(&mut self, bars: u8) {
        let old = self.cells();
        self.bars = bars.clamp(1, 8);
        let n = self.cells();
        for l in &mut self.lines {
            l.hits = (0..n).map(|i| l.hits.get(i % old).copied().unwrap_or(0)).collect();
        }
    }
    /// Passe de binaire à ternaire ou l'inverse : chaque frappe va dans la case la plus proche.
    pub fn set_steps(&mut self, steps: u8) {
        let (old, was) = (self.cells(), self.steps as usize);
        self.steps = if steps == 3 { 3 } else { 4 };
        let (n, now) = (self.cells(), self.steps as usize);
        for l in &mut self.lines {
            let mut hits = vec![0; n];
            for (i, h) in l.hits.iter().take(old).enumerate() {
                let at = i / was * now + (i % was * now / was).min(now - 1);
                hits[at] = (*h).max(hits[at]);
            }
            l.hits = hits;
        }
    }
    pub fn mark(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.steps, self.bars, self.swing.to_bits(), self.human.to_bits()).hash(&mut h);
        for l in &self.lines {
            (l.voice, l.gain_db.to_bits(), l.tune, l.on, &l.hits).hash(&mut h);
        }
        h.finish()
    }
}

type Hit = Arc<Vec<Frame>>;
type Hits = HashMap<(PathBuf, u8, u8, i8), Hit>;

fn hits() -> &'static Mutex<Hits> {
    static C: OnceLock<Mutex<Hits>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// Une frappe seule, gardée en mémoire : on la rejoue à chaque retouche.
fn hit(path: &Path, note: u8, vel: u8, tune: i8) -> Result<Hit, String> {
    let k = (path.to_path_buf(), note, vel, tune);
    if let Some(h) = hits().lock().unwrap_or_else(|e| e.into_inner()).get(&k) {
        return Ok(h.clone());
    }
    let raw = if tune == 0 {
        strike(path, note, vel)?
    } else {
        tuned(&hit(path, note, vel, 0)?, tune)
    };
    let h = Arc::new(raw);
    let mut c = hits().lock().unwrap_or_else(|e| e.into_inner());
    if c.values().map(|h| h.len() * 8).sum::<usize>() > 48 << 20 {
        c.clear();
    }
    c.insert(k, h.clone());
    Ok(h)
}

fn strike(path: &Path, note: u8, vel: u8) -> Result<Vec<Frame>, String> {
    let mut f = sf2::plug(path, Some("0:0"))?;
    f.midi([0x90, note, vel]);
    let mut out = vec![];
    let mut buf = [[0f32; 2]; 512];
    while out.len() < 4 * SR as usize && f.process(&mut buf) {
        out.extend_from_slice(&buf);
    }
    let last = out.iter().rposition(|f| f[0].abs().max(f[1].abs()) > 3e-4).map_or(0, |i| i + 1);
    out.truncate(last);
    let n = out.len().min(480);
    let len = out.len();
    for (i, f) in out[len - n..].iter_mut().enumerate() {
        let g = 1.0 - (i + 1) as f32 / n as f32;
        *f = [f[0] * g, f[1] * g];
    }
    Ok(out)
}

/// Le même tambour accordé plus haut ou plus bas, comme en resserrant la peau.
fn tuned(src: &[Frame], semis: i8) -> Vec<Frame> {
    let r = 2f64.powf(semis as f64 / 12.0);
    let at = |i: isize, c: usize| usize::try_from(i).ok().and_then(|i| src.get(i)).map_or(0.0, |f| f[c]);
    (0..(src.len() as f64 / r) as usize)
        .map(|n| {
            let x = n as f64 * r;
            let (i, t) = (x as isize, x.fract() as f32);
            std::array::from_fn(|c| {
                let (a, b, d, e) = (at(i - 1, c), at(i, c), at(i + 1, c), at(i + 2, c));
                b + 0.5 * t * (d - a + t * (2.0 * a - 5.0 * b + 4.0 * d - e + t * (3.0 * (b - d) + e - a)))
            })
        })
        .collect()
}

/// Hasard toujours le même : une boucle doit retomber pareil à chaque tour.
fn chance(line: usize, cell: usize, salt: u32) -> f32 {
    let mut x = (line as u32 * 7919) ^ (cell as u32 * 104_729) ^ (salt * 15_485_863);
    x = (x ^ (x >> 15)).wrapping_mul(0x2c1b_3c6d);
    x = (x ^ (x >> 12)).wrapping_mul(0x297a_2d39);
    ((x ^ (x >> 15)) as f64 / u32::MAX as f64 * 2.0 - 1.0) as f32
}

/// Calcule la boucle entière, longue de `len` échantillons tout rond.
pub fn render(r: &Rhythm, kit: &Path, len: usize) -> Result<Vec<Frame>, String> {
    let mut out = vec![[0f32; 2]; len];
    let cells = r.cells();
    let cell = len as f64 / cells as f64;
    // (départ, frappe, volume, groupe, accord)
    let mut all: Vec<(usize, Hit, f32, u8, i8)> = vec![];
    for (n, l) in r.lines.iter().enumerate().filter(|(_, l)| l.on) {
        for (i, &h) in l.hits.iter().take(cells).enumerate().filter(|(_, h)| **h > 0) {
            let vel = [0, 58, 94, 122][h.min(3) as usize];
            let mut at = i as f64 * cell;
            if r.steps == 4 && i % 2 == 1 {
                at += cell * r.swing as f64 * 0.6;
            }
            // Le premier coup de chaque temps reste droit : c'est lui qui tient la salle.
            let loose = if i % r.steps.max(1) as usize == 0 { 0.25 } else { 1.0 };
            at += (chance(n, i, 1) * r.human * loose) as f64 * 0.011 * SR as f64;
            let gain = 10f32.powf((l.gain_db + chance(n, i, 2) * r.human * 2.2) / 20.0);
            let at = at.round().rem_euclid(len as f64) as usize % len;
            all.push((at, hit(kit, l.voice, vel, l.tune)?, gain, group(l.voice), l.tune));
        }
    }
    const FADE: usize = 384;
    for (at, h, gain, g, tune) in &all {
        let next = all.iter().filter(|o| *g > 0 && o.3 == *g && o.4 == *tune).map(|o| (o.0 + len - at) % len).filter(|d| *d > 0).min();
        let stop = next.unwrap_or(if *g > 0 { len } else { usize::MAX });
        for (i, f) in h.iter().enumerate().take(stop.saturating_add(FADE)) {
            let k = if i < stop { *gain } else { gain * (1.0 - (i - stop) as f32 / FADE as f32) };
            let o = &mut out[(at + i) % len];
            o[0] += f[0] * k;
            o[1] += f[1] * k;
        }
    }
    // Beaucoup de tambours ensemble : on arrondit les crêtes plutôt que de les couper.
    for f in &mut out {
        for x in f {
            let a = x.abs();
            if a > 0.7 {
                *x = x.signum() * (0.7 + 0.28 * ((a - 0.7) / 0.28).tanh());
            }
        }
    }
    Ok(out)
}

// ---- Les rythmes de départ -----------------------------------------------

/// Une ligne écrite à la main : `o` léger, `x` normal, `X` accent, le reste est vide.
fn line(voice: u8, tune: i8, gain_db: f32, text: &str) -> Line {
    let hits = text.chars().filter(|c| "oxX.".contains(*c)).map(|c| ".oxX".find(c).unwrap_or(0) as u8).collect();
    Line { voice, gain_db, tune, on: true, hits }
}

fn beat(steps: u8, bpm: f64, swing: f32, mut lines: Vec<Line>) -> Rhythm {
    let bar = steps as usize * 4;
    let bars = lines.iter().map(|l| l.hits.len().div_ceil(bar)).max().unwrap_or(1).max(1);
    for l in &mut lines {
        let n = l.hits.len().max(1);
        l.hits = (0..bar * bars).map(|i| l.hits.get(i % n).copied().unwrap_or(0)).collect();
    }
    Rhythm { steps, bars: bars as u8, bpm, swing, human: 0.35, lines }
}

/// Les modèles. La cloche ternaire est la phrase à sept coups bien connue du golfe de Guinée ;
/// les phrases de tambour sont des points de départ, à reprendre à sa façon.
pub fn models() -> Vec<(&'static str, Rhythm)> {
    const BELL: &str = "X.x.xx.x.x.x";
    vec![
        (
            "Alujo",
            beat(3, 122.0, 0.0, vec![
                line(50, 0, 0.0, "X.. ..x x.. ... | X.. ..x x.x x.."),
                line(49, 0, -1.0, "... x.. ..x ... | ... x.. ... ..."),
                line(48, 0, 0.0, "... ... ... X.x | ... ... ... ..X"),
                line(51, 0, -1.0, "... ... ... ... | ... ... ... .x."),
                line(50, 5, -7.0, "x.. x.. x.. x.."),
                line(49, 5, -7.0, "..x ..x ..x ..x"),
                line(55, 0, -7.0, "xox xox xox xox"),
                line(67, 0, -9.0, BELL),
                line(68, 0, -8.0, "X.x x.x X.x x.x"),
                line(36, 0, -3.0, "X.. x.. X.. x.."),
            ]),
        ),
        (
            "Alujo de louange",
            beat(3, 108.0, 0.0, vec![
                line(50, 0, 0.0, "X.x ..x ... x.. | X.x ..x ..x x.."),
                line(48, 0, 0.0, "... x.. X.. ... | ... x.. X.. ..."),
                line(54, 0, -1.0, "... ... ... ... | ... ... ... ..x"),
                line(66, 0, -9.0, "X.. ... ... ..."),
                line(67, 0, -9.0, "..x .xx .x. x.x"),
                line(69, 0, -8.0, "X.. x.. X.. x.."),
                line(68, 0, -11.0, "..o ..o ..o ..o"),
                line(39, 0, -5.0, "... X.. ... X.."),
                line(36, 0, -2.0, "X.. ..x X.. ..."),
            ]),
        ),
        (
            "Alujo rapide",
            beat(3, 138.0, 0.0, vec![
                line(50, 0, 0.0, "X.x x.. X.x x.. | X.x x.x xxx x.."),
                line(49, 0, -1.0, "... ..x ... ..x | ... ... ... ..."),
                line(48, 0, 0.0, "... ... ... ... | ... ... ... .xX"),
                line(50, 7, -8.0, "x.x x.x x.x x.x"),
                line(55, 0, -8.0, "oxo oxo oxo oxo"),
                line(67, 0, -9.0, BELL),
                line(68, 0, -8.0, "X.x X.x X.x X.x"),
                line(36, 0, -3.0, "X.. X.. X.. X.."),
            ]),
        ),
        (
            "Dundun",
            beat(3, 110.0, 0.0, vec![
                line(48, 0, 0.0, "X.. ... x.. ... | X.. ... ..x x.."),
                line(49, 0, 0.0, "..x x.. ... ..x | ..x ... ... ..."),
                line(50, 0, 0.0, "... ..x ..x x.. | ... x.x x.. ..x"),
                line(52, 0, -1.0, "... ... ... ... | ... ... ... .x."),
                line(49, 5, -7.0, "x.. ..x x.. ..x"),
                line(50, 5, -7.0, "..x x.. ..x x.."),
                line(55, 0, -6.0, ".xx .xx .xx .xx"),
                line(68, 0, -10.0, "X.x x.x X.x x.x"),
            ]),
        ),
        (
            "Agbadja",
            beat(3, 116.0, 0.0, vec![
                line(66, 0, -8.0, "X.. ... ... ..."),
                line(67, 0, -8.0, "..x .xx .x. x.x"),
                line(68, 0, -9.0, "x.x x.x x.x x.x"),
                line(39, 0, -7.0, "x.. x.. x.. x.."),
                line(59, 0, -1.0, "X.. ... ..x x.. | X.. ... ..x x.."),
                line(60, 0, -3.0, "... .xx ... .x. | ... .xx .x. ..."),
                line(61, 0, -4.0, "..x ... x.. ..x | ..x ... x.. xxx"),
                line(76, 0, -4.0, "... ... X.. x.. "),
            ]),
        ),
        (
            "Cloche et shekere",
            beat(3, 112.0, 0.0, vec![line(67, 0, -4.0, BELL), line(69, 0, -5.0, "X.. x.. X.. x.."), line(68, 0, -7.0, "..x ..x ..x ..x")]),
        ),
        (
            "Jùjú",
            beat(4, 110.0, 0.12, vec![
                line(50, 0, 0.0, "X..x ..x. ..x. x... | X..x ..x. .... x.x."),
                line(49, 0, -1.0, ".... x... .... ..x. | .... x... .... ...."),
                line(48, 0, 0.0, ".... .... X... .... | .... .... X..x ...."),
                line(54, 0, -2.0, ".... .... .... .... | .... .... .... ...x"),
                line(67, 0, -10.0, "X..x ..xx ..x. x..x"),
                line(68, 0, -9.0, "X.xo X.xo X.xo X.xo"),
                line(62, 0, -6.0, "..x. ..x. ..x. ..xx"),
                line(36, 0, -2.0, "X... ..x. X... ...."),
                line(37, 0, -7.0, ".... x... .... x..."),
            ]),
        ),
        (
            "Fuji",
            beat(4, 130.0, 0.1, vec![
                line(50, 0, 0.0, "X.xx ..x. X.x. x... | X.xx ..x. xxx. x..."),
                line(48, 0, 0.0, ".... X... .... ..X. | .... X... .... ..Xx"),
                line(51, 0, -1.0, ".... .... ...x .... | .... .... ...x ...."),
                line(50, 5, -8.0, "x..x x..x x..x x..x"),
                line(56, 0, -5.0, "x... x.x. x... x.x."),
                line(57, 0, -6.0, "..x. ...x ..x. ...x"),
                line(67, 0, -10.0, "X..x ..xx ..x. x..x"),
                line(69, 0, -8.0, "X.x. X.x. X.x. X.x."),
                line(36, 0, -3.0, "X... X... X... X..."),
            ]),
        ),
        (
            "Highlife",
            beat(4, 116.0, 0.12, vec![
                line(67, 0, -8.0, "X..x ..x. ..x. x..."),
                line(40, 0, -10.0, "x.x. x.x. x.x. x.x."),
                line(37, 0, -5.0, ".... X... .... X..."),
                line(36, 0, -2.0, "X... ..x. ..x. ...."),
                line(62, 0, -4.0, "..x. ...x ..x. ..xx"),
                line(63, 0, -6.0, "x... x... x... x..."),
                line(49, 0, -3.0, ".... .... .... .... | .... .... ..x. x.x."),
                line(70, 0, -11.0, "xoxo xoxo xoxo xoxo"),
            ]),
        ),
        (
            "Le tambour parle",
            beat(4, 96.0, 0.0, vec![
                line(50, 0, 0.0, "X..x .... x.x. .... | X..x ..x. .... ...."),
                line(49, 0, 0.0, ".... x... .... x... | .... .... x... ...."),
                line(48, 0, 0.0, ".... ..X. .... .... | .... .... ..X. ...."),
                line(54, 0, 0.0, ".... .... .... ..x. | .... .... .... x..."),
                line(68, 0, -12.0, "x... x... x... x..."),
            ]),
        ),
        (
            "Louange et talking drum",
            beat(4, 104.0, 0.1, vec![
                line(36, 0, -1.0, "X... ..x. ..X. ...x"),
                line(38, 0, -4.0, ".... X... .... X..."),
                line(40, 0, -11.0, "x.xx x.x. x.xx x.x."),
                line(41, 0, -12.0, ".... ..x. .... ..x."),
                line(50, 0, -2.0, "...x ..x. .... .... | ...x ..x. ..xx x..."),
                line(48, 0, -2.0, ".... .... X..x .... | .... .... X... ...."),
                line(67, 0, -11.0, "X..x ..xx ..x. x..x"),
                line(68, 0, -10.0, "x.X. x.X. x.X. x.X."),
            ]),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_modeles_sont_complets() {
        for (name, r) in models() {
            let mut q = r.clone();
            q.repair();
            assert_eq!(q, r, "{name}");
            assert!(r.lines.iter().all(|l| voice(l.voice) != "Percussion" && l.hits.iter().any(|h| *h > 0)), "{name}");
            // Les coups d'une cloche ternaire : sept, ni plus ni moins.
            if name == "Cloche et shekere" {
                assert_eq!(r.lines[0].hits.iter().filter(|h| **h > 0).count(), 7);
            }
        }
    }

    #[test]
    fn binaire_et_ternaire_gardent_les_temps() {
        let mut r = Rhythm { steps: 4, lines: vec![Line { hits: (0..16).map(|i| if i % 4 == 0 { 3 } else { 0 }).collect(), ..Default::default() }], ..Default::default() };
        r.set_steps(3);
        assert_eq!(r.lines[0].hits, [3, 0, 0, 3, 0, 0, 3, 0, 0, 3, 0, 0]);
        r.set_steps(4);
        assert_eq!(r.lines[0].hits.iter().enumerate().filter(|h| *h.1 > 0).map(|h| h.0).collect::<Vec<_>>(), [0, 4, 8, 12]);
    }
    #[test]
    fn allonger_repete_et_retoucher_se_voit() {
        let mut r = models().remove(0).1;
        let old = r.lines[0].hits.clone();
        let mark = r.mark();
        r.set_bars(4);
        assert_eq!(r.lines[0].hits, [old.clone(), old].concat());
        assert_ne!(r.mark(), mark);
        let mark = r.mark();
        r.lines[1].hits[3] ^= 1;
        assert_ne!(r.mark(), mark);
    }

    /// Avec la vraie banque : la boucle tombe juste, au tempo demandé, sans saturer.
    #[test]
    #[ignore = "demande le dossier Banques"]
    fn les_rythmes_sonnent() {
        let Some(kit) = crate::luxe::bank("tambours", Path::new("."), None) else { panic!("banque absente") };
        for (name, r) in models() {
            let len = (r.beats() * 60.0 / r.bpm * SR as f64).round() as usize;
            let t = std::time::Instant::now();
            let a = render(&r, &kit, len).unwrap();
            let first = t.elapsed();
            let t = std::time::Instant::now();
            let b = render(&r, &kit, len).unwrap();
            let peak = a.iter().fold(0f32, |m, f| m.max(f[0].abs()).max(f[1].abs()));
            let rms = (a.iter().map(|f| (f[0] * f[0] + f[1] * f[1]) as f64 / 2.0).sum::<f64>() / len as f64).sqrt();
            eprintln!("{name:20} crête {peak:.2}  niveau {:.1} dB  {first:?} puis {:?}", 20.0 * rms.log10(), t.elapsed());
            assert_eq!(a.len(), len);
            assert_eq!(a, b, "{name} : deux calculs différents");
            assert!(peak < 1.0 && rms > 0.01, "{name}");
            if let Ok(dir) = std::env::var("SELAH_ECOUTE") {
                let spec = hound::WavSpec { channels: 2, sample_rate: SR, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
                let mut w = hound::WavWriter::create(Path::new(&dir).join(format!("rythme-{name}.wav")), spec).unwrap();
                for f in a.iter().chain(&a) {
                    w.write_sample((f[0] * 32767.0) as i16).unwrap();
                    w.write_sample((f[1] * 32767.0) as i16).unwrap();
                }
                w.finalize().unwrap();
            }
        }
    }
}
