//! Reconnaître n'importe quel clavier : ce qu'il répond quand on lui demande qui il est,
//! sinon ce que dit le nom de sa prise, et le reste en l'écoutant jouer.

use crate::model::NOTES;

/// La question que tout appareil MIDI est censé comprendre : « qui es-tu ? »
pub const WHO: [u8; 6] = [0xF0, 0x7E, 0x7F, 0x06, 0x01, 0xF7];

/// Un clavier branché.
#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub brand: Option<&'static str>,
    /// Nom de la prise, nettoyé. Vide quand il ne dit rien (« USB MIDI »).
    pub model: String,
    /// Nombre de touches annoncé par son nom.
    pub count: Option<u8>,
    /// Sa carte d'identité, qui ne change pas d'une prise USB à l'autre.
    pub code: Option<String>,
    /// Première et dernière touches, élargies dès qu'une note en sort.
    pub span: (u8, u8),
}

const SIZES: [(u8, u8, u8); 9] =
    [(25, 48, 72), (32, 41, 72), (37, 48, 84), (49, 36, 84), (61, 36, 96), (73, 28, 100), (76, 28, 103), (88, 21, 108), (128, 0, 127)];

/// Tailles proposées quand le clavier n'a rien dit.
pub fn sizes() -> impl Iterator<Item = (u8, (u8, u8))> {
    SIZES.iter().filter(|s| s.0 < 128).map(|s| (s.0, (s.1, s.2)))
}

/// Marques des appareils, d'après le numéro que leur donne la norme MIDI.
fn maker(id: &[u8]) -> Option<&'static str> {
    Some(match id {
        [0x01] => "Sequential",
        [0x04] => "Moog",
        [0x07] => "Kurzweil",
        [0x0F] => "Ensoniq",
        [0x10] => "Oberheim",
        [0x18] => "E-mu",
        [0x33] => "Nord",
        [0x40] => "Kawai",
        [0x41] => "Roland",
        [0x42] => "Korg",
        [0x43] => "Yamaha",
        [0x44] => "Casio",
        [0x47] => "Akai",
        [0, 0x00, 0x0E] => "Alesis",
        [0, 0x01, 0x05] => "M-Audio",
        [0, 0x01, 0x77] => "Nektar",
        [0, 0x20, 0x29] => "Novation",
        [0, 0x20, 0x32] => "Behringer",
        [0, 0x20, 0x33] => "Access",
        [0, 0x20, 0x3C] => "Elektron",
        [0, 0x20, 0x6B] => "Arturia",
        [0, 0x21, 0x09] => "Native Instruments",
        _ => return None,
    })
}

/// Débuts de mots qui trahissent une marque dans le nom d'une prise.
const HINTS: [(&str, &[&str]); 20] = [
    ("Yamaha", &["yamaha", "psr", "dgx", "modx", "montage", "motif", "portable grand", "digital keyboard", "ypt", "ez-", "np-", "clavinova", "cvp", "clp", "genos", "reface"]),
    ("Roland", &["roland", "fp-", "rd-", "juno", "fantom", "xps", "go:", "a-49", "a-88", "a-800", "jupiter", "e-x", "bk-", "edirol"]),
    ("Korg", &["korg", "kronos", "nautilus", "triton", "microkey", "nanokey", "krome", "kross", "pa1", "pa3", "pa4", "pa5", "pa6", "pa7", "pa9", "i3"]),
    ("Casio", &["casio", "ctk", "ct-", "privia", "px-", "wk-", "cdp"]),
    ("Kawai", &["kawai"]),
    ("Nord", &["nord", "clavia"]),
    ("Novation", &["novation", "launchkey", "impulse", "flkey", "launchpad"]),
    ("Arturia", &["arturia", "keylab", "minilab", "keystep", "microlab"]),
    ("Akai", &["akai", "mpk", "lpk", "mpc", "advance"]),
    ("M-Audio", &["m-audio", "keystation", "oxygen", "hammer 88", "axiom"]),
    ("Alesis", &["alesis", "vortex", "qx", "recital", "vi25", "vi49", "vi61"]),
    ("Native Instruments", &["native instruments", "komplete", "kontrol"]),
    ("Nektar", &["nektar", "impact", "panorama", "se25", "se49", "se61"]),
    ("Behringer", &["behringer", "umx", "deepmind", "motor"]),
    ("Studiologic", &["studiologic", "numa", "sl88", "sl73"]),
    ("Kurzweil", &["kurzweil"]),
    ("Dexibell", &["dexibell", "vivo"]),
    ("Medeli", &["medeli"]),
    ("PreSonus", &["presonus", "atom"]),
    ("Donner", &["donner"]),
];

/// Noms passe-partout : ils ne disent pas de quel modèle il s'agit.
const PLAIN: [&str; 14] = [
    "digital keyboard", "digital piano", "portable grand", "usb midi", "usb-midi", "usb midi device", "usb midi interface", "midi interface",
    "usb audio device", "midi", "usb device", "keyboard", "piano", "midi keyboard",
];

/// Retire ce que Windows, Linux et macOS ajoutent autour du nom d'un appareil.
fn clean(port: &str) -> String {
    let mut s = port.trim();
    // « MIDIIN2 (Launchkey 61) » : le vrai nom est entre parenthèses.
    let low = s.to_lowercase();
    if (low.starts_with("midiin") || low.starts_with("midiout"))
        && let (Some(a), Some(b)) = (s.find('('), s.rfind(')'))
        && a < b
    {
        s = s[a + 1..b].trim();
    }
    // Linux : « Clavier:Clavier MIDI 1 20:0 ».
    if let Some((_, b)) = s.split_once(':').filter(|(a, b)| !a.is_empty() && b.starts_with(a)) {
        s = b;
    }
    let mut w: Vec<&str> = s.split_whitespace().collect();
    if let Some(l) = w.first()
        && l.ends_with('-')
        && l[..l.len() - 1].parse::<u32>().is_ok()
    {
        // Windows : « 2- Digital Keyboard ».
        w.remove(0);
    }
    loop {
        let Some(l) = w.last().map(|l| l.to_lowercase()) else { break };
        let number = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit());
        let marker = (l.starts_with('(') && l.ends_with(')') && number(&l[1..l.len() - 1])) || l.split_once(':').is_some_and(|(a, b)| number(a) && number(b));
        let before = w.len().checked_sub(2).map(|i| w[i].to_lowercase());
        if marker || (w.len() > 1 && matches!(l.as_str(), "in" | "out" | "port" | "midi" | "input" | "output") && before.as_deref() != Some("usb")) {
            w.pop();
        } else if number(&l) && l.len() < 2 && before.is_some_and(|b| matches!(b.as_str(), "midi" | "port" | "in" | "out")) {
            w.pop();
        } else {
            break;
        }
    }
    w.join(" ")
}

/// Deux prises d'un même appareil, son entrée et sa sortie, donnent la même clé.
pub fn pair(port: &str) -> String {
    let twin = port.trim().rsplit_once(" (").filter(|(_, n)| n.trim_end_matches(')').parse::<u8>().is_ok()).map_or("", |t| t.1);
    format!("{}{}", clean(port).to_lowercase(), twin)
}

/// Prises internes de l'ordinateur : ce ne sont pas des claviers.
pub fn virtual_port(port: &str) -> bool {
    let l = port.to_lowercase();
    ["loopmidi", "midi through", "microsoft gs", "iac ", "virtual", "loopbe", "rtpmidi"].iter().any(|w| l.contains(w))
}

impl Board {
    pub fn from_port(port: &str) -> Self {
        let model = clean(port);
        let low = model.to_lowercase();
        let start = |w: &str| low.match_indices(w).any(|(i, _)| i == 0 || !low.as_bytes()[i - 1].is_ascii_alphanumeric());
        let brand = HINTS.iter().find(|(_, h)| h.iter().any(|w| start(w))).map(|(b, _)| *b);
        // « KeyLab 61 », « MPK249 », « Oxygen Pro 49 » : le nombre de touches est dans le nom.
        let count = low
            .split(|c: char| !c.is_ascii_digit())
            .filter(|n| !n.is_empty())
            .filter_map(|n| sizes().find(|(s, _)| n == s.to_string() || (n.len() == 3 && n.starts_with('2') && n[1..] == s.to_string())))
            .map(|(s, _)| s)
            .next();
        let count = count.or(low.contains("dgx").then_some(88)).or(low.contains("psr-e").then_some(61));
        let span = sizes().find(|(s, _)| Some(*s) == count).map_or((36, 96), |s| s.1);
        let model = if PLAIN.contains(&low.as_str()) { String::new() } else { model };
        Self { brand, model, count, code: None, span }
    }

    /// Lit la réponse à [`WHO`]. Faux si ce n'en est pas une.
    pub fn introduce(&mut self, msg: &[u8]) -> bool {
        let Some(id) = msg.strip_prefix(&[0xF0, 0x7E]).filter(|m| m.len() >= 8 && m[1..3] == [6, 2]).map(|m| &m[3..]) else { return false };
        let n = if id[0] == 0 { 3 } else { 1 };
        // Marque, famille et modèle ; la version du logiciel change avec les mises à jour.
        let Some(code) = id.get(..n + 4) else { return false };
        if let Some(b) = maker(&code[..n]) {
            self.brand = Some(b);
        }
        self.code = Some(code.iter().map(|b| format!("{b:02X}")).collect());
        true
    }

    /// Le nom à montrer : la marque, puis le modèle s'il est connu.
    pub fn label(&self) -> String {
        match (self.brand, self.model.as_str()) {
            (Some(b), "") => format!("Clavier {b}"),
            (None, "") => "Clavier MIDI".into(),
            (Some(b), m) if !m.to_lowercase().contains(&b.to_lowercase()) => format!("{b} {m}"),
            (_, m) => m.into(),
        }
    }

    /// Clavier à styles : en jouant tout seul, il envoie aussi son accompagnement.
    pub fn arranger(&self) -> bool {
        let m = self.model.to_lowercase();
        let has = |w: &[&str]| w.iter().any(|w| m.contains(w));
        match self.brand {
            Some("Yamaha") => m.is_empty() || has(&["psr", "dgx", "ypt", "ez-", "genos", "cvp", "keyboard", "grand"]),
            Some("Casio") => m.is_empty() || has(&["ct", "wk", "usb-midi"]),
            Some("Roland") => has(&["e-x", "bk-"]),
            Some("Korg") => has(&["pa1", "pa3", "pa4", "pa5", "pa6", "pa7", "pa9", "i3"]),
            Some("Medeli") => true,
            _ => false,
        }
    }
    /// Sous quel nom s'en souvenir.
    pub fn key(&self, port: &str) -> String {
        self.code.clone().unwrap_or_else(|| pair(port))
    }

    /// Une touche vient de sonner. Vrai si le clavier est plus grand que prévu.
    pub fn reach(&mut self, key: u8) -> bool {
        let (a, b) = self.span;
        if (a..=b).contains(&key) {
            return false;
        }
        let (a, b) = (a.min(key), b.max(key));
        let next = SIZES[4..].iter().find(|s| s.1 <= a && s.2 >= b);
        self.span = next.map_or((0, 127), |s| (s.1, s.2));
        true
    }
    /// Nombre de touches montré.
    pub fn width(&self) -> u8 {
        self.span.1 - self.span.0 + 1
    }
}

const SHAPES: [(&str, &[u8]); 26] = [
    ("", &[0, 4, 7]),
    ("m", &[0, 3, 7]),
    ("7", &[0, 4, 7, 10]),
    ("maj7", &[0, 4, 7, 11]),
    ("m7", &[0, 3, 7, 10]),
    ("sus4", &[0, 5, 7]),
    ("sus2", &[0, 2, 7]),
    ("dim", &[0, 3, 6]),
    ("aug", &[0, 4, 8]),
    ("m7♭5", &[0, 3, 6, 10]),
    ("dim7", &[0, 3, 6, 9]),
    ("6", &[0, 4, 7, 9]),
    ("m6", &[0, 3, 7, 9]),
    ("7sus4", &[0, 5, 7, 10]),
    ("(add9)", &[0, 2, 4, 7]),
    ("m(add9)", &[0, 2, 3, 7]),
    ("9", &[0, 2, 4, 7, 10]),
    ("maj9", &[0, 2, 4, 7, 11]),
    ("m9", &[0, 2, 3, 7, 10]),
    ("mM7", &[0, 3, 7, 11]),
    ("7", &[0, 4, 10]),
    ("maj7", &[0, 4, 11]),
    ("m7", &[0, 3, 10]),
    ("9", &[0, 2, 4, 10]),
    ("maj9", &[0, 2, 4, 11]),
    ("6/9", &[0, 2, 4, 7, 9]),
];

/// Nom de l'accord tenu, « La m7 » ou « Sol/Si ». Rien pour moins de trois notes différentes.
pub fn chord(keys: u128) -> Option<String> {
    if keys == 0 {
        return None;
    }
    let bass = (keys.trailing_zeros() % 12) as u8;
    let mut set = 0u16;
    (0..128).filter(|k| keys >> k & 1 == 1).for_each(|k| set |= 1 << (k % 12));
    if set.count_ones() < 3 {
        return None;
    }
    let find = |root: u8, set: u16| SHAPES.iter().find(|(_, s)| s.iter().fold(0u16, |m, i| m | 1 << ((root + i) % 12)) == set).map(|(n, _)| (root, *n));
    // « Do maj7 », « La m7 » : l'espace évite de lire « Dom7 » pour « Do7 ».
    let name = |(r, n): (u8, &str)| {
        let gap = if n.starts_with(|c: char| c.is_ascii_lowercase()) { " " } else { "" };
        format!("{}{gap}{n}", NOTES[r as usize])
    };
    // La basse d'abord ; puis un renversement ; enfin un accord posé sur une basse étrangère.
    if let Some(f) = find(bass, set) {
        return Some(name(f));
    }
    let any = |set: u16| (0..12u8).filter_map(|r| find(r, set)).min_by_key(|(_, n)| SHAPES.iter().position(|s| s.0 == *n));
    let f = any(set).or_else(|| any(set & !(1 << bass)))?;
    Some(format!("{}/{}", name(f), NOTES[bass as usize]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_clavier_se_presente() {
        for (port, label, keys) in [
            ("Digital Keyboard", "Clavier Yamaha", None),
            ("2- Digital Keyboard", "Clavier Yamaha", None),
            ("Portable Grand-1", "Yamaha Portable Grand-1", None),
            ("Yamaha DGX-670", "Yamaha DGX-670", Some(88)),
            ("PSR-E473", "Yamaha PSR-E473", Some(61)),
            ("KeyLab 61:KeyLab 61 MIDI 1 20:0", "Arturia KeyLab 61", Some(61)),
            ("Arturia MiniLab mkII", "Arturia MiniLab mkII", None),
            ("MIDIIN2 (Launchkey Mini MK3 25)", "Novation Launchkey Mini MK3 25", Some(25)),
            ("MPK249", "Akai MPK249", Some(49)),
            ("Oxygen Pro 49 MIDI", "M-Audio Oxygen Pro 49", Some(49)),
            ("CASIO USB-MIDI", "CASIO USB-MIDI", None),
            ("Roland Digital Piano", "Roland Digital Piano", None),
            ("USB MIDI Interface", "Clavier MIDI", None),
            ("Truc inconnu (2)", "Truc inconnu", None),
        ] {
            let b = Board::from_port(port);
            assert_eq!((b.label().as_str(), b.count), (label, keys), "{port}");
        }
        assert!(virtual_port("loopMIDI Port 1") && !virtual_port("Digital Keyboard"));
        assert_eq!(pair("KeyStep 37 MIDI IN"), pair("KeyStep 37 MIDI OUT"));
        assert_eq!(pair("MIDIIN2 (Launchkey 61)"), pair("MIDIOUT2 (Launchkey 61)"));
        assert_ne!(pair("Digital Keyboard"), pair("Digital Keyboard (2)"));
    }

    #[test]
    fn la_carte_d_identite_passe_avant_le_nom() {
        let mut b = Board::from_port("USB MIDI Interface");
        assert!(!b.introduce(&WHO));
        assert!(!b.introduce(&[0xF0, 0x43, 0x10, 0x4C, 0, 0, 0x7E, 0, 0xF7]));
        assert!(b.introduce(&[0xF0, 0x7E, 0x7F, 6, 2, 0x43, 0, 0x44, 0x4B, 0x1C, 1, 0, 0, 0x7F, 0xF7]));
        assert_eq!((b.label().as_str(), b.code.as_deref()), ("Clavier Yamaha", Some("4300444B1C")));
        // Un fabricant à trois octets, puis un inconnu : le nom de la prise reste.
        let mut b = Board::from_port("Truc");
        assert!(b.introduce(&[0xF0, 0x7E, 0, 6, 2, 0, 0x20, 0x6B, 2, 0, 5, 0x72, 0, 0, 1, 1, 0xF7]));
        assert_eq!(b.label(), "Arturia Truc");
        let mut b = Board::from_port("Truc");
        assert!(b.introduce(&[0xF0, 0x7E, 0, 6, 2, 0x5D, 2, 0, 5, 0, 0, 0, 1, 1, 0xF7]));
        assert_eq!(b.label(), "Truc");
        // Coupée en route : ni panique, ni fausse carte.
        for n in 0..14 {
            Board::from_port("x").introduce(&[0xF0, 0x7E, 0, 6, 2, 0, 0x20, 0x6B, 2, 0, 5, 0x72, 0, 0][..n]);
        }
    }

    #[test]
    fn la_taille_suit_ce_qui_est_joue() {
        let mut b = Board::from_port("Digital Keyboard");
        assert!(!b.reach(36) && !b.reach(96));
        assert_eq!(b.width(), 61);
        assert!(b.reach(21));
        assert_eq!((b.span, b.width()), ((21, 108), 88));
        let mut b = Board::from_port("LPK25");
        assert!(b.reach(84));
        assert_eq!(b.width(), 61);
    }

    #[test]
    fn les_accords_ont_un_nom() {
        let held = |k: &[u8]| chord(k.iter().fold(0, |m, k| m | 1u128 << k));
        for (keys, name) in [
            (&[60u8, 64, 67][..], Some("Do")),
            (&[57, 60, 64], Some("La m")),
            (&[59, 62, 67], Some("Sol/Si")),
            (&[43, 59, 62, 65, 67], Some("Sol7")),
            (&[57, 60, 64, 67], Some("La m7")),
            (&[60, 64, 67, 69], Some("Do6")),
            (&[41, 60, 64, 67], Some("Do/Fa")),
            (&[62, 60, 64, 67], Some("Do(add9)")),
            (&[46, 60, 64, 67], Some("Do7/Si♭")),
            (&[60, 72], None),
            (&[60, 64], None),
            (&[], None),
        ] {
            let got = held(keys);
            assert_eq!(got.as_deref(), name, "{keys:?}");
        }
    }
}
