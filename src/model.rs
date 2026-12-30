//! Ce qui est enregistré sur le disque : sons, presets, instruments, réglages.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Tout le moteur travaille à cette fréquence.
pub const SR: u32 = 48_000;
pub const SRF: f64 = SR as f64;
pub const TRACKS: usize = 8;
pub const SHOTS: usize = 8;
pub const PRESETS: usize = 10;
/// Sons du clavier sous les chiffres 1 à 8.
pub const PATCHES: usize = 8;

pub const NOTES: [&str; 12] = [
    "Do", "Do♯", "Ré", "Mi♭", "Mi", "Fa", "Fa♯", "Sol", "La♭", "La", "Si♭", "Si",
];

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    /// Calée sur le tempo, tourne en boucle.
    #[default]
    Boucle,
    /// Ambiance libre : pas calée, se croise avec elle-même.
    Fond,
    /// Joué une fois quand on appuie.
    Effet,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Sound {
    pub id: u32,
    pub name: String,
    /// Nom du fichier dans le dossier `Sons`.
    pub file: String,
    pub kind: Kind,
    /// Longueur de la partie jouée, en temps (boucles).
    pub beats: f64,
    /// Suit la tonalité du preset (piano, basse…). Faux pour une batterie.
    pub tonal: bool,
    /// Tonalité d'origine si on la connaît.
    pub key: Option<u8>,
    pub gain_db: f32,
    /// Partie jouée, en secondes. `end` = 0 : jusqu'à la fin.
    pub start: f64,
    pub end: f64,
    /// Durée totale du fichier, en secondes.
    pub length: f64,
    /// Écrit coup par coup dans Selah : pas de fichier, tout se recalcule.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rhythm: Option<crate::rhythm::Rhythm>,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            file: String::new(),
            kind: Kind::Boucle,
            beats: 4.0,
            tonal: false,
            key: None,
            gain_db: 0.0,
            start: 0.0,
            end: 0.0,
            length: 0.0,
            rhythm: None,
        }
    }
}

impl Sound {
    pub fn stop(&self) -> f64 {
        if self.end > self.start { self.end.min(self.length.max(0.01)) } else { self.length.max(0.01) }
    }
    /// Durée jouée, en secondes.
    pub fn span(&self) -> f64 {
        (self.stop() - self.start).max(0.01)
    }
    /// Tempo d'origine, déduit de la durée et du nombre de temps.
    pub fn bpm(&self) -> f64 {
        self.beats * 60.0 / self.span()
    }
    /// Bornes en échantillons pour un fichier décodé de `len` échantillons.
    pub fn range(&self, len: usize) -> (usize, usize) {
        let a = ((self.start * SRF).round() as usize).min(len.saturating_sub(1));
        let b = ((self.stop() * SRF).round() as usize).clamp(a + 1, len.max(a + 1));
        (a, b.min(len))
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Meter {
    pub beats: u8,
    /// Divisions d'un temps : 2 en binaire, 3 en ternaire (6/8, 12/8).
    pub pulses: u8,
}

impl Meter {
    pub const ALL: [(Meter, &'static str); 6] = [
        (Meter { beats: 4, pulses: 2 }, "4/4"),
        (Meter { beats: 3, pulses: 2 }, "3/4"),
        (Meter { beats: 2, pulses: 2 }, "2/4"),
        (Meter { beats: 2, pulses: 3 }, "6/8"),
        (Meter { beats: 4, pulses: 3 }, "12/8"),
        (Meter { beats: 3, pulses: 3 }, "9/8"),
    ];
    pub fn label(&self) -> &'static str {
        Self::ALL.iter().find(|(m, _)| m == self).map(|(_, l)| *l).unwrap_or("4/4")
    }
    pub fn compound(&self) -> bool {
        self.pulses == 3
    }
    /// Signature envoyée aux VST.
    pub fn signature(&self) -> (i32, i32) {
        if self.compound() { (self.beats as i32 * 3, 8) } else { (self.beats as i32, 4) }
    }
    /// Un temps vaut combien de noires.
    pub fn quarters(&self) -> f64 {
        if self.compound() { 1.5 } else { 1.0 }
    }
}

impl Default for Meter {
    fn default() -> Self {
        Meter { beats: 4, pulses: 2 }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Track {
    pub sound: Option<u32>,
    pub gain_db: f32,
    pub on: bool,
}
impl Default for Track {
    fn default() -> Self {
        Self { sound: None, gain_db: 0.0, on: true }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Pad {
    pub on: bool,
    /// 0 chaud, 1 clair, 2 orgue.
    pub timbre: u8,
    pub gain_db: f32,
}
impl Default for Pad {
    fn default() -> Self {
        Self { on: false, timbre: 3, gain_db: -8.0 }
    }
}
/// Les trois premiers sont calculés, les autres suivent `luxe::PADS`.
pub const TIMBRES: [&str; 14] = [
    "Chaud léger",
    "Clair léger",
    "Orgue",
    "Nappe chaude",
    "Nappe claire",
    "Nappe céleste",
    "Chœur",
    "Cordes",
    "Nappe profonde",
    "Nappe louange",
    "Cordes d'église",
    "Nappe analogique",
    "Voix du ciel",
    "Nappe étoilée",
];

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Fx {
    /// -1 coupe les aigus, +1 coupe les graves, 0 ne fait rien. Agit sur les boucles.
    pub filter: f32,
    pub reverb: f32,
    pub echo: f32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct RackUse {
    pub slot: u32,
    pub on: bool,
    pub gain_db: f32,
}
impl Default for RackUse {
    fn default() -> Self {
        Self { slot: 0, on: true, gain_db: 0.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Preset {
    pub name: String,
    /// Pense-bête affiché pendant qu'on joue (structure, entrée, qui chante…).
    pub note: String,
    pub bpm: f64,
    pub meter: Meter,
    pub key: u8,
    pub tracks: Vec<Track>,
    pub shots: Vec<Option<u32>>,
    pub pad: Pad,
    pub click: bool,
    pub fx: Fx,
    pub rack: Vec<RackUse>,
    /// Les sons des touches 1 à 8 pour cette louange. Vide : ceux du clavier.
    pub voices: Vec<Option<u32>>,
    /// Dual et split de cette louange, quand elle a ses propres sons.
    pub hands: Option<Hands>,
    /// Demi-tons ajoutés à ce que joue le clavier, sans toucher aux boucles.
    pub transpose: i8,
    pub octave: i8,
    /// Une touche joue l'accord entier, dans la tonalité.
    pub chords: bool,
    /// L'accord continue quand on lève les mains, jusqu'au suivant.
    pub hold: bool,
    pub arp: Arp,
    /// Paroles et accords, tels que le musicien les a écrits.
    pub words: String,
    /// Demi-tons ajoutés aux accords écrits.
    pub words_shift: i8,
    /// Son rang dans l'ordre du culte ; 0 : elle n'y est pas.
    pub turn: u16,
    /// Les boucles partent dès qu'on rappelle la louange.
    pub autostart: bool,
}

impl Default for Preset {
    fn default() -> Self {
        Self {
            name: "Sans nom".into(),
            note: String::new(),
            bpm: 80.0,
            meter: Meter::default(),
            key: 0,
            tracks: vec![Track::default(); TRACKS],
            shots: vec![None; SHOTS],
            pad: Pad::default(),
            click: false,
            fx: Fx::default(),
            rack: vec![],
            voices: vec![None; PATCHES],
            hands: None,
            transpose: 0,
            octave: 0,
            chords: false,
            hold: false,
            arp: Arp::default(),
            words: String::new(),
            words_shift: 0,
            turn: 0,
            autostart: true,
        }
    }
}

impl Preset {
    pub fn sounds(&self) -> impl Iterator<Item = u32> + '_ {
        self.tracks.iter().filter_map(|t| t.sound).chain(self.shots.iter().flatten().copied())
    }
    pub fn rack_use(&self, slot: u32) -> RackUse {
        self.rack
            .iter()
            .find(|r| r.slot == slot)
            .cloned()
            .unwrap_or(RackUse { slot, on: false, gain_db: 0.0 })
    }
    /// Un instrument éteint au volume normal ne laisse pas de trace : sinon le simple fait
    /// de l'afficher ferait passer le preset pour modifié.
    pub fn set_rack(&mut self, u: RackUse) {
        self.rack.retain(|r| r.slot != u.slot);
        if u.on || u.gain_db != 0.0 {
            self.rack.push(u);
            self.rack.sort_by_key(|r| r.slot);
        }
    }
    fn repair(&mut self) {
        self.tracks.resize(TRACKS, Track::default());
        self.shots.resize(SHOTS, None);
        self.bpm = if self.bpm.is_finite() { self.bpm.clamp(30.0, 260.0) } else { 80.0 };
        self.voices.resize(PATCHES, None);
        self.arp.rate = self.arp.rate.clamp(1, 8);
        self.arp.octaves = self.arp.octaves.clamp(1, 3);
        self.words_shift = self.words_shift.clamp(-11, 11);
        if let Some(h) = &mut self.hands {
            h.repair();
        }
        self.transpose = self.transpose.clamp(-12, 12);
        self.octave = self.octave.clamp(-3, 3);
        self.rack.retain(|r| r.on || r.gain_db != 0.0);
        self.rack.sort_by_key(|r| r.slot);
        self.key %= 12;
        self.meter.beats = self.meter.beats.clamp(1, 12);
        self.meter.pulses = self.meter.pulses.clamp(1, 4);
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Bank {
    pub name: String,
    pub presets: Vec<Option<Preset>>,
}
impl Default for Bank {
    fn default() -> Self {
        Self { name: "Page".into(), presets: vec![None; PRESETS] }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Role {
    #[default]
    Instrument,
    Effet,
}

/// Où un effet VST se branche.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Insert {
    Boucles,
    Fonds,
    Instruments,
    #[default]
    General,
}
impl Insert {
    pub const ALL: [(Insert, &'static str); 4] = [
        (Insert::Boucles, "les boucles"),
        (Insert::Fonds, "les fonds"),
        (Insert::Instruments, "les instruments"),
        (Insert::General, "tout le son"),
    ];
}

/// Combien de sons le clavier joue à la fois, et où.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    #[default]
    Simple,
    /// Deux sons ensemble sur tout le clavier.
    Dual,
    /// Un son par main.
    Split,
}

/// Le sens d'un arpège.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
pub enum Way {
    #[default]
    Up,
    Down,
    Both,
}

/// L'accord tenu, égrené sur le tempo.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Arp {
    pub on: bool,
    pub way: Way,
    /// Notes par temps.
    pub rate: u8,
    pub octaves: u8,
}
impl Default for Arp {
    fn default() -> Self {
        Self { on: false, way: Way::Up, rate: 2, octaves: 1 }
    }
}

/// Le deuxième son et le partage du clavier. Première valeur : le son choisi au chiffre
/// (main droite en split) ; seconde : l'autre (main gauche en split).
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Hands {
    pub mode: Mode,
    pub second: Option<u32>,
    /// Première touche de la main droite.
    pub at: u8,
    pub gain_db: [f32; 2],
    pub octave: [i8; 2],
}
impl Default for Hands {
    fn default() -> Self {
        Self { mode: Mode::Simple, second: None, at: 55, gain_db: [0.0; 2], octave: [0; 2] }
    }
}
impl Hands {
    fn repair(&mut self) {
        self.at = self.at.clamp(1, 127);
        self.octave.iter_mut().for_each(|o| *o = (*o).clamp(-3, 3));
        self.gain_db.iter_mut().for_each(|g| *g = if g.is_finite() { g.clamp(-60.0, 12.0) } else { 0.0 });
    }
}

/// Un clavier déjà vu, pour le retrouver au prochain branchement.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Known {
    /// Sa carte d'identité MIDI s'il en donne une, sinon le nom de sa prise.
    pub key: String,
    /// Nom donné par le musicien.
    pub name: Option<String>,
    /// Première et dernière touches.
    pub span: Option<(u8, u8)>,
    /// Les notes de l'accompagnement (canaux 9 à 16) sont ignorées. `None` : selon le clavier.
    pub solo: Option<bool>,
    /// Pédale qui marche à l'envers.
    pub flip: bool,
}

/// Un instrument dans un son : son volume, sa partie du clavier, son octave.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Layer {
    pub slot: u32,
    pub gain_db: f32,
    pub low: u8,
    pub high: u8,
    pub shift: i32,
}
impl Default for Layer {
    fn default() -> Self {
        Self { slot: 0, gain_db: 0.0, low: 0, high: 127, shift: 0 }
    }
}

/// Un son de clavier prêt à jouer : un instrument, ou plusieurs ensemble.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Patch {
    pub id: u32,
    pub name: String,
    pub layers: Vec<Layer>,
    /// Numéro envoyé par la sortie MIDI quand on choisit ce son (0 à 127).
    pub program: Option<u8>,
}

/// Ce qu'un bouton du clavier MIDI peut faire.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Voice(u8),
    Song(u8),
    NextSong,
    PrevSong,
    Play,
    Tap,
    Click,
    Fade,
    Silence,
    TransposeUp,
    TransposeDown,
    OctaveUp,
    OctaveDown,
    Track(u8),
    Shot(u8),
    Record,
    VolMaster,
    VolKeys,
    Filter,
    Reverb,
    Echo,
    Cutoff,
    Resonance,
    KeysReverb,
    Dual,
    Split,
    Chords,
    Hold,
    Arp,
    /// Molette dont le milieu est la note juste.
    Pitch,
    /// Molette sans ressort : en bas la note juste, en haut l'amplitude entière.
    PitchUp,
}
impl Act {
    /// Se règle avec un curseur ou une molette, pas avec un bouton.
    pub fn analog(self) -> bool {
        matches!(self, Act::VolMaster | Act::VolKeys | Act::Filter | Act::Reverb | Act::Echo | Act::Cutoff | Act::Resonance | Act::KeysReverb | Act::Pitch | Act::PitchUp)
    }
    pub fn name(self) -> String {
        match self {
            Act::Voice(n) => format!("Son {}", n + 1),
            Act::Song(n) => format!("Louange {}", n + 1),
            Act::NextSong => "Louange suivante".into(),
            Act::PrevSong => "Louange d'avant".into(),
            Act::Play => "Lecture / arrêt".into(),
            Act::Tap => "Battre le tempo".into(),
            Act::Click => "Clic".into(),
            Act::Fade => "Fondu de sortie".into(),
            Act::Silence => "Tout couper".into(),
            Act::TransposeUp => "Transposer +1".into(),
            Act::TransposeDown => "Transposer −1".into(),
            Act::OctaveUp => "Octave +1".into(),
            Act::OctaveDown => "Octave −1".into(),
            Act::Track(n) => format!("Piste {}", n + 1),
            Act::Shot(n) => format!("Effet {}", n + 1),
            Act::Record => "Enregistrer".into(),
            Act::VolMaster => "Volume général".into(),
            Act::VolKeys => "Volume du clavier".into(),
            Act::Filter => "Filtre des boucles".into(),
            Act::Reverb => "Réverbération générale".into(),
            Act::Echo => "Écho des boucles".into(),
            Act::Cutoff => "Cutoff".into(),
            Act::Resonance => "Résonance".into(),
            Act::KeysReverb => "Réverb du clavier".into(),
            Act::Dual => "Dual".into(),
            Act::Split => "Split".into(),
            Act::Chords => "Accords assistés".into(),
            Act::Hold => "Tenir l'accord".into(),
            Act::Arp => "Arpège".into(),
            Act::Pitch => "Pitch (milieu = juste)".into(),
            Act::PitchUp => "Pitch (bas = juste)".into(),
        }
    }
    pub fn all() -> Vec<Act> {
        let mut v: Vec<Act> = (0..PATCHES as u8).map(Act::Voice).collect();
        v.extend([Act::NextSong, Act::PrevSong, Act::Play, Act::Tap, Act::Click, Act::Fade, Act::Silence]);
        v.extend([Act::TransposeDown, Act::TransposeUp, Act::OctaveDown, Act::OctaveUp, Act::Record]);
        v.extend([Act::Dual, Act::Split, Act::Chords, Act::Hold, Act::Arp, Act::Pitch, Act::PitchUp, Act::Cutoff, Act::Resonance, Act::KeysReverb]);
        v.extend([Act::VolKeys, Act::VolMaster, Act::Filter, Act::Reverb, Act::Echo]);
        v.extend((0..PRESETS as u8).map(Act::Song));
        v.extend((0..TRACKS as u8).map(Act::Track));
        v.extend((0..SHOTS as u8).map(Act::Shot));
        v
    }
}

/// Un bouton du clavier MIDI, reconnu à ce qu'il envoie.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Bind {
    pub port: String,
    /// 0x90 note, 0xB0 contrôleur, 0xC0 changement de son, 0xFA départ ou arrêt.
    pub kind: u8,
    pub chan: u8,
    pub num: u8,
    /// Banque annoncée juste avant un changement de son.
    pub bank: u16,
    pub act: Act,
}
impl Bind {
    pub fn same_button(&self, o: &Bind) -> bool {
        (&self.port, self.kind, self.chan, self.num, self.bank) == (&o.port, o.kind, o.chan, o.num, o.bank)
    }
    pub fn label(&self) -> String {
        match self.kind {
            0x90 => format!("touche {}{}", NOTES[self.num as usize % 12], self.num as i32 / 12 - 1),
            0xB0 => format!("contrôleur {}", self.num),
            0xC0 => format!("bouton de son {}", self.num as u32 + 1),
            _ => "départ / arrêt".into(),
        }
    }
}

/// Ce que font les boutons de sons du clavier qu'on n'a pas appris un par un.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Programs {
    #[default]
    Sons,
    Louanges,
    Rien,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Slot {
    pub id: u32,
    pub name: String,
    pub path: PathBuf,
    pub class_id: Option<String>,
    pub role: Role,
    pub insert: Insert,
}
impl Slot {
    /// Son fabriqué par Selah : son identifiant.
    pub fn built_in(&self) -> Option<&str> {
        self.path.to_str()?.strip_prefix("selah:")
    }
    /// Un son de luxe livré avec Selah, chargé seulement quand une louange s'en sert.
    pub fn luxe(&self) -> Option<&'static crate::luxe::Luxe> {
        self.path.to_str()?.strip_prefix("sons:")?;
        crate::luxe::find(&self.path, self.class_id.as_deref()?)
    }
    pub fn sf2(&self) -> bool {
        self.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("sf2"))
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ClickOut {
    /// Mélangé à la musique : tout le monde l’entend.
    #[default]
    Partout,
    /// Clic à gauche, musique en mono à droite : un câble Y suffit.
    Gauche,
    /// Clic sur les sorties 3-4 d'une carte son à 4 sorties.
    Sorties34,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Quantize {
    #[default]
    Mesure,
    Temps,
    Direct,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    pub device: Option<String>,
    pub buffer: u32,
    /// Ports MIDI refusés ; tout le reste est écouté.
    pub midi_off: Vec<String>,
    pub click_out: ClickOut,
    pub click_db: f32,
    pub click_sub: bool,
    pub count_in: bool,
    pub quantize: Quantize,
    /// Durée du croisement des nappes, en secondes.
    pub crossfade: f32,
    /// Durée du fondu de sortie, en secondes.
    pub fade_out: f32,
    pub master_db: f32,
    pub light: bool,
    pub zoom: f32,
    /// Lettres affichées : None = détection automatique.
    pub azerty: Option<bool>,
    /// Volume de tous les sons du clavier.
    pub keys_db: f32,
    /// Toucher : sous 1 plus facile à faire sonner, au-dessus plus dur.
    pub touch: f32,
    /// Demi-tons parcourus par la molette de pitch, de chaque côté.
    pub bend: u8,
    /// Accordage du clavier, en centièmes de demi-ton.
    pub tune: i8,
    /// Réverbération ajoutée au son du clavier, 0 à 1.
    pub keys_reverb: f32,
    /// Claviers déjà rencontrés.
    pub keyboards: Vec<Known>,
    /// Le panneau des louanges et des loops est ouvert sur l'écran Jouer.
    pub loops_open: bool,
    /// Taille des paroles à l'écran ; 0 : la plus grande qui montre tout.
    pub words_size: f32,
    pub binds: Vec<Bind>,
    pub programs: Programs,
    pub midi_out: Option<String>,
    /// Carte d'entrée choisie ; `None` : entrée coupée.
    pub input: Option<String>,
    pub input_channel: u16,
    pub input_heard: bool,
    pub input_db: f32,
    pub input_reverb: f32,
    pub input_voice: bool,
    /// Un fichier par famille de sons en plus du mélange.
    pub multitrack: bool,
    /// Dossier où se trouvent « Banques » et « Loops ».
    pub luxe: Option<PathBuf>,
    /// Les sons marqués d'une étoile.
    pub favorites: Vec<u32>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            device: None,
            buffer: 256,
            midi_off: vec![],
            click_out: ClickOut::Partout,
            click_db: -6.0,
            click_sub: false,
            count_in: false,
            quantize: Quantize::Mesure,
            crossfade: 3.0,
            fade_out: 5.0,
            master_db: 0.0,
            light: false,
            zoom: 1.0,
            azerty: None,
            keys_db: 0.0,
            touch: 1.0,
            bend: 2,
            tune: 0,
            keys_reverb: 0.0,
            keyboards: vec![],
            favorites: vec![],
            loops_open: false,
            words_size: 0.0,
            binds: vec![],
            programs: Programs::Sons,
            midi_out: None,
            input: None,
            input_channel: 0,
            input_heard: false,
            input_db: 0.0,
            input_reverb: 0.25,
            input_voice: true,
            multitrack: true,
            luxe: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Project {
    pub version: u32,
    pub next_id: u32,
    pub banks: Vec<Bank>,
    pub sounds: Vec<Sound>,
    pub rack: Vec<Slot>,
    /// Tous les sons de clavier.
    pub patches: Vec<Patch>,
    /// Les 8 sons communs, pour les louanges qui n'ont pas les leurs.
    pub voices: Vec<Option<u32>>,
    /// Dual et split, pour les louanges qui n'ont pas les leurs.
    pub hands: Hands,
    pub settings: Settings,
}

impl Project {
    pub fn sound(&self, id: u32) -> Option<&Sound> {
        self.sounds.iter().find(|s| s.id == id)
    }
    pub fn sound_mut(&mut self, id: u32) -> Option<&mut Sound> {
        self.sounds.iter_mut().find(|s| s.id == id)
    }
    pub fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }
    pub fn patch(&self, id: u32) -> Option<&Patch> {
        self.patches.iter().find(|p| p.id == id)
    }
    /// Les 8 sons d'une louange : les siens, ou les sons communs.
    pub fn voices_of<'a>(&'a self, p: &'a Preset) -> &'a [Option<u32>] {
        if p.voices.iter().any(|v| v.is_some()) { &p.voices } else { &self.voices }
    }
    fn built_in(&mut self) {
        // Une nouvelle version peut apporter de nouveaux sons : ils s'ajoutent, rien ne bouge.
        for (_, id, name) in crate::synth::Timbre::ALL {
            let path = PathBuf::from(format!("selah:{id}"));
            if self.rack.iter().any(|s| s.path == path) {
                continue;
            }
            let slot = self.new_id();
            self.rack.push(Slot { id: slot, name: name.into(), path, class_id: None, role: Role::Instrument, insert: Insert::Instruments });
            let id = self.new_id();
            self.patches.push(Patch { id, name: name.into(), layers: vec![Layer { slot, ..Default::default() }], program: None });
        }
    }
    fn mixed(&mut self, name: &str, layers: &[(&str, f32)]) {
        let layers = layers
            .iter()
            .filter_map(|(t, gain_db)| {
                let slot = self.rack.iter().find(|s| s.built_in() == Some(t))?.id;
                Some(Layer { slot, gain_db: *gain_db, ..Default::default() })
            })
            .collect();
        let id = self.new_id();
        self.patches.push(Patch { id, name: name.into(), layers, program: None });
    }
    pub fn repair(&mut self) {
        let max = self.sounds.iter().map(|s| s.id).chain(self.rack.iter().map(|r| r.id)).chain(self.patches.iter().map(|p| p.id)).max();
        self.next_id = self.next_id.max(max.unwrap_or(0));
        for s in &mut self.sounds {
            if let Some(r) = &mut s.rhythm {
                r.repair();
                (s.beats, s.start, s.end, s.length) = (r.beats(), 0.0, 0.0, r.beats() * 60.0 / r.bpm);
            }
        }
        self.built_in();
        self.voices.resize(PATCHES, None);
        if self.version < 2 {
            self.mixed("Piano et cordes", &[("piano", 0.0), ("cordes", -7.0)]);
            self.mixed("Piano et nappe", &[("piano", 0.0), ("nappe", -8.0)]);
            self.mixed("Fanfare et orgue", &[("fanfare", 0.0), ("orgue", -9.0)]);
            let first = ["Grand piano", "Piano électrique", "Orgue", "Fanfare", "Cordes", "Chœur", "Piano et cordes", "Rhodes lofi"];
            for (v, name) in self.voices.iter_mut().zip(first) {
                *v = self.patches.iter().find(|p| p.name == name).map(|p| p.id);
            }
        }
        self.version = self.version.max(2);
        let (rack, patches) = (&self.rack, &mut self.patches);
        for p in patches.iter_mut() {
            p.layers.retain(|l| rack.iter().any(|s| s.id == l.slot));
            for l in &mut p.layers {
                (l.low, l.high) = (l.low.min(127), l.high.min(127));
                l.shift = l.shift.clamp(-36, 36);
            }
        }
        let known = |v: &mut Option<u32>| {
            if v.is_some_and(|id| !self.patches.iter().any(|p| p.id == id)) {
                *v = None;
            }
        };
        self.voices.iter_mut().for_each(known);
        known(&mut self.hands.second);
        self.hands.repair();
        for p in self.banks.iter_mut().flat_map(|b| b.presets.iter_mut().flatten()) {
            p.voices.iter_mut().for_each(known);
            if let Some(h) = &mut p.hands {
                known(&mut h.second);
            }
            p.rack.retain(|u| self.rack.iter().any(|s| s.id == u.slot && s.role == Role::Effet));
        }
        if self.banks.is_empty() {
            self.banks.push(Bank { name: "Page 1".into(), ..Default::default() });
        }
        for b in &mut self.banks {
            b.presets.resize(PRESETS, None);
            for p in b.presets.iter_mut().flatten() {
                p.repair();
            }
        }
        self.settings.buffer = self.settings.buffer.clamp(64, 4096);
        self.settings.zoom = self.settings.zoom.clamp(0.6, 2.0);
        self.settings.touch = self.settings.touch.clamp(0.4, 2.0);
        self.settings.bend = self.settings.bend.clamp(1, 12);
        self.settings.tune = self.settings.tune.clamp(-50, 50);
        self.settings.keys_reverb = if self.settings.keys_reverb.is_finite() { self.settings.keys_reverb.clamp(0.0, 1.0) } else { 0.0 };
        for k in &mut self.settings.keyboards {
            k.span = k.span.filter(|(a, b)| a < b && *b < 128);
        }
    }
}

/// Dossier de travail : `Documents/Selah`, ou `SELAH_DIR` pour les essais.
#[derive(Clone)]
pub struct Store {
    pub root: PathBuf,
}

impl Store {
    pub fn open() -> std::io::Result<Self> {
        let root = std::env::var_os("SELAH_DIR").map(PathBuf::from).unwrap_or_else(default_root);
        Self::at(root)
    }
    pub fn at(root: PathBuf) -> std::io::Result<Self> {
        std::fs::create_dir_all(root.join("Sons"))?;
        std::fs::create_dir_all(root.join("Instruments"))?;
        std::fs::create_dir_all(root.join("Enregistrements"))?;
        Ok(Self { root })
    }
    pub fn sounds(&self) -> PathBuf {
        self.root.join("Sons")
    }
    pub fn takes(&self) -> PathBuf {
        self.root.join("Enregistrements")
    }
    pub fn slot_state(&self, id: u32) -> PathBuf {
        self.root.join("Instruments").join(format!("{id}.vstpreset"))
    }
    fn file(&self) -> PathBuf {
        self.root.join("projet.json")
    }
    /// Le projet, ou la copie de secours si le fichier est abîmé. `None` : premier lancement.
    pub fn load(&self) -> (Option<Project>, Option<String>) {
        let main = self.file();
        let backup = self.root.join("projet.bak.json");
        if !main.exists() && !backup.exists() {
            return (None, None);
        }
        match read(&main) {
            Ok(p) => (Some(p), None),
            Err(e) => {
                // On garde le fichier abîmé à côté plutôt que de l'écraser.
                let _ = std::fs::copy(&main, self.root.join("projet.abime.json"));
                match read(&backup) {
                    Ok(p) => (Some(p), Some(format!("Projet illisible ({e}). J'ai repris la copie de secours."))),
                    Err(_) => (None, Some(format!("Projet illisible ({e}). Il est gardé dans projet.abime.json."))),
                }
            }
        }
    }
    /// Garde à côté une copie du projet tel qu'il est, sans en écraser une plus ancienne.
    pub fn keep(&self, name: &str) -> std::io::Result<()> {
        let to = self.root.join(name);
        if self.file().exists() && !to.exists() {
            std::fs::copy(self.file(), to)?;
        }
        Ok(())
    }
    /// Écriture sans risque : fichier temporaire, puis remplacement.
    pub fn save(&self, p: &Project) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(p)?;
        let tmp = self.root.join("projet.tmp.json");
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
        }
        let main = self.file();
        if read(&main).is_ok() {
            let _ = std::fs::copy(&main, self.root.join("projet.bak.json"));
        }
        std::fs::rename(&tmp, &main)
    }
    /// Copie un fichier dans `Sons` sans écraser un autre du même nom.
    pub fn import(&self, from: &Path) -> std::io::Result<String> {
        let dir = self.sounds();
        let stem = from.file_stem().and_then(|s| s.to_str()).unwrap_or("son").to_string();
        let ext = from.extension().and_then(|s| s.to_str()).unwrap_or("wav").to_string();
        if from.parent().map(|p| p == dir).unwrap_or(false) {
            return Ok(format!("{stem}.{ext}"));
        }
        let mut name = format!("{stem}.{ext}");
        let mut n = 2;
        while dir.join(&name).exists() {
            name = format!("{stem} ({n}).{ext}");
            n += 1;
        }
        std::fs::copy(from, dir.join(&name))?;
        Ok(name)
    }
}

fn read(p: &Path) -> Result<Project, String> {
    let text = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
    let mut p: Project = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    p.repair();
    Ok(p)
}

fn default_root() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    // Windows range parfois Documents dans OneDrive.
    for d in ["Documents", "OneDrive/Documents"] {
        if home.join(d).is_dir() {
            return home.join(d).join("Selah");
        }
    }
    home.join("Selah")
}

pub fn db(v: f32) -> f32 {
    if v <= -59.0 { 0.0 } else { 10f32.powf(v / 20.0) }
}

/// Transposition la plus courte de `from` vers `to` : entre -5 et +6 demi-tons.
pub fn shift(from: u8, to: u8) -> i32 {
    let d = (to as i32 - from as i32).rem_euclid(12);
    if d > 6 { d - 12 } else { d }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn afficher_un_vst_ne_modifie_pas_le_preset() {
        let mut p = Preset::default();
        p.set_rack(p.rack_use(7));
        assert!(p == Preset::default());
        p.set_rack(RackUse { slot: 7, on: true, gain_db: -3.0 });
        assert!(p != Preset::default() && p.rack_use(7).on && p.rack_use(7).gain_db == -3.0);
        p.set_rack(RackUse { slot: 7, on: false, gain_db: 0.0 });
        assert!(p == Preset::default());
    }

    /// Un projet d'avant les 8 sons les reçoit, et une seconde lecture n'ajoute rien.
    #[test]
    fn un_ancien_projet_recoit_les_sons_integres() {
        let mut p = Project { version: 1, next_id: 3, ..Default::default() };
        p.rack.push(Slot { id: 9, name: "Kontakt".into(), path: "K.vst3".into(), ..Default::default() });
        p.repair();
        assert!(p.voices.iter().all(|v| v.is_some_and(|id| p.patch(id).is_some_and(|x| !x.layers.is_empty()))), "{:?}", p.voices);
        let mut ids: Vec<u32> = p.rack.iter().map(|s| s.id).chain(p.patches.iter().map(|x| x.id)).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
        let q = p.clone();
        p.repair();
        assert!(p == q);
        assert_eq!(p.voices_of(&Preset::default()), &p.voices[..]);
    }

    #[test]
    fn transpose_au_plus_court() {
        assert_eq!(shift(0, 2), 2);
        assert_eq!(shift(0, 11), -1);
        assert_eq!(shift(9, 2), 5);
        assert_eq!(shift(4, 4), 0);
        assert_eq!(shift(0, 6), 6);
    }

    #[test]
    fn projet_abime_reprend_la_copie() {
        let dir = std::env::temp_dir().join(format!("selah-test-{}", std::process::id()));
        let s = Store::at(dir.clone()).unwrap();
        assert!(s.load().0.is_none());
        let mut p = Project::default();
        p.repair();
        p.banks[0].name = "Dimanche".into();
        s.save(&p).unwrap();
        s.save(&p).unwrap();
        assert_eq!(s.load().0.unwrap(), p);
        std::fs::write(s.root.join("projet.json"), "{ cassé").unwrap();
        let (q, msg) = s.load();
        assert_eq!(q.unwrap().banks[0].name, "Dimanche");
        assert!(msg.is_some());
        let _ = std::fs::remove_dir_all(dir);
    }
}
