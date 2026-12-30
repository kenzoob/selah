//! Le moteur audio. Tourne dans le fil temps réel : ni verrou, ni allocation, ni fichier.
//! L'interface lui parle par une file de commandes et lit son état dans `Status`.

use crate::audio_file::{Clip, Frame};
use crate::fx::{Echo, Filter, Limiter, Reverb, Smooth, Tone};
use crate::input::{Input, InputSet};
use crate::model::{Arp, ClickOut, Insert, Meter, Quantize, Role, SHOTS, SRF, TRACKS, Way};
use crate::pad::{Drone, Pad};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};

pub const BLOCK: usize = 128;
const VOICES: usize = 3;
const SHOT_VOICES: usize = 16;
pub const RACK: usize = 256;
/// Pistes d'un enregistrement : tout, boucles, fonds, instruments, effets, voix.
pub const STEMS: usize = 6;
pub type Stems = [Frame; STEMS];
const NONE: u8 = 255;

/// Un son prêt à tourner en rond.
#[derive(Clone)]
pub struct Data {
    pub sound: u32,
    pub semis: i32,
    /// Vrai pour un fond : il tourne à son rythme, sans suivre le tempo.
    pub free: bool,
    pub clip: Clip,
    pub from: usize,
    pub len: usize,
    pub beats: f64,
}

#[derive(Clone, Default)]
pub struct SceneTrack {
    pub data: Option<Data>,
    pub gain: f32,
    pub on: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct PadSet {
    pub on: bool,
    pub key: u8,
    pub timbre: u8,
    pub gain: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Use {
    pub slot: u32,
    pub on: bool,
    pub gain: f32,
    /// Partie du clavier qui le joue, touches comprises.
    pub low: u8,
    pub high: u8,
    /// Décalage propre à cet instrument, en demi-tons.
    pub shift: i32,
    /// Prend les accords assistés quand ils sont allumés.
    pub chord: bool,
}
impl Use {
    pub fn new(slot: u32, on: bool, gain: f32) -> Self {
        Self { slot, on, gain, low: 0, high: 127, shift: 0, chord: true }
    }
}

/// Ce qui arrive aux touches avant les instruments.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Keys {
    /// Transposition et octave ensemble, en demi-tons.
    pub shift: i32,
    /// Tonalité des accords à un doigt.
    pub chord: Option<u8>,
    /// Toucher : 1 normal, moins = plus léger, plus = plus dur.
    pub touch: f32,
    /// L'accord reste quand on lève les mains, jusqu'au suivant.
    pub hold: bool,
    pub arp: Arp,
    /// Dernière touche que l'accord tenu et l'arpège concernent.
    pub top: u8,
    /// Amplitude de la molette de pitch, en demi-tons.
    pub bend: f32,
    /// Accordage, en centièmes de demi-ton.
    pub tune: f32,
}
impl Keys {
    /// Touches prises en charge par l'accord tenu ou l'arpège.
    fn helped(&self) -> u128 {
        if self.hold || self.arp.on { u128::MAX >> (127 - self.top.min(127)) } else { 0 }
    }
    fn vel(&self, v: u8) -> u8 {
        if self.touch == 1.0 { v } else { ((v as f32 / 127.0).powf(self.touch) * 127.0).round().clamp(1.0, 127.0) as u8 }
    }
}
impl Default for Keys {
    fn default() -> Self {
        Self { shift: 0, chord: None, touch: 1.0, hold: false, arp: Arp::default(), top: 127, bend: 2.0, tune: 0.0 }
    }
}

/// Notes entendues pour une touche : elle seule, ou l'accord de la gamme bâti dessus.
pub fn notes_for(key: u8, shift: i32, chord: Option<u8>) -> [u8; 3] {
    let n = key as i32 + shift;
    let ok = |n: i32| if (0..128).contains(&n) { n as u8 } else { NONE };
    let Some(k) = chord else { return [ok(n), NONE, NONE] };
    match (n - k as i32).rem_euclid(12) {
        0 | 5 | 7 => [ok(n), ok(n + 4), ok(n + 7)],
        2 | 4 | 9 => [ok(n), ok(n + 3), ok(n + 7)],
        11 => [ok(n), ok(n + 3), ok(n + 6)],
        _ => [ok(n), NONE, NONE],
    }
}

/// Tout ce qui change quand on tape un chiffre, préparé à l'avance.
pub struct Scene {
    pub id: u64,
    pub bpm: f64,
    pub meter: Meter,
    pub tracks: [SceneTrack; TRACKS],
    pub pad: PadSet,
    pub filter: f32,
    pub reverb: f32,
    pub echo: f32,
    pub click: bool,
    pub start: bool,
    pub rack: Vec<Use>,
    pub keys: Keys,
}

/// Force d'une note jouée avec la pédale douce.
pub fn hush(vel: u8, soft: bool) -> u8 {
    if soft { (vel as f32 * 0.68).round().max(1.0) as u8 } else { vel }
}

/// Un instrument ou un effet VST vu par le moteur.
pub trait Plug: Send {
    fn midi(&mut self, msg: [u8; 3]);
    fn transport(&mut self, bpm: f64, quarters: f64, sig: (i32, i32), playing: bool);
    /// Amplitude de la molette de pitch en demi-tons, et accordage en centièmes.
    fn tune(&mut self, _range: f32, _cents: f32) {}
    /// Traite `buf` sur place. Faux si le plugin n'était pas disponible : `buf` est intact.
    fn process(&mut self, buf: &mut [Frame]) -> bool;
}

pub struct NewPlug {
    pub id: u32,
    pub role: Role,
    pub insert: Insert,
    pub with: Use,
    pub plug: Box<dyn Plug>,
}

pub enum Cmd {
    Scene(Box<Scene>, Quantize),
    /// Son prêt (décodé ou recalculé au bon tempo) pour une scène donnée.
    Data(u64, usize, Data),
    /// Vide une piste.
    Clear(usize),
    Track(usize, bool, f32),
    Tempo(f64),
    Meter(Meter),
    Pad(PadSet),
    Fx(f32, f32, f32),
    /// Cutoff (−1 à 1), résonance et réverbération (0 à 1) du clavier.
    Tone(f32, f32, f32),
    Click(bool),
    Play,
    Stop,
    FadeOut,
    Silence,
    Shot(usize, Clip, usize, usize, f32),
    Preview(Clip, usize, usize, bool),
    /// Le même son retouché : on continue là où on en était.
    PreviewSwap(Clip),
    PreviewStop,
    Master(f32),
    Config { click_out: ClickOut, click_gain: f32, click_sub: bool, count_in: bool, crossfade: f32, fade_out: f32 },
    AddPlug(Box<NewPlug>),
    /// Banque pour un timbre de la nappe tenue.
    Drone(usize, Drone),
    DropPlug(u32),
    Insert(u32, Insert),
    Use(Use),
    Keys(Keys),
    /// Branche ou retire l'entrée de la carte son.
    Input(Option<Box<Input>>),
    InputSet(InputSet),
    /// Où déposer les pistes pendant un enregistrement.
    Record(Option<Box<rtrb::Producer<Stems>>>),
}

/// Ce que le fil audio rend pour qu'on le libère ailleurs.
#[allow(dead_code)]
pub enum Trash {
    Scene(Box<Scene>),
    Data(Data),
    Clip(Clip),
    Plug(Box<dyn Plug>),
    Shell(Box<NewPlug>),
    Input(Box<Input>),
    Record(Box<rtrb::Producer<Stems>>),
    Drone(Drone),
}

#[derive(Default)]
pub struct Status {
    beat: AtomicU64,
    bpm: AtomicU64,
    pub playing: AtomicBool,
    pub fading: AtomicBool,
    pub scene: AtomicU64,
    pub pending: AtomicU64,
    pub shots: AtomicU32,
    pub preview: AtomicBool,
    pub preview_at: AtomicUsize,
    pub notes: AtomicU32,
    /// Compteur de messages MIDI reçus, pour le témoin.
    pub midi: AtomicU32,
    /// Touches enfoncées en ce moment, telles que le musicien les joue.
    keys: [AtomicU64; 2],
    /// Pédales : tenue (0 à 127), puis un bit pour la sostenuto et un pour la douce.
    pedals: AtomicU32,
    peak: [AtomicU32; 2],
    tracks: [AtomicU32; TRACKS],
    limit: AtomicU32,
    load: AtomicU32,
    pub blocks: AtomicU64,
    pub xruns: AtomicU32,
    input: AtomicU32,
    input_delay: AtomicU32,
    pub input_gaps: AtomicU32,
    /// Échantillons perdus pendant un enregistrement : le disque n'a pas suivi.
    pub lost: AtomicU32,
}

impl Status {
    pub fn keys(&self) -> u128 {
        self.keys[0].load(Relaxed) as u128 | (self.keys[1].load(Relaxed) as u128) << 64
    }
    /// Tenue (0 à 1), sostenuto, douce.
    pub fn pedals(&self) -> (f32, bool, bool) {
        let p = self.pedals.load(Relaxed);
        ((p & 127) as f32 / 127.0, p & 128 != 0, p & 256 != 0)
    }
    pub fn beat(&self) -> f64 {
        f64::from_bits(self.beat.load(Relaxed))
    }
    #[cfg(test)]
    pub fn bpm(&self) -> f64 {
        f64::from_bits(self.bpm.load(Relaxed))
    }
    pub fn peak(&self, c: usize) -> f32 {
        f32::from_bits(self.peak[c].load(Relaxed))
    }
    pub fn track(&self, i: usize) -> f32 {
        f32::from_bits(self.tracks[i].load(Relaxed))
    }
    pub fn input(&self) -> f32 {
        f32::from_bits(self.input.load(Relaxed))
    }
    /// Attente du son d'entrée avant d'être rejoué, en secondes.
    pub fn input_delay(&self) -> f32 {
        f32::from_bits(self.input_delay.load(Relaxed))
    }
    /// 1 = le limiteur dort, plus bas = il retient le son.
    pub fn limit(&self) -> f32 {
        f32::from_bits(self.limit.load(Relaxed))
    }
    pub fn load(&self) -> f32 {
        f32::from_bits(self.load.load(Relaxed))
    }
}

fn hold(a: &AtomicU32, v: f32, decay: f32) {
    let old = f32::from_bits(a.load(Relaxed)) * decay;
    a.store(if v > old { v } else { old }.to_bits(), Relaxed);
}

struct Voice {
    data: Option<Data>,
    env: Smooth,
    level: Smooth,
    pos: f64,
    inc: f64,
    /// Voix remplacée : elle finit de s'éteindre puis rend sa mémoire.
    out: bool,
    run: bool,
}

impl Voice {
    fn new() -> Self {
        Self { data: None, env: Smooth::new(0.0), level: Smooth::new(0.0), pos: 0.0, inc: 1.0, out: false, run: false }
    }
    fn render(&mut self, buf: &mut [Frame]) -> f32 {
        let Some(d) = &self.data else { return 0.0 };
        if !self.run || (self.env.idle()) {
            return 0.0;
        }
        let s = &d.clip[d.from..d.from + d.len];
        let n = s.len();
        let soft = d.free;
        let mut peak = 0f32;
        for f in buf {
            let e = self.env.next();
            let g = self.level.next() * if soft { (e * std::f32::consts::FRAC_PI_2).sin() } else { e };
            let i = self.pos as usize;
            let t = (self.pos - i as f64) as f32;
            let (a, b, c, d) = if i >= 1 && i + 2 < n {
                (s[i - 1], s[i], s[i + 1], s[i + 2])
            } else {
                let i = i.min(n - 1);
                (s[(i + n - 1) % n], s[i], s[(i + 1) % n], s[(i + 2) % n])
            };
            for ch in 0..2 {
                let v = hermite(a[ch], b[ch], c[ch], d[ch], t) * g;
                f[ch] += v;
                peak = peak.max(v.abs());
            }
            self.pos += self.inc;
            if self.pos >= n as f64 {
                self.pos %= n as f64;
            }
        }
        peak
    }
}

#[inline]
pub fn hermite(a: f32, b: f32, c: f32, d: f32, t: f32) -> f32 {
    let c1 = 0.5 * (c - a);
    let c2 = a - 2.5 * b + 2.0 * c - 0.5 * d;
    let c3 = 0.5 * (d - a) + 1.5 * (b - c);
    ((c3 * t + c2) * t + c1) * t + b
}

struct Track {
    voices: [Voice; VOICES],
    cur: usize,
}

struct Shot {
    clip: Option<Clip>,
    pos: usize,
    end: usize,
    from: usize,
    looped: bool,
    gain: f32,
    env: Smooth,
    slot: usize,
}

struct Rack {
    id: u32,
    role: Role,
    insert: Insert,
    on: bool,
    gain: Smooth,
    /// 0 = son direct, 1 = son traité (effets).
    mix: Smooth,
    held: u128,
    low: u8,
    high: u8,
    shift: i32,
    chord: bool,
    /// Notes envoyées par chaque touche tenue : on relâche celles-là, même si la transposition a changé.
    sent: [[u8; 3]; 128],
    /// Combien de touches tiennent chaque note : deux accords peuvent la partager.
    count: [u8; 128],
    /// Note d'arpège en cours.
    arp: u8,
    /// Dernière position de la molette de pitch envoyée.
    bent: i32,
    plug: Box<dyn Plug>,
}

/// Coups d'arpège dans un temps, par bloc de calcul : la note s'arrête un peu avant la suivante.
const GATE: f64 = 0.82;

/// L'arpège en cours.
#[derive(Default)]
struct Walk {
    pos: usize,
    step: i64,
    /// Son propre temps, quand rien ne joue.
    clock: f64,
    /// Une première touche vient d'arriver.
    fresh: bool,
}

impl Rack {
    fn note(&mut self, chan: u8, n: u8, vel: u8) {
        self.count[n as usize] = self.count[n as usize].saturating_add(1);
        self.plug.midi([0x90 | chan, n, vel]);
    }
    fn quit(&mut self, chan: u8, n: u8, vel: u8) {
        let c = &mut self.count[n as usize];
        *c = c.saturating_sub(1);
        if *c == 0 {
            self.plug.midi([0x80 | chan, n, vel]);
        }
    }
    fn end_arp(&mut self) {
        let n = std::mem::replace(&mut self.arp, NONE);
        if n != NONE {
            self.quit(0, n, 64);
        }
    }
    fn lift(&mut self, chan: u8, key: u8, vel: u8) {
        let bit = 1u128 << key;
        if self.held & bit == 0 {
            return;
        }
        self.held &= !bit;
        for n in self.sent[key as usize].into_iter().filter(|n| *n != NONE) {
            self.quit(chan, n, vel);
        }
    }
}

struct Click {
    phase: f32,
    step: f32,
    env: f32,
    gain: Smooth,
}

pub struct Engine {
    cmds: rtrb::Consumer<Cmd>,
    trash: rtrb::Producer<Trash>,
    midi: rtrb::Consumer<[u8; 3]>,
    pub status: Arc<Status>,

    beat: f64,
    bpm: f64,
    meter: Meter,
    playing: bool,
    pending: Option<(Box<Scene>, Quantize)>,
    scene: u64,

    tracks: [Track; TRACKS],
    shots: [Shot; SHOT_VOICES],
    preview: Shot,
    pad: Pad,
    pad_set: PadSet,
    pad_gain: Smooth,
    rack: Vec<Rack>,
    keys: Keys,
    pedal: bool,
    /// Touches enfoncées, celles que tient la pédale du milieu, et celles déjà lâchées qu'elle fait durer.
    down: u128,
    /// Touches que l'accord tenu ou l'arpège font sonner, tenues ou non.
    fed: u128,
    vel: [u8; 128],
    walk: Walk,
    /// Molette de pitch : où elle est, et où en est le son qui la suit. −1 à 1.
    pitch: (f32, f32),
    sost: u128,
    late: u128,
    pedals: u32,
    tone: Tone,
    send_keys: Smooth,
    input: Option<Box<Input>>,
    rec: Option<Box<rtrb::Producer<Stems>>>,

    filter: Filter,
    reverb: Reverb,
    echo: Echo,
    send_rev: Smooth,
    send_echo: Smooth,
    master: Smooth,
    limiter: Limiter,
    fade: Smooth,

    click: Click,
    click_on: bool,
    click_out: ClickOut,
    click_sub: bool,
    count_in: bool,
    crossfade: f32,
    fade_out: f32,

    loops: [Frame; BLOCK],
    fonds: [Frame; BLOCK],
    once: [Frame; BLOCK],
    tmp: [Frame; BLOCK],
    block: [Frame; BLOCK],
    clicks: [f32; BLOCK],
    at: usize,
    // Conversion quand la carte son ne sait pas faire 48 kHz.
    hist: [(Frame, f32); 4],
    frac: f64,
}

/// Les deux bouts de la conversation avec le moteur, côté interface.
pub struct Link {
    pub cmds: rtrb::Producer<Cmd>,
    pub trash: rtrb::Consumer<Trash>,
    pub midi: rtrb::Producer<[u8; 3]>,
    pub status: Arc<Status>,
}

impl Engine {
    pub fn new() -> (Engine, Link) {
        let (ctx, crx) = rtrb::RingBuffer::new(1024);
        let (ttx, trx) = rtrb::RingBuffer::new(4096);
        let (mtx, mrx) = rtrb::RingBuffer::new(2048);
        let status = Arc::new(Status::default());
        let shot = || Shot {
            clip: None,
            pos: 0,
            end: 0,
            from: 0,
            looped: false,
            gain: 1.0,
            env: Smooth::new(0.0),
            slot: usize::MAX,
        };
        let e = Engine {
            cmds: crx,
            trash: ttx,
            midi: mrx,
            status: status.clone(),
            beat: 0.0,
            bpm: 80.0,
            meter: Meter::default(),
            playing: false,
            pending: None,
            scene: 0,
            tracks: std::array::from_fn(|_| Track { voices: std::array::from_fn(|_| Voice::new()), cur: 0 }),
            shots: std::array::from_fn(|_| shot()),
            preview: shot(),
            pad: Pad::new(),
            pad_set: PadSet::default(),
            pad_gain: Smooth::new(0.4),
            rack: Vec::with_capacity(RACK),
            keys: Keys::default(),
            pedal: false,
            down: 0,
            fed: 0,
            vel: [100; 128],
            walk: Walk::default(),
            pitch: (0.0, 0.0),
            sost: 0,
            late: 0,
            pedals: 0,
            tone: Tone::new(),
            send_keys: Smooth::new(0.0),
            input: None,
            rec: None,
            filter: Filter::new(),
            reverb: Reverb::new(),
            echo: Echo::new(),
            send_rev: Smooth::new(0.0),
            send_echo: Smooth::new(0.0),
            master: Smooth::new(1.0),
            limiter: Limiter::new(),
            fade: Smooth::new(1.0),
            click: Click { phase: 0.0, step: 0.0, env: 0.0, gain: Smooth::new(0.5) },
            click_on: false,
            click_out: ClickOut::Partout,
            click_sub: false,
            count_in: false,
            crossfade: 3.0,
            fade_out: 5.0,
            loops: [[0.0; 2]; BLOCK],
            fonds: [[0.0; 2]; BLOCK],
            once: [[0.0; 2]; BLOCK],
            tmp: [[0.0; 2]; BLOCK],
            block: [[0.0; 2]; BLOCK],
            clicks: [0.0; BLOCK],
            at: BLOCK,
            hist: [([0.0; 2], 0.0); 4],
            frac: 0.0,
        };
        (e, Link { cmds: ctx, trash: trx, midi: mtx, status })
    }

    /// Remplit le tampon de la carte son.
    pub fn fill<T: cpal::SizedSample + cpal::FromSample<f32>>(&mut self, out: &mut [T], channels: usize, rate: u32) {
        let t0 = std::time::Instant::now();
        let ch = channels.max(1);
        let same = rate == crate::model::SR;
        let step = SRF / rate as f64;
        for f in out.chunks_mut(ch) {
            let (m, k) = if same {
                self.pull()
            } else {
                while self.frac >= 1.0 {
                    self.hist.rotate_left(1);
                    self.hist[3] = self.pull();
                    self.frac -= 1.0;
                }
                let (h, t) = (&self.hist, self.frac as f32);
                let r = (
                    [0, 1].map(|c| hermite(h[0].0[c], h[1].0[c], h[2].0[c], h[3].0[c], t)),
                    hermite(h[0].1, h[1].1, h[2].1, h[3].1, t),
                );
                self.frac += step;
                r
            };
            for s in f.iter_mut() {
                *s = T::from_sample(0f32);
            }
            let (l, r) = match self.click_out {
                ClickOut::Gauche if ch >= 2 => (k, (m[0] + m[1]) * 0.5),
                ClickOut::Sorties34 if ch >= 4 => {
                    f[2] = T::from_sample(k);
                    f[3] = T::from_sample(k);
                    (m[0], m[1])
                }
                _ => (m[0] + k, m[1] + k),
            };
            if ch == 1 {
                f[0] = T::from_sample(((l + r) * 0.5).clamp(-1.0, 1.0));
            } else {
                f[0] = T::from_sample(l.clamp(-1.0, 1.0));
                f[1] = T::from_sample(r.clamp(-1.0, 1.0));
            }
        }
        let have = out.len() as f64 / ch as f64 / rate.max(1) as f64;
        if have > 0.0 {
            hold(&self.status.load, (t0.elapsed().as_secs_f64() / have) as f32, 0.98);
        }
    }

    #[inline]
    fn pull(&mut self) -> (Frame, f32) {
        if self.at >= BLOCK {
            self.render();
            self.at = 0;
        }
        let r = (self.block[self.at], self.clicks[self.at]);
        self.at += 1;
        r
    }

    fn bin(&mut self, t: Trash) {
        // File pleine : l'interface est figée. On préfère perdre la mémoire que bloquer le son.
        if let Err(rtrb::PushError::Full(t)) = self.trash.push(t) {
            std::mem::forget(t);
        }
    }

    fn inc(&self) -> f64 {
        self.bpm / 60.0 / SRF
    }

    fn command(&mut self, c: Cmd) {
        // Un preset attend la mesure : ce qu'on règle à l'écran est pour lui, pas pour celui qui finit.
        if let Some((s, _)) = &mut self.pending {
            match &c {
                Cmd::Track(i, on, gain) => return (s.tracks[*i].on, s.tracks[*i].gain) = (*on, *gain),
                Cmd::Tempo(b) => return s.bpm = b.clamp(20.0, 300.0),
                Cmd::Meter(m) => return s.meter = *m,
                Cmd::Pad(p) => return s.pad = *p,
                Cmd::Fx(f, r, e) => return (s.filter, s.reverb, s.echo) = (*f, *r, *e),
                Cmd::Click(on) => return s.click = *on,
                Cmd::Keys(k) => return s.keys = *k,
                Cmd::Use(u) => {
                    if let Some(x) = s.rack.iter_mut().find(|x| x.slot == u.slot) {
                        *x = *u;
                        return;
                    }
                }
                Cmd::Clear(i) => {
                    if let Some(d) = s.tracks[*i].data.take() {
                        self.bin(Trash::Data(d));
                    }
                    return;
                }
                _ => {}
            }
        }
        match c {
            Cmd::Scene(s, q) => {
                if let Some((old, _)) = self.pending.take() {
                    self.bin(Trash::Scene(old));
                }
                if self.playing && self.beat >= 0.0 && q != Quantize::Direct {
                    self.pending = Some((s, q));
                } else {
                    self.apply(s);
                }
            }
            Cmd::Data(scene, i, d) => {
                if let Some((p, _)) = &mut self.pending
                    && p.id == scene
                {
                    if let Some(old) = p.tracks[i].data.replace(d) {
                        self.bin(Trash::Data(old));
                    }
                } else if scene == self.scene {
                    let t = &self.tracks[i];
                    let v = &t.voices[t.cur];
                    let (lvl, fresh) = (v.level.to, v.data.as_ref().map(|o| o.sound) != Some(d.sound));
                    let sec = if d.free { self.crossfade } else { 0.012 };
                    self.swap(i, d, lvl, sec, fresh);
                } else {
                    self.bin(Trash::Data(d));
                }
            }
            Cmd::Clear(i) => self.release(i, 0.05),
            Cmd::Track(i, on, gain) => {
                let cross = self.crossfade;
                let t = &mut self.tracks[i];
                let v = &mut t.voices[t.cur];
                v.level.go(if on { gain } else { 0.0 }, 0.015);
                if on && let Some(d) = &v.data && d.free && v.env.to == 0.0 {
                    v.run = true;
                    v.env.go(1.0, cross.min(1.0));
                }
            }
            Cmd::Tempo(b) => {
                self.bpm = b.clamp(20.0, 300.0);
                self.echo.tempo(self.bpm, self.meter.compound());
            }
            Cmd::Meter(m) => {
                self.meter = m;
                self.echo.tempo(self.bpm, m.compound());
            }
            Cmd::Pad(p) => self.set_pad(p),
            Cmd::Drone(n, d) => {
                if let Some(d) = self.pad.load(n, d, self.crossfade) {
                    self.bin(Trash::Drone(d));
                }
            }
            Cmd::Fx(f, r, e) => self.set_fx(f, r, e),
            Cmd::Tone(cut, res, rev) => {
                self.tone.cut_to = cut.clamp(-1.0, 1.0);
                self.tone.res_to = res.clamp(0.0, 1.0);
                self.send_keys.go(rev.clamp(0.0, 1.0), 0.05);
            }
            Cmd::Click(on) => self.click_on = on,
            Cmd::Play => {
                self.unfade();
                if !self.playing {
                    self.play();
                }
                self.wake();
            }
            Cmd::Stop => {
                if let Some((s, _)) = self.pending.take() {
                    self.apply_with(s, false);
                }
                self.stop(0.04);
            }
            Cmd::FadeOut => self.fade.go(0.0, self.fade_out),
            Cmd::Silence => {
                if let Some((s, _)) = self.pending.take() {
                    self.apply_with(s, false);
                }
                self.stop(0.03);
                self.mute_all(0.03);
                self.reverb.clear();
                self.echo.clear();
                self.pedal = false;
                (self.sost, self.late, self.fed) = (0, 0, 0);
                for r in &mut self.rack {
                    r.held = 0;
                    r.arp = NONE;
                    r.count = [0; 128];
                    r.plug.midi([0xB0, 64, 0]);
                    r.plug.midi([0xB0, 120, 0]);
                    r.plug.midi([0xB0, 123, 0]);
                }
            }
            Cmd::Shot(slot, clip, a, b, gain) => self.shot(slot, clip, a, b, gain),
            Cmd::Preview(clip, a, b, looped) => {
                if let Some(c) = self.preview.clip.take() {
                    self.bin(Trash::Clip(c));
                }
                let mut env = Smooth::new(0.0);
                env.go(1.0, 0.003);
                self.preview = Shot { clip: Some(clip), pos: a, end: b, from: a, looped, gain: 1.0, env, slot: usize::MAX };
            }
            Cmd::PreviewSwap(clip) => {
                let p = &mut self.preview;
                if p.clip.is_some() && p.looped {
                    p.pos = (p.pos as f64 * clip.len() as f64 / p.end.max(1) as f64) as usize % clip.len().max(1);
                    (p.from, p.end) = (0, clip.len());
                    if let Some(c) = p.clip.replace(clip) {
                        self.bin(Trash::Clip(c));
                    }
                } else {
                    self.bin(Trash::Clip(clip));
                }
            }
            Cmd::PreviewStop => self.preview.env.go(0.0, 0.05),
            Cmd::Master(g) => self.master.go(g, 0.03),
            Cmd::Config { click_out, click_gain, click_sub, count_in, crossfade, fade_out } => {
                self.click_out = click_out;
                self.click.gain.go(click_gain, 0.02);
                self.click_sub = click_sub;
                self.count_in = count_in;
                self.crossfade = crossfade;
                self.fade_out = fade_out;
            }
            Cmd::AddPlug(n) => {
                if self.rack.len() >= RACK {
                    self.bin(Trash::Shell(n));
                    return;
                }
                let mut n = n;
                let plug = std::mem::replace(&mut n.plug, Box::new(NoPlug));
                self.rack.push(Rack {
                    id: n.id,
                    role: n.role,
                    insert: n.insert,
                    on: n.with.on,
                    gain: Smooth::new(n.with.gain),
                    mix: Smooth::new(if n.with.on { 1.0 } else { 0.0 }),
                    held: 0,
                    low: n.with.low,
                    high: n.with.high,
                    shift: n.with.shift,
                    chord: n.with.chord,
                    sent: [[NONE; 3]; 128],
                    count: [0; 128],
                    arp: NONE,
                    bent: 0,
                    plug,
                });
                let (range, cents) = (self.keys.bend, self.keys.tune);
                if let Some(r) = self.rack.last_mut().filter(|r| r.role == Role::Instrument) {
                    r.plug.tune(range, cents);
                }
                if self.pedal && let Some(r) = self.rack.last_mut() {
                    r.plug.midi([0xB0, 64, 127]);
                }
                self.bin(Trash::Shell(n));
            }
            Cmd::DropPlug(id) => {
                if let Some(i) = self.rack.iter().position(|r| r.id == id) {
                    let r = self.rack.remove(i);
                    self.bin(Trash::Plug(r.plug));
                }
            }
            Cmd::Insert(id, ins) => {
                if let Some(r) = self.rack.iter_mut().find(|r| r.id == id) {
                    r.insert = ins;
                }
            }
            Cmd::Use(u) => self.set_use(u),
            Cmd::Keys(k) => self.set_keys(k),
            Cmd::Input(i) => {
                if let Some(old) = std::mem::replace(&mut self.input, i) {
                    self.bin(Trash::Input(old));
                }
            }
            Cmd::InputSet(s) => {
                if let Some(i) = &mut self.input {
                    i.set(s);
                }
            }
            Cmd::Record(r) => {
                if let Some(old) = std::mem::replace(&mut self.rec, r) {
                    self.bin(Trash::Record(old));
                }
            }
        }
    }

    fn set_use(&mut self, u: Use) {
        if let Some(r) = self.rack.iter_mut().find(|r| r.id == u.slot) {
            // La pédale déjà enfoncée vaut aussi pour l'instrument qui arrive.
            if u.on && !r.on && r.role == Role::Instrument && self.pedal {
                r.plug.midi([0xB0, 64, 127]);
            }
            r.on = u.on;
            r.mix.go(if u.on { 1.0 } else { 0.0 }, 0.05);
            // Un instrument qu'on quitte garde son volume : l'accord tenu finit tranquillement.
            if u.on {
                r.gain.go(u.gain, 0.03);
                (r.low, r.high, r.shift, r.chord) = (u.low, u.high, u.shift, u.chord);
            }
        }
    }

    fn set_pad(&mut self, p: PadSet) {
        self.pad_set = p;
        self.pad_gain.go(p.gain, 0.05);
        self.pad.set(p.on, p.key, p.timbre, self.crossfade);
    }

    fn set_fx(&mut self, f: f32, r: f32, e: f32) {
        self.filter.to = f.clamp(-1.0, 1.0);
        self.send_rev.go(r, 0.05);
        self.send_echo.go(e, 0.05);
    }

    fn play(&mut self) {
        self.playing = true;
        self.beat = if self.count_in { -(self.meter.beats as f64) } else { 0.0 };
        if !self.count_in {
            self.start_loops();
        }
    }

    fn start_loops(&mut self) {
        for t in &mut self.tracks {
            let v = &mut t.voices[t.cur];
            if let Some(d) = &v.data && !d.free {
                v.run = true;
                v.pos = 0.0;
                v.env.v = 0.0;
                v.env.go(1.0, 0.0005);
            }
        }
    }

    fn stop(&mut self, sec: f32) {
        self.playing = false;
        self.beat = 0.0;
        for t in &mut self.tracks {
            for v in &mut t.voices {
                if let Some(d) = &v.data && !d.free {
                    v.env.go(0.0, sec);
                }
            }
        }
    }

    /// Fonds, nappe et effets se taisent, mais restent prêts à revenir.
    fn mute_all(&mut self, sec: f32) {
        for v in self.tracks.iter_mut().flat_map(|t| t.voices.iter_mut()) {
            v.env.go(0.0, sec);
        }
        self.shots.iter_mut().for_each(|s| s.env.go(0.0, sec));
        self.preview.env.go(0.0, sec);
        self.pad.set(false, 0, 0, sec);
    }

    /// Relance ce qui s'était tu après un fondu ou un arrêt total.
    fn wake(&mut self) {
        let sec = self.crossfade;
        for t in &mut self.tracks {
            let v = &mut t.voices[t.cur];
            if let Some(d) = &v.data && d.free && v.env.to == 0.0 {
                v.run = true;
                v.env.go(1.0, sec);
            }
        }
        self.pad.set(self.pad_set.on, self.pad_set.key, self.pad_set.timbre, sec);
    }

    /// Un fondu en cours est annulé : ce qui sonne repart du volume où il en était.
    fn unfade(&mut self) {
        let g = self.fade.v;
        if g < 1.0 || self.fade.to < 1.0 {
            for v in self.tracks.iter_mut().flat_map(|t| t.voices.iter_mut()) {
                v.env.v *= g;
                if v.env.to > 0.0 {
                    v.env.go(1.0, 0.4);
                }
            }
            self.pad.scale(g);
            for s in &mut self.shots {
                s.env.v *= g;
            }
            self.fade = Smooth::new(1.0);
        }
    }

    fn release(&mut self, i: usize, sec: f32) {
        let t = &mut self.tracks[i];
        let v = &mut t.voices[t.cur];
        if v.data.is_some() {
            v.out = true;
            v.env.go(0.0, sec);
        }
    }

    /// Met `d` sur la piste, en croisant avec ce qui y jouait.
    fn swap(&mut self, i: usize, d: Data, level: f32, sec: f32, fresh: bool) {
        let live = if d.free { true } else { self.playing && self.beat >= 0.0 };
        let t = &mut self.tracks[i];
        let old = &mut t.voices[t.cur];
        let ratio = old.data.as_ref().map(|o| old.pos / o.len as f64).unwrap_or(0.0);
        old.out = true;
        old.env.go(0.0, sec);
        let next = (0..VOICES)
            .filter(|k| *k != t.cur || t.voices[*k].data.is_none())
            .min_by(|a, b| t.voices[*a].env.v.total_cmp(&t.voices[*b].env.v))
            .unwrap();
        t.cur = next;
        let v = &mut t.voices[next];
        let before = v.data.take();
        v.pos = if fresh { 0.0 } else { (ratio * d.len as f64).min(d.len as f64 - 1.0) };
        v.inc = 1.0;
        v.out = false;
        v.run = live;
        v.env = Smooth::new(0.0);
        if live {
            v.env.go(1.0, sec);
        }
        v.level = Smooth::new(level);
        v.data = Some(d);
        if let Some(b) = before {
            self.bin(Trash::Data(b));
        }
    }

    fn apply(&mut self, s: Box<Scene>) {
        let start = s.start;
        self.apply_with(s, start);
    }

    fn apply_with(&mut self, mut s: Box<Scene>, start: bool) {
        self.unfade();
        let was = self.playing;
        self.scene = s.id;
        self.bpm = s.bpm;
        self.meter = s.meter;
        self.echo.tempo(s.bpm, s.meter.compound());
        self.playing = was && start;
        self.beat = 0.0;
        for i in 0..TRACKS {
            let level = if s.tracks[i].on { s.tracks[i].gain } else { 0.0 };
            let Some(d) = s.tracks[i].data.take() else {
                let t = &self.tracks[i];
                let free = t.voices[t.cur].data.as_ref().is_some_and(|d| d.free);
                self.release(i, if free { self.crossfade } else { 0.03 });
                let t = &mut self.tracks[i];
                // Le son arrive peut-être plus tard : son volume, lui, est déjà connu.
                if let Some(k) = (0..VOICES).find(|k| t.voices[*k].data.is_none()) {
                    t.cur = k;
                    t.voices[k].level = Smooth::new(level);
                }
                continue;
            };
            if d.free {
                let t = &mut self.tracks[i];
                let v = &mut t.voices[t.cur];
                let same = v.data.as_ref().filter(|o| o.free && o.sound == d.sound && !v.out).map(|o| o.semis);
                if same == Some(d.semis) {
                    v.run = true;
                    v.level.go(level, 1.0);
                    v.env.go(1.0, 1.0);
                    self.bin(Trash::Data(d));
                } else {
                    self.swap(i, d, level, self.crossfade, same.is_none());
                }
            } else {
                // L'ancienne boucle s'éteint en 30 ms, la nouvelle attaque franchement.
                self.swap(i, d, level, 0.03, true);
                let t = &mut self.tracks[i];
                let v = &mut t.voices[t.cur];
                v.env = Smooth::new(0.0);
                if self.playing {
                    v.env.go(1.0, 0.0005);
                }
            }
        }
        self.set_pad(s.pad);
        self.set_fx(s.filter, s.reverb, s.echo);
        self.click_on = s.click;
        self.set_keys(s.keys);
        for k in 0..self.rack.len() {
            let id = self.rack[k].id;
            let u = s.rack.iter().find(|u| u.slot == id).copied().unwrap_or(Use::new(id, false, 1.0));
            self.set_use(u);
        }
        self.bin(Trash::Scene(s));
        if start && !was {
            self.play();
        }
    }

    fn shot(&mut self, slot: usize, clip: Clip, a: usize, b: usize, gain: f32) {
        let b = b.min(clip.len());
        let long = b.saturating_sub(a) > (4.0 * SRF) as usize;
        let mut was = false;
        for s in self.shots.iter_mut().filter(|s| s.slot == slot && s.clip.is_some() && s.env.to > 0.0) {
            s.env.go(0.0, if long { 0.3 } else { 0.01 });
            was = true;
        }
        if (was && long) || a >= b {
            self.bin(Trash::Clip(clip));
            return;
        }
        let k = (0..SHOT_VOICES)
            .min_by_key(|k| {
                let s = &self.shots[*k];
                if s.clip.is_none() { 0 } else { 1 + s.end - s.pos }
            })
            .unwrap();
        if let Some(c) = self.shots[k].clip.take() {
            self.bin(Trash::Clip(c));
        }
        let mut env = Smooth::new(0.0);
        env.go(1.0, 0.001);
        self.shots[k] = Shot { clip: Some(clip), pos: a, end: b, from: a, looped: false, gain, env, slot };
    }

    fn render(&mut self) {
        while let Ok(c) = self.cmds.pop() {
            self.command(c);
        }
        self.notes();
        self.glide();
        self.arpeggio();

        self.loops = [[0.0; 2]; BLOCK];
        self.fonds = [[0.0; 2]; BLOCK];
        self.once = [[0.0; 2]; BLOCK];
        self.clicks = [0.0; BLOCK];
        let mut peaks = [0f32; TRACKS];
        let (beat0, playing0) = (self.beat, self.playing);

        let mut a = 0;
        while a < BLOCK {
            let mut b = BLOCK;
            if self.playing {
                let inc = self.inc();
                // Prochain moment qui compte : le départ après décompte, ou la mesure où changer.
                let goal = if self.beat < 0.0 {
                    Some(0.0)
                } else {
                    self.pending.as_ref().map(|(_, q)| {
                        let g = if *q == Quantize::Temps { 1.0 } else { self.meter.beats as f64 };
                        // Demi-échantillon de marge : un arrondi ne doit pas faire rater la mesure.
                        ((self.beat - inc * 0.5) / g).ceil() * g
                    })
                };
                if let Some(g) = goal {
                    let left = ((g - self.beat) / inc).round().max(0.0) as usize;
                    if left == 0 {
                        if self.beat < 0.0 {
                            self.beat = 0.0;
                            self.start_loops();
                        } else if let Some((s, _)) = self.pending.take() {
                            self.apply(s);
                        }
                        continue;
                    }
                    // L'ancienne boucle s'éteint dans les 8 ms avant la barre : sinon elle rejouerait
                    // son premier coup par-dessus celui de la nouvelle.
                    if self.beat >= 0.0 && left <= 384 {
                        for v in self.tracks.iter_mut().flat_map(|t| t.voices.iter_mut()) {
                            if v.data.as_ref().is_some_and(|d| !d.free) && v.run {
                                v.env.go(0.0, left as f32 / SRF as f32);
                            }
                        }
                    }
                    b = (a + left).min(BLOCK);
                }
            }
            self.segment(a, b, &mut peaks);
            a = b;
        }
        self.mix(beat0, playing0);

        let st = &self.status;
        for (s, p) in st.tracks.iter().zip(peaks) {
            hold(s, p, 0.985);
        }
        for c in 0..2 {
            hold(&st.peak[c], self.block.iter().fold(0f32, |m, f| m.max(f[c].abs())), 0.985);
        }
        st.limit.store(self.limiter.least.to_bits(), Relaxed);
        st.beat.store(self.beat.to_bits(), Relaxed);
        st.bpm.store(self.bpm.to_bits(), Relaxed);
        st.playing.store(self.playing, Relaxed);
        st.fading.store(self.fade.to < 1.0, Relaxed);
        st.pending.store(self.pending.as_ref().map(|p| p.0.id).unwrap_or(0), Relaxed);
        st.scene.store(self.scene, Relaxed);
        st.preview.store(self.preview.clip.is_some(), Relaxed);
        st.preview_at.store(self.preview.pos, Relaxed);
        let on = self
            .shots
            .iter()
            .filter(|s| s.clip.is_some() && s.env.to > 0.0 && s.slot < SHOTS)
            .fold(0, |m, s| m | 1 << s.slot);
        st.shots.store(on, Relaxed);
        st.notes.store(self.rack.iter().map(|r| r.held.count_ones()).sum(), Relaxed);
        st.blocks.fetch_add(1, Relaxed);
    }

    /// Boucles, fonds, nappe, effets et clic, entre deux moments qui comptent.
    fn segment(&mut self, a: usize, b: usize, peaks: &mut [f32; TRACKS]) {
        let n = b - a;
        let inc = self.inc();
        for (i, t) in self.tracks.iter_mut().enumerate() {
            for (k, v) in t.voices.iter_mut().enumerate() {
                let Some(d) = &v.data else { continue };
                let free = d.free;
                if !free {
                    v.inc = d.len as f64 / d.beats * inc;
                    if k == t.cur && !v.out && self.playing && self.beat >= 0.0 {
                        v.pos = (self.beat / d.beats).fract() * d.len as f64;
                    }
                }
                let bus = if free { &mut self.fonds } else { &mut self.loops };
                let p = v.render(&mut bus[a..b]);
                peaks[i] = peaks[i].max(p);
                if v.out && v.env.idle() {
                    let d = v.data.take().unwrap();
                    v.out = false;
                    if let Err(rtrb::PushError::Full(t)) = self.trash.push(Trash::Data(d)) {
                        std::mem::forget(t);
                    }
                }
            }
        }
        if self.pad.active() {
            let tmp = &mut self.tmp[..n];
            tmp.fill([0.0; 2]);
            self.pad.render(tmp, 1.0);
            for (f, t) in self.fonds[a..b].iter_mut().zip(tmp) {
                let g = self.pad_gain.next();
                f[0] += t[0] * g;
                f[1] += t[1] * g;
            }
        }
        for s in &mut self.shots {
            play_once(s, &mut self.once[a..b], &mut self.trash);
        }
        if self.fade.v < 1.0 || self.fade.to < 1.0 {
            for i in a..b {
                let g = self.fade.next();
                for bus in [&mut self.loops, &mut self.fonds, &mut self.once] {
                    bus[i][0] *= g;
                    bus[i][1] *= g;
                }
            }
            if self.fade.v == 0.0 {
                self.stop(0.0);
                self.mute_all(0.0);
                for v in self.tracks.iter_mut().flat_map(|t| t.voices.iter_mut()) {
                    v.env.v = 0.0;
                }
                self.pad.scale(0.0);
                self.shots.iter_mut().for_each(|s| s.env.v = 0.0);
                self.fade = Smooth::new(1.0);
                return;
            }
        }
        // Le clic : un top sur chaque temps, plus aigu sur le premier.
        let audible = self.playing && (self.click_on || self.beat < 0.0);
        let div = if self.click_sub { self.meter.pulses as f64 } else { 1.0 };
        for i in 0..n {
            if audible {
                let now = self.beat + i as f64 * inc;
                let x = now * div;
                // Écart au top le plus proche, en échantillons.
                let k = x.round();
                let off = (now - k / div) / inc;
                if (-0.5..0.5).contains(&off) {
                    let sub = (k / div).fract().abs() > 1e-6;
                    let one = (k / div).rem_euclid(self.meter.beats as f64) < 1e-6;
                    let (hz, amp) = if sub { (900.0, 0.35) } else if one { (1760.0, 1.0) } else { (1175.0, 0.75) };
                    self.click.step = hz / SRF as f32;
                    self.click.phase = 0.0;
                    self.click.env = amp;
                }
            }
            let g = self.click.gain.next();
            if self.click.env > 1e-4 {
                let s = (self.click.phase * std::f32::consts::TAU).sin();
                self.clicks[a + i] = (s + 0.3 * s * s * s) * self.click.env * g * 0.7;
                self.click.phase += self.click.step;
                self.click.env *= 0.9982;
            }
        }
        if self.playing {
            self.beat += n as f64 * inc;
        }
    }

    /// Relâche ces touches chez tous les instruments.
    fn lift_all(&mut self, mut keys: u128) {
        while keys != 0 {
            let key = keys.trailing_zeros() as u8;
            keys &= keys - 1;
            self.rack.iter_mut().for_each(|r| r.lift(0, key, 64));
        }
    }

    fn set_keys(&mut self, k: Keys) {
        let old = std::mem::replace(&mut self.keys, k);
        if (old.bend, old.tune) != (k.bend, k.tune) {
            for r in self.rack.iter_mut().filter(|r| r.role == Role::Instrument) {
                r.plug.tune(k.bend, k.tune);
            }
        }
        if (old.hold, old.arp.on, old.top) == (k.hold, k.arp.on, k.top) {
            return;
        }
        // Ce que plus aucun doigt ne tient s'arrête ; ce qui est encore sous les doigts continue.
        self.lift_all(self.fed & !self.down);
        self.fed = self.down & k.helped();
        if k.arp.on && !old.arp.on {
            self.lift_all(self.fed);
            self.walk = Walk { fresh: true, ..Walk::default() };
        }
        if !k.arp.on {
            self.rack.iter_mut().for_each(Rack::end_arp);
        }
    }

    /// Le son rejoint la molette en quelques millièmes de seconde : ses 128 crans ne s'entendent pas.
    fn glide(&mut self) {
        let (to, at) = &mut self.pitch;
        *at = if (*to - *at).abs() < 2e-3 { *to } else { *at + (*to - *at) * 0.4 };
        let v = (*at * 8192.0).round().clamp(-8192.0, 8191.0) as i32;
        for r in self.rack.iter_mut().filter(|r| r.role == Role::Instrument && r.bent != v && (r.on || r.held != 0)) {
            r.bent = v;
            r.plug.midi([0xE0, ((v + 8192) & 127) as u8, ((v + 8192) >> 7) as u8]);
        }
    }

    /// Égrène l'accord tenu : sur le tempo de la musique si elle joue, sinon dès la première touche.
    fn arpeggio(&mut self) {
        let k = self.keys;
        if !k.arp.on {
            return;
        }
        if self.fed == 0 {
            self.rack.iter_mut().for_each(Rack::end_arp);
            return;
        }
        let fresh = std::mem::take(&mut self.walk.fresh);
        if fresh {
            (self.walk.clock, self.walk.pos) = (0.0, 0);
        }
        let t = if self.playing { self.beat } else { self.walk.clock } * k.arp.rate.clamp(1, 8) as f64;
        self.walk.clock += self.inc() * BLOCK as f64;
        let (step, part) = (t.floor() as i64, t.rem_euclid(1.0));
        // Un doigt un peu en retard sur le temps sonne tout de suite ; sinon on attend le coup suivant.
        if if fresh { part < 0.35 } else { step != self.walk.step } {
            self.walk.step = step;
            self.rack.iter_mut().for_each(Rack::end_arp);
            let mut list = [(NONE, 0u8); 64];
            let mut n = 0;
            let mut left = self.fed;
            while left != 0 {
                let key = left.trailing_zeros() as u8;
                left &= left - 1;
                for x in notes_for(key, k.shift, k.chord) {
                    for o in 0..k.arp.octaves.clamp(1, 3) {
                        let x = x as u32 + 12 * o as u32;
                        if x < 128 && n < list.len() && !list[..n].iter().any(|l| l.0 as u32 == x) {
                            list[n] = (x as u8, key);
                            n += 1;
                        }
                    }
                }
            }
            if n == 0 {
                return;
            }
            list[..n].sort_unstable();
            let pos = self.walk.pos;
            self.walk.pos = pos.wrapping_add(1);
            let i = match k.arp.way {
                Way::Up => pos % n,
                Way::Down => n - 1 - pos % n,
                Way::Both => {
                    let turn = (2 * n).saturating_sub(2).max(1);
                    let i = pos % turn;
                    if i < n { i } else { turn - i }
                }
            };
            let (x, key) = list[i];
            let vel = k.vel(self.vel[key as usize]);
            for r in self.rack.iter_mut().filter(|r| r.role == Role::Instrument && r.on && (r.low..=r.high).contains(&key)) {
                let x = x as i32 + r.shift;
                if (0..128).contains(&x) {
                    r.arp = x as u8;
                    r.note(0, x as u8, vel);
                }
            }
        } else if fresh {
            self.walk.step = step;
        } else if part > GATE {
            self.rack.iter_mut().for_each(Rack::end_arp);
        }
    }

    fn notes(&mut self) {
        let mut seen = 0;
        while let Ok(m) = self.midi.pop() {
            seen += 1;
            let kind = m[0] & 0xF0;
            if kind == 0xB0 && m[1] == 64 {
                self.pedal = m[2] >= 64;
                self.pedals = self.pedals & !127 | m[2] as u32;
            }
            let hit = 1u128 << (m[1] & 127);
            let helped = self.keys.helped();
            match kind {
                0x90 if m[2] > 0 => {
                    // Le nouvel accord remplace celui qui était tenu.
                    if self.keys.hold && hit & helped != 0 && self.down & helped == 0 {
                        self.lift_all(self.fed);
                        self.walk.fresh |= self.keys.arp.on && !self.playing;
                        self.walk.pos = 0;
                        self.fed = 0;
                    }
                    self.down |= hit;
                    self.late &= !hit;
                    if hit & helped != 0 {
                        self.walk.fresh |= self.fed == 0;
                        self.fed |= hit;
                        self.vel[(m[1] & 127) as usize] = m[2];
                        if self.keys.arp.on {
                            continue;
                        }
                    }
                }
                0x80 | 0x90 => {
                    self.down &= !hit;
                    if self.fed & hit != 0 {
                        if self.keys.hold {
                            continue;
                        }
                        self.fed &= !hit;
                        if self.keys.arp.on {
                            continue;
                        }
                    }
                    // Prise par la pédale du milieu : elle sonnera jusqu'à ce que la pédale remonte.
                    if self.sost & hit != 0 {
                        self.late |= hit;
                        continue;
                    }
                }
                0xB0 if m[1] == 66 => {
                    let on = m[2] >= 64;
                    if on && self.pedals & 128 == 0 {
                        self.sost = self.down;
                    } else if !on {
                        let mut late = std::mem::take(&mut self.late) & !self.down;
                        self.sost = 0;
                        while late != 0 {
                            let key = late.trailing_zeros() as u8;
                            late &= late - 1;
                            for r in self.rack.iter_mut().filter(|r| r.role == Role::Instrument) {
                                r.lift(m[0] & 15, key, 64);
                            }
                        }
                    }
                    self.pedals = self.pedals & !128 | (on as u32) << 7;
                    continue;
                }
                0xE0 => {
                    self.pitch.0 = ((m[1] as i32 | (m[2] as i32) << 7) - 8192) as f32 / 8192.0;
                    continue;
                }
                0xB0 if m[1] == 67 => self.pedals = self.pedals & !256 | ((m[2] >= 64) as u32) << 8,
                _ => {}
            }
            let keys = self.keys;
            for r in self.rack.iter_mut().filter(|r| r.role == Role::Instrument) {
                let key = m[1] & 127;
                let bit = 1u128 << key;
                match kind {
                    0x90 if m[2] > 0 => {
                        if r.on && (r.low..=r.high).contains(&key) {
                            r.lift(m[0] & 15, key, 64);
                            r.held |= bit;
                            let set = notes_for(key, keys.shift + r.shift, keys.chord.filter(|_| r.chord));
                            r.sent[key as usize] = set;
                            for n in set.into_iter().filter(|n| *n != NONE) {
                                r.note(m[0] & 15, n, keys.vel(m[2]));
                            }
                        }
                    }
                    // La fin d'une note arrive toujours, même si le son a changé entre-temps.
                    0x80 | 0x90 => r.lift(m[0] & 15, key, m[2]),
                    0xB0 if matches!(m[1], 64 | 67) && m[2] < 64 => r.plug.midi(m),
                    0xA0 | 0xB0 | 0xD0 => {
                        if r.on || r.held != 0 {
                            r.plug.midi(m);
                        }
                    }
                    _ => {}
                }
            }
        }
        if seen > 0 {
            self.status.midi.fetch_add(seen, Relaxed);
            self.status.keys[0].store(self.down as u64, Relaxed);
            self.status.keys[1].store((self.down >> 64) as u64, Relaxed);
            self.status.pedals.store(self.pedals, Relaxed);
        }
    }

    fn insert(rack: &mut [Rack], at: Insert, buf: &mut [Frame; BLOCK], tmp: &mut [Frame; BLOCK]) {
        for r in rack.iter_mut().filter(|r| r.role == Role::Effet && r.insert == at) {
            tmp.copy_from_slice(buf);
            // Traité même débranché : sa queue de réverbération n'est pas coupée au retour.
            if !r.plug.process(tmp) {
                continue;
            }
            for (f, w) in buf.iter_mut().zip(tmp.iter()) {
                let (m, g) = (r.mix.next(), r.gain.next());
                for c in 0..2 {
                    f[c] += (w[c] * g - f[c]) * m;
                }
            }
        }
    }

    fn mix(&mut self, beat0: f64, playing0: bool) {
        let quarters = beat0 * self.meter.quarters();
        let sig = self.meter.signature();
        let bpm = self.bpm * self.meter.quarters();
        for r in &mut self.rack {
            r.plug.transport(bpm, quarters, sig, playing0);
        }
        self.filter.run(&mut self.loops);
        Self::insert(&mut self.rack, Insert::Boucles, &mut self.loops, &mut self.tmp);
        Self::insert(&mut self.rack, Insert::Fonds, &mut self.fonds, &mut self.tmp);
        let mut inst = [[0f32; 2]; BLOCK];
        for r in self.rack.iter_mut().filter(|r| r.role == Role::Instrument) {
            self.tmp = [[0.0; 2]; BLOCK];
            if r.plug.process(&mut self.tmp) {
                for (f, w) in inst.iter_mut().zip(&self.tmp) {
                    let g = r.gain.next();
                    f[0] += w[0] * g;
                    f[1] += w[1] * g;
                }
            }
        }
        self.tone.run(&mut inst);
        Self::insert(&mut self.rack, Insert::Instruments, &mut inst, &mut self.tmp);

        let mut to_rev = [[0f32; 2]; BLOCK];
        let mut voice = [[0f32; 2]; BLOCK];
        let mut heard = [[0f32; 2]; BLOCK];
        if let Some(i) = &mut self.input {
            i.run(&mut voice, &mut heard, &mut to_rev);
            let st = &self.status;
            st.input.store(i.peak.to_bits(), Relaxed);
            st.input_delay.store(i.delay.to_bits(), Relaxed);
            st.input_gaps.store(i.gaps, Relaxed);
        }
        let mut to_echo = [[0f32; 2]; BLOCK];
        for i in 0..BLOCK {
            let (r, e) = (self.send_rev.next(), self.send_echo.next());
            let k = self.send_keys.next();
            for c in 0..2 {
                let dry = self.loops[i][c] + self.once[i][c];
                self.block[i][c] = dry + self.fonds[i][c] + inst[i][c] + heard[i][c];
                to_rev[i][c] += (dry + inst[i][c]) * r * r + inst[i][c] * k * k + self.fonds[i][c] * 0.18;
                to_echo[i][c] = dry * e * e;
            }
        }
        self.echo.run(&to_echo, &mut self.block);
        self.reverb.run(&to_rev, &mut self.block);
        Self::insert(&mut self.rack, Insert::General, &mut self.block, &mut self.tmp);
        if let Some(rec) = &mut self.rec {
            // Le mélange est pris avant le volume général (jouer bas dans la salle ne donne pas
            // un fichier inaudible) et avant la pré-écoute, qui ne regarde que le musicien ;
            // l'écriture sur disque le protège de la saturation.
            if rec.slots() >= BLOCK {
                for i in 0..BLOCK {
                    let _ = rec.push([self.block[i], self.loops[i], self.fonds[i], inst[i], self.once[i], voice[i]]);
                }
            } else {
                self.status.lost.fetch_add(BLOCK as u32, Relaxed);
            }
        }
        for f in &mut self.block {
            let g = self.master.next();
            f[0] *= g;
            f[1] *= g;
        }
        // La pré-écoute passe à côté des effets de la louange.
        play_once(&mut self.preview, &mut self.block, &mut self.trash);
        self.limiter.run(&mut self.block);
    }
}

fn play_once(s: &mut Shot, buf: &mut [Frame], trash: &mut rtrb::Producer<Trash>) {
    let Some(c) = &s.clip else { return };
    for f in buf {
        let g = s.env.next() * s.gain;
        // Petite pente à la fin : un fichier coupé net ne claque pas.
        let end = ((s.end - s.pos) as f32 / 96.0).min(1.0);
        let x = c[s.pos];
        f[0] += x[0] * g * end;
        f[1] += x[1] * g * end;
        s.pos += 1;
        if s.pos >= s.end {
            if s.looped {
                s.pos = s.from;
            } else {
                s.env = Smooth::new(0.0);
                break;
            }
        }
    }
    if s.env.idle() && let Some(c) = s.clip.take() {
        if let Err(rtrb::PushError::Full(t)) = trash.push(Trash::Clip(c)) {
            std::mem::forget(t);
        }
    }
}

struct NoPlug;
impl Plug for NoPlug {
    fn midi(&mut self, _: [u8; 3]) {}
    fn transport(&mut self, _: f64, _: f64, _: (i32, i32), _: bool) {}
    fn process(&mut self, _: &mut [Frame]) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Boucle silencieuse avec un seul échantillon fort au début.
    fn pulse(len: usize, beats: f64, sound: u32, amp: f32) -> Data {
        let mut v = vec![[0f32; 2]; len];
        for (i, f) in v.iter_mut().enumerate().take(400) {
            *f = [amp * (1.0 - i as f32 / 400.0); 2];
        }
        Data { sound, semis: 0, free: false, clip: Arc::new(v), from: 0, len, beats }
    }
    fn tone(sound: u32, amp: f32) -> Data {
        let v = (0..48_000).map(|i| [(i as f32 * std::f32::consts::TAU / 480.0).sin() * amp; 2]).collect();
        Data { sound, semis: 0, free: true, clip: Arc::new(v), from: 0, len: 48_000, beats: 4.0 }
    }
    fn scene(id: u64, bpm: f64) -> Box<Scene> {
        Box::new(Scene {
            id,
            bpm,
            meter: Meter::default(),
            tracks: Default::default(),
            pad: PadSet::default(),
            filter: 0.0,
            reverb: 0.0,
            echo: 0.0,
            click: false,
            start: true,
            rack: vec![],
            keys: Keys::default(),
        })
    }
    fn put(s: &mut Scene, i: usize, d: Data) {
        s.tracks[i] = SceneTrack { data: Some(d), gain: 1.0, on: true };
    }
    fn run(e: &mut Engine, n: usize) -> Vec<f32> {
        let mut o = vec![0f32; n * 2];
        // Taille de tampon biscornue exprès.
        for c in o.chunks_mut(2 * 441) {
            e.fill(c, 2, 48_000);
        }
        o.chunks(2).map(|c| c[0]).collect()
    }
    fn hits(o: &[f32], min: f32) -> Vec<usize> {
        let mut r: Vec<usize> = vec![];
        for (i, v) in o.iter().enumerate() {
            if v.abs() > min && r.last().is_none_or(|l| i - l > 3000) {
                r.push(i);
            }
        }
        r
    }

    #[test]
    fn la_boucle_ne_derive_pas() {
        let (mut e, mut l) = Engine::new();
        // 100 à la noire : 4 temps = 115 200 échantillons.
        let mut s = scene(1, 100.0);
        put(&mut s, 0, pulse(115_200, 4.0, 1, 0.8));
        l.cmds.push(Cmd::Scene(s, Quantize::Mesure)).ok().unwrap();
        let o = run(&mut e, 115_200 * 20 + 500);
        let h = hits(&o, 0.3);
        assert_eq!(h.len(), 21);
        for (k, p) in h.iter().enumerate() {
            let want = h[1] + k * 115_200 - 115_200;
            assert!((*p as i64 - want as i64).abs() <= if k == 0 { 24 } else { 1 }, "tour {k} : {p} au lieu de {want}");
        }
    }

    #[test]
    fn le_preset_change_pile_sur_la_mesure() {
        let (mut e, mut l) = Engine::new();
        let mut a = scene(1, 120.0);
        put(&mut a, 0, pulse(96_000, 4.0, 1, 0.8));
        l.cmds.push(Cmd::Scene(a, Quantize::Mesure)).ok().unwrap();
        let mut o = run(&mut e, 130_000);
        let mut b = scene(2, 90.0);
        put(&mut b, 0, pulse(128_000, 4.0, 2, 0.5));
        l.cmds.push(Cmd::Scene(b, Quantize::Mesure)).ok().unwrap();
        o.extend(run(&mut e, 40_000));
        assert_eq!(l.status.pending.load(Relaxed), 2);
        o.extend(run(&mut e, 300_000));
        assert_eq!(l.status.scene.load(Relaxed), 2);
        let h = hits(&o, 0.2);
        // Le limiteur regarde 96 échantillons en avance.
        let d: Vec<i64> = h.iter().map(|p| *p as i64 - 96).collect();
        for (got, want) in d.iter().zip([0, 96_000, 192_000, 320_000, 448_000]) {
            assert!((got - want).abs() <= 24, "{d:?}");
        }
        assert!(o[h[2] + 20] < 0.6, "c'est bien la nouvelle boucle");
        assert_eq!(l.status.bpm(), 90.0);
    }

    #[test]
    fn decompte_puis_depart() {
        let (mut e, mut l) = Engine::new();
        l.cmds
            .push(Cmd::Config { click_out: ClickOut::Gauche, click_gain: 0.5, click_sub: false, count_in: true, crossfade: 1.0, fade_out: 1.0 })
            .ok()
            .unwrap();
        let mut s = scene(1, 120.0);
        put(&mut s, 0, pulse(96_000, 4.0, 1, 0.8));
        l.cmds.push(Cmd::Scene(s, Quantize::Mesure)).ok().unwrap();
        let mut o = vec![0f32; 200_000 * 2];
        e.fill(&mut o, 2, 48_000);
        let click: Vec<f32> = o.chunks(2).map(|c| c[0]).collect();
        let music: Vec<f32> = o.chunks(2).map(|c| c[1]).collect();
        let c = hits(&click, 0.1);
        assert_eq!(c.len(), 4, "quatre tops, puis silence : {c:?}");
        assert!((c[1] as i64 - c[0] as i64 - 24_000).abs() < 12);
        let m = hits(&music, 0.3);
        assert!((m[0] as i64 - 96_000).abs() < 150, "{m:?}");
    }

    #[test]
    fn le_fond_continue_entre_deux_presets_et_s_efface() {
        let (mut e, mut l) = Engine::new();
        l.cmds
            .push(Cmd::Config { click_out: ClickOut::Partout, click_gain: 0.5, click_sub: false, count_in: false, crossfade: 0.5, fade_out: 1.0 })
            .ok()
            .unwrap();
        let d = tone(7, 0.3);
        let mut a = scene(1, 80.0);
        put(&mut a, 3, d.clone());
        l.cmds.push(Cmd::Scene(a, Quantize::Mesure)).ok().unwrap();
        run(&mut e, 48_000);
        let mut b = scene(2, 120.0);
        put(&mut b, 3, d);
        l.cmds.push(Cmd::Scene(b, Quantize::Direct)).ok().unwrap();
        let o = run(&mut e, 48_000);
        let jump = o.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
        assert!(jump < 0.012, "saut de {jump}");
        assert!(o[1000..].chunks(2000).all(|c| c.iter().any(|v| v.abs() > 0.2)), "trou dans le fond");
        l.cmds.push(Cmd::FadeOut).ok().unwrap();
        run(&mut e, 49_000);
        // La réverbération finit doucement derrière.
        run(&mut e, 48_000 * 5);
        assert!(run(&mut e, 4800).iter().all(|v| v.abs() < 1e-3));
        assert!(!l.status.playing.load(Relaxed));
        l.cmds.push(Cmd::Play).ok().unwrap();
        run(&mut e, 48_000);
        assert!(run(&mut e, 4800).iter().any(|v| v.abs() > 0.2), "le fond revient avec Espace");
    }

    struct Fake(Arc<Mutex<Vec<[u8; 3]>>>);
    impl Plug for Fake {
        fn midi(&mut self, m: [u8; 3]) {
            self.0.lock().unwrap().push(m);
        }
        fn transport(&mut self, _: f64, _: f64, _: (i32, i32), _: bool) {}
        fn process(&mut self, b: &mut [Frame]) -> bool {
            b.fill([0.0; 2]);
            true
        }
    }

    #[test]
    fn aucune_note_bloquee_quand_on_change_de_preset() {
        let (mut e, mut l) = Engine::new();
        let log = Arc::new(Mutex::new(vec![]));
        l.cmds
            .push(Cmd::AddPlug(Box::new(NewPlug {
                id: 5,
                role: Role::Instrument,
                insert: Insert::General,
                with: Use::new(5, true, 1.0),
                plug: Box::new(Fake(log.clone())),
            })))
            .ok()
            .unwrap();
        l.midi.push([0x90, 60, 100]).unwrap();
        run(&mut e, 1000);
        l.cmds.push(Cmd::Scene(scene(2, 90.0), Quantize::Direct)).ok().unwrap();
        run(&mut e, 1000);
        l.midi.push([0x90, 64, 100]).unwrap(); // instrument éteint : ignorée
        l.midi.push([0x80, 60, 0]).unwrap();
        run(&mut e, 1000);
        assert_eq!(*log.lock().unwrap(), vec![[0x90, 60, 100], [0x80, 60, 0]]);
        assert_eq!(l.status.notes.load(Relaxed), 0);
    }

    fn plugged(on: bool) -> (Engine, Link, Arc<Mutex<Vec<[u8; 3]>>>) {
        let (mut e, mut l) = Engine::new();
        let log = Arc::new(Mutex::new(vec![]));
        let plug = Box::new(Fake(log.clone()));
        let n = NewPlug { id: 5, role: Role::Instrument, insert: Insert::General, with: Use::new(5, on, 1.0), plug };
        l.cmds.push(Cmd::AddPlug(Box::new(n))).ok().unwrap();
        run(&mut e, 200);
        (e, l, log)
    }

    #[test]
    fn transposer_pendant_un_accord_relache_les_bonnes_notes() {
        let (mut e, mut l, log) = plugged(true);
        l.midi.push([0x90, 60, 100]).unwrap();
        run(&mut e, 200);
        l.cmds.push(Cmd::Keys(Keys { shift: 14, ..Keys::default() })).ok().unwrap();
        l.midi.push([0x90, 64, 100]).unwrap();
        run(&mut e, 200);
        l.midi.push([0x80, 60, 0]).unwrap();
        l.midi.push([0x80, 64, 0]).unwrap();
        run(&mut e, 200);
        assert_eq!(*log.lock().unwrap(), vec![[0x90, 60, 100], [0x90, 78, 100], [0x80, 60, 0], [0x80, 78, 0]]);
    }

    #[test]
    fn accords_a_un_doigt_dans_la_tonalite() {
        // En Ré : Ré majeur, Mi mineur, Do♯ diminué, et une note hors gamme reste seule.
        assert_eq!(notes_for(62, 0, Some(2)), [62, 66, 69]);
        assert_eq!(notes_for(64, 0, Some(2)), [64, 67, 71]);
        assert_eq!(notes_for(61, 0, Some(2)), [61, 64, 67]);
        assert_eq!(notes_for(63, 0, Some(2)), [63, NONE, NONE]);
        // Joué en Do et transposé de deux demi-tons, c'est bien un accord de Ré.
        assert_eq!(notes_for(60, 2, Some(2)), [62, 66, 69]);
        // Do et Mi mineur partagent Mi et Sol : relâcher Do ne doit pas les couper.
        let (mut e, mut l, log) = plugged(true);
        l.cmds.push(Cmd::Keys(Keys { chord: Some(0), ..Keys::default() })).ok().unwrap();
        for m in [[0x90, 60, 90], [0x90, 64, 90], [0x80, 60, 0]] {
            l.midi.push(m).unwrap();
        }
        run(&mut e, 200);
        let off: Vec<_> = log.lock().unwrap().iter().filter(|m| m[0] == 0x80).map(|m| m[1]).collect();
        assert_eq!(off, vec![60]);
    }

    /// Notes parties et notes encore en l'air.
    fn tally(log: &Arc<Mutex<Vec<[u8; 3]>>>) -> (Vec<u8>, i32) {
        let l = log.lock().unwrap();
        let on: Vec<u8> = l.iter().filter(|m| m[0] == 0x90).map(|m| m[1]).collect();
        let left = on.len() as i32 - l.iter().filter(|m| m[0] == 0x80).count() as i32;
        (on, left)
    }

    #[test]
    fn l_accord_tenu_dure_jusqu_au_suivant() {
        let (mut e, mut l, log) = plugged(true);
        let on = Keys { hold: true, ..Keys::default() };
        l.cmds.push(Cmd::Keys(on)).ok().unwrap();
        for m in [[0x90, 60, 90], [0x90, 64, 90], [0x80, 60, 0], [0x80, 64, 0]] {
            l.midi.push(m).unwrap();
        }
        run(&mut e, 4800);
        assert_eq!(tally(&log), (vec![60, 64], 2));
        l.midi.push([0x90, 65, 90]).unwrap();
        l.midi.push([0x90, 69, 90]).unwrap();
        run(&mut e, 4800);
        assert_eq!(tally(&log), (vec![60, 64, 65, 69], 2));
        // On coupe pendant qu'un doigt est encore là : seule sa note reste.
        l.midi.push([0x80, 65, 0]).unwrap();
        l.cmds.push(Cmd::Keys(Keys::default())).ok().unwrap();
        run(&mut e, 200);
        run(&mut e, 200);
        l.midi.push([0x80, 69, 0]).unwrap();
        run(&mut e, 200);
        assert_eq!(tally(&log).1, 0);
        // En split, la main droite reste libre.
        l.cmds.push(Cmd::Keys(Keys { top: 59, ..on })).ok().unwrap();
        for m in [[0x90, 48, 90], [0x90, 72, 90], [0x80, 48, 0], [0x80, 72, 0]] {
            l.midi.push(m).unwrap();
        }
        run(&mut e, 200);
        assert_eq!(tally(&log).1, 1);
        assert_eq!(log.lock().unwrap().last(), Some(&[0x80, 72, 0]));
    }

    #[test]
    fn l_arpege_suit_le_tempo_et_ne_laisse_rien() {
        for (way, want) in [(Way::Up, [60, 64, 67, 60]), (Way::Down, [67, 64, 60, 67]), (Way::Both, [60, 64, 67, 64])] {
            let (mut e, mut l, log) = plugged(true);
            let k = Keys { arp: Arp { on: true, way, rate: 2, octaves: 1 }, ..Keys::default() };
            l.cmds.push(Cmd::Keys(k)).ok().unwrap();
            for n in [64, 60, 67] {
                l.midi.push([0x90, n, 90]).unwrap();
            }
            let half = (48_000.0 * 60.0 / e.bpm / 2.0) as usize;
            // Quatre coups : la première note part tout de suite, jamais deux à la fois.
            run(&mut e, half * 4 - 1000);
            let (on, left) = tally(&log);
            assert_eq!(on, want, "{way:?}");
            assert!((0..=1).contains(&left));
            // Transposer en route, puis lever les mains : tout s'arrête.
            l.cmds.push(Cmd::Keys(Keys { shift: 2, ..k })).ok().unwrap();
            run(&mut e, half);
            for n in [60, 64, 67] {
                l.midi.push([0x80, n, 0]).unwrap();
            }
            run(&mut e, half);
            assert_eq!(tally(&log).1, 0);
            let n = tally(&log).0.len();
            run(&mut e, half * 3);
            assert_eq!(tally(&log).0.len(), n);
            // Couper l'arpège doigts posés, puis les lever.
            l.midi.push([0x90, 60, 90]).unwrap();
            run(&mut e, half / 2);
            l.cmds.push(Cmd::Keys(Keys::default())).ok().unwrap();
            l.midi.push([0x80, 60, 0]).unwrap();
            run(&mut e, half);
            assert_eq!(tally(&log).1, 0);
        }
    }

    #[test]
    fn la_molette_glisse_sans_marche_et_revient_juste() {
        let (mut e, mut l, log) = plugged(true);
        l.midi.push([0xE0, 127, 127]).unwrap();
        run(&mut e, 4800);
        l.midi.push([0xE0, 0, 64]).unwrap();
        run(&mut e, 4800);
        let v: Vec<i32> = log.lock().unwrap().iter().map(|m| m[1] as i32 | (m[2] as i32) << 7).collect();
        assert_eq!((v.iter().max(), v.last()), (Some(&16383), Some(&8192)));
        assert!(v.len() > 10 && v.windows(2).all(|w| (w[0] - w[1]).abs() < 3400));
    }

    #[test]
    fn clavier_partage_et_pedale_suivent_l_instrument() {
        let (mut e, mut l, log) = plugged(false);
        l.midi.push([0xB0, 64, 127]).unwrap();
        run(&mut e, 200);
        l.cmds.push(Cmd::Use(Use { low: 0, high: 59, shift: 12, ..Use::new(5, true, 1.0) })).ok().unwrap();
        run(&mut e, 200);
        l.midi.push([0x90, 60, 100]).unwrap(); // à droite du partage : pas pour lui
        l.midi.push([0x90, 59, 100]).unwrap();
        run(&mut e, 200);
        assert_eq!(*log.lock().unwrap(), vec![[0xB0, 64, 127], [0x90, 71, 100]]);
    }

    #[test]
    fn la_sostenuto_ne_tient_que_les_notes_deja_la() {
        let (mut e, mut l, log) = plugged(true);
        for m in [[0x90, 48, 100], [0xB0, 66, 127], [0x90, 60, 100], [0x80, 60, 0], [0x80, 48, 0]] {
            l.midi.push(m).unwrap();
            run(&mut e, 200);
        }
        let notes = |log: &Arc<Mutex<Vec<[u8; 3]>>>| log.lock().unwrap().iter().filter(|m| m[0] < 0xB0).copied().collect::<Vec<_>>();
        assert_eq!(notes(&log), vec![[0x90, 48, 100], [0x90, 60, 100], [0x80, 60, 0]]);
        assert!(l.status.pedals().1);
        l.midi.push([0xB0, 66, 0]).unwrap();
        run(&mut e, 200);
        assert_eq!(notes(&log).last().map(|m| (m[0], m[1])), Some((0x80, 48)));
        assert!(!l.status.pedals().1 && l.status.keys() == 0);
    }

    #[test]
    fn en_split_seule_la_main_gauche_plaque_des_accords() {
        for (chord, n) in [(true, 3), (false, 1)] {
            let (mut e, mut l, log) = plugged(true);
            l.cmds.push(Cmd::Use(Use { chord, ..Use::new(5, true, 1.0) })).ok().unwrap();
            l.cmds.push(Cmd::Keys(Keys { chord: Some(0), ..Keys::default() })).ok().unwrap();
            run(&mut e, 200);
            l.midi.push([0x90, 60, 100]).unwrap();
            run(&mut e, 200);
            assert_eq!(log.lock().unwrap().iter().filter(|m| m[0] == 0x90).count(), n);
        }
    }

    #[test]
    fn cutoff_neutre_ne_touche_a_rien_et_bouge_dans_le_bon_sens() {
        // Énergie d'un aigu à 6 kHz après le réglage.
        let level = |cut: f32, res: f32| {
            let mut t = crate::fx::Tone::new();
            (t.cut_to, t.res_to) = (cut, res);
            let (mut sum, mut same) = (0.0, true);
            for b in 0..200usize {
                let mut x: Vec<[f32; 2]> = (0..240).map(|i| [((b * 240 + i) as f32 * 6000.0 * std::f32::consts::TAU / 48000.0).sin() * 0.3; 2]).collect();
                let y = x.clone();
                t.run(&mut x);
                same &= x == y;
                if b > 100 {
                    sum += x.iter().map(|s| s[0] * s[0]).sum::<f32>();
                }
            }
            assert!(sum.is_finite());
            (sum, same)
        };
        let (flat, same) = level(0.0, 0.0);
        assert!(same);
        assert!(level(-0.8, 0.0).0 < flat * 0.1, "plus sombre");
        assert!(level(0.8, 0.0).0 > flat * 1.5, "plus brillant");
        assert!(level(-1.0, 1.0).0.is_finite());
    }

    #[test]
    fn huit_boucles_fortes_ne_saturent_pas_et_tiennent_dans_le_temps() {
        let (mut e, mut l) = Engine::new();
        let mut s = scene(1, 100.0);
        for i in 0..8 {
            let mut d = tone(i as u32, 0.9);
            d.free = i > 5;
            put(&mut s, i, d);
        }
        s.pad = PadSet { on: true, key: 2, timbre: 1, gain: 0.7 };
        s.reverb = 0.8;
        s.echo = 0.5;
        s.filter = -0.3;
        l.cmds.push(Cmd::Scene(s, Quantize::Mesure)).ok().unwrap();
        let t = std::time::Instant::now();
        let o = run(&mut e, 480_000);
        println!("10 s de son calculées en {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        assert!(o.iter().all(|v| v.abs() <= 1.0 && v.is_finite()));
    }
}
