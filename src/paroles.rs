//! Paroles et accords : reconnaître les accords dans un texte écrit ou collé, et les transposer.
//!
//! Deux écritures se mélangent librement : une ligne d'accords au-dessus de la ligne
//! chantée, ou les accords entre crochets dans les mots, « Seigneur [Sol]tu es grand ».

use crate::model::NOTES;

#[derive(Debug, PartialEq, Clone)]
pub enum Line {
    /// Accords, chacun au-dessus d'une lettre de la ligne chantée.
    Song { chords: Vec<(usize, String)>, text: String },
    /// « Refrain : », « [Couplet 2] ».
    Part(String),
    Blank,
}

const FRENCH: [(&str, u8); 8] = [("Sol", 7), ("Do", 0), ("Ré", 2), ("Re", 2), ("Mi", 4), ("Fa", 5), ("La", 9), ("Si", 11)];
const ENGLISH: [(&str, u8); 7] = [("C", 0), ("D", 2), ("E", 4), ("F", 5), ("G", 7), ("A", 9), ("B", 11)];
const LETTERS: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];

/// La note au début du mot : sa hauteur, si elle est écrite à la française, et la suite.
fn root(t: &str) -> Option<(u8, bool, &str)> {
    let read = |list: &[(&str, u8)]| {
        let (n, p) = list.iter().find(|(n, _)| t.starts_with(n))?;
        let rest = &t[n.len()..];
        let mut c = rest.chars();
        Some(match c.next() {
            Some('#' | '♯') => ((p + 1) % 12, c.as_str()),
            Some('b' | '♭') => ((p + 11) % 12, c.as_str()),
            _ => (*p, rest),
        })
    };
    // « Do » est un do, pas un ré suivi d'un o.
    let good = |r: &str| tail(r).is_some();
    if let Some((p, r)) = read(&FRENCH).filter(|x| good(x.1)) {
        return Some((p, true, r));
    }
    read(&ENGLISH).filter(|x| good(x.1)).map(|(p, r)| (p, false, r))
}

/// La couleur de l'accord (« m7 », « sus4 ») et sa basse, ou rien si ce n'est pas un accord.
fn tail(t: &str) -> Option<(&str, Option<&str>)> {
    let (color, bass) = match t.rsplit_once('/') {
        Some((a, b)) if !b.starts_with(|c: char| c.is_ascii_digit()) => (a, Some(b)),
        _ => (t, None),
    };
    if let Some(b) = bass {
        let ok = FRENCH.iter().chain(&ENGLISH).any(|(n, _)| b.strip_prefix(n).is_some_and(|r| matches!(r, "" | "#" | "b" | "♯" | "♭")));
        if !ok {
            return None;
        }
    }
    let mut s = color;
    'next: while !s.is_empty() {
        for p in ["maj", "Maj", "min", "dim", "aug", "sus", "add", "omit", "no", "M", "m", "°", "ø", "Δ", "+", "-", "#", "b", "♯", "♭", "(", ")", "/", ","] {
            if let Some(r) = s.strip_prefix(p) {
                s = r;
                continue 'next;
            }
        }
        s = s.strip_prefix(|c: char| c.is_ascii_digit())?;
    }
    Some((color, bass))
}

/// `sharp` : là où le bémol se lirait mal, « Mi/Sol♯ » et non « Mi/La♭ ».
fn name(p: u8, french: bool, shift: i8, sharp: bool) -> &'static str {
    let k = (p as i32 + shift as i32).rem_euclid(12) as usize;
    match (sharp, k, french) {
        (true, 3, true) => "Ré♯",
        (true, 3, false) => "D♯",
        (true, 8, true) => "Sol♯",
        (true, 8, false) => "G♯",
        (_, _, true) => NOTES[k],
        _ => LETTERS[k],
    }
}

/// L'accord écrit, décalé de `shift` demi-tons ; rien si le mot n'est pas un accord.
pub fn chord(t: &str, shift: i8) -> Option<String> {
    let (p, french, rest) = root(t)?;
    if shift == 0 {
        return Some(t.replace('#', "♯"));
    }
    let (color, bass) = tail(rest)?;
    let minor = color.starts_with('m') && !color.starts_with("maj");
    let mut out = format!("{}{}", name(p, french, shift, minor && (p as i8 + shift).rem_euclid(12) == 8), color.replace('#', "♯"));
    if let Some((b, f, _)) = bass.and_then(root) {
        out.push('/');
        // La basse est la tierce de l'accord : elle s'écrit comme elle.
        out.push_str(name(b, f, shift, (b + 12 - p) % 12 == 4));
    }
    Some(out)
}

/// Une ligne qui ne porte que des accords, avec la colonne de chacun.
fn chords(line: &str, shift: i8) -> Option<Vec<(usize, String)>> {
    let mut v = vec![];
    let mut real = false;
    let mut col = 0;
    for word in line.split_inclusive(char::is_whitespace) {
        let t = word.trim();
        if !t.is_empty() {
            let bare = t.trim_matches(|c| matches!(c, '|' | '(' | ')' | '[' | ']' | ':'));
            if let Some(c) = chord(t, shift).or_else(|| chord(bare, shift)) {
                real = true;
                v.push((col, c));
            } else if bare.is_empty() || matches!(bare, "-" | "–" | "%" | "/" | "." | "N.C." | "NC") || bare.strip_prefix('x').is_some_and(|n| n.parse::<u8>().is_ok()) {
                v.push((col, t.to_owned()));
            } else {
                return None;
            }
        }
        // Une tabulation avance jusqu'à la colonne multiple de quatre.
        for c in word.chars() {
            col += if c == '\t' { 4 - col % 4 } else { 1 };
        }
    }
    real.then_some(v)
}

/// Les accords entre crochets, retirés du texte et gardés à leur place.
fn inline(line: &str, shift: i8) -> Option<Line> {
    let (mut text, mut found, mut rest) = (String::new(), vec![], line);
    while let Some(a) = rest.find('[') {
        let b = a + rest[a..].find(']')?;
        let c = chord(rest[a + 1..b].trim(), shift)?;
        text.push_str(&rest[..a]);
        found.push((text.chars().count(), c));
        rest = &rest[b + 1..];
    }
    text.push_str(rest);
    (!found.is_empty()).then_some(Line::Song { chords: found, text })
}

pub fn read(words: &str, shift: i8) -> Vec<Line> {
    let mut out = vec![];
    let mut lines = words.lines().map(str::trim_end).peekable();
    while let Some(l) = lines.next() {
        let t = l.trim();
        if t.is_empty() {
            // Une ligne vide sépare ; dix n'éloignent pas davantage.
            if !matches!(out.last(), None | Some(Line::Blank)) {
                out.push(Line::Blank);
            }
        } else if let Some(x) = inline(l, shift) {
            out.push(x);
        } else if let Some(c) = chords(l, shift) {
            let sung = lines.next_if(|n| {
                let n = n.trim();
                !n.is_empty() && !part(n) && !n.contains('[') && chords(n, 0).is_none()
            });
            out.push(Line::Song { chords: c, text: sung.unwrap_or("").replace('\t', "    ") });
        } else if part(t) {
            out.push(Line::Part(t.trim_matches(|c| matches!(c, '[' | ']' | ':')).trim().to_owned()));
        } else {
            out.push(Line::Song { chords: vec![], text: l.replace('\t', "    ") });
        }
    }
    if out.last() == Some(&Line::Blank) {
        out.pop();
    }
    out
}

fn part(t: &str) -> bool {
    t.starts_with('[') && t.ends_with(']') || t.ends_with(':') && t.chars().count() < 28
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_accords_se_reconnaissent_et_se_transposent() {
        for (t, shift, want) in [
            ("Do", 2, "Ré"),
            ("Sol7", 2, "La7"),
            ("Lam", -2, "Solm"),
            ("Ré/Fa#", 1, "Mi♭/Sol"),
            ("Sib", 2, "Do"),
            ("Si", 1, "Do"),
            ("G", 2, "A"),
            ("Bbmaj7", 2, "Cmaj7"),
            ("F#m7b5", 1, "Gm7b5"),
            ("D/F#", 2, "E/G♯"),
            ("Fa#m", 2, "Sol♯m"),
            ("Lab", 0, "Lab"),
            ("Csus4", 5, "Fsus4"),
            ("Am7", 12, "Am7"),
        ] {
            assert_eq!(chord(t, shift).as_deref(), Some(want), "{t} {shift:+}");
        }
        for t in ["Dieu", "Seigneur", "Domine", "Amen", "la", "Grand", "Misère", "Fais", "Abba", "Do-ré-mi", "Lamentation"] {
            assert_eq!(chord(t, 0), None, "{t}");
        }
    }

    #[test]
    fn les_deux_ecritures_donnent_la_meme_page() {
        let v = read("Refrain :\nSol      Ré\nMon âme chante\n\n\n[Do]Gloire à [Fa]toi\nSans accord\nDo Fa | Sol x2\n", 0);
        let song = |c: &[(usize, &str)], t: &str| Line::Song { chords: c.iter().map(|(i, c)| (*i, c.to_string())).collect(), text: t.into() };
        assert_eq!(v, [
            Line::Part("Refrain".into()),
            song(&[(0, "Sol"), (9, "Ré")], "Mon âme chante"),
            Line::Blank,
            song(&[(0, "Do"), (9, "Fa")], "Gloire à toi"),
            song(&[], "Sans accord"),
            song(&[(0, "Do"), (3, "Fa"), (6, "|"), (8, "Sol"), (12, "x2")], ""),
        ]);
        // Un crochet jamais refermé, un accord inconnu : le texte reste lisible.
        assert_eq!(read("Voici [Do le jour", 3), [song(&[], "Voici [Do le jour")]);
        assert_eq!(read("", 0), []);
    }
}
