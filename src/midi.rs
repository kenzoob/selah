//! Claviers MIDI : tous branchés d'office, repris tout seuls après un débranchement.
//! Leurs boutons s'apprennent : on choisit une action, on appuie, c'est retenu.

use crate::model::{Act, Bind};
use midir::{MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};
use std::collections::HashMap;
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
}

#[derive(Default)]
struct Shared {
    binds: Vec<Bind>,
    learn: Option<Act>,
    /// Dernier changement de son envoyé : certains claviers le renvoient aussitôt.
    sent: Option<Instant>,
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
}

impl Ear {
    fn new(port: String, shared: Arc<Mutex<Shared>>) -> Self {
        Self { port, shared, taken: Box::new([false; 2048]), buttons: HashMap::new(), bank: [0; 16] }
    }

    /// Rend l'ordre reconnu, et le message à passer aux instruments.
    fn hear(&mut self, now: Instant, msg: &[u8]) -> (Option<Event>, Option<[u8; 3]>) {
        let Some(&s) = msg.first() else { return (None, None) };
        let m = [s, msg.get(1).copied().unwrap_or(0) & 127, msg.get(2).copied().unwrap_or(0) & 127];
        let (kind, chan) = (s & 0xF0, s & 0x0F);
        let mut sh = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        let mut bind = Bind { port: self.port.clone(), kind, chan, num: m[1], bank: 0, act: Act::Play };
        let note = chan as usize * 128 + m[1] as usize;
        match kind {
            0x80 | 0x90 if kind == 0x80 || m[2] == 0 => {
                let taken = std::mem::take(&mut self.taken[note]);
                return (None, (!taken).then_some(m));
            }
            0x90 => {}
            0xB0 => {
                match m[1] {
                    0 => self.bank[chan as usize] = (m[2] as u16) << 7 | self.bank[chan as usize] & 127,
                    32 => self.bank[chan as usize] = self.bank[chan as usize] & !127 | m[2] as u16,
                    _ => {}
                }
                // Banques et messages de service ne sont jamais des boutons.
                if matches!(m[1], 0 | 32 | 120..) {
                    return (None, Some(m));
                }
            }
            0xC0 => bind.bank = self.bank[chan as usize],
            0xF0 if matches!(s, 0xFA..=0xFC) => (bind.kind, bind.chan, bind.num) = (0xFA, 0, 0),
            0xF0 => return (None, None),
            _ => return (None, Some(m)),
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
                0xC0 if sh.sent.is_some_and(|t| now - t < Duration::from_millis(400)) => (None, None),
                0xC0 => (Some(Event::Program(bind.bank, m[1])), None),
                0xF0 => (None, None),
                _ => (None, Some(m)),
            };
        };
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
        }
    }

    fn shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn on(&self, port: &str) -> bool {
        self.conns.contains_key(port)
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
            let mut ear = Ear::new(n.clone(), self.shared.clone());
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
                    }
                },
                (),
            );
            if let Ok(c) = conn {
                self.conns.insert(n, c);
            }
        }
        self.conns.retain(|n, _| names.contains(n) && !refused.contains(n));
        self.ports = names;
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
        (Ear::new("Clavier".into(), s.clone()), s)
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
        assert_eq!(e.hear(t, &[0x90, 60, 90]), (None, Some([0x90, 60, 90])));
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
