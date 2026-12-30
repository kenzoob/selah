//! Les sons de luxe : des banques échantillonnées livrées à côté du logiciel. Chacune ne se
//! charge que si un son des touches 1 à 8 en a besoin.

use crate::audio_file::Frame;
use crate::model::SRF;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Effect {
    Aucun,
    /// Le son passe doucement d'une oreille à l'autre, comme sur un Rhodes de scène.
    Balance,
    Chorus,
    Phaser,
    /// Tremblement au même endroit, et un ampli un peu poussé.
    Soul,
}

pub struct Luxe {
    pub name: &'static str,
    pub file: &'static str,
    pub program: i32,
    /// Le son calculé qui le remplace si la banque manque.
    pub spare: &'static str,
    pub effect: Effect,
    pub gain_db: f32,
    pub cents: f32,
}

const fn s(name: &'static str, file: &'static str, program: i32, spare: &'static str, gain_db: f32) -> Luxe {
    Luxe { name, file, program, spare, effect: Effect::Aucun, gain_db, cents: 0.0 }
}

pub static ALL: [Luxe; 74] = [
    s("Grand piano", "pianos", 0, "piano", 6.5),
    s("Piano doux", "pianos", 1, "piano", 6.2),
    s("Piano feutré", "pianos", 2, "feutre", 7.9),
    s("Piano de scène", "pianos", 3, "brillant", 7.1),
    s("Rhodes", "rhodes", 0, "electrique", 4.0),
    Luxe { effect: Effect::Balance, ..s("Rhodes de scène", "rhodes", 1, "electrique", 3.7) },
    Luxe { effect: Effect::Chorus, ..s("Rhodes chorus", "rhodes", 2, "electrique", 5.3) },
    Luxe { effect: Effect::Phaser, ..s("Rhodes phaser", "rhodes", 3, "electrique", 7.9) },
    s("Wurlitzer", "epianos", 0, "electrique", 5.0),
    Luxe { effect: Effect::Soul, ..s("Wurlitzer soul", "epianos", 1, "electrique", 6.8) },
    s("Pianet", "epianos", 2, "electrique", 4.9),
    s("Grand électrique 80", "epianos", 3, "brillant", 10.3),
    s("Piano cristal", "synthes", 0, "cristal", 11.0),
    s("Nappe chaude", "nappe-chaude", 0, "nappe", 10.5),
    s("Nappe claire", "nappe-claire", 0, "nappe", 10.5),
    s("Nappe céleste", "nappe-celeste", 0, "nappe", 10.4),
    s("Chœur ambiant", "nappe-choeur", 0, "choeur", 11.5),
    s("Cordes vintage", "nappe-cordes", 0, "cordes", 10.3),
    s("Nappe profonde", "nappe-profonde", 0, "nappe", 11.4),
    s("Cordes", "cordes", 0, "cordes", 6.0),
    s("Cordes lentes", "cordes", 1, "cordes", 6.1),
    s("Violoncelles", "cordes", 2, "cordes", 7.5),
    Luxe { cents: 16.0, ..s("Violons", "cordes", 3, "cordes", 6.7) },
    s("Fanfare", "cuivres", 0, "fanfare", 4.5),
    s("Trompette", "cuivres", 1, "fanfare", 8.9),
    s("Trombone", "cuivres", 2, "fanfare", 4.8),
    s("Cor", "cuivres", 3, "fanfare", 8.1),
    s("Tuba", "cuivres", 4, "fanfare", 7.1),
    s("Sax ténor", "saxophones", 0, "fanfare", 10.8),
    s("Sax alto", "saxophones", 1, "fanfare", 11.3),
    s("Synthé cuivré", "synthes", 1, "cuivres", 16.0),
    s("Pluck clair", "synthes", 2, "guitare", 16.0),
    s("Grand synthé", "synthes", 3, "cuivres", 14.2),
    s("Lead compas", "synthes", 4, "cuivres", 16.0),
    s("Cloches", "synthes", 5, "cloches", 9.6),
    s("Harpe", "harpe", 0, "guitare", 10.6),
    s("Glockenspiel", "harpe", 1, "cloches", 2.9),
    s("Piano Headroom", "headroom", 0, "piano", 13.5),
    s("Piano Headroom scène", "headroom", 1, "brillant", 13.5),
    s("Piano Headroom doux", "headroom", 2, "piano", 13.2),
    s("Nappe louange", "nappe-louange", 0, "nappe", 12.3),
    s("Cordes d'église", "nappe-orchestre", 0, "cordes", 12.4),
    s("Nappe analogique", "nappe-juno", 0, "nappe", 11.6),
    s("Voix du ciel", "nappe-voix", 0, "choeur", 12.1),
    s("Nappe étoilée", "nappe-etoiles", 0, "nappe", 12.8),
    s("Orgue d'église", "orgues", 0, "orgue", 2.9),
    s("Orgue doux", "orgues", 1, "orgue", 5.2),
    s("Marimba", "lames", 0, "kalimba", 15.8),
    s("Vibraphone", "lames", 1, "cloches", 5.5),
    s("Vibraphone doux", "lames", 2, "cloches", 5.5),
    s("Xylophone", "lames", 3, "kalimba", 8.3),
    s("Balafon", "lames", 4, "kalimba", 8.3),
    s("Kalimba", "lames", 5, "kalimba", 17.4),
    s("Steel drum", "lames", 6, "cloches", 8.7),
    s("Carillon", "lames", 7, "cloches", 12.1),
    s("Cloches tubulaires", "lames", 8, "cloches", 6.5),
    s("Guitare nylon", "guitares", 0, "guitare", 14.4),
    s("Guitare folk", "guitares", 1, "guitare", 18.0),
    s("Guitare électrique", "guitares", 2, "guitare", 5.8),
    Luxe { effect: Effect::Chorus, ..s("Guitare chorus", "guitares", 3, "guitare", 6.3) },
    s("Basse aux doigts", "basses", 0, "basse", 9.0),
    s("Basse au médiator", "basses", 1, "basse", 11.0),
    s("Contrebasse", "basses", 2, "basse", 12.0),
    s("Basse synthé", "basses", 3, "basse", 8.0),
    s("Basse ronde", "basses", 4, "basse", 6.0),
    s("Flûte", "vents-doux", 0, "choeur", 6.0),
    s("Harmonica", "vents-doux", 1, "orgue", 6.8),
    s("Piano FM", "synthes-80", 0, "electrique", 9.2),
    Luxe { effect: Effect::Chorus, ..s("Piano FM chorus", "synthes-80", 1, "electrique", 9.6) },
    s("Cuivres synthé", "synthes-80", 2, "cuivres", 10.4),
    s("Cuivres larges", "synthes-80", 3, "cuivres", 1.6),
    s("Cordes synthé", "synthes-80", 4, "cordes", 11.0),
    s("Percussions", "tambours", 0, "kalimba", 14.0),
    s("Talking drum", "tambours", 1, "basse", 12.0),
];

/// Les banques de la nappe tenue, dans l'ordre de `model::TIMBRES` à partir du quatrième.
pub const PADS: [&str; 11] = [
    "nappe-chaude",
    "nappe-claire",
    "nappe-celeste",
    "nappe-choeur",
    "nappe-cordes",
    "nappe-profonde",
    "nappe-louange",
    "nappe-orchestre",
    "nappe-juno",
    "nappe-voix",
    "nappe-etoiles",
];

/// Les rayons où l'on cherche un son, dans l'ordre où on les demande au culte.
pub const FAMILIES: [&str; 11] = [
    "Pianos",
    "Pianos électriques",
    "Orgues",
    "Nappes",
    "Cordes et chœurs",
    "Marimba et cloches",
    "Guitares",
    "Basses",
    "Vents",
    "Synthés",
    "Percussions",
];

impl Luxe {
    pub fn family(&self) -> &'static str {
        match (self.file, self.name) {
            (_, "Piano cristal" | "Piano FM" | "Piano FM chorus") => "Pianos électriques",
            (_, "Cloches") => "Marimba et cloches",
            (_, "Chœur ambiant" | "Cordes vintage" | "Cordes d'église" | "Voix du ciel" | "Cordes synthé") => "Cordes et chœurs",
            ("pianos" | "headroom", _) => "Pianos",
            ("rhodes" | "epianos", _) => "Pianos électriques",
            ("orgues", _) => "Orgues",
            ("cordes", _) => "Cordes et chœurs",
            ("lames" | "harpe", _) => "Marimba et cloches",
            ("guitares", _) => "Guitares",
            ("basses", _) => "Basses",
            ("cuivres" | "saxophones" | "vents-doux", _) => "Vents",
            ("tambours", _) => "Percussions",
            (f, _) if f.starts_with("nappe") => "Nappes",
            _ => "Synthés",
        }
    }
}

impl Luxe {
    /// Son adresse dans le projet, la même sur tous les ordinateurs.
    pub fn path(&self) -> PathBuf {
        PathBuf::from(format!("sons:{}.sf2", self.file))
    }
    pub fn class(&self) -> String {
        format!("0:{}", self.program)
    }
}

/// La fiche d'un son d'après sa banque et son numéro, d'où que vienne le fichier.
pub fn find(path: &Path, class: &str) -> Option<&'static Luxe> {
    let file = path.file_stem()?.to_str()?;
    let file = file.strip_prefix("sons:").unwrap_or(file);
    ALL.iter().find(|l| l.file == file && l.class() == class)
}

/// Les endroits où chercher ce qui est livré avec Selah : à côté du programme, dans ses
/// données, puis là où on l'a trouvé la dernière fois.
fn places(root: &Path, last: Option<&Path>) -> Vec<PathBuf> {
    // Sert aux essais : rien d'autre ne doit alors être lu.
    if let Some(d) = std::env::var_os("SELAH_LIVRAISON") {
        return vec![d.into()];
    }
    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    exe.into_iter().chain([root.into()]).chain(last.map(Into::into)).collect()
}

pub fn bank(file: &str, root: &Path, last: Option<&Path>) -> Option<PathBuf> {
    places(root, last).into_iter().map(|d| d.join("Banques").join(format!("{file}.sf2"))).find(|p| p.is_file())
}

/// Les sons livrés avec la 1.1 ; les suivants peuvent manquer sans rien bloquer.
pub const OLD: usize = 37;

/// Le dossier qui contient les banques, pour s'en souvenir.
pub fn home(root: &Path, last: Option<&Path>) -> Option<PathBuf> {
    let full = |d: &PathBuf| ALL[..OLD].iter().all(|l| d.join("Banques").join(format!("{}.sf2", l.file)).is_file());
    places(root, last).into_iter().find(full)
}

pub fn loops(root: &Path, last: Option<&Path>) -> Option<PathBuf> {
    places(root, last).into_iter().map(|d| d.join("Loops")).find(|d| d.is_dir())
}

const LINE: usize = 2048;

/// L'effet d'un son, calculé après lui. Rien n'est réservé pendant qu'on joue.
pub struct Color {
    kind: Effect,
    phase: f32,
    line: Vec<Frame>,
    at: usize,
    stages: [[f32; 6]; 2],
    back: Frame,
}

impl Color {
    pub fn new(kind: Effect) -> Self {
        let line = if kind == Effect::Chorus { vec![[0.0; 2]; LINE] } else { vec![] };
        Self { kind, phase: 0.0, line, at: 0, stages: [[0.0; 6]; 2], back: [0.0; 2] }
    }
    pub fn run(&mut self, buf: &mut [Frame]) {
        let hz = match self.kind {
            Effect::Aucun => return,
            Effect::Balance => 4.6,
            Effect::Chorus => 0.55,
            Effect::Phaser => 0.32,
            Effect::Soul => 5.4,
        };
        let step = hz / SRF as f32;
        for f in buf {
            self.phase = (self.phase + step).fract();
            let turn = |p: f32| ((self.phase + p) * std::f32::consts::TAU).sin();
            match self.kind {
                Effect::Aucun => {}
                Effect::Balance => {
                    let a = 0.38 * turn(0.0);
                    f[0] *= 1.0 + a;
                    f[1] *= 1.0 - a;
                }
                Effect::Soul => {
                    let a = 1.0 - 0.2 * (1.0 - turn(0.0));
                    // Pente 1 au repos : seules les notes fortes s'épaississent.
                    for x in f {
                        *x = (*x * 1.6).tanh() / 1.6 * a;
                    }
                }
                Effect::Chorus => {
                    self.line[self.at] = *f;
                    // Deux lectures en sens contraire : l'image s'ouvre, le centre reste.
                    for (c, x) in f.iter_mut().enumerate() {
                        let ms = 11.0 + 3.2 * turn(c as f32 * 0.5);
                        let d = ms * SRF as f32 / 1000.0;
                        let (n, t) = (d as usize, d.fract());
                        let a = self.line[(self.at + LINE - n) % LINE][c];
                        let b = self.line[(self.at + LINE - n - 1) % LINE][c];
                        *x = *x * 0.78 + (a + (b - a) * t) * 0.55;
                    }
                    self.at = (self.at + 1) % LINE;
                }
                Effect::Phaser => {
                    for (c, x) in f.iter_mut().enumerate() {
                        let hz = 620.0 * 2f32.powf(1.35 * turn(c as f32 * 0.12));
                        let w = std::f32::consts::PI * hz / SRF as f32;
                        let k = (w - 1.0) / (w + 1.0);
                        let mut y = *x + self.back[c] * 0.35;
                        for z in &mut self.stages[c] {
                            let o = k * y + *z;
                            *z = y - k * o;
                            y = o;
                        }
                        // Une très petite valeur entretenue ralentirait le processeur.
                        self.back[c] = if y.abs() < 1e-12 { 0.0 } else { y };
                        *x = (*x + y) * 0.62;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_son_a_une_adresse_et_un_secours() {
        for (i, l) in ALL.iter().enumerate() {
            assert!(std::ptr::eq(find(&l.path(), &l.class()).unwrap(), l), "{}", l.name);
            assert!(crate::synth::Timbre::find(l.spare).is_some(), "{}", l.name);
            assert!(ALL[..i].iter().all(|o| o.name != l.name), "{} en double", l.name);
            assert_eq!(l.path().extension().unwrap(), "sf2");
        }
        assert!(PADS.iter().all(|p| ALL.iter().any(|l| l.file == *p)));
    }

    /// Aucun effet ne change nettement le volume, ne sature, ni ne laisse traîner du son.
    #[test]
    fn les_effets_restent_sages() {
        for kind in [Effect::Balance, Effect::Chorus, Effect::Phaser, Effect::Soul] {
            let mut c = Color::new(kind);
            let n = 3 * SRF as usize;
            let tone = |i: usize| 0.3 * (i as f32 * 330.0 * std::f32::consts::TAU / SRF as f32).sin();
            let mut b: Vec<Frame> = (0..n).map(|i| [tone(i); 2]).collect();
            c.run(&mut b);
            let rms = (b.iter().map(|f| f[0] * f[0] + f[1] * f[1]).sum::<f32>() / n as f32 / 2.0).sqrt();
            let db = 20.0 * (rms / (0.3 / 2f32.sqrt())).log10();
            let top = b.iter().flatten().fold(0f32, |m, v| m.max(v.abs()));
            println!("{kind:?} {db:+.1} dB, crête {top:.2}");
            assert!(db.abs() < 4.0 && top < 0.6, "{kind:?}");
            let mut end = vec![[0f32; 2]; SRF as usize / 2];
            c.run(&mut end);
            assert!(end[end.len() - 100..].iter().flatten().all(|v| v.abs() < 1e-4), "{kind:?}");
        }
    }

    /// Les essais à écouter : la même phrase, un son après l'autre, tels que Selah les joue.
    /// SELAH_LIVRAISON=dossier, SELAH_ECOUTE=dossier
    #[test]
    #[ignore]
    fn essais() {
        use crate::engine::{BLOCK, Plug};
        // Temps, note, force, durée : en temps de la mesure.
        type Note = (f32, u8, u8, f32);
        let mut piano: Vec<Note> = vec![];
        for (bar, (bass, chord, tune)) in [(38, [57, 62, 66], [78, 76, 74, 69]), (33, [57, 61, 64], [73, 76, 81, 76]), (35, [59, 62, 66], [78, 81, 83, 81]), (31, [59, 62, 67], [79, 78, 76, 74])].into_iter().enumerate() {
            let t = bar as f32 * 4.0;
            piano.extend([(t, bass, 70, 3.9), (t, bass + 12, 62, 3.9)]);
            for i in 0..8 {
                piano.push((t + i as f32 * 0.5, chord[[0, 1, 2, 1][i % 4]], 48 + (i % 2) as u8 * 6 + bar as u8 * 4, 3.9 - i as f32 * 0.45));
            }
            for (i, n) in tune.into_iter().enumerate() {
                piano.push((t + i as f32, n, 76 + [8, 0, 6, 0][i] + bar as u8 * 4, 1.0));
            }
        }
        let pad: Vec<Note> = [[38, 57, 62, 66, 69], [45, 57, 61, 64, 69], [47, 59, 62, 66, 71], [43, 59, 62, 67, 74]].iter().enumerate()
            .flat_map(|(b, c)| c.map(|n| (b as f32 * 4.0, n, 84, 4.0))).collect();
        let mut mallet: Vec<Note> = vec![];
        for (i, n) in [62, 69, 74, 78, 74, 69, 62, 71, 74, 79, 74, 71, 61, 69, 73, 76, 81, 76, 78, 76, 74, 71, 69, 74].into_iter().enumerate() {
            mallet.push((i as f32 / 3.0 * 2.0, n, if i % 3 == 0 { 100 } else { 78 }, 0.6));
        }
        mallet.extend([(16.0, 62, 95, 2.0), (16.0, 74, 100, 2.0)]);
        let dir = PathBuf::from(std::env::var("SELAH_LIVRAISON").unwrap()).join("Banques");
        let to = PathBuf::from(std::env::var("SELAH_ECOUTE").unwrap());
        for (file, bpm, room, notes, names) in [
            ("essai-pianos", 92.0, 0.2, &piano, ["Piano Headroom", "Piano Headroom scène", "Piano Headroom doux", "Piano de scène"]),
            ("essai-nappes", 96.0, 0.0, &pad, ["Nappe louange", "Cordes d'église", "Voix du ciel", "Nappe étoilée"]),
            ("essai-lames", 150.0, 0.2, &mallet, ["Marimba", "Balafon", "Vibraphone", "Steel drum"]),
        ] {
            let mut all: Vec<Frame> = vec![];
            for name in names {
                let l = ALL.iter().find(|l| l.name == name).unwrap();
                let mut p = crate::sf2::plug(&dir.join(format!("{}.sf2", l.file)), Some(&l.class())).unwrap();
                let beat = 60.0 / bpm * SRF as f32;
                let mut ev: Vec<(usize, [u8; 3])> = notes.iter().flat_map(|&(t, n, v, d)| [((t * beat) as usize, [0x90, n, v]), (((t + d) * beat) as usize - 200, [0x80, n, 0])]).collect();
                ev.sort_by_key(|e| e.0);
                let end = ev.last().unwrap().0 + 2 * SRF as usize;
                let mut rev = crate::fx::Reverb::new();
                let (mut at, mut k, from) = (0, 0, all.len());
                while at < end {
                    while k < ev.len() && ev[k].0 <= at {
                        p.midi(ev[k].1);
                        k += 1;
                    }
                    let mut b = [[0f32; 2]; BLOCK];
                    p.process(&mut b);
                    let send = b.map(|f| f.map(|v| v * room));
                    rev.run(&send, &mut b);
                    all.extend(b);
                    at += BLOCK;
                }
                let n = all.len();
                for i in 0..24_000 {
                    all[n - 1 - i].iter_mut().for_each(|v| *v *= i as f32 / 24_000.0);
                }
                let top = all[from..].iter().flatten().fold(0f32, |m, v| m.max(v.abs()));
                println!("{file} {name} à {:.0} s, crête {top:.2}", from as f64 / SRF);
            }
            let top = all.iter().flatten().fold(0f32, |m, v| m.max(v.abs()));
            all.iter_mut().flatten().for_each(|v| *v *= 0.9 / top.max(0.9));
            crate::audio_file::write_wav(&to.join(format!("{file}.wav")), &all).unwrap();
        }
    }

    /// Volume perçu de chaque son, à comparer au piano calculé qui sert de repère.
    /// SELAH_LIVRAISON=dossier ; SELAH_FILTRE=banque pour n'en mesurer qu'une.
    #[test]
    #[ignore]
    fn volumes_des_sons() {
        use crate::engine::{BLOCK, Plug};
        let loud = |p: &mut dyn Plug| {
            let mut out: Vec<Frame> = vec![];
            for n in [55u8, 60, 64, 67] {
                p.midi([0x90, n, 92]);
            }
            while out.len() < 3 * SRF as usize {
                let mut b = [[0f32; 2]; BLOCK];
                p.process(&mut b);
                out.extend(b);
            }
            let top = out.iter().flatten().fold(0f32, |m, v| m.max(v.abs()));
            // Oreille simplifiée : graves atténués sous 150 Hz, aigus relevés au-dessus de 1,5 kHz.
            let (mut lo, mut hi) = ([0f32; 2], [0f32; 2]);
            let e: Vec<f32> = out
                .iter()
                .map(|f| {
                    let mut t = 0.0;
                    for c in 0..2 {
                        lo[c] += 0.0194 * (f[c] - lo[c]);
                        let x = f[c] - lo[c];
                        hi[c] += 0.178 * (x - hi[c]);
                        t += (x + 0.58 * (x - hi[c])).powi(2);
                    }
                    t
                })
                .collect();
            // La demi-seconde la plus forte.
            let w = SRF as usize / 2;
            let best = e.chunks(w / 4).map(|c| c.iter().sum::<f32>()).collect::<Vec<_>>().windows(4).map(|v| v.iter().sum::<f32>()).fold(0f32, f32::max);
            (10.0 * (best / w as f32 / 2.0).log10(), top)
        };
        let only = std::env::var("SELAH_FILTRE").unwrap_or_default();
        if only.is_empty() || only == "repere" {
            for (t, id, _) in crate::synth::Timbre::ALL {
                let (v, top) = loud(&mut crate::synth::Synth::new(t));
                println!("selah:{id:<18} {v:+6.1} dB crête {top:.2}");
            }
        }
        let dir = PathBuf::from(std::env::var("SELAH_LIVRAISON").unwrap()).join("Banques");
        for l in ALL.iter().filter(|l| only.is_empty() || l.file == only) {
            let mut f = crate::sf2::plug(&dir.join(format!("{}.sf2", l.file)), Some(&l.class())).unwrap();
            let (v, top) = loud(&mut f);
            println!("{:<24} {v:+6.1} dB crête {top:.2} (réglé {:+.1})", l.name, l.gain_db);
        }
    }
}
