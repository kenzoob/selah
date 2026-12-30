//! Claviers MIDI : tous branchés d'office, repris tout seuls après un débranchement.
//! Leurs boutons s'apprennent : on choisit une action, on appuie, c'est retenu.

use crate::clavier;
use crate::model::{Act, Bind};
use midir::{MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq, Debug)]
pub enum Event {
    /// Un bouton appris ; la valeur (0 à 1) ne sert qu'aux curseurs.
    Act(Act, f32),
    Learned(Bind),
    /// Changement de son qu'aucun bouton appris n'explique : banque, numéro.
    Program(u16, u8),
    /// Un clavier dit qui il est.
    Identity(String, Vec<u8>),
    /// Une touche plus basse ou plus haute que toutes celles déjà jouées sur ce clavier.
    Reach(String, u8),
    /// Une molette qui ne règle rien de connu, et sa valeur.
    Knob(Bind, u8),
}

/// Ce qu'il faut savoir d'un clavier pour bien l'écouter.
#[derive(Default)]
struct Traits {
    /// Seules les mains comptent : l'accompagnement (canaux 9 à 16) se tait, le reste est réuni.
    solo: AtomicBool,
    /// La pédale marche à l'envers.
    flip: AtomicBool,
}

#[derive(Default)]
struct Shared {
    binds: Vec<Bind>,
    learn: Option<Act>,
    /// Dernier changement de son envoyé : certains claviers le renvoient aussitôt.
    sent: Option<Instant>,
    /// Dernier clavier joué.
    last: Option<String>,
}

/// Au-delà, un bouton qui retombe à zéro est un interrupteur qu'on a rappuyé.
const HOLD: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Default)]
struct Button {
    down: Option<Instant>,
    /// A déjà renvoyé zéro en se relâchant : ce n'est pas un interrupteur.
    springs: bool,
}

/// L'écoute d'un port : sépare ce qui se joue de ce qui commande.
struct Ear {
    port: String,
    shared: Arc<Mutex<Shared>>,
    /// Notes prises par un bouton : leur relâchement ne va pas aux instruments.
    taken: Box<[bool; 16 * 128]>,
    buttons: HashMap<(u8, u8), Button>,
    bank: [u16; 16],
    traits: Arc<Traits>,
    /// Canaux qui tiennent chaque touche, et celui qui l'a jouée.
    down: Box<[(u16, u8); 128]>,
    seen: (u8, u8),
    /// Dernier changement de son : le clavier envoie ses réglages d'usine dans la foulée.
    voiced: Option<Instant>,
}

/// Les réglages que tout clavier appelle par le même numéro.
fn usual(cc: u8, v: u8) -> Option<Event> {
    // 64 est le milieu : le son tel qu'il est.
    let from_middle = |v: u8| ((v as f32 - 64.0) / 63.0).clamp(-1.0, 1.0);
    Some(match cc {
        74 => Event::Act(Act::Cutoff, from_middle(v) * 0.5 + 0.5),
        71 => Event::Act(Act::Resonance, from_middle(v).max(0.0)),
        91 => Event::Act(Act::KeysReverb, v as f32 / 127.0),
        _ => return None,
    })
}
/// Numéros que les instruments comprennent d'eux-mêmes ; les autres sont des boutons libres.
fn played(cc: u8) -> bool {
    matches!(cc, 0..=2 | 4..=8 | 10 | 11 | 32..=69 | 72 | 73 | 75..=79 | 84 | 91..=93 | 96..=101 | 120..)
}

impl Ear {
    fn new(port: String, shared: Arc<Mutex<Shared>>, traits: Arc<Traits>) -> Self {
        Self {
            port,
            shared,
            taken: Box::new([false; 2048]),
            buttons: HashMap::new(),
            bank: [0; 16],
            traits,
            down: Box::new([(0, 0); 128]),
            seen: (127, 0),
            voiced: None,
        }
    }

    /// Dernier tri avant les instruments : une touche ne sonne qu'une fois, même si le clavier
    /// l'envoie sur deux canaux parce qu'il superpose lui-même deux sons.
    fn play(&mut self, m: [u8; 3]) -> Option<[u8; 3]> {
        let (kind, mut chan) = (m[0] & 0xF0, m[0] & 15);
        if self.traits.solo.load(Relaxed) {
            if chan > 7 {
                return None;
            }
            chan = 0;
        }
        let mut m = [kind | chan, m[1], m[2]];
        if kind == 0xB0 && m[1] == 64 && self.traits.flip.load(Relaxed) {
            m[2] = 127 - m[2];
        }
        Some(m)
    }
    fn press(&mut self, m: [u8; 3]) -> Option<[u8; 3]> {
        let raw = m[0] & 15;
        let m = self.play(m)?;
        // Les pads de batterie (canal 10) ne doublent aucune touche.
        if raw == 9 {
            return Some(m);
        }
        let d = &mut self.down[m[1] as usize];
        // La même touche rejouée sur son canal (relâchement perdu) sonne ; un doublon, non.
        let twin = d.0 & !(1 << raw) != 0;
        d.0 |= 1 << raw;
        if twin {
            return None;
        }
        d.1 = m[0] & 15;
        Some(m)
    }
    fn release(&mut self, m: [u8; 3]) -> Option<[u8; 3]> {
        let raw = m[0] & 15;
        let m = self.play(m)?;
        if raw == 9 {
            return Some(m);
        }
        let d = &mut self.down[m[1] as usize];
        d.0 &= !(1 << raw);
        (d.0 == 0).then_some([m[0] & 0xF0 | d.1, m[1], m[2]])
    }

    /// Rend l'ordre reconnu, et le message à passer aux instruments.
    fn hear(&mut self, now: Instant, msg: &[u8]) -> (Option<Event>, Option<[u8; 3]>) {
        let Some(&s) = msg.first() else { return (None, None) };
        if s == 0xF0 {
            let reply = msg.len() > 5 && msg[1] == 0x7E && msg[3..5] == [6, 2];
            return (reply.then(|| Event::Identity(self.port.clone(), msg.to_vec())), None);
        }
        let m = [s, msg.get(1).copied().unwrap_or(0) & 127, msg.get(2).copied().unwrap_or(0) & 127];
        let (kind, chan) = (s & 0xF0, s & 0x0F);
        let shared = self.shared.clone();
        let mut sh = shared.lock().unwrap_or_else(|e| e.into_inner());
        let mut bind = Bind { port: self.port.clone(), kind, chan, num: m[1], bank: 0, act: Act::Play };
        let note = chan as usize * 128 + m[1] as usize;
        match kind {
            0x80 | 0x90 if kind == 0x80 || m[2] == 0 => {
                let taken = std::mem::take(&mut self.taken[note]);
                return (None, if taken { None } else { self.release(m) });
            }
            0x90 => {}
            0xB0 => {
                match m[1] {
                    0 => self.bank[chan as usize] = (m[2] as u16) << 7 | self.bank[chan as usize] & 127,
                    32 => self.bank[chan as usize] = self.bank[chan as usize] & !127 | m[2] as u16,
                    _ => {}
                }
                // Banques et messages de service ne sont jamais des boutons.
                if matches!(m[1], 0 | 32) {
                    self.voiced = Some(now);
                }
                if matches!(m[1], 0 | 32 | 120..) {
                    return (None, self.play(m));
                }
            }
            0xC0 => {
                self.voiced = Some(now);
                bind.bank = self.bank[chan as usize];
            }
            0xF0 if matches!(s, 0xFA..=0xFC) => (bind.kind, bind.chan, bind.num) = (0xFA, 0, 0),
            0xF0 => return (None, None),
            _ => return (None, self.play(m)),
        }
        if let Some(act) = sh.learn {
            let wheel = kind == 0xB0;
            if (act.analog() && !wheel) || (wheel && m[2] == 0) {
                return (None, None);
            }
            bind.act = act;
            sh.learn = None;
            if kind == 0x90 {
                self.taken[note] = true;
            }
            if wheel {
                self.buttons.insert((chan, m[1]), Button { down: Some(now), springs: false });
            }
            return (Some(Event::Learned(bind)), None);
        }
        let Some(act) = sh.binds.iter().find(|b| b.same_button(&bind)).map(|b| b.act) else {
            return match kind {
                // Un style qui démarre change les sons de l'accompagnement, pas celui des mains.
                0xB0 | 0xC0 if chan > 7 && self.traits.solo.load(Relaxed) => (None, None),
                0xC0 if sh.sent.is_some_and(|t| now - t < Duration::from_millis(400)) => (None, None),
                0xC0 => (Some(Event::Program(bind.bank, m[1])), None),
                0xF0 => (None, None),
                0xB0 => {
                    if let Some(e) = usual(m[1], m[2]) {
                        let dump = self.voiced.is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(300));
                        return ((!dump && self.play(m).is_some()).then_some(e), None);
                    }
                    ((!played(m[1])).then_some(Event::Knob(bind, m[2])), self.play(m))
                }
                _ => {
                    if sh.last.as_deref() != Some(&self.port) {
                        sh.last = Some(self.port.clone());
                    }
                    let play = self.press(m);
                    let out = play.is_some() && (m[1] < self.seen.0 || m[1] > self.seen.1);
                    if out {
                        self.seen = (self.seen.0.min(m[1]), self.seen.1.max(m[1]));
                    }
                    (out.then(|| Event::Reach(self.port.clone(), m[1])), play)
                }
            };
        };
        // Droit aux instruments, sans passer par l'écran : une molette de pitch ne supporte aucun retard.
        if matches!(act, Act::Pitch | Act::PitchUp) {
            let x = m[2] as u16;
            let v = match act {
                Act::PitchUp => 8192 + x * 64 + x / 2,
                _ if x <= 64 => x * 128,
                _ => 8192 + (x - 64) * 130,
            };
            return (None, self.play([0xE0 | chan, (v & 127) as u8, (v >> 7) as u8]));
        }
        if act.analog() {
            return (Some(Event::Act(act, m[2] as f32 / 127.0)), None);
        }
        let press = match kind {
            0x90 => {
                self.taken[note] = true;
                true
            }
            0xB0 => {
                let b = self.buttons.entry((chan, m[1])).or_default();
                if m[2] >= 64 {
                    b.down.replace(now).is_none()
                } else if let Some(t) = b.down.take() {
                    b.springs |= now - t < HOLD;
                    !b.springs
                } else {
                    false
                }
            }
            _ => true,
        };
        (press.then_some(Event::Act(act, 1.0)), None)
    }
}

pub struct Midi {
    conns: HashMap<String, MidiInputConnection<()>>,
    /// Tous les ports vus, branchés ou refusés.
    pub ports: Vec<String>,
    /// Sorties vues.
    pub outs: Vec<String>,
    to: Option<(String, MidiOutputConnection)>,
    next: Instant,
    out: Arc<Mutex<rtrb::Producer<[u8; 3]>>>,
    shared: Arc<Mutex<Shared>>,
    events: Sender<Event>,
    wake: eframe::egui::Context,
    traits: HashMap<String, Arc<Traits>>,
    /// Un clavier imaginaire, pour les captures d'écran.
    #[cfg(debug_assertions)]
    pub fake: Option<String>,
    /// Entrées branchées à qui on n'a pas encore demandé leur nom.
    ask: Vec<String>,
}

/// Deux claviers identiques portent le même nom.
fn unique(names: &[String], base: String) -> String {
    let (mut n, mut k) = (base.clone(), 2);
    while names.contains(&n) {
        n = format!("{base} ({k})");
        k += 1;
    }
    n
}

impl Midi {
    pub fn new(out: rtrb::Producer<[u8; 3]>, events: Sender<Event>, wake: eframe::egui::Context) -> Self {
        Self {
            conns: HashMap::new(),
            ports: vec![],
            outs: vec![],
            to: None,
            next: Instant::now(),
            out: Arc::new(Mutex::new(out)),
            shared: Default::default(),
            events,
            wake,
            traits: HashMap::new(),
            #[cfg(debug_assertions)]
            fake: None,
            ask: vec![],
        }
    }

    fn shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn on(&self, port: &str) -> bool {
        #[cfg(debug_assertions)]
        if self.fake.as_deref() == Some(port) {
            return true;
        }
        self.conns.contains_key(port)
    }

    /// Le dernier clavier joué, sinon le premier branché.
    pub fn main_port(&self) -> Option<String> {
        #[cfg(debug_assertions)]
        if self.fake.is_some() {
            return self.fake.clone();
        }
        let last = self.shared().last.clone().filter(|p| self.on(p));
        last.or_else(|| self.ports.iter().find(|p| self.on(p) && !clavier::virtual_port(p)).cloned())
    }
    pub fn set_traits(&self, port: &str, solo: bool, flip: bool) {
        if let Some(t) = self.traits.get(port) {
            t.solo.store(solo, Relaxed);
            t.flip.store(flip, Relaxed);
        }
    }

    pub fn set_binds(&self, b: &[Bind]) {
        self.shared().binds = b.to_vec();
    }
    /// Le prochain bouton appuyé fera `act`. `None` : on laisse tomber.
    pub fn learn(&self, act: Option<Act>) {
        self.shared().learn = act;
    }
    pub fn learning(&self) -> Option<Act> {
        self.shared().learn
    }

    /// Une note jouée à l'écran ou sur le clavier du PC suit le même chemin.
    pub fn send(&self, m: [u8; 3]) {
        if let Ok(mut o) = self.out.lock() {
            let _ = o.push(m);
        }
    }

    /// Demande un son à l'appareil branché sur la sortie MIDI.
    pub fn program(&mut self, n: u8) {
        if let Some((_, c)) = &mut self.to {
            self.shared.lock().unwrap_or_else(|e| e.into_inner()).sent = Some(Instant::now());
            let _ = c.send(&[0xC0, n & 127]);
        }
    }

    /// À appeler souvent : ne regarde vraiment les ports que toutes les deux secondes.
    pub fn refresh(&mut self, refused: &[String], to: Option<&str>) {
        if self.to.as_ref().map(|t| t.0.as_str()) != to && (to.is_none() || self.outs.iter().any(|o| Some(o.as_str()) == to)) {
            self.to = to.and_then(|n| Some((n.to_string(), connect(n)?)));
        }
        if Instant::now() < self.next {
            return;
        }
        self.next = Instant::now() + Duration::from_secs(2);
        if let Ok(m) = MidiOutput::new("Selah") {
            let mut names = vec![];
            for p in &m.ports() {
                if let Ok(n) = m.port_name(p) {
                    names.push(unique(&names, n));
                }
            }
            self.to.take_if(|t| !names.contains(&t.0));
            self.outs = names;
        }
        let Ok(m) = MidiInput::new("Selah") else { return };
        let mut names = vec![];
        for p in &m.ports() {
            let Ok(n) = m.port_name(p) else { continue };
            let n = unique(&names, n);
            names.push(n.clone());
            if self.conns.contains_key(&n) || refused.contains(&n) {
                continue;
            }
            let Ok(input) = MidiInput::new("Selah") else { continue };
            let (out, events, wake) = (self.out.clone(), self.events.clone(), self.wake.clone());
            let mut ear = {
                let t = self.traits.entry(n.clone()).or_default();
                Ear::new(n.clone(), self.shared.clone(), t.clone())
            };
            let conn = input.connect(
                p,
                "Selah",
                move |_, msg, _| {
                    let (event, play) = ear.hear(Instant::now(), msg);
                    if let Some(e) = event {
                        let _ = events.send(e);
                        wake.request_repaint();
                    }
                    if let Some(m) = play
                        && let Ok(mut o) = out.lock()
                    {
                        let _ = o.push(m);
                        drop(o);
                        // Les touches et les pédales s'allument à l'écran.
                        if matches!(m[0] & 0xF0, 0x80 | 0x90) || m[1] == 64 {
                            wake.request_repaint();
                        }
                    }
                },
                (),
            );
            if let Ok(c) = conn {
                self.ask.push(n.clone());
                self.conns.insert(n, c);
            }
        }
        self.conns.retain(|n, _| names.contains(n) && !refused.contains(n));
        self.ports = names;
        self.introduce();
    }

    /// Demande leur nom aux claviers qui viennent d'arriver, par leur prise d'écoute.
    fn introduce(&mut self) {
        for port in std::mem::take(&mut self.ask) {
            let key = clavier::pair(&port);
            if clavier::virtual_port(&port) {
                continue;
            }
            match &mut self.to {
                Some((n, c)) if clavier::pair(n) == key => {
                    let _ = c.send(&clavier::WHO);
                }
                _ => {
                    let Some(out) = self.outs.iter().find(|o| clavier::pair(o) == key).cloned() else { continue };
                    // Ouvrir une prise peut prendre du temps : jamais pendant qu'on dessine.
                    std::thread::spawn(move || {
                        if let Some(mut c) = connect(&out) {
                            let _ = c.send(&clavier::WHO);
                            std::thread::sleep(Duration::from_millis(200));
                        }
                    });
                }
            }
        }
    }
}

fn connect(name: &str) -> Option<MidiOutputConnection> {
    let m = MidiOutput::new("Selah").ok()?;
    let mut names = vec![];
    let mut port = None;
    for p in m.ports() {
        let n = unique(&names, m.port_name(&p).ok()?);
        if n == name {
            port = Some(p);
        }
        names.push(n);
    }
    m.connect(&port?, "Selah").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ear() -> (Ear, Arc<Mutex<Shared>>) {
        let s: Arc<Mutex<Shared>> = Default::default();
        (Ear::new("Clavier".into(), s.clone(), Default::default()), s)
    }
    fn teach(e: &mut Ear, s: &Arc<Mutex<Shared>>, act: Act, now: Instant, msg: &[u8]) -> bool {
        s.lock().unwrap().learn = Some(act);
        let (ev, play) = e.hear(now, msg);
        assert!(play.is_none());
        let Some(Event::Learned(b)) = ev else { return false };
        s.lock().unwrap().binds.push(b);
        true
    }

    #[test]
    fn un_bouton_appris_commande_et_ne_joue_plus() {
        let (mut e, s) = ear();
        let t = Instant::now();
        assert_eq!(e.hear(t, &[0x90, 60, 90]), (Some(Event::Reach("Clavier".into(), 60)), Some([0x90, 60, 90])));
        assert_eq!(e.hear(t, &[0x80, 60, 0]), (None, Some([0x80, 60, 0])));
        // Un pad qui envoie une note.
        assert!(teach(&mut e, &s, Act::Voice(2), t, &[0x99, 36, 100]));
        assert_eq!(e.hear(t, &[0x89, 36, 0]), (None, None));
        assert_eq!(e.hear(t, &[0x99, 36, 100]), (Some(Event::Act(Act::Voice(2), 1.0)), None));
        assert_eq!(e.hear(t, &[0x99, 36, 0]), (None, None));
        // La même note sur un autre canal continue de jouer.
        assert_eq!(e.hear(t, &[0x90, 36, 80]).1, Some([0x90, 36, 80]));
    }

    #[test]
    fn tout_clavier_regle_le_son_sans_rien_apprendre() {
        let (mut e, s) = ear();
        let t = Instant::now();
        let act = |r: (Option<Event>, Option<[u8; 3]>)| match r {
            (Some(Event::Act(a, v)), None) => (a, v),
            r => panic!("{r:?}"),
        };
        assert_eq!(act(e.hear(t, &[0xB0, 74, 64])), (Act::Cutoff, 0.5));
        assert_eq!(act(e.hear(t, &[0xB0, 74, 0])), (Act::Cutoff, 0.0));
        assert_eq!(act(e.hear(t, &[0xB3, 71, 127])), (Act::Resonance, 1.0));
        assert_eq!(act(e.hear(t, &[0xB0, 71, 20])), (Act::Resonance, 0.0));
        assert_eq!(act(e.hear(t, &[0xB0, 91, 127])), (Act::KeysReverb, 1.0));
        // Molette, expression et pédales restent aux instruments ; un numéro libre se signale.
        for cc in [1u8, 7, 11, 64, 66, 67, 72, 73, 93] {
            assert_eq!(e.hear(t, &[0xB0, cc, 30]), (None, Some([0xB0, cc, 30])));
        }
        let (Some(Event::Knob(b, 30)), Some(_)) = e.hear(t, &[0xB0, 22, 30]) else { panic!() };
        assert_eq!((b.kind, b.num), (0xB0, 22));
        // Ce que le clavier envoie de lui-même en changeant de son ne dérègle rien.
        e.hear(t, &[0xC0, 5]);
        assert_eq!(e.hear(t, &[0xB0, 74, 90]), (None, None));
        assert_eq!(act(e.hear(t + Duration::from_secs(1), &[0xB0, 74, 127])), (Act::Cutoff, 1.0));
        // Un bouton appris passe avant l'usage.
        assert!(teach(&mut e, &s, Act::VolKeys, t, &[0xB0, 74, 50]));
        assert_eq!(act(e.hear(t, &[0xB0, 74, 127])), (Act::VolKeys, 1.0));
        // Sa réponse à « qui es-tu ? » arrive ; les autres messages longs, non.
        let who = [0xF0, 0x7E, 0x7F, 6, 2, 0x43, 0, 0x44, 1, 1, 0, 0, 0, 0, 0xF7];
        assert_eq!(e.hear(t, &who), (Some(Event::Identity("Clavier".into(), who.to_vec())), None));
        assert_eq!(e.hear(t, &[0xF0, 0x43, 0x10, 0xF7]), (None, None));
    }

    #[test]
    fn une_touche_ne_sonne_qu_une_fois_et_l_accompagnement_se_tait() {
        let (mut e, s) = ear();
        let t = Instant::now();
        // Le clavier superpose deux sons : même touche sur deux canaux.
        assert_eq!(e.hear(t, &[0x90, 60, 90]).1, Some([0x90, 60, 90]));
        assert_eq!(e.hear(t, &[0x91, 60, 90]).1, None);
        assert_eq!(e.hear(t, &[0x80, 60, 0]).1, None);
        assert_eq!(e.hear(t, &[0x81, 60, 0]).1, Some([0x80, 60, 0]));
        assert_eq!(e.hear(t, &[0x91, 60, 90]).1, Some([0x91, 60, 90]));
        assert_eq!(e.hear(t, &[0x81, 60, 0]).1, Some([0x81, 60, 0]));
        e.traits.solo.store(true, Relaxed);
        assert_eq!(e.hear(t, &[0x99, 36, 90]), (None, None));
        assert_eq!(e.hear(t, &[0xCA, 5]), (None, None));
        assert_eq!(e.hear(t, &[0xBA, 74, 5]), (None, None));
        assert_eq!(e.hear(t, &[0x92, 40, 90]).1, Some([0x90, 40, 90]));
        assert_eq!(e.hear(t, &[0x82, 40, 0]).1, Some([0x80, 40, 0]));
        // Un bouton appris sur ces canaux marche quand même.
        assert!(teach(&mut e, &s, Act::Play, t, &[0x99, 37, 90]));
        assert_eq!(e.hear(t, &[0x99, 37, 90]).0, Some(Event::Act(Act::Play, 1.0)));
        e.traits.flip.store(true, Relaxed);
        assert_eq!(e.hear(t, &[0xB0, 64, 0]).1, Some([0xB0, 64, 127]));
    }

    #[test]
    fn bouton_a_ressort_et_interrupteur() {
        let (mut e, s) = ear();
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let play = Some(Event::Act(Act::Play, 1.0));
        assert!(teach(&mut e, &s, Act::Play, t, &[0xB0, 20, 127]));
        // Il se relâche vite : bouton à ressort, le retour à zéro ne compte pas, même tenu longtemps.
        assert_eq!(e.hear(at(200), &[0xB0, 20, 0]), (None, None));
        assert_eq!(e.hear(at(900), &[0xB0, 20, 127]).0, play);
        assert_eq!(e.hear(at(9000), &[0xB0, 20, 0]).0, None);
        // Un interrupteur envoie zéro à l'appui suivant : il compte.
        assert!(teach(&mut e, &s, Act::Click, t, &[0xB0, 21, 127]));
        assert_eq!(e.hear(at(5000), &[0xB0, 21, 0]).0, Some(Event::Act(Act::Click, 1.0)));
        assert_eq!(e.hear(at(8000), &[0xB0, 21, 127]).0, Some(Event::Act(Act::Click, 1.0)));
    }

    #[test]
    fn n_importe_quelle_molette_fait_le_pitch() {
        let t = Instant::now();
        let bend = |m: Option<[u8; 3]>| m.map(|m| (m[0], m[1] as i32 | (m[2] as i32) << 7));
        // À ressort : juste au milieu, tout en bas, tout en haut. Sans ressort : juste en bas.
        for (act, want) in [(Act::Pitch, [(0, 0), (64, 8192), (127, 16382)]), (Act::PitchUp, [(0, 8192), (64, 12320), (127, 16383)])] {
            let (mut e, s) = ear();
            assert!(teach(&mut e, &s, act, t, &[0xB0, 1, 50]));
            for (x, v) in want {
                let (ev, play) = e.hear(t, &[0xB0, 1, x]);
                assert_eq!((ev, bend(play)), (None, Some((0xE0, v))), "{act:?} {x}");
            }
        }
    }

    #[test]
    fn curseur_programme_et_depart() {
        let (mut e, s) = ear();
        let t = Instant::now();
        // Une note ne peut pas régler un volume : l'apprentissage continue d'attendre.
        assert!(!teach(&mut e, &s, Act::VolKeys, t, &[0x90, 60, 90]));
        assert!(teach(&mut e, &s, Act::VolKeys, t, &[0xB0, 7, 50]));
        assert_eq!(e.hear(t, &[0xB0, 7, 127]), (Some(Event::Act(Act::VolKeys, 1.0)), None));
        // La pédale et la modulation restent aux instruments.
        assert_eq!(e.hear(t, &[0xB0, 64, 127]).1, Some([0xB0, 64, 127]));
        // Deux boutons de son ne diffèrent parfois que par la banque.
        for (bank, act) in [(0u8, Act::Voice(0)), (8, Act::Voice(1))] {
            s.lock().unwrap().learn = Some(act);
            assert!(e.hear(t, &[0xB0, 0, bank]).0.is_none());
            assert!(e.hear(t, &[0xB0, 32, 0]).0.is_none());
            assert!(teach(&mut e, &s, act, t, &[0xC0, 4]));
        }
        assert_eq!(e.hear(t, &[0xC0, 4]).0, Some(Event::Act(Act::Voice(1), 1.0)));
        e.hear(t, &[0xB0, 0, 0]);
        assert_eq!(e.hear(t, &[0xC0, 4]).0, Some(Event::Act(Act::Voice(0), 1.0)));
        assert_eq!(e.hear(t, &[0xC0, 3]).0, Some(Event::Program(0, 3)));
        // Notre propre demande renvoyée en écho ne change rien.
        s.lock().unwrap().sent = Some(t);
        assert_eq!(e.hear(t + Duration::from_millis(50), &[0xC0, 3]), (None, None));
        assert_eq!(e.hear(t, &[0xFA]), (None, None));
        assert!(teach(&mut e, &s, Act::Play, t, &[0xFA]));
        assert_eq!(e.hear(t, &[0xFC]).0, Some(Event::Act(Act::Play, 1.0)));
        assert_eq!(e.hear(t, &[0xF8]), (None, None));
    }
}
