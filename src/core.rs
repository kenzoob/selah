//! Le cœur : relie le projet, le moteur, les calculs, les VST et le MIDI.
//!
//! L'écran modifie directement `live` et `project` ; `tick` compare avec ce que le moteur a déjà
//! reçu et n'envoie que la différence. Aucun bouton n'a donc à savoir parler au moteur.

use crate::clavier::{self, Board};
use crate::analysis::Tap;
use crate::audio_file::Clip;
use crate::audio_out::{self, Output, Recording, Source};
use crate::engine::*;
use crate::jobs::{Done, Found, Jobs, Key};
use crate::input::{Input, InputSet};
use crate::midi::{Event, Midi};
use crate::model::*;
use crate::rhythm::Rhythm;
use crate::recorder::{self, Recorder, Take};
use crate::synth::{Synth, Timbre};
use crate::{luxe, sf2, vst};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MEMORY: usize = 800 << 20;
/// Au-delà, une banque de sons reste où elle est au lieu d'être copiée.
const BIG_FONT: u64 = 400 << 20;
/// Un son de luxe dont plus aucune louange de la page ne se sert rend sa mémoire après ce temps.
const KEEP_FONT: Duration = Duration::from_secs(20);
const SETTLE: Duration = Duration::from_millis(250);

pub enum Listening {
    No,
    Record { source: Source, rec: Arc<Recording>, since: Instant },
    Compute,
}
/// Écoute en cours : la chanson dont on vérifie le tempo.
pub const CHECK: u32 = u32::MAX;
pub const LISTEN_SECONDS: f32 = 12.0;

pub struct Toast {
    pub text: String,
    pub bad: bool,
    pub until: Instant,
}

pub struct Core {
    pub store: Store,
    pub project: Project,
    saved: Project,
    check_at: Instant,
    /// Ce qui joue, modifiable à tout moment.
    pub live: Preset,
    sent: Preset,
    sent_settings: Option<Settings>,
    sent_rack: HashMap<u32, Insert>,
    pub bank: usize,
    /// Preset rappelé : (page, case).
    pub at: Option<(usize, usize)>,
    /// Vrai : ce qu'on touche est enregistré dans le preset.
    pub edit: bool,
    /// Le son de clavier choisi, 0 à 7. Il ne fait pas partie de la louange : en changer
    /// pendant qu'on joue ne la marque pas comme modifiée.
    pub voice: usize,
    /// Un son qu'on essaie depuis l'écran Sons, à la place de celui choisi.
    pub trying: Option<u32>,
    /// La partie que les chiffres changent en dual ou en split : 0 le son principal, 1 l'autre.
    pub part: usize,
    /// Cutoff (−1 à 1) et résonance (0 à 1) du clavier. Neutres à chaque ouverture.
    pub tone: (f32, f32),
    sent_tone: Option<(f32, f32, f32)>,
    /// Les claviers branchés, par prise.
    pub boards: HashMap<String, Board>,
    /// Dernière molette tournée qui ne règle rien.
    pub knob: Option<(Bind, u8, Instant)>,
    sent_uses: HashMap<u32, Use>,
    sent_keys: Option<Keys>,
    sent_program: Option<u32>,
    undo: Vec<(String, Project)>,

    engine: Arc<Mutex<Engine>>,
    cmds: rtrb::Producer<Cmd>,
    trash: rtrb::Consumer<Trash>,
    outbox: VecDeque<Cmd>,
    pub status: Arc<Status>,
    scene: u64,
    tracks: [Option<Key>; TRACKS],
    settled: (f64, u8),
    moved: Instant,

    pub out: Option<Output>,
    retry: Instant,
    ghost: Instant,
    pub devices: Vec<(String, String)>,
    pub midi: Midi,
    events: Receiver<Event>,
    /// Bouton du clavier qui vient d'être appris.
    pub learned: Option<Bind>,

    pub input: Option<audio_out::In>,
    pub inputs: Vec<(String, String, u16)>,
    pub input_error: Option<String>,
    input_retry: Instant,
    pub rec: Option<Recorder>,
    stopping: bool,
    pub takes: Vec<Take>,
    /// Prise en cours de conversion en MP3.
    pub converting: Option<PathBuf>,

    jobs: Jobs,
    raw: HashMap<u32, (Clip, u64)>,
    made: HashMap<Key, (Clip, u64)>,
    busy: HashSet<Key>,
    reading: HashSet<u32>,
    pub broken: HashMap<u32, String>,
    clock: u64,
    want_shot: Option<(usize, u32)>,
    want_preview: Option<u32>,
    pub previewing: Option<u32>,
    /// La version du rythme qu'on écoute : change à chaque retouche.
    heard: Option<Key>,
    pub importing: usize,
    drop_on: VecDeque<(PathBuf, usize)>,

    pub rack: Vec<vst::Loaded>,
    to_load: VecDeque<u32>,
    load_delay: u8,
    pub rack_errors: HashMap<u32, String>,
    /// Banques en cours de lecture.
    fetching: Vec<u32>,
    /// Sons de luxe de la louange en cours, puis de la page.
    needed: Vec<u32>,
    used_at: HashMap<u32, Instant>,
    lost_banks: bool,
    /// Banques de la nappe tenue déjà demandées.
    drones: [bool; luxe::PADS.len()],

    pub listening: Listening,
    pub found: Option<Found>,
    pub find_error: Option<String>,
    tap: Tap,
    pub t0: Instant,
    pub toast: Option<Toast>,
}

impl Core {
    pub fn new(store: Store, wake: eframe::egui::Context) -> Self {
        let (loaded, message) = store.load();
        let mut toast = message;
        let first = loaded.is_none() && toast.is_none();
        let project = loaded.unwrap_or_else(|| {
            let mut p = if first { crate::demo::project(&store).unwrap_or_default() } else { Project::default() };
            p.repair();
            p
        });
        let mut project = project;
        match crate::upgrade::run(&mut project, &store) {
            Ok(true) if !first => toast = toast.or(Some("Nouveaux pianos, nappes, marimba, talking drum… Clique sur un son pour en changer".into())),
            Ok(_) => {}
            Err(e) => toast = Some(format!("Les nouveaux sons n'ont pas pu être ajoutés : {e}")),
        }
        if let Some(d) = luxe::home(&store.root, project.settings.luxe.as_deref()) {
            project.settings.luxe = Some(d);
        }
        let (engine, link) = Engine::new();
        let (etx, events) = channel();
        let Link { cmds, trash, midi, status } = link;
        let mut c = Self {
            midi: Midi::new(midi, etx, wake.clone()),
            jobs: Jobs::new(wake),
            saved: Project::default(),
            check_at: Instant::now(),
            live: Preset::default(),
            sent: Preset::default(),
            sent_settings: None,
            sent_rack: HashMap::new(),
            bank: 0,
            at: None,
            edit: false,
            voice: 0,
            part: 0,
            tone: (0.0, 0.0),
            sent_tone: None,
            boards: HashMap::new(),
            knob: None,
            trying: None,
            sent_uses: HashMap::new(),
            sent_keys: None,
            sent_program: None,
            undo: vec![],
            engine: Arc::new(Mutex::new(engine)),
            cmds,
            trash,
            outbox: VecDeque::new(),
            status,
            scene: 0,
            tracks: [None; TRACKS],
            settled: (0.0, 0),
            moved: Instant::now(),
            out: None,
            retry: Instant::now(),
            ghost: Instant::now(),
            devices: vec![],
            events,
            learned: None,
            input: None,
            inputs: vec![],
            input_error: None,
            input_retry: Instant::now(),
            rec: None,
            stopping: false,
            takes: recorder::takes(&store.takes()),
            converting: None,
            raw: HashMap::new(),
            made: HashMap::new(),
            busy: HashSet::new(),
            reading: HashSet::new(),
            broken: HashMap::new(),
            clock: 0,
            want_shot: None,
            want_preview: None,
            heard: None,
            previewing: None,
            importing: 0,
            drop_on: VecDeque::new(),
            rack: vec![],
            to_load: project.rack.iter().filter(|s| s.luxe().is_none()).map(|s| s.id).collect(),
            load_delay: 3,
            rack_errors: HashMap::new(),
            fetching: vec![],
            needed: vec![],
            used_at: HashMap::new(),
            lost_banks: false,
            drones: Default::default(),
            listening: Listening::No,
            found: None,
            find_error: None,
            tap: Tap::default(),
            t0: Instant::now(),
            toast: None,
            project,
            store,
        };
        // Un plugin qui a fait tomber l'application au dernier lancement reste de côté.
        let flag = c.crash_flag();
        if let Some(id) = std::fs::read_to_string(&flag).ok().and_then(|t| t.trim().parse::<u32>().ok()) {
            c.to_load.retain(|x| *x != id);
            c.rack_errors.insert(id, "Il a fait planter le logiciel au dernier chargement. Laissé de côté.".into());
            let _ = std::fs::remove_file(&flag);
            toast = Some("Un instrument a planté la dernière fois : il est laissé de côté.".into());
        }
        c.live.pad.on = false;
        c.live.autostart = false;
        c.sent = c.live.clone();
        c.settled = (c.live.bpm, c.live.key);
        if let Some(t) = toast {
            c.warn(t);
        }
        c
    }

    fn crash_flag(&self) -> PathBuf {
        self.store.root.join("Instruments").join("chargement.txt")
    }

    // ---- Messages -------------------------------------------------------

    pub fn say(&mut self, t: impl Into<String>) {
        self.toast = Some(Toast { text: t.into(), bad: false, until: Instant::now() + Duration::from_secs(4) });
    }
    pub fn warn(&mut self, t: impl Into<String>) {
        self.toast = Some(Toast { text: t.into(), bad: true, until: Instant::now() + Duration::from_secs(8) });
    }

    fn send(&mut self, c: Cmd) {
        self.outbox.push_back(c);
        self.flush();
    }
    fn flush(&mut self) {
        while let Some(c) = self.outbox.pop_front() {
            if let Err(rtrb::PushError::Full(c)) = self.cmds.push(c) {
                self.outbox.push_front(c);
                return;
            }
        }
    }

    // ---- Jouer ----------------------------------------------------------

    pub fn playing(&self) -> bool {
        self.status.playing.load(Relaxed)
    }
    pub fn fading(&self) -> bool {
        self.status.fading.load(Relaxed)
    }
    /// Un preset attend la prochaine mesure.
    pub fn armed(&self) -> bool {
        self.status.pending.load(Relaxed) != 0
    }

    pub fn stored(&self) -> Option<&Preset> {
        let (b, n) = self.at?;
        self.project.banks.get(b)?.presets.get(n)?.as_ref()
    }
    pub fn modified(&self) -> bool {
        self.stored().is_some_and(|p| *p != self.live)
    }

    /// Le geste central : taper un chiffre.
    pub fn recall(&mut self, n: usize) {
        let Some(p) = self.project.banks[self.bank].presets[n].clone() else {
            self.say(format!("Le {} est vide", digit(n)));
            return;
        };
        let same = self.at == Some((self.bank, n)) && self.live == p && !self.armed();
        if same && !self.fading() && (self.playing() || !p.autostart) {
            return;
        }
        self.at = Some((self.bank, n));
        // Une louange qui a ses propres sons commence sur le premier ; sinon on garde la main.
        if p.voices.iter().any(|v| v.is_some()) {
            self.voice = p.voices.iter().position(|v| v.is_some()).unwrap_or(0);
        }
        self.trying = None;
        self.part = 0;
        self.live = p;
        self.launch();
    }

    pub fn revert(&mut self) {
        if let Some(p) = self.stored().cloned() {
            self.live = p;
        }
    }

    pub fn keep(&mut self) {
        if let Some((b, n)) = self.at {
            self.snapshot("Réglage gardé");
            self.project.banks[b].presets[n] = Some(self.live.clone());
        }
    }

    fn launch(&mut self) {
        let p = self.live.clone();
        self.sent = p.clone();
        self.settled = (p.bpm, p.key);
        self.scene += 1;
        let mut tracks: [SceneTrack; TRACKS] = Default::default();
        for i in 0..TRACKS {
            let t = &p.tracks[i];
            let key = self.want(&p, i, p.bpm, p.key, p.key);
            let data = key.and_then(|k| self.data(k));
            self.tracks[i] = if data.is_some() { key } else { None };
            tracks[i] = SceneTrack { gain: self.track_gain(t), on: t.on, data };
        }
        let rack = self.wiring(&p);
        self.sent_uses = rack.iter().map(|u| (u.slot, *u)).collect();
        let keys = self.keys(&p);
        self.sent_keys = Some(keys);
        let scene = Scene {
            id: self.scene,
            bpm: p.bpm,
            meter: p.meter,
            tracks,
            pad: pad_set(&p),
            filter: p.fx.filter,
            reverb: p.fx.reverb,
            echo: p.fx.echo,
            click: p.click,
            start: p.autostart,
            rack,
            keys,
        };
        let q = if self.playing() { self.project.settings.quantize } else { Quantize::Direct };
        self.send(Cmd::Scene(Box::new(scene), q));
    }

    // ---- Sons du clavier ------------------------------------------------

    /// Les 8 sons du moment : ceux de la louange, ou les sons communs.
    pub fn voices(&self) -> &[Option<u32>] {
        self.project.voices_of(&self.live)
    }
    /// La louange a ses propres sons.
    pub fn own_voices(&self) -> bool {
        self.live.voices.iter().any(|v| v.is_some())
    }
    /// Le son que joue le clavier.
    pub fn patch(&self) -> Option<&Patch> {
        let id = self.trying.or_else(|| self.voices().get(self.voice).copied().flatten())?;
        self.project.patch(id)
    }
    /// Dual et split du moment : ceux de la louange si elle a ses propres sons.
    pub fn hands(&self) -> Hands {
        self.hands_of(&self.live)
    }
    fn hands_of(&self, p: &Preset) -> Hands {
        if p.voices.iter().any(|v| v.is_some()) { p.hands.unwrap_or_default() } else { self.project.hands }
    }
    pub fn hands_mut(&mut self) -> &mut Hands {
        if self.own_voices() { self.live.hands.get_or_insert_default() } else { &mut self.project.hands }
    }
    /// Un son, deux ensemble, ou un par main. Sans deuxième son choisi, prend le voisin du premier :
    /// le bouton fait quelque chose tout de suite.
    pub fn set_mode(&mut self, mode: Mode) {
        if mode != Mode::Simple && self.hands().second.and_then(|id| self.project.patch(id)).is_none() {
            let main = self.patch().map(|p| p.id);
            let v = self.voices();
            let next = (1..=v.len()).filter_map(|d| v[(self.voice + d) % v.len()]).find(|id| Some(*id) != main && self.project.patch(*id).is_some());
            if next.is_none() {
                return self.say("Il faut au moins deux sons sur 1 à 8");
            }
            self.hands_mut().second = next;
        }
        self.hands_mut().mode = mode;
        self.part = 0;
        self.wire();
    }
    fn toggle_mode(&mut self, mode: Mode) {
        let now = self.hands().mode;
        self.set_mode(if now == mode { Mode::Simple } else { mode });
    }
    pub fn set_second(&mut self, patch: u32) {
        self.hands_mut().second = Some(patch);
        self.wire();
    }
    /// Le deuxième son, quand il joue.
    pub fn second(&self) -> Option<&Patch> {
        self.second_of(&self.live)
    }
    fn second_of(&self, p: &Preset) -> Option<&Patch> {
        let h = self.hands_of(p);
        h.second.filter(|_| h.mode != Mode::Simple).and_then(|id| self.project.patch(id))
    }
    /// Les deux parties se servent du même instrument : il ne peut pas jouer deux sons à la fois.
    pub fn clash(&self) -> bool {
        let slots = |p: &Patch| p.layers.iter().map(|l| l.slot).collect::<HashSet<_>>();
        match (self.patch(), self.second()) {
            (Some(a), Some(b)) => !slots(a).is_disjoint(&slots(b)),
            _ => false,
        }
    }

    /// Le geste central : taper 1 à 8.
    pub fn set_voice(&mut self, i: usize) {
        let Some(id) = self.voices().get(i).copied().flatten() else {
            return self.say(format!("Aucun son sur le {}", digit(i)));
        };
        if self.part == 1 && self.hands().mode != Mode::Simple {
            return self.set_second(id);
        }
        self.voice = i;
        self.trying = None;
        self.wire();
    }
    /// Range un son sur une touche, pour cette louange ou pour toutes.
    pub fn put_voice(&mut self, i: usize, patch: Option<u32>) {
        if self.own_voices() {
            self.live.voices[i] = patch;
        } else {
            self.project.voices[i] = patch;
        }
    }
    pub fn swap_voices(&mut self, a: usize, b: usize) {
        if self.own_voices() {
            self.live.voices.swap(a, b);
        } else {
            self.project.voices.swap(a, b);
        }
        if self.voice == a {
            self.voice = b;
        } else if self.voice == b {
            self.voice = a;
        }
    }
    /// Donne à la louange ses propres sons, en partant des sons communs, ou l'inverse.
    pub fn set_own_voices(&mut self, own: bool) {
        self.live.hands = own.then_some(self.project.hands);
        self.live.voices = if own { self.project.voices.clone() } else { vec![None; PATCHES] };
    }
    pub fn new_patch(&mut self, name: String, layers: Vec<Layer>) -> u32 {
        let id = self.project.new_id();
        self.project.patches.push(Patch { id, name, layers, program: None });
        id
    }
    pub fn remove_patch(&mut self, id: u32) {
        self.snapshot("son retiré");
        self.project.patches.retain(|p| p.id != id);
        self.forget_patches();
    }
    /// Vide les touches qui montraient un son disparu.
    fn forget_patches(&mut self) {
        let known: HashSet<u32> = self.project.patches.iter().map(|p| p.id).collect();
        let clean = |v: &mut Vec<Option<u32>>| v.iter_mut().filter(|v| v.is_some_and(|id| !known.contains(&id))).for_each(|v| *v = None);
        clean(&mut self.live.voices);
        clean(&mut self.project.voices);
        self.project.banks.iter_mut().flat_map(|b| b.presets.iter_mut().flatten()).for_each(|p| clean(&mut p.voices));
        let all = self.project.banks.iter_mut().flat_map(|b| b.presets.iter_mut().flatten()).chain([&mut self.live]);
        for h in all.filter_map(|p| p.hands.as_mut()).chain([&mut self.project.hands]) {
            if h.second.is_some_and(|id| !known.contains(&id)) {
                (h.second, h.mode) = (None, Mode::Simple);
            }
        }
        self.trying = self.trying.filter(|id| known.contains(id));
    }

    /// Qui joue, et comment : l'instrument suit le son choisi, l'effet suit la louange.
    fn wiring(&self, p: &Preset) -> Vec<Use> {
        let id = self.trying.or_else(|| self.project.voices_of(p).get(self.voice).copied().flatten());
        let patch = id.and_then(|id| self.project.patch(id));
        let keys = db(self.project.settings.keys_db);
        let (h, second) = (self.hands_of(p), self.second_of(p));
        let split = h.mode == Mode::Split && second.is_some();
        let find = |p: Option<&Patch>, slot: u32| p.and_then(|p| p.layers.iter().find(|l| l.slot == slot).cloned());
        // `part` : 0 la partie principale, 1 la deuxième. En split, chacune garde sa moitié du clavier.
        let play = |l: Layer, part: usize, alone: bool| {
            let (a, b) = match part {
                _ if !split || alone => (0, 127),
                0 => (h.at, 127),
                _ => (0, h.at - 1),
            };
            let (gain, octave) = if second.is_some() { (db(h.gain_db[part]), h.octave[part] as i32 * 12) } else { (1.0, 0) };
            let (low, high) = (l.low.max(a), l.high.min(b));
            Use {
                low,
                high,
                shift: l.shift + octave,
                // La main gauche plaque les accords, la droite garde sa mélodie.
                chord: !split || part == 1,
                ..Use::new(l.slot, low <= high, db(l.gain_db) * keys * gain)
            }
        };
        self.project
            .rack
            .iter()
            .map(|s| match s.role {
                Role::Effet => {
                    let u = p.rack_use(s.id);
                    Use::new(s.id, u.on, db(u.gain_db))
                }
                Role::Instrument => match (find(patch, s.id), find(second, s.id)) {
                    (Some(l), both) => play(l, 0, both.is_some()),
                    (None, Some(l)) => play(l, 1, false),
                    (None, None) => Use::new(s.id, false, 1.0),
                },
            })
            .collect()
    }
    fn keys(&self, p: &Preset) -> Keys {
        let (s, h) = (&self.project.settings, self.hands_of(p));
        Keys {
            shift: p.transpose as i32 + 12 * p.octave as i32,
            chord: p.chords.then_some(p.key),
            touch: s.touch,
            hold: p.hold,
            arp: p.arp,
            // En split, la droite garde sa mélodie.
            top: if h.mode == Mode::Split && self.second_of(p).is_some() { h.at - 1 } else { 127 },
            bend: s.bend as f32,
            tune: s.tune as f32,
        }
    }
    /// Envoie ce qui a changé dans les sons du clavier.
    fn wire(&mut self) {
        let keys = self.keys(&self.live);
        if self.sent_keys != Some(keys) {
            self.sent_keys = Some(keys);
            self.send(Cmd::Keys(keys));
        }
        for u in self.wiring(&self.live) {
            if self.sent_uses.get(&u.slot) != Some(&u) {
                self.sent_uses.insert(u.slot, u);
                self.send(Cmd::Use(u));
            }
        }
        let patch = self.patch().map(|p| (p.id, p.program));
        if self.sent_program != patch.map(|p| p.0) {
            self.sent_program = patch.map(|p| p.0);
            if let Some((_, Some(n))) = patch {
                self.midi.program(n);
            }
        }
    }

    // ---- Boutons du clavier MIDI ----------------------------------------

    /// `v` : 0 à 1 pour un curseur, sans importance pour un bouton.
    pub fn act(&mut self, a: Act, v: f32) {
        // Le milieu d'un curseur donne −12 dB : la course utile est en haut, comme sur une console.
        let volume = if v < 0.01 { -60.0 } else { (40.0 * v.log10()).max(-59.0) };
        match a {
            Act::Voice(n) => self.set_voice(n as usize % PATCHES),
            Act::Song(n) => self.recall(n as usize % PRESETS),
            Act::NextSong => self.step_song(1),
            Act::PrevSong => self.step_song(-1),
            Act::Play => self.play_stop(),
            Act::Tap => self.tap(),
            Act::Click => self.live.click = !self.live.click,
            Act::Fade => self.fade_out(),
            Act::Silence => self.silence(),
            Act::TransposeUp => self.transpose(1),
            Act::TransposeDown => self.transpose(-1),
            Act::OctaveUp => self.octave(1),
            Act::OctaveDown => self.octave(-1),
            Act::Track(n) => {
                let t = &mut self.live.tracks[n as usize % TRACKS];
                t.on = !t.on;
            }
            Act::Shot(n) => self.shot(n as usize % SHOTS),
            Act::Record => self.record_toggle(),
            Act::Dual => self.toggle_mode(Mode::Dual),
            Act::Split => self.toggle_mode(Mode::Split),
            Act::Chords => self.live.chords = !self.live.chords,
            Act::Hold => self.live.hold = !self.live.hold,
            Act::Arp => self.live.arp.on = !self.live.arp.on,
            // Déjà parti aux instruments, voir `midi`.
            Act::Pitch | Act::PitchUp => {}
            Act::Cutoff => self.tone.0 = if (v - 0.5).abs() < 0.012 { 0.0 } else { v * 2.0 - 1.0 },
            Act::Resonance => self.tone.1 = v,
            Act::KeysReverb => self.project.settings.keys_reverb = v,
            Act::VolMaster => self.project.settings.master_db = volume,
            Act::VolKeys => self.project.settings.keys_db = volume,
            // Le milieu du curseur laisse le son intact.
            Act::Filter => self.live.fx.filter = if (v - 0.5).abs() < 0.03 { 0.0 } else { v * 2.0 - 1.0 },
            Act::Reverb => self.live.fx.reverb = v,
            Act::Echo => self.live.fx.echo = v,
        }
    }
    pub fn transpose(&mut self, d: i8) {
        self.live.transpose = (self.live.transpose + d).clamp(-12, 12);
    }
    pub fn octave(&mut self, d: i8) {
        self.live.octave = (self.live.octave + d).clamp(-3, 3);
    }
    /// Louange suivante ou précédente, d'une page à l'autre, sans s'arrêter aux cases vides.
    fn step_song(&mut self, d: i32) {
        let order = self.order();
        if !order.is_empty() {
            let at = self.at.and_then(|x| order.iter().position(|y| *y == x)).map(|i| i as i32);
            // Hors de l'ordre du culte, « suivante » le commence.
            let i = at.map_or(if d > 0 { 0 } else { -1 }, |i| i + d);
            let Some((b, k)) = usize::try_from(i).ok().and_then(|i| order.get(i)).copied() else {
                return self.say(if d > 0 { "C'était la dernière louange" } else { "C'est la première louange" });
            };
            self.bank = b;
            return self.recall(k);
        }
        let n = (self.project.banks.len() * PRESETS) as i32;
        let mut i = match self.at {
            Some((b, k)) => (b * PRESETS + k) as i32,
            None => (self.bank * PRESETS) as i32 - d.max(0),
        };
        loop {
            i += d;
            if !(0..n).contains(&i) {
                return self.say(if d > 0 { "C'était la dernière louange" } else { "C'est la première louange" });
            }
            let (b, k) = (i as usize / PRESETS, i as usize % PRESETS);
            if self.project.banks[b].presets[k].is_some() {
                self.bank = b;
                return self.recall(k);
            }
        }
    }

    // ---- Ordre du culte et paroles --------------------------------------

    /// Les louanges du culte, dans l'ordre choisi. Le rang vit dans la louange :
    /// la déplacer, l'effacer ou annuler ne dérègle jamais la liste.
    pub fn order(&self) -> Vec<(usize, usize)> {
        let mut v: Vec<_> = self.project.banks.iter().enumerate()
            .flat_map(|(b, x)| x.presets.iter().enumerate().filter_map(move |(k, p)| Some((p.as_ref()?.turn, (b, k)))))
            .filter(|x| x.0 > 0)
            .collect();
        v.sort();
        v.into_iter().map(|x| x.1).collect()
    }
    pub fn set_order(&mut self, list: &[(usize, usize)]) {
        self.snapshot("ordre du culte");
        for (b, x) in self.project.banks.iter_mut().enumerate() {
            for (k, p) in x.presets.iter_mut().enumerate() {
                if let Some(p) = p {
                    p.turn = list.iter().position(|y| *y == (b, k)).map_or(0, |i| i as u16 + 1);
                }
            }
        }
        if let Some(t) = self.stored().map(|p| p.turn) {
            self.live.turn = t;
        }
    }
    /// Le nom de la louange qui vient après, si le culte a un ordre.
    pub fn next_song(&self) -> Option<&str> {
        let order = self.order();
        let i = order.iter().position(|x| Some(*x) == self.at)?;
        let (b, k) = *order.get(i + 1)?;
        Some(&self.project.banks[b].presets[k].as_ref()?.name)
    }
    /// Les paroles s'enregistrent tout de suite, sans toucher au reste de la louange.
    pub fn set_words(&mut self, words: String, shift: i8) {
        self.live.words = words.clone();
        self.live.words_shift = shift;
        if let Some((b, k)) = self.at
            && let Some(p) = &mut self.project.banks[b].presets[k]
        {
            (p.words, p.words_shift) = (words, shift);
        }
    }
    pub fn before_words(&mut self) {
        self.snapshot("paroles");
    }

    // ---- Claviers branchés ----------------------------------------------

    /// Le clavier sous les mains : le dernier joué.
    pub fn board(&self) -> Option<(String, &Board)> {
        let port = self.midi.main_port()?;
        let b = self.boards.get(&port)?;
        Some((port, b))
    }
    pub fn known(&self, port: &str) -> Option<&Known> {
        let key = self.boards.get(port)?.key(port);
        self.project.settings.keyboards.iter().find(|k| k.key == key)
    }
    /// Le nom à montrer : celui du musicien, sinon celui de l'appareil.
    pub fn board_name(&self, port: &str) -> String {
        let named = self.known(port).and_then(|k| k.name.clone());
        named.or_else(|| self.boards.get(port).map(|b| b.label())).unwrap_or_else(|| port.into())
    }
    /// L'accompagnement du clavier est ignoré.
    pub fn solo(&self, port: &str) -> bool {
        self.known(port).and_then(|k| k.solo).unwrap_or_else(|| self.boards.get(port).is_some_and(|b| b.arranger()))
    }
    /// Retient un réglage propre à ce clavier.
    pub fn remember(&mut self, port: &str, f: impl FnOnce(&mut Known)) {
        let Some(key) = self.boards.get(port).map(|b| b.key(port)) else { return };
        let all = &mut self.project.settings.keyboards;
        let i = all.iter().position(|k| k.key == key).unwrap_or_else(|| {
            all.push(Known { key, ..Default::default() });
            all.len() - 1
        });
        f(&mut all[i]);
        self.recognise(port);
    }
    /// Applique ce qu'on sait déjà de ce clavier.
    fn recognise(&mut self, port: &str) {
        let (span, flip) = self.known(port).map_or((None, false), |k| (k.span, k.flip));
        if let (Some(s), Some(b)) = (span, self.boards.get_mut(port)) {
            b.span = s;
        }
        self.midi.set_traits(port, self.solo(port), flip);
    }
    /// Suit les branchements.
    fn watch_boards(&mut self) {
        let midi = &self.midi;
        self.boards.retain(|p, _| midi.on(p));
        let new: Vec<String> = midi.ports.iter().filter(|p| midi.on(p) && !self.boards.contains_key(*p) && !clavier::virtual_port(p)).cloned().collect();
        for port in new {
            self.boards.insert(port.clone(), Board::from_port(&port));
            self.recognise(&port);
            self.say(format!("{} : branché", self.board_name(&port)));
        }
    }
    /// Donne un rôle à la dernière molette tournée.
    pub fn use_knob(&mut self, act: Act) {
        if let Some((b, _, _)) = self.knob.take() {
            self.hear(Event::Learned(Bind { act, ..b }));
        }
    }

    pub fn bind_of(&self, a: Act) -> Option<&Bind> {
        self.project.settings.binds.iter().find(|b| b.act == a)
    }
    pub fn unbind(&mut self, a: Act) {
        self.project.settings.binds.retain(|b| b.act != a);
    }
    fn hear(&mut self, e: Event) {
        match e {
            Event::Act(a, v) => self.act(a, v),
            Event::Learned(b) => {
                let binds = &mut self.project.settings.binds;
                // Un bouton ne fait qu'une chose, et une chose n'a qu'un bouton.
                binds.retain(|x| !x.same_button(&b) && x.act != b.act);
                binds.push(b.clone());
                self.say(format!("{} : {}", b.act.name(), b.label()));
                self.learned = Some(b);
            }
            Event::Identity(port, msg) => {
                if self.boards.get_mut(&port).is_some_and(|b| b.introduce(&msg)) {
                    self.recognise(&port);
                }
            }
            Event::Reach(port, key) => {
                if self.boards.get_mut(&port).is_some_and(|b| b.reach(key)) {
                    let span = self.boards[&port].span;
                    self.remember(&port, |k| k.span = Some(span));
                }
            }
            Event::Knob(b, v) => self.knob = Some((b, v, Instant::now())),
            Event::Program(_, n) => match self.project.settings.programs {
                Programs::Sons => {
                    // Un son peut porter le numéro du bouton ; sinon les 8 premiers se suivent.
                    let i = self.voices().iter().position(|v| v.and_then(|id| self.project.patch(id)).is_some_and(|p| p.program == Some(n)));
                    if let Some(i) = i.or((n < PATCHES as u8).then_some(n as usize)) {
                        self.set_voice(i);
                    }
                }
                Programs::Louanges => {
                    let n = n as usize;
                    if n / PRESETS < self.project.banks.len() {
                        self.bank = n / PRESETS;
                        self.recall(n % PRESETS);
                    }
                }
                Programs::Rien => {}
            },
        }
    }

    // ---- Enregistrer ----------------------------------------------------

    pub fn recording(&self) -> bool {
        self.rec.is_some() && !self.stopping
    }
    pub fn record_toggle(&mut self) {
        if self.stopping {
            return;
        }
        if self.rec.is_some() {
            self.stopping = true;
            return self.send(Cmd::Record(None));
        }
        let song = if self.at.is_some() { self.live.name.clone() } else { String::new() };
        match Recorder::start(&self.store.takes(), &song, self.project.settings.multitrack) {
            Ok((r, ring)) => {
                self.rec = Some(r);
                self.send(Cmd::Record(Some(Box::new(ring))));
            }
            Err(e) => self.warn(format!("Enregistrement impossible : {e}")),
        }
    }
    fn record_done(&mut self) {
        self.stopping = false;
        let Some(r) = self.rec.take() else { return };
        match r.finish() {
            Ok(_) => self.say("Enregistrement gardé"),
            Err(e) => self.warn(format!("Enregistrement incomplet : {e}")),
        }
        self.takes = recorder::takes(&self.store.takes());
    }
    pub fn export_mp3(&mut self, dir: &Path) {
        if self.converting.is_none() {
            self.converting = Some(dir.into());
            self.jobs.mp3(dir.into());
        }
    }
    /// Rend ce que le moteur a fini d'utiliser. Un enregistrement se ferme à ce moment-là.
    fn empty_trash(&mut self) {
        while let Ok(t) = self.trash.pop() {
            let end = matches!(t, Trash::Record(_));
            drop(t);
            if end {
                self.record_done();
            }
        }
        if self.rec.as_ref().is_some_and(|r| r.ended()) && !self.stopping {
            self.record_toggle();
        }
    }

    // ---- Entrée micro ou guitare ----------------------------------------

    fn input_set(&self) -> InputSet {
        let s = &self.project.settings;
        InputSet { heard: s.input_heard, gain: db(s.input_db), reverb: s.input_reverb, voice: s.input_voice }
    }
    fn close_input(&mut self) {
        if self.input.take().is_some() {
            self.send(Cmd::Input(None));
        }
        self.input_error = None;
        self.input_retry = Instant::now();
    }
    fn watch_input(&mut self) {
        if self.input.as_ref().is_some_and(|i| i.lost()) {
            self.close_input();
            self.warn("L'entrée a été débranchée");
        }
        if self.input.is_some() || Instant::now() < self.input_retry {
            return;
        }
        let s = &self.project.settings;
        let Some(wanted) = &s.input else { return };
        match audio_out::open_input(wanted, s.input_channel, s.buffer) {
            Ok((i, ring)) => {
                let input = Input::new(ring, i.rate, self.input_set());
                self.input = Some(i);
                self.input_error = None;
                self.send(Cmd::Input(Some(Box::new(input))));
            }
            Err(e) => {
                self.input_error = Some(e);
                self.input_retry = Instant::now() + Duration::from_secs(3);
            }
        }
    }

    pub fn play_stop(&mut self) {
        let c = if self.playing() { Cmd::Stop } else { Cmd::Play };
        self.send(c);
    }
    pub fn fade_out(&mut self) {
        self.send(Cmd::FadeOut);
    }
    pub fn silence(&mut self) {
        self.previewing = None;
        self.send(Cmd::Silence);
    }
    pub fn shot(&mut self, i: usize) {
        let Some(id) = self.live.shots[i] else { return };
        self.fire(i, id, true);
    }
    fn fire(&mut self, i: usize, id: u32, ask: bool) {
        let Some(s) = self.project.sound(id).cloned() else { return };
        if let Some(clip) = self.raw_clip(id) {
            let (a, b) = s.range(clip.len());
            self.send(Cmd::Shot(i, clip, a, b, db(s.gain_db)));
        } else if ask {
            self.want_shot = Some((i, id));
            self.read(id, 0);
        }
    }

    /// Écoute d'un son de la bibliothèque, hors preset.
    pub fn preview(&mut self, id: u32) {
        if self.previewing == Some(id) {
            return self.stop_preview();
        }
        let Some(s) = self.project.sound(id).cloned() else { return };
        self.previewing = Some(id);
        self.heard = None;
        if s.rhythm.is_some() {
            self.send(Cmd::PreviewStop);
            return;
        }
        if let Some(clip) = self.raw_clip(id) {
            let (a, b) = s.range(clip.len());
            self.send(Cmd::Preview(clip, a, b, s.kind != Kind::Effet));
        } else {
            self.want_preview = Some(id);
            self.read(id, 0);
        }
    }
    pub fn stop_preview(&mut self) {
        self.previewing = None;
        self.want_preview = None;
        self.heard = None;
        self.send(Cmd::PreviewStop);
    }

    pub fn tap(&mut self) {
        let now = self.t0.elapsed().as_secs_f64();
        if let Some(b) = self.tap.hit(now) {
            self.live.bpm = ((b * 2.0).round() / 2.0).clamp(40.0, 240.0);
        }
    }
    pub fn taps(&self) -> usize {
        self.tap.count()
    }

    pub fn nudge_key(&mut self, d: i32) {
        self.live.key = (self.live.key as i32 + d).rem_euclid(12) as u8;
    }
    pub fn nudge_bpm(&mut self, d: f64) {
        self.live.bpm = (self.live.bpm + d).clamp(40.0, 240.0);
    }

    // ---- Presets --------------------------------------------------------

    pub fn snapshot(&mut self, what: &str) {
        self.undo.push((what.into(), self.project.clone()));
        if self.undo.len() > 30 {
            self.undo.remove(0);
        }
    }
    pub fn can_undo(&self) -> Option<&str> {
        self.undo.last().map(|u| u.0.as_str())
    }
    pub fn undo(&mut self) {
        let Some((what, p)) = self.undo.pop() else { return };
        let settings = self.project.settings.clone();
        let next = self.project.next_id.max(p.next_id);
        let rack = std::mem::take(&mut self.project.rack);
        self.project = p;
        self.project.settings = settings;
        self.project.next_id = next;
        self.project.rack = rack;
        self.project.repair();
        self.bank = self.bank.min(self.project.banks.len() - 1);
        match self.stored().cloned() {
            Some(p) => self.live = p,
            None => self.at = None,
        }
        self.forget_patches();
        self.say(format!("Annulé : {what}"));
    }

    /// Crée un preset dans la case `n` et l'ouvre en modification.
    pub fn create(&mut self, n: usize, copy: bool) {
        self.snapshot("nouvelle louange");
        let mut p = if copy { self.live.clone() } else { Preset::default() };
        p.turn = 0;
        p.name = if copy && !p.name.is_empty() { format!("{} (copie)", p.name) } else { format!("Louange {}", n + 1) };
        self.project.banks[self.bank].presets[n] = Some(p);
        self.edit = true;
        self.recall(n);
    }
    pub fn clear(&mut self, n: usize) {
        self.snapshot("louange effacée");
        self.project.banks[self.bank].presets[n] = None;
        if self.at == Some((self.bank, n)) {
            self.at = None;
        }
    }
    pub fn swap(&mut self, a: usize, b: usize) {
        if a == b {
            return;
        }
        self.snapshot("louanges échangées");
        self.project.banks[self.bank].presets.swap(a, b);
        if let Some((k, n)) = self.at
            && k == self.bank
        {
            self.at = Some((k, if n == a { b } else if n == b { a } else { n }));
        }
    }
    pub fn turn_page(&mut self, d: i32) {
        let n = self.project.banks.len() as i32;
        self.bank = (self.bank as i32 + d).clamp(0, n - 1) as usize;
    }
    pub fn add_bank(&mut self) {
        self.snapshot("page ajoutée");
        let n = self.project.banks.len() + 1;
        self.project.banks.push(Bank { name: format!("Page {n}"), ..Default::default() });
        self.project.repair();
        self.bank = self.project.banks.len() - 1;
    }
    pub fn remove_bank(&mut self) {
        if self.project.banks.len() < 2 {
            return;
        }
        self.snapshot("page effacée");
        self.project.banks.remove(self.bank);
        self.at = match self.at {
            Some((b, _)) if b == self.bank => None,
            Some((b, n)) if b > self.bank => Some((b - 1, n)),
            x => x,
        };
        self.bank = self.bank.min(self.project.banks.len() - 1);
    }

    // ---- Sons -----------------------------------------------------------

    pub fn import(&mut self, files: Vec<PathBuf>, kind: Option<Kind>, track: Option<usize>) {
        for f in files {
            let known = f.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase());
            if !known.is_some_and(|e| crate::audio_file::EXTENSIONS.contains(&e.as_str())) {
                self.warn(format!("{} n'est pas un fichier son", vst::title(&f)));
                continue;
            }
            if let Some(t) = track {
                self.drop_on.push_back((f.clone(), t));
            }
            self.importing += 1;
            self.jobs.import(f, kind);
        }
    }

    pub fn uses(&self, id: u32) -> usize {
        self.project.banks.iter().flat_map(|b| b.presets.iter().flatten()).filter(|p| p.sounds().any(|s| s == id)).count()
    }

    /// Retire un son partout. Le fichier reste dans le dossier Sons.
    pub fn remove_sound(&mut self, id: u32) {
        if self.previewing == Some(id) {
            self.stop_preview();
        }
        self.snapshot("son retiré");
        self.project.sounds.retain(|s| s.id != id);
        let strip = |p: &mut Preset| {
            p.tracks.iter_mut().filter(|t| t.sound == Some(id)).for_each(|t| t.sound = None);
            p.shots.iter_mut().filter(|s| **s == Some(id)).for_each(|s| *s = None);
        };
        strip(&mut self.live);
        self.project.banks.iter_mut().flat_map(|b| b.presets.iter_mut().flatten()).for_each(strip);
        // Un son qui n'avait que cet instrument n'a plus rien à jouer.
        for p in &mut self.project.patches {
            p.layers.retain(|l| l.slot != id);
        }
        self.project.patches.retain(|p| !p.layers.is_empty());
        self.forget_patches();
    }

    fn read(&mut self, id: u32, prio: u32) {
        if self.reading.contains(&id) || self.broken.contains_key(&id) {
            return;
        }
        if let Some(s) = self.project.sound(id) {
            self.reading.insert(id);
            match s.rhythm.is_some() {
                true => self.jobs.beat_raw(prio, Key::new(s, s.bpm(), 0), s.clone(), self.kit()),
                false => self.jobs.decode(prio, id, self.store.sounds().join(&s.file)),
            }
        }
    }
    /// La banque où sont les tambours.
    fn kit(&self) -> Option<PathBuf> {
        luxe::bank("tambours", &self.store.root, self.project.settings.luxe.as_deref())
    }
    /// La version d'écoute d'un rythme écrit.
    fn beat_key(&self, id: u32) -> Option<Key> {
        let s = self.project.sound(id)?;
        Some(Key::new(s, s.rhythm.as_ref()?.bpm, 0))
    }
    /// Où en est l'écoute d'un son, de 0 à 1.
    pub fn preview_at(&self, id: u32) -> Option<f32> {
        let k = self.heard.filter(|k| k.sound == id && self.previewing == Some(id))?;
        Some((self.status.preview_at.load(Relaxed) as f32 / k.len.max(1) as f32).min(1.0))
    }
    /// Retouche un rythme ; tout ce qui le joue suit.
    pub fn set_rhythm(&mut self, id: u32, r: Rhythm) {
        if let Some(s) = self.project.sound_mut(id) {
            (s.beats, s.length) = (r.beats(), r.beats() * 60.0 / r.bpm);
            s.rhythm = Some(r);
            self.raw.remove(&id);
        }
    }
    pub fn new_rhythm(&mut self, name: &str, r: Rhythm) -> u32 {
        self.snapshot("nouveau rythme");
        let taken = |n: &str| self.project.sounds.iter().any(|s| s.name == n);
        let name = (1..).map(|i| if i == 1 { name.to_string() } else { format!("{name} {i}") }).find(|n| !taken(n)).unwrap();
        let id = self.project.new_id();
        self.project.sounds.push(Sound { id, name, ..Sound::default() });
        self.set_rhythm(id, r);
        id
    }

    /// Son brut s'il est en mémoire.
    pub fn raw_clip(&mut self, id: u32) -> Option<Clip> {
        self.clock += 1;
        let (c, t) = self.raw.get_mut(&id)?;
        *t = self.clock;
        Some(c.clone())
    }
    /// Pareil, en le demandant au besoin.
    pub fn need_raw(&mut self, id: u32) -> Option<Clip> {
        let r = self.raw_clip(id);
        if r.is_none() {
            self.read(id, 3);
        }
        r
    }

    fn track_gain(&self, t: &Track) -> f32 {
        let own = t.sound.and_then(|id| self.project.sound(id)).map(|s| s.gain_db).unwrap_or(0.0);
        db(t.gain_db) * db(own)
    }

    /// La version du son qu'il faut sur la piste `i`.
    fn want(&self, p: &Preset, i: usize, bpm: f64, key: u8, home: u8) -> Option<Key> {
        let s = self.project.sound(p.tracks[i].sound?)?;
        let semis = match (s.tonal, s.key) {
            (false, _) => 0,
            (true, Some(k)) => shift(k, key),
            (true, None) => shift(home, key),
        };
        Some(Key::new(s, bpm, semis))
    }

    fn data(&mut self, k: Key) -> Option<Data> {
        self.clock += 1;
        let beats = self.project.sound(k.sound)?.beats;
        let (clip, t) = self.made.get_mut(&k)?;
        *t = self.clock;
        let clip = clip.clone();
        Some(Data { sound: k.sound, semis: k.semis as i32, free: k.free, from: 0, len: clip.len(), clip, beats })
    }

    /// La piste a un son choisi mais pas encore prêt.
    pub fn track_waiting(&self, i: usize) -> bool {
        self.live.tracks[i].sound.is_some_and(|s| !self.broken.contains_key(&s)) && self.tracks[i].is_none()
    }
    /// Part des sons de la page déjà prêts, 0 à 1.
    pub fn ready(&self) -> f32 {
        let list = self.wishes();
        if list.is_empty() {
            return 1.0;
        }
        let ok = list.iter().filter(|(k, _)| self.made.contains_key(k) || self.broken.contains_key(&k.sound)).count();
        ok as f32 / list.len() as f32
    }

    /// Tout ce qui doit être prêt : ce qui joue d'abord, puis la page entière.
    fn wishes(&self) -> Vec<(Key, u32)> {
        let mut v: Vec<(Key, u32)> = self.previewing.and_then(|id| self.beat_key(id)).map(|k| (k, 1)).into_iter().collect();
        let home = self.stored().map(|p| p.key).unwrap_or(self.live.key);
        for i in 0..TRACKS {
            if let Some(k) = self.want(&self.live, i, self.settled.0, self.settled.1, home) {
                v.push((k, 1));
            }
        }
        for (n, p) in self.project.banks[self.bank].presets.iter().enumerate() {
            let Some(p) = p else { continue };
            for i in 0..TRACKS {
                if let Some(k) = self.want(p, i, p.bpm, p.key, p.key)
                    && !v.iter().any(|(x, _)| *x == k)
                {
                    v.push((k, 10 + n as u32));
                }
            }
        }
        v
    }

    fn prepare(&mut self) {
        let wishes = self.wishes();
        // Les demandes périmées (un tempo dépassé) laissent la place aux bonnes.
        let stale = self.busy.iter().any(|k| !wishes.iter().any(|(w, _)| w == k));
        let urgent = wishes.iter().any(|(k, p)| *p == 1 && !self.made.contains_key(k) && !self.busy.contains(k));
        if stale || (urgent && !self.busy.is_empty()) {
            for k in self.jobs.drop_renders() {
                self.busy.remove(&k);
            }
        }
        for (k, prio) in &wishes {
            if self.made.contains_key(k) || self.busy.contains(k) || self.broken.contains_key(&k.sound) {
                continue;
            }
            let Some(s) = self.project.sound(k.sound).cloned() else { continue };
            if s.rhythm.is_some() {
                self.busy.insert(*k);
                self.jobs.beat(*prio, *k, s, self.kit());
                continue;
            }
            match self.raw_clip(k.sound) {
                Some(raw) => {
                    self.busy.insert(*k);
                    self.jobs.render(*prio, *k, s, raw);
                }
                None => self.read(k.sound, *prio),
            }
        }
        let mut shots: Vec<u32> = self.live.shots.iter().flatten().copied().collect();
        for p in self.project.banks[self.bank].presets.iter().flatten() {
            shots.extend(p.shots.iter().flatten());
        }
        shots.sort();
        shots.dedup();
        for id in &shots {
            if !self.raw.contains_key(id) {
                self.read(*id, 8);
            }
        }
        // Ménage : le plus ancien d'abord, jamais ce qui sert à la page.
        let size = |c: &Clip| c.len() * 8;
        let mut total: usize = self.raw.values().map(|c| size(&c.0)).sum::<usize>() + self.made.values().map(|c| size(&c.0)).sum::<usize>();
        while total > MEMORY {
            let a = self.raw.iter().filter(|(id, _)| !shots.contains(id)).min_by_key(|(_, c)| c.1).map(|(id, c)| (*id, c.1));
            let b = self.made.iter().filter(|(k, _)| !wishes.iter().any(|(w, _)| w == *k)).min_by_key(|(_, c)| c.1).map(|(k, c)| (*k, c.1));
            let gone = match (a, b) {
                (Some((id, x)), Some((_, y))) if x < y => self.raw.remove(&id),
                (_, Some((k, _))) => self.made.remove(&k),
                (Some((id, _)), None) => self.raw.remove(&id),
                (None, None) => break,
            };
            total -= gone.map(|c| size(&c.0)).unwrap_or(0);
        }
    }

    // ---- Tempo d'une chanson --------------------------------------------

    pub fn find_in_file(&mut self, path: PathBuf) {
        self.find_error = None;
        self.listening = Listening::Compute;
        self.jobs.find_in_file(path);
    }
    pub fn listen(&mut self, source: Source) {
        self.find_error = None;
        let rec = Arc::new(Recording::default());
        self.jobs.listen(source, LISTEN_SECONDS, rec.clone());
        self.listening = Listening::Record { source, rec, since: Instant::now() };
    }
    pub fn stop_listening(&mut self) {
        if let Listening::Record { rec, .. } = &self.listening {
            rec.stop.store(true, Relaxed);
        }
    }
    /// Fait entendre la chanson avec des clics au tempo `bpm`.
    pub fn check_tempo(&mut self, bpm: f64) {
        if let Some(f) = &self.found {
            let first = f.tempo.as_ref().map(|t| t.first).unwrap_or(0.0);
            self.jobs.check(f.clip.clone(), bpm, first);
        }
    }

    // ---- VST ------------------------------------------------------------

    pub fn add_plugin(&mut self, name: String, path: PathBuf, class: String, role: Role) {
        if self.project.rack.len() >= RACK {
            return self.warn(format!("{RACK} instruments au maximum"));
        }
        let id = self.project.new_id();
        let insert = if role == Role::Instrument { Insert::Instruments } else { Insert::General };
        self.project.rack.push(Slot { id, name: name.clone(), path, class_id: Some(class), role, insert });
        if role == Role::Instrument {
            let p = self.new_patch(name, vec![Layer { slot: id, ..Default::default() }]);
            self.offer(p);
        } else {
            self.live.set_rack(RackUse { slot: id, on: true, gain_db: 0.0 });
        }
        self.to_load.push_back(id);
        self.load_delay = 2;
    }
    /// Pose un nouveau son sur la première touche libre et le fait entendre.
    fn offer(&mut self, patch: u32) {
        match self.voices().iter().position(|v| v.is_none()) {
            Some(i) => {
                self.put_voice(i, Some(patch));
                (self.voice, self.trying) = (i, None);
            }
            None => self.trying = Some(patch),
        }
    }
    /// Met une banque .sf2 à l'abri dans le dossier de Selah et rend son chemin définitif.
    pub fn keep_font(&mut self, from: &Path) -> PathBuf {
        let dir = self.store.root.join("Banques");
        let size = std::fs::metadata(from).map(|m| m.len()).unwrap_or(u64::MAX);
        let Some(name) = from.file_name() else { return from.into() };
        let to = dir.join(name);
        if from.parent() == Some(&dir) || size > BIG_FONT {
            return from.into();
        }
        if std::fs::metadata(&to).is_ok_and(|m| m.len() == size) {
            return to;
        }
        match std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(from, &to)) {
            Ok(_) => to,
            Err(_) => from.into(),
        }
    }
    /// Ajoute un son d'une banque .sf2 à la liste.
    pub fn add_tone(&mut self, path: PathBuf, tone: &sf2::Tone) {
        let class = Some(tone.id());
        if let Some(slot) = self.project.rack.iter().find(|s| s.path == path && s.class_id == class).map(|s| s.id) {
            // Déjà là : on le fait simplement entendre.
            let p = self.project.patches.iter().find(|p| p.layers.len() == 1 && p.layers[0].slot == slot).map(|p| p.id);
            self.trying = Some(p.unwrap_or_else(|| self.new_patch(tone.name.clone(), vec![Layer { slot, ..Default::default() }])));
            return;
        }
        if self.project.rack.len() >= RACK {
            return self.warn(format!("{RACK} instruments au maximum"));
        }
        let id = self.project.new_id();
        self.project.rack.push(Slot { id, name: tone.name.clone(), path, class_id: class, role: Role::Instrument, insert: Insert::Instruments });
        let p = self.new_patch(tone.name.clone(), vec![Layer { slot: id, ..Default::default() }]);
        self.offer(p);
        self.to_load.push_back(id);
        self.load_delay = 1;
    }
    pub fn retry_plugin(&mut self, id: u32) {
        self.rack_errors.remove(&id);
        if self.project.rack.iter().any(|s| s.id == id && s.luxe().is_some()) {
            if self.sent_rack.remove(&id).is_some() {
                self.send(Cmd::DropPlug(id));
            }
            return;
        }
        self.to_load.push_back(id);
        self.load_delay = 2;
    }
    pub fn remove_plugin(&mut self, id: u32) {
        if self.project.rack.iter().any(|s| s.id == id && (s.built_in().is_some() || s.luxe().is_some())) {
            return;
        }
        if let Some(i) = self.rack.iter().position(|p| p.id == id) {
            let mut p = self.rack.remove(i);
            p.close();
        }
        if self.sent_rack.remove(&id).is_some() {
            self.send(Cmd::DropPlug(id));
        }
        self.sent_uses.remove(&id);
        self.rack_errors.remove(&id);
        self.to_load.retain(|x| *x != id);
        self.project.rack.retain(|s| s.id != id);
        let strip = |p: &mut Preset| p.rack.retain(|u| u.slot != id);
        strip(&mut self.live);
        self.project.banks.iter_mut().flat_map(|b| b.presets.iter_mut().flatten()).for_each(strip);
    }
    /// Tous les instruments de ce son sont branchés, prêts à jouer.
    pub fn loaded(&self, patch: u32) -> bool {
        self.project.patch(patch).is_some_and(|p| p.layers.iter().all(|l| self.sent_rack.contains_key(&l.slot)))
    }
    /// Nom de l'instrument en cours de chargement.
    pub fn loading(&self) -> Option<&str> {
        let live = self.slots_of(&self.live);
        let id = self.fetching.iter().find(|x| self.project.rack.iter().any(|s| s.id == **x && s.luxe().is_none()) || live.contains(x));
        let id = id.or(self.to_load.front())?;
        self.project.rack.iter().find(|s| s.id == *id && s.built_in().is_none()).map(|s| s.name.as_str())
    }

    /// Branche un instrument prêt sur le moteur.
    fn plug(&mut self, id: u32, role: Role, insert: Insert, plug: Box<dyn Plug>) {
        let with = self.wiring(&self.live).into_iter().find(|u| u.slot == id).unwrap_or(Use::new(id, false, 1.0));
        self.sent_rack.insert(id, insert);
        self.sent_uses.insert(id, with);
        self.send(Cmd::AddPlug(Box::new(NewPlug { id, role, insert, with, plug })));
    }

    fn load_next(&mut self) {
        // Les sons du logiciel sont prêts tout de suite, sans attendre leur tour.
        let ours: Vec<(u32, Timbre)> = self
            .project
            .rack
            .iter()
            .filter(|s| self.to_load.contains(&s.id))
            .filter_map(|s| Some((s.id, Timbre::find(s.built_in()?)?)))
            .collect();
        for (id, t) in ours {
            self.to_load.retain(|x| *x != id);
            self.plug(id, Role::Instrument, Insert::Instruments, Box::new(Synth::new(t)));
        }
        if self.to_load.is_empty() {
            return;
        }
        // On laisse l'écran afficher « Chargement » avant de le bloquer.
        if self.load_delay > 0 {
            self.load_delay -= 1;
            return;
        }
        let Some(id) = self.to_load.pop_front() else { return };
        self.load_delay = 2;
        let Some(s) = self.project.rack.iter().find(|s| s.id == id).cloned() else { return };
        if s.sf2() {
            self.fetching.push(id);
            self.jobs.font(1, id, s.path, s.class_id);
            return;
        }
        let flag = self.crash_flag();
        let _ = std::fs::write(&flag, id.to_string());
        let r = vst::load(id, &s.path, s.class_id.as_deref(), s.role, &self.store.slot_state(id));
        let _ = std::fs::remove_file(&flag);
        match r {
            Ok((p, plug, note)) => {
                let insert = if p.role == s.role { s.insert } else { Insert::Instruments };
                if let Some(x) = self.project.rack.iter_mut().find(|x| x.id == id) {
                    (x.role, x.insert) = (p.role, insert);
                }
                let role = p.role;
                self.rack.push(p);
                self.plug(id, role, insert, plug);
                match note {
                    Some(n) => self.warn(n),
                    None => self.say(format!("{} est prêt", s.name)),
                }
            }
            Err(e) => {
                self.warn(format!("{} ne se charge pas", s.name));
                self.rack_errors.insert(id, e);
            }
        }
    }

    /// Les sons de luxe que les touches 1 à 8 d'une louange peuvent faire entendre.
    fn slots_of(&self, p: &Preset) -> Vec<u32> {
        let voices = self.project.voices_of(p);
        let first = self.trying.or(voices.get(self.voice).copied().flatten());
        let all = first.into_iter().chain(self.second_of(p).map(|p| p.id)).chain(voices.iter().flatten().copied());
        all.filter_map(|v| self.project.patch(v)).flat_map(|p| p.layers.iter().map(|l| l.slot)).collect()
    }
    /// Un son de luxe est prêt, ou se chargera dès qu'une louange le demandera.
    pub fn plugged(&self, id: u32) -> bool {
        self.sent_rack.contains_key(&id)
    }

    /// Charge les banques utiles à la page affichée, rend la mémoire des autres.
    fn serve_fonts(&mut self) {
        let mut want = self.slots_of(&self.live);
        let now = want.len();
        for p in self.project.banks[self.bank].presets.iter().flatten() {
            want.extend(self.slots_of(p));
        }
        if want != self.needed {
            self.needed = want;
        }
        let clock = Instant::now();
        for i in 0..self.needed.len() {
            let id = self.needed[i];
            let Some(s) = self.project.rack.iter().find(|s| s.id == id) else { continue };
            let Some(l) = s.luxe() else { continue };
            self.used_at.insert(id, clock);
            if self.sent_rack.contains_key(&id) || self.fetching.contains(&id) || self.rack_errors.contains_key(&id) {
                continue;
            }
            match luxe::bank(l.file, &self.store.root, self.project.settings.luxe.as_deref()) {
                Some(path) => {
                    self.fetching.push(id);
                    self.jobs.font(if i < now { 0 } else { 3 }, id, path, Some(l.class()));
                }
                None => {
                    self.spare(id, l);
                    if !std::mem::replace(&mut self.lost_banks, true) {
                        self.warn("Dossier « Banques » introuvable : sons de secours");
                    }
                }
            }
        }
        let page = self.project.banks[self.bank].presets.iter().flatten();
        let pads = page.map(|p| &p.pad).filter(|p| p.on).chain([&self.live.pad]);
        let pads: Vec<usize> = pads.filter_map(|p| (p.timbre as usize).checked_sub(3)).collect();
        for n in pads {
            if self.drones.get(n) == Some(&false) {
                self.drones[n] = true;
                if let Some(path) = luxe::bank(luxe::PADS[n], &self.store.root, self.project.settings.luxe.as_deref()) {
                    self.jobs.drone(n, path);
                }
            }
        }
        let idle = |t: &Instant| clock.duration_since(*t) > KEEP_FONT;
        let old: Vec<u32> = self.used_at.iter().filter(|(_, t)| idle(t)).map(|(id, _)| *id).collect();
        for id in old {
            self.used_at.remove(&id);
            if self.sent_rack.remove(&id).is_some() {
                self.sent_uses.remove(&id);
                self.send(Cmd::DropPlug(id));
            }
        }
    }
    /// Le son calculé le plus proche : une touche ne reste jamais muette.
    fn spare(&mut self, id: u32, l: &luxe::Luxe) {
        if let Some(t) = Timbre::find(l.spare) {
            self.plug(id, Role::Instrument, Insert::Instruments, Box::new(Synth::new(t)));
        }
    }

    // ---- Battement ------------------------------------------------------

    /// À appeler à chaque image, et au moins toutes les 100 ms.
    pub fn tick(&mut self) {
        self.empty_trash();
        while let Ok(e) = self.events.try_recv() {
            self.hear(e);
        }
        while let Ok(d) = self.jobs.done.try_recv() {
            self.finish(d);
        }
        self.sync();
        self.prepare();
        self.feed();
        self.flush();
        self.watch_output();
        self.watch_input();
        let off = std::mem::take(&mut self.project.settings.midi_off);
        self.midi.refresh(&off, self.project.settings.midi_out.as_deref());
        self.project.settings.midi_off = off;
        self.watch_boards();
        self.load_next();
        self.serve_fonts();
        for p in &mut self.rack {
            p.service(&self.store.slot_state(p.id));
        }
        if let Some(k) = self.previewing.and_then(|id| self.beat_key(id)) {
            if self.broken.contains_key(&k.sound) {
                self.stop_preview();
            } else if self.heard != Some(k)
                && let Some((clip, _)) = self.made.get(&k)
            {
                let clip = clip.clone();
                let n = clip.len();
                let fresh = self.heard.replace(k).is_none_or(|h| h.sound != k.sound);
                self.send(if fresh { Cmd::Preview(clip, 0, n, true) } else { Cmd::PreviewSwap(clip) });
            }
        }
        if self.previewing.is_some() && self.want_preview.is_none() && !self.status.preview.load(Relaxed) && self.outbox.is_empty() {
            self.check_preview();
        }
        if self.toast.as_ref().is_some_and(|t| Instant::now() > t.until) {
            self.toast = None;
        }
        if self.check_at.elapsed() > Duration::from_millis(700) {
            self.check_at = Instant::now();
            self.save();
        }
    }

    fn check_preview(&mut self) {
        // Un effet joué une fois se termine tout seul.
        if let Some(s) = self.previewing.and_then(|id| self.project.sound(id))
            && s.kind == Kind::Effet
        {
            self.previewing = None;
        }
    }

    pub fn save(&mut self) {
        if self.project == self.saved {
            return;
        }
        match self.store.save(&self.project) {
            Ok(()) => self.saved = self.project.clone(),
            Err(e) => self.warn(format!("Enregistrement impossible : {e}")),
        }
    }

    pub fn close(&mut self) {
        self.save();
        for p in &mut self.rack {
            p.close();
            p.save(&self.store.slot_state(p.id));
        }
        self.out = None;
        self.close_input();
        if self.recording() {
            self.record_toggle();
        }
        // Les plugins se ferment ici, sur le fil principal, avant l'application.
        let ids: Vec<u32> = self.rack.iter().map(|p| p.id).collect();
        for id in ids {
            self.send(Cmd::DropPlug(id));
        }
        let mut buf = vec![0f32; 4096];
        self.engine.lock().unwrap_or_else(|e| e.into_inner()).fill(&mut buf, 2, SR);
        self.empty_trash();
        self.rack.clear();
    }

    fn finish(&mut self, d: Done) {
        self.clock += 1;
        match d {
            Done::Drone(n, Ok(d)) => self.send(Cmd::Drone(n, d)),
            Done::Drone(n, Err(e)) => self.warn(format!("{} : {e}", TIMBRES[n + 3])),
            Done::Font(id, r) => {
                self.fetching.retain(|x| *x != id);
                let Some(s) = self.project.rack.iter().find(|s| s.id == id).cloned() else { return };
                match r {
                    Ok(f) => self.plug(id, s.role, s.insert, Box::new(f)),
                    Err(e) => {
                        self.warn(format!("{} ne se charge pas", s.name));
                        self.rack_errors.insert(id, e);
                        if let Some(l) = s.luxe() {
                            self.spare(id, l);
                        }
                    }
                }
            }
            Done::Decoded(id, Ok(clip)) => {
                self.reading.remove(&id);
                if let Some(s) = self.project.sound_mut(id) {
                    s.length = clip.len() as f64 / SRF;
                }
                self.raw.insert(id, (clip, self.clock));
                if let Some((i, w)) = self.want_shot
                    && w == id
                {
                    self.want_shot = None;
                    self.fire(i, id, false);
                }
                if self.want_preview == Some(id) {
                    self.want_preview = None;
                    self.previewing = None;
                    self.preview(id);
                }
            }
            Done::Decoded(id, Err(e)) => {
                self.reading.remove(&id);
                self.busy.retain(|k| k.sound != id);
                let name = self.project.sound(id).map(|s| s.name.clone()).unwrap_or_default();
                self.warn(format!("{name} : {e}"));
                self.broken.insert(id, e);
                if self.want_preview == Some(id) {
                    self.want_preview = None;
                    self.previewing = None;
                }
            }
            Done::Rendered(k, clip) => {
                self.busy.remove(&k);
                self.made.insert(k, (clip, self.clock));
            }
            Done::Imported(Ok(i)) => {
                self.importing = self.importing.saturating_sub(1);
                match self.store.import(&i.from) {
                    Ok(file) => {
                        let id = self.project.new_id();
                        let length = i.clip.len() as f64 / SRF;
                        self.project.sounds.push(Sound {
                            id,
                            name: i.name.clone(),
                            file,
                            kind: i.kind,
                            beats: i.beats,
                            tonal: i.tonal,
                            key: i.key,
                            length,
                            ..Default::default()
                        });
                        self.raw.insert(id, (i.clip, self.clock));
                        if let Some(p) = self.drop_on.iter().position(|(f, _)| *f == i.from) {
                            let (_, t) = self.drop_on.remove(p).unwrap();
                            self.live.tracks[t] = Track { sound: Some(id), ..Default::default() };
                        }
                        self.say(format!("{} est dans la bibliothèque", i.name));
                    }
                    Err(e) => self.warn(format!("Copie impossible : {e}")),
                }
            }
            Done::Imported(Err(e)) => {
                self.importing = self.importing.saturating_sub(1);
                self.warn(e);
            }
            Done::Found(r) => {
                self.listening = Listening::No;
                match r {
                    Ok(f) => self.found = Some(f),
                    Err(e) => self.find_error = Some(e),
                }
            }
            Done::Mp3(r) => {
                self.converting = None;
                self.takes = recorder::takes(&self.store.takes());
                match r {
                    Ok(()) => self.say("Le MP3 est prêt"),
                    Err(e) => self.warn(format!("MP3 impossible : {e}")),
                }
            }
            Done::Check(clip) => {
                self.previewing = Some(CHECK);
                let n = clip.len();
                self.send(Cmd::Preview(clip, 0, n, false));
            }
        }
    }

    /// Envoie au moteur ce qui a changé depuis la dernière image.
    fn sync(&mut self) {
        let (p, o) = (self.live.clone(), self.sent.clone());
        if p != o {
            if p.bpm != o.bpm {
                self.send(Cmd::Tempo(p.bpm));
            }
            if p.meter != o.meter {
                self.send(Cmd::Meter(p.meter));
            }
            if pad_set(&p) != pad_set(&o) {
                self.send(Cmd::Pad(pad_set(&p)));
            }
            if p.fx != o.fx {
                self.send(Cmd::Fx(p.fx.filter, p.fx.reverb, p.fx.echo));
            }
            if p.click != o.click {
                self.send(Cmd::Click(p.click));
            }
            if p.bpm != o.bpm || p.key != o.key {
                self.moved = Instant::now();
            }
            for i in 0..TRACKS {
                let (a, b) = (&p.tracks[i], &o.tracks[i]);
                if a.sound != b.sound && a.sound.is_none() {
                    self.send(Cmd::Clear(i));
                    self.tracks[i] = None;
                }
                if a != b {
                    let g = self.track_gain(a);
                    self.send(Cmd::Track(i, a.on, g));
                }
            }
            self.sent = p.clone();
        }
        if self.edit
            && let Some((b, n)) = self.at
            && self.stored() != Some(&p)
        {
            self.project.banks[b].presets[n] = Some(p);
        }
        if self.moved.elapsed() > SETTLE {
            self.settled = (self.live.bpm, self.live.key);
        }

        self.wire();
        let tone = (self.tone.0, self.tone.1, self.project.settings.keys_reverb);
        if self.sent_tone != Some(tone) {
            self.sent_tone = Some(tone);
            self.send(Cmd::Tone(tone.0, tone.1, tone.2));
        }
        let s = &self.project.settings;
        if self.sent_settings.as_ref() != Some(s) {
            let (s, old) = (s.clone(), self.sent_settings.take());
            self.send(Cmd::Master(db(s.master_db)));
            self.send(Cmd::Config {
                click_out: s.click_out,
                click_gain: db(s.click_db),
                click_sub: s.click_sub,
                count_in: s.count_in,
                crossfade: s.crossfade,
                fade_out: s.fade_out,
            });
            self.midi.set_binds(&s.binds);
            self.send(Cmd::InputSet(self.input_set()));
            if let Some(o) = old {
                if o.device != s.device || o.buffer != s.buffer {
                    self.reopen();
                }
                if o.input != s.input || o.input_channel != s.input_channel || o.buffer != s.buffer {
                    self.close_input();
                }
            }
            self.sent_settings = Some(s);
        }
        for i in 0..self.project.rack.len() {
            let (id, ins) = (self.project.rack[i].id, self.project.rack[i].insert);
            if self.sent_rack.get(&id).is_some_and(|x| *x != ins) {
                self.sent_rack.insert(id, ins);
                self.send(Cmd::Insert(id, ins));
            }
        }
    }

    /// Change le volume propre d'un son pendant qu'il joue.
    pub fn regain(&mut self, id: u32) {
        for i in 0..TRACKS {
            let t = self.live.tracks[i].clone();
            if t.sound == Some(id) {
                let g = self.track_gain(&t);
                self.send(Cmd::Track(i, t.on, g));
            }
        }
    }

    /// Donne aux pistes la bonne version de leur son dès qu'elle est prête.
    fn feed(&mut self) {
        let home = self.stored().map(|p| p.key).unwrap_or(self.live.key);
        for i in 0..TRACKS {
            let live = &self.live;
            let k = self.want(live, i, self.settled.0, self.settled.1, home);
            if k == self.tracks[i] {
                continue;
            }
            let Some(d) = k.and_then(|k| self.data(k)) else { continue };
            self.tracks[i] = k;
            self.send(Cmd::Data(self.scene, i, d));
        }
    }

    pub fn reopen(&mut self) {
        self.out = None;
        self.retry = Instant::now();
    }

    fn watch_output(&mut self) {
        if self.out.as_ref().is_some_and(|o| o.lost()) {
            self.out = None;
            self.retry = Instant::now() + Duration::from_millis(300);
            self.warn("La carte son a changé, je la reprends");
        }
        if self.out.is_some() {
            return;
        }
        if Instant::now() >= self.retry {
            let s = &self.project.settings;
            match audio_out::open(&self.engine, s.device.as_deref(), s.buffer) {
                Ok(o) => {
                    self.out = Some(o);
                    self.devices = audio_out::outputs();
                    self.inputs = audio_out::inputs();
                    return;
                }
                Err(_) => self.retry = Instant::now() + Duration::from_secs(2),
            }
            self.ghost = Instant::now();
        }
        // Sans carte son, le moteur avance quand même : l'écran reste juste.
        let n = (self.ghost.elapsed().as_secs_f64() * SRF) as usize;
        self.ghost = Instant::now();
        let mut buf = vec![0f32; n.min(SR as usize / 4) * 2];
        if let Ok(mut e) = self.engine.lock() {
            e.fill(&mut buf, 2, SR);
        }
    }
}

fn pad_set(p: &Preset) -> PadSet {
    PadSet { on: p.pad.on, key: p.key, timbre: p.pad.timbre, gain: db(p.pad.gain_db) }
}

/// La touche d'une case : 1 à 9, puis 0.
pub fn digit(n: usize) -> char {
    char::from(b'0' + ((n + 1) % 10) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(c: &mut Core, sec: f32, ok: impl Fn(&Core) -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed().as_secs_f32() < sec {
            c.tick();
            if ok(c) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    /// « Suivante » suit l'ordre du culte, d'une page à l'autre, et s'arrête au bout.
    #[test]
    fn suit_l_ordre_du_culte() {
        let dir = std::env::temp_dir().join(format!("selah-ordre-{}", std::process::id()));
        let mut c = Core::new(Store::at(dir).unwrap(), Default::default());
        let all: Vec<_> = (0..c.project.banks.len()).flat_map(|b| (0..PRESETS).map(move |k| (b, k)))
            .filter(|&(b, k)| c.project.banks[b].presets[k].is_some()).collect();
        let list = [*all.last().unwrap(), all[0], all[2]];
        c.set_order(&list);
        assert_eq!(c.order(), list);
        for want in list {
            c.step_song(1);
            assert_eq!(c.at, Some(want));
        }
        assert_eq!(c.next_song(), None);
        c.step_song(1);
        assert_eq!(c.at, Some(list[2]), "au bout, on ne bouge plus");
        c.step_song(-1);
        assert_eq!(c.at, Some(list[1]));
        // Les paroles restent dans leur louange, et l'ordre s'annule.
        c.set_words("[Sol]Un mot".into(), 2);
        c.step_song(1);
        assert_eq!(c.live.words, "");
        c.step_song(-1);
        assert_eq!((c.live.words.as_str(), c.live.words_shift), ("[Sol]Un mot", 2));
        c.set_order(&[]);
        assert!(c.order().is_empty());
        c.undo();
        assert_eq!(c.order(), list);
        assert_eq!(c.live.words, "[Sol]Un mot");
    }

    /// Un projet à deux sons sur deux instruments, et un troisième qui partage le premier.
    fn duo(name: &str) -> Core {
        let dir = std::env::temp_dir().join(format!("selah-{name}-{}", std::process::id()));
        let mut c = Core::new(Store::at(dir).unwrap(), Default::default());
        let kind = c.project.rack.iter().find(|s| s.role == Role::Instrument).expect("un instrument").clone();
        c.project.rack = [900, 901].map(|id| Slot { id, ..kind.clone() }).to_vec();
        let layer = |slot| Layer { slot, ..Default::default() };
        c.project.patches = [(1, 900), (2, 901), (3, 900)].map(|(id, s)| Patch { id, name: id.to_string(), layers: vec![layer(s)], program: None }).to_vec();
        c.project.voices = vec![None; PATCHES];
        (c.project.voices[0], c.project.voices[1], c.project.voices[2]) = (Some(1), Some(2), Some(3));
        c.live = Preset::default();
        (c.voice, c.trying) = (0, None);
        c.project.hands = Hands::default();
        c
    }
    fn uses(c: &Core) -> [Use; 2] {
        c.wiring(&c.live).try_into().unwrap()
    }

    #[test]
    fn dual_et_split() {
        let mut c = duo("mains");
        assert_eq!(uses(&c).map(|u| u.on), [true, false]);
        // Le bouton prend le son voisin : il se passe quelque chose tout de suite.
        c.act(Act::Dual, 1.0);
        assert_eq!(c.second().map(|p| p.id), Some(2));
        assert!(uses(&c).iter().all(|u| u.on && (u.low, u.high) == (0, 127) && u.chord));
        c.act(Act::Split, 1.0);
        let [r, l] = uses(&c);
        assert_eq!(((r.low, r.high, r.chord), (l.low, l.high, l.chord)), ((55, 127, false), (0, 54, true)));
        // Chaque main a son octave et son volume.
        (c.hands_mut().octave[1], c.hands_mut().gain_db[1]) = (-1, -6.0);
        let [r2, l2] = uses(&c);
        assert_eq!((r2, l2.shift), (r, l.shift - 12));
        assert!((l2.gain / l.gain - 0.501).abs() < 0.01);
        // Changer le son de la main droite ne touche pas à la gauche.
        c.set_voice(2);
        assert_eq!((c.patch().unwrap().id, c.second().unwrap().id), (3, 2));
        // La partie touchée à l'écran reçoit le chiffre suivant.
        c.part = 1;
        c.set_voice(0);
        assert_eq!((c.voice, c.second().unwrap().id), (2, 1));
        // Même instrument des deux côtés : il couvre tout, et l'écran le dit.
        assert!(c.clash());
        assert_eq!((uses(&c)[0].low, uses(&c)[0].high, uses(&c)[1].on), (0, 127, false));
        c.act(Act::Split, 1.0);
        assert_eq!((c.hands().mode, uses(&c).map(|u| u.on)), (Mode::Simple, [true, false]));
        assert_eq!(uses(&c)[0].shift, 0);
    }

    #[test]
    fn le_deuxieme_son_suit_la_louange_et_disparait_proprement() {
        let mut c = duo("louange");
        c.set_mode(Mode::Split);
        c.set_own_voices(true);
        c.hands_mut().at = 60;
        assert_eq!((c.hands().at, c.project.hands.at), (60, 55));
        assert!(c.slots_of(&c.live).contains(&901));
        c.set_own_voices(false);
        assert_eq!(c.hands().at, 55);
        c.remove_patch(2);
        assert_eq!((c.hands().mode, c.hands().second), (Mode::Simple, None));
        assert_eq!(uses(&c).map(|u| u.on), [true, false]);
        // Un seul son : le bouton explique au lieu de ne rien faire.
        c.project.voices = vec![None; PATCHES];
        c.project.voices[0] = Some(1);
        c.set_mode(Mode::Dual);
        assert!(c.hands().mode == Mode::Simple && c.toast.is_some());
    }

    #[test]
    fn un_clavier_est_reconnu_et_retenu() {
        let mut c = duo("clavier");
        let port = "Digital Keyboard".to_string();
        c.boards.insert(port.clone(), Board::from_port(&port));
        assert_eq!((c.board_name(&port).as_str(), c.solo(&port)), ("Clavier Yamaha", true));
        c.hear(Event::Identity(port.clone(), vec![0xF0, 0x7E, 0x7F, 6, 2, 0x43, 0, 0x44, 0x4B, 0x1C, 1, 0, 0, 0x7F, 0xF7]));
        c.hear(Event::Reach(port.clone(), 21));
        c.remember(&port, |k| k.name = Some("Mon DGX".into()));
        // Rebranché ailleurs, sous un autre nom de prise : il se retrouve par sa carte d'identité.
        let other = "2- Portable Grand".to_string();
        c.boards.insert(other.clone(), Board::from_port(&other));
        c.hear(Event::Identity(other.clone(), vec![0xF0, 0x7E, 0x7F, 6, 2, 0x43, 0, 0x44, 0x4B, 0x1C, 9, 0, 0, 0x7F, 0xF7]));
        assert_eq!((c.board_name(&other).as_str(), c.boards[&other].width()), ("Mon DGX", 88));
        // Une molette inconnue reçoit un rôle, et le garde.
        let b = Bind { port, kind: 0xB0, chan: 0, num: 20, bank: 0, act: Act::Play };
        c.hear(Event::Knob(b, 40));
        c.use_knob(Act::Cutoff);
        assert_eq!(c.bind_of(Act::Cutoff).map(|b| b.num), Some(20));
        c.act(Act::Cutoff, 0.504);
        assert_eq!(c.tone.0, 0.0);
    }

    /// Le parcours complet, sur la vraie carte son : premier lancement, chiffre, changement, retour.
    #[test]
    #[ignore]
    fn en_vrai() {
        let dir = std::env::temp_dir().join(format!("selah-vrai-{}", std::process::id()));
        let t = Instant::now();
        let mut c = Core::new(Store::at(dir.clone()).unwrap(), Default::default());
        println!("premier lancement : {:?}", t.elapsed());
        c.project.settings.master_db = -30.0;
        let t = Instant::now();
        assert!(wait(&mut c, 40.0, |c| c.ready() == 1.0));
        println!("page prête : {:?}", t.elapsed());
        let o = c.out.as_ref().expect("carte son");
        println!("sortie : {} {} Hz, {} voies, tampon {:?} = {:?} ms", o.name, o.rate, o.channels, o.buffer, o.latency_ms());
        println!("sorties : {:?}", c.devices);
        println!("midi : {:?}", c.midi.ports);

        c.recall(1);
        assert!(wait(&mut c, 1.0, |c| c.playing()));
        assert!(wait(&mut c, 2.0, |c| c.status.track(0) > 0.0001), "piste 1 muette");
        c.recall(2);
        wait(&mut c, 0.3, |_| false);
        println!("en attente : {} ; tempo {}", c.armed(), c.status.bpm());
        assert!(wait(&mut c, 5.0, |c| !c.armed() && c.status.bpm() == 118.0));
        // Tempo et tonalité bougent à chaud, puis le preset revient à l'identique.
        c.live.bpm = 124.0;
        c.nudge_key(2);
        assert!(wait(&mut c, 5.0, |c| (0..3).all(|i| c.tracks[i] == c.want(&c.live, i, 124.0, c.live.key, 9))), "pas de mise au tempo");
        assert!(c.modified());
        c.revert();
        assert!(!c.modified());
        c.shot(3);
        assert!(wait(&mut c, 1.0, |c| c.status.shots.load(Relaxed) & 8 != 0), "effet muet");
        // Modifier : enregistré tout seul.
        c.edit = true;
        c.live.name = "Louange du matin".into();
        assert!(wait(&mut c, 2.0, |c| c.saved.banks[0].presets[2].as_ref().unwrap().name == "Louange du matin"));
        wait(&mut c, 3.0, |_| false);
        println!("charge {:.1} %, coupures {}", c.status.load() * 100.0, c.status.xruns.load(Relaxed));
        c.play_stop();
        assert!(wait(&mut c, 1.0, |c| !c.playing()));
        c.close();
        let c2 = Core::new(Store::at(dir.clone()).unwrap(), Default::default());
        assert_eq!(c2.project.banks[0].presets[2].as_ref().unwrap().name, "Louange du matin");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Les 8 sons joués l'un après l'autre pendant une louange, enregistrés en pistes, puis relus.
    #[test]
    #[ignore]
    fn huit_sons_enregistres() {
        let dir = std::env::temp_dir().join(format!("selah-sons-{}", std::process::id()));
        let mut c = Core::new(Store::at(dir.clone()).unwrap(), Default::default());
        c.project.settings.master_db = -30.0;
        assert!(wait(&mut c, 40.0, |c| c.ready() == 1.0));
        c.recall(4);
        c.record_toggle();
        wait(&mut c, 0.5, |_| false);
        for i in 0..8 {
            c.set_voice(i);
            wait(&mut c, 0.05, |_| false);
            for k in [48, 60, 64, 67] {
                c.midi.send([0x90, k, 110]);
            }
            wait(&mut c, 0.6, |_| false);
            for k in [48, 60, 64, 67] {
                c.midi.send([0x80, k, 0]);
            }
            wait(&mut c, 0.35, |_| false);
        }
        c.record_toggle();
        assert!(wait(&mut c, 5.0, |c| !c.recording() && c.takes.len() == 1));
        println!("coupures {}, prise {:.1} s", c.status.xruns.load(Relaxed), c.takes[0].seconds);
        let take = c.takes[0].dir.clone();
        let mut sum: Vec<f32> = vec![];
        for f in std::fs::read_dir(&take).unwrap().flatten() {
            let mut r = hound::WavReader::open(f.path()).unwrap();
            let sp = r.spec();
            let v: Vec<f32> = match sp.sample_format {
                hound::SampleFormat::Float => r.samples::<f32>().map(|x| x.unwrap()).collect(),
                _ => r.samples::<i32>().map(|x| x.unwrap() as f32 / (1i64 << (sp.bits_per_sample - 1)) as f32).collect(),
            };
            let w = sp.sample_rate as usize * sp.channels as usize;
            let level: Vec<String> = v.chunks(w).map(|c| format!("{:.3}", c.iter().fold(0f32, |a, x| a.max(x.abs())))).collect();
            println!("{:?} {level:?}", f.file_name());
            if f.file_name().to_string_lossy().contains("lange") {
                assert!(v.iter().fold(0f32, |a, x| a.max(x.abs())) > 0.3, "mélange trop bas");
            } else {
                sum.resize(sum.len().max(v.len()), 0.0);
                sum.iter_mut().zip(&v).for_each(|(a, b)| *a += b);
            }
            if f.file_name().to_string_lossy().contains("Instruments") {
                for i in 0..8 {
                    let a = ((0.6 + i as f32) * w as f32) as usize / 2 * 2;
                    let p = v[a..(a + w / 2).min(v.len())].iter().fold(0f32, |a, x| a.max(x.abs()));
                    assert!(p > 0.003, "son {} muet : {p}", i + 1);
                }
            }
        }
        let mut lim = crate::fx::Limiter::new();
        let mut cut: Vec<f32> = sum
            .chunks_exact(256)
            .map(|b| {
                let mut b: Vec<[f32; 2]> = b.chunks_exact(2).map(|f| [f[0], f[1]]).collect();
                lim.run(&mut b);
                -20.0 * lim.least.log10()
            })
            .collect();
        cut.sort_by(f32::total_cmp);
        println!("limiteur : médiane {:.1} dB, 95 % {:.1} dB, pire {:.1} dB", cut[cut.len() / 2], cut[cut.len() * 95 / 100], cut[cut.len() - 1]);
        c.export_mp3(&take);
        assert!(wait(&mut c, 20.0, |c| c.takes[0].mp3), "pas de MP3");
        c.close();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Mémoire réservée par l'application, en Mo, même quand Windows l'a mise de côté.
    fn memory() -> u32 {
        let ask = format!("[int]((Get-Process -Id {}).PrivateMemorySize64/1MB)", std::process::id());
        let o = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &ask]).output().unwrap();
        String::from_utf8_lossy(&o.stdout).trim().parse().unwrap()
    }

    /// Les deux pages avec les vraies banques : délais, mémoire, chaque touche sonne, chaque
    /// nappe sonne, les banques inutiles repartent. SELAH_LIVRAISON=dossier
    #[test]
    #[ignore]
    fn tout_le_kit() {
        let dir = std::env::temp_dir().join(format!("selah-kit-{}", std::process::id()));
        let t = Instant::now();
        let mut c = Core::new(Store::at(dir.clone()).unwrap(), Default::default());
        println!("premier lancement {:?}", t.elapsed());
        assert_eq!(c.project.banks.len(), 2);
        c.project.settings.master_db = -30.0;
        let mine = |c: &Core| c.slots_of(&c.live).iter().all(|s| c.plugged(*s));
        let page = |c: &Core| c.ready() == 1.0 && c.needed.iter().all(|s| c.plugged(*s));
        let t = Instant::now();
        assert!(wait(&mut c, 30.0, mine));
        println!("touches 1 à 8 prêtes {:?}", t.elapsed());
        assert!(wait(&mut c, 40.0, page));
        println!("page 1 prête {:?}, {} Mo", t.elapsed(), memory());
        c.bank = 1;
        c.tick();
        let t = Instant::now();
        assert!(wait(&mut c, 40.0, page));
        println!("page 2 prête {:?}, {} Mo", t.elapsed(), memory());
        let mut low = vec![];
        for n in 0..9 {
            let q = c.project.banks[1].presets[n].as_mut().unwrap();
            q.autostart = false;
            let q = q.clone();
            c.recall(n);
            c.live.tracks.iter_mut().for_each(|t| t.on = false);
            if q.pad.on {
                wait(&mut c, 1.5, |_| false);
                let p = c.status.peak(0);
                println!("{} : nappe {} {p:.4}", q.name, TIMBRES[q.pad.timbre as usize]);
                assert!(p > 0.0005, "nappe muette");
                c.live.pad.on = false;
                c.project.settings.crossfade = 0.1;
            }
            wait(&mut c, 0.6, |_| false);
            // Les huit sons communs aux louanges lentes ne se jouent qu'une fois.
            if [1, 2, 3, 5, 7, 8].contains(&n) {
                continue;
            }
            let mut line = vec![];
            for v in 0..8 {
                c.set_voice(v);
                wait(&mut c, 0.1, |_| false);
                [48, 60, 64, 67].iter().for_each(|k| c.midi.send([0x90, *k, 100]));
                let mut top = 0f32;
                for _ in 0..9 {
                    wait(&mut c, 0.04, |_| false);
                    top = top.max(c.status.peak(0));
                }
                [48, 60, 64, 67].iter().for_each(|k| c.midi.send([0x80, *k, 0]));
                wait(&mut c, 0.3, |_| false);
                let name = c.project.patch(c.voices()[v].unwrap()).unwrap().name.clone();
                line.push(format!("{name} {top:.4}"));
                if top < 0.003 {
                    low.push(name);
                }
            }
            println!("  {}", line.join(", "));
        }
        println!("charge {:.1} %, coupures {}", c.status.load() * 100.0, c.status.xruns.load(Relaxed));
        c.bank = 0;
        c.recall(0);
        wait(&mut c, 23.0, |_| false);
        println!("retour page 1, 23 s après : {} Mo, {} sons chargés", memory(), c.sent_rack.len());
        c.close();
        let _ = std::fs::remove_dir_all(dir);
        assert!(low.is_empty(), "muets : {low:?}");
    }
}
