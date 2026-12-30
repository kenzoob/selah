//! Banques de sons SoundFont (.sf2) : des instruments échantillonnés, gratuits et légers.

use crate::audio_file::Frame;
use crate::engine::{BLOCK, Plug};
use crate::luxe::{self, Color, Effect};
use crate::model::{SR, db};
use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};

/// Une même banque ne se charge qu'une fois, même si dix sons en viennent.
fn cache() -> &'static Mutex<HashMap<PathBuf, Weak<SoundFont>>> {
    static C: OnceLock<Mutex<HashMap<PathBuf, Weak<SoundFont>>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

pub fn open(path: &Path) -> Result<Arc<SoundFont>, String> {
    let mut c = cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(f) = c.get(path).and_then(|w| w.upgrade()) {
        return Ok(f);
    }
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut file = std::io::BufReader::with_capacity(1 << 18, file);
    let font = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| SoundFont::new(&mut file)))
        .map_err(|_| "banque abîmée".to_string())?
        .map_err(|e| format!("banque illisible ({e})"))?;
    let font = Arc::new(font);
    c.retain(|_, w| w.strong_count() > 0);
    c.insert(path.to_path_buf(), Arc::downgrade(&font));
    Ok(font)
}

#[derive(Clone, PartialEq, Debug)]
pub struct Tone {
    pub bank: i32,
    pub program: i32,
    pub name: String,
}
impl Tone {
    /// Forme gardée dans le projet.
    pub fn id(&self) -> String {
        format!("{}:{}", self.bank, self.program)
    }
}

/// Les sons d'une banque, rangés comme sur un clavier.
pub fn tones(f: &SoundFont) -> Vec<Tone> {
    let mut v: Vec<Tone> = f
        .get_presets()
        .iter()
        .map(|p| Tone { bank: p.get_bank_number(), program: p.get_patch_number(), name: p.get_name().trim().to_string() })
        .collect();
    v.sort_by_key(|t| (t.bank, t.program));
    v
}

pub struct Font {
    synth: Synthesizer,
    chan: i32,
    soft: bool,
    /// Blocs silencieux d'affilée ; au-delà d'un moment, on ne calcule plus rien.
    quiet: u32,
    gain: f32,
    /// Accord d'origine de la banque, corrigé.
    cents: f32,
    color: Color,
}

/// Règle un paramètre que le MIDI appelle « enregistré », sur 14 bits.
fn registered(synth: &mut Synthesizer, chan: i32, what: i32, v: i32) {
    for (c, x) in [(101, 0), (100, what), (6, v >> 7), (38, v & 127), (101, 127), (100, 127)] {
        synth.process_midi_message(chan, 0xB0, c, x);
    }
}
/// Accord fin : 8192 au milieu, un demi-ton de chaque côté.
fn fine(cents: f32) -> i32 {
    (8192.0 + cents * 81.92).clamp(0.0, 16383.0) as i32
}

/// Prépare un son de la banque. À faire hors du fil audio.
pub fn plug(path: &Path, id: Option<&str>) -> Result<Font, String> {
    let font = open(path)?;
    let (bank, program) = id
        .and_then(|i| i.split_once(':'))
        .and_then(|(b, p)| Some((b.parse().ok()?, p.parse().ok()?)))
        .or_else(|| tones(&font).first().map(|t| (t.bank, t.program)))
        .ok_or("banque vide")?;
    let mut set = SynthesizerSettings::new(SR as i32);
    set.block_size = 64;
    set.maximum_polyphony = 96;
    // La réverbération de Selah s'en charge : celle-ci coûterait à chaque instrument.
    set.enable_reverb_and_chorus = false;
    let mut synth = Synthesizer::new(&font, &set).map_err(|e| e.to_string())?;
    // Les batteries sont sur le canal 10, comme dans tout clavier General MIDI.
    let chan = if bank == 128 { 9 } else { 0 };
    if chan == 0 {
        synth.process_midi_message(chan, 0xB0, 0, bank);
    }
    synth.process_midi_message(chan, 0xC0, program, 0);
    synth.set_master_volume(0.8);
    let known = luxe::find(path, &format!("{bank}:{program}"));
    let cents = known.map_or(0.0, |l| l.cents);
    if cents != 0.0 {
        registered(&mut synth, chan, 1, fine(cents));
    }
    let color = Color::new(known.map_or(Effect::Aucun, |l| l.effect));
    Ok(Font { synth, chan, soft: false, quiet: u32::MAX, gain: known.map_or(1.0, |l| db(l.gain_db)), cents, color })
}

impl Plug for Font {
    fn midi(&mut self, m: [u8; 3]) {
        let cmd = (m[0] & 0xF0) as i32;
        // Un changement de banque, de programme ou d'accordage venu du clavier changerait le son en cachette.
        if cmd == 0xC0 || cmd == 0xB0 && matches!(m[1], 0 | 32 | 6 | 38 | 96..=101) {
            return;
        }
        if cmd == 0xB0 && m[1] == 120 {
            self.synth.note_off_all(true);
            return;
        }
        if cmd == 0xB0 && m[1] == 67 {
            self.soft = m[2] >= 64;
        }
        let v = if cmd == 0x90 && m[2] > 0 { crate::engine::hush(m[2], self.soft) } else { m[2] };
        self.synth.process_midi_message(self.chan, cmd, m[1] as i32, v as i32);
        if cmd == 0x90 && m[2] > 0 {
            self.quiet = 0;
        }
    }
    fn tune(&mut self, range: f32, cents: f32) {
        registered(&mut self.synth, self.chan, 0, (range as i32) << 7);
        // Une batterie ne s'accorde pas.
        if self.chan != 9 {
            registered(&mut self.synth, self.chan, 1, fine(self.cents + cents));
        }
    }
    fn transport(&mut self, _: f64, _: f64, _: (i32, i32), _: bool) {}
    fn process(&mut self, buf: &mut [Frame]) -> bool {
        // Un quart de seconde de silence complet : plus aucune voix ne sonne.
        if self.quiet > SR / 4 / BLOCK as u32 {
            return false;
        }
        let (mut l, mut r) = ([0f32; BLOCK], [0f32; BLOCK]);
        let mut peak = 0f32;
        for b in buf.chunks_mut(BLOCK) {
            let n = b.len();
            self.synth.render(&mut l[..n], &mut r[..n]);
            for (f, (l, r)) in b.iter_mut().zip(l.iter().zip(&r)) {
                *f = [*l * self.gain, *r * self.gain];
                peak = peak.max(l.abs()).max(r.abs());
            }
        }
        self.color.run(buf);
        self.quiet = if peak < 1e-5 { self.quiet + 1 } else { 0 };
        true
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn chunk(id: &[u8; 4], body: Vec<u8>) -> Vec<u8> {
        let mut v = id.to_vec();
        v.extend((body.len() as u32).to_le_bytes());
        v.extend(body);
        if v.len() % 2 == 1 {
            v.push(0);
        }
        v
    }
    fn name(s: &str) -> Vec<u8> {
        let mut v = s.as_bytes().to_vec();
        v.resize(20, 0);
        v
    }

    /// Une vraie petite banque : une sinusoïde bouclée à 480 Hz, deux sons.
    pub fn tiny(path: &Path) {
        let wave: Vec<u8> = (0..4846i32)
            .map(|i| if i < 4800 { ((i as f32 * std::f32::consts::TAU / 100.0).sin() * 20000.0) as i16 } else { 0 })
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let info = [
            chunk(b"ifil", vec![2, 0, 1, 0]),
            chunk(b"isng", b"EMU8000\0".to_vec()),
            chunk(b"INAM", b"Essai\0\0\0".to_vec()),
        ]
        .concat();
        let w = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let phdr = |n: &str, prog: u16, bag: u16| [name(n), w(&[prog, 0, bag]), vec![0; 12]].concat();
        let pdta = [
            chunk(b"phdr", [phdr("Piano d'essai", 0, 0), phdr("Orgue d'essai", 19, 1), phdr("EOP", 0, 2)].concat()),
            chunk(b"pbag", w(&[0, 0, 1, 0, 2, 0])),
            chunk(b"pmod", vec![0; 10]),
            chunk(b"pgen", w(&[41, 0, 41, 0, 0, 0])),
            chunk(b"inst", [name("I"), w(&[0]), name("EOI"), w(&[1])].concat()),
            chunk(b"ibag", w(&[0, 0, 2, 0])),
            chunk(b"imod", vec![0; 10]),
            // 54 = boucle continue, 53 = échantillon
            chunk(b"igen", w(&[54, 1, 53, 0, 0, 0])),
            chunk(b"shdr", {
                let head = |n: &str, v: [u32; 5], key: u8, kind: u16| {
                    [name(n), v.iter().flat_map(|x| x.to_le_bytes()).collect(), vec![key, 0], w(&[0, kind])].concat()
                };
                [head("S", [0, 4800, 1000, 4000, 48000], 69, 1), head("EOS", [0; 5], 0, 0)].concat()
            }),
        ]
        .concat();
        let list = |id: &[u8; 4], body: Vec<u8>| chunk(b"LIST", [id.to_vec(), body].concat());
        let all = [b"sfbk".to_vec(), list(b"INFO", info), list(b"sdta", chunk(b"smpl", wave)), list(b"pdta", pdta)].concat();
        std::fs::write(path, chunk(b"RIFF", all)).unwrap();
    }

    fn hz(buf: &[Frame]) -> f32 {
        let up = buf.windows(2).filter(|w| w[0][0] <= 0.0 && w[1][0] > 0.0).count();
        up as f32 * SR as f32 / buf.len() as f32
    }

    #[test]
    fn une_banque_sf2_se_lit_et_joue_juste() {
        let p = std::env::temp_dir().join(format!("selah-{}.sf2", std::process::id()));
        tiny(&p);
        let f = open(&p).unwrap();
        let t = tones(&f);
        assert_eq!(t.iter().map(|t| (t.id(), t.name.as_str())).collect::<Vec<_>>(), [
            ("0:0".to_string(), "Piano d'essai"),
            ("0:19".to_string(), "Orgue d'essai")
        ]);
        let mut s = plug(&p, Some("0:19")).unwrap();
        assert!(Arc::ptr_eq(&open(&p).unwrap(), &f), "banque chargée deux fois");
        let mut b = vec![[0f32; 2]; 24_000];
        assert!(!s.process(&mut b));
        // Le pitch du clavier suit l'amplitude réglée ; l'accordage survit à une remise à zéro.
        for (bend, cents, want) in [(12.0, 0.0, 960.0), (2.0, 0.0, 538.8), (7.0, 50.0, 740.3)] {
            s.tune(bend, cents);
            s.midi([0xB0, 121, 0]);
            s.midi([0xE0, 127, 127]);
            s.midi([0x90, 69, 100]);
            b.chunks_mut(BLOCK).for_each(|c| assert!(s.process(c)));
            let f = hz(&b[4800..]);
            assert!((f / want - 1.0f32).abs() < 0.01, "pitch de {bend} et {cents} centièmes : {f} Hz au lieu de {want}");
            s.midi([0x80, 69, 0]);
            b.chunks_mut(BLOCK).for_each(|c| {
                s.process(c);
            });
        }
        s.tune(2.0, 0.0);
        s.midi([0xE0, 0, 64]);
        for (key, want) in [(69, 480.0), (81, 960.0)] {
            s.midi([0x90, key, 100]);
            b.chunks_mut(BLOCK).for_each(|c| assert!(s.process(c)));
            let f = hz(&b[4800..]);
            assert!((f / want - 1.0f32).abs() < 0.01, "touche {key} : {f} Hz au lieu de {want}");
            s.midi([0x80, key, 0]);
            b.chunks_mut(BLOCK).for_each(|c| {
                s.process(c);
            });
        }
        b.chunks_mut(BLOCK).for_each(|c| {
            s.process(c);
        });
        assert!(!s.process(&mut b[..BLOCK]), "calcule encore après la fin des notes");
        std::fs::write(&p, b"RIFF1234sfbkpas une banque").unwrap();
        assert!(open(&p.with_extension("absent")).is_err());
        drop((s, f));
        assert!(open(&p).is_err());
        let _ = std::fs::remove_file(p);
    }

    /// Un extrait par son des banques livrées, avec justesse et niveau.
    #[test]
    #[ignore]
    fn extraits() {
        let from = std::env::var("SELAH_BANQUE").unwrap();
        let to = std::path::PathBuf::from(std::env::var("SELAH_ECOUTE").unwrap());
        let t = std::time::Instant::now();
        let f = open(Path::new(&from)).unwrap();
        let ms = t.elapsed().as_millis();
        // Do, Sol, La mineur, Fa : la grille la plus jouée.
        let grid: [[u8; 5]; 4] = [[48, 60, 64, 67, 72], [43, 59, 62, 67, 74], [45, 60, 64, 69, 72], [41, 60, 65, 69, 72]];
        for tone in tones(&f) {
            let mut p = plug(Path::new(&from), Some(&tone.id())).unwrap();
            let mut play = |on: &[u8], off: &[u8], n: usize, out: &mut Vec<Frame>| {
                off.iter().for_each(|k| p.midi([0x80, *k, 0]));
                on.iter().for_each(|k| p.midi([0x90, *k, 84]));
                for _ in 0..n / 128 {
                    let mut b = [Frame::default(); 128];
                    p.process(&mut b);
                    out.extend(b);
                }
            };
            let mut one = vec![];
            play(&[69], &[], 72_000, &mut one);
            let near = |f: f32| {
                (-20..=20).map(|c| {
                    let w = std::f32::consts::TAU * f * 2f32.powf(c as f32 / 1200.0) / 48_000.0;
                    let (a, b) = one[24_000..].iter().enumerate().fold((0.0, 0.0), |(a, b), (i, x)| {
                        let v = x[0] + x[1];
                        (a + v * (w * i as f32).cos(), b + v * (w * i as f32).sin())
                    });
                    (10.0 * (a * a + b * b + 1e-9).log10(), c)
                }).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
            };
            let (lo, mid, hi) = (near(220.0), near(440.0), near(880.0));
            play(&[], &[69], 96_000, &mut vec![]);
            let mut out = vec![];
            for (i, c) in grid.iter().enumerate() {
                let old: &[u8] = if i > 0 { &grid[i - 1] } else { &[] };
                play(c, old, 124_800, &mut out);
            }
            play(&[], &grid[3], 120_000, &mut out);
            let peak = out.iter().flatten().fold(0f32, |m, v| m.max(v.abs()));
            let rms = (out.iter().flatten().map(|v| v * v).sum::<f32>() / out.len() as f32 / 2.0).sqrt();
            println!("{:20} {ms}ms la {:+}c 220:{:.0} 440:{:.0} 880:{:.0} crete {peak:.2} rms {:.1}", tone.name, mid.1, lo.0, mid.0, hi.0, 20.0 * rms.log10());
            let g = (0.12 / rms.max(1e-6)).min(0.9 / peak.max(1e-6));
            out.iter_mut().flatten().for_each(|v| *v *= g);
            crate::audio_file::write_wav(&to.join(format!("{}.wav", tone.name)), &out).unwrap();
        }
    }
}
