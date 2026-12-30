//! Calculs longs (lecture des fichiers, mise au tempo, écoute) hors de l'écran et du son.

use crate::analysis::{self, Tempo};
use crate::audio_file::{self, Clip, Frame};
use crate::audio_out::{self, Recording, Source};
use crate::model::{Kind, SR, SRF, Sound};
use crate::pad::Drone;
use crate::sf2::{self, Font};
use crate::stretch;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

/// Une version précise d'un son : durée visée, transposition, coupe.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key {
    pub sound: u32,
    pub free: bool,
    pub len: u32,
    pub semis: i8,
    cut: (u32, u32),
    /// Empreinte d'un rythme écrit : une case changée, et la boucle se refait.
    edit: u64,
}

impl Key {
    pub fn new(s: &Sound, bpm: f64, semis: i32) -> Self {
        let free = s.kind != Kind::Boucle || s.beats <= 0.0;
        let len = if free { 0 } else { (s.beats * 60.0 / bpm * SRF).round() as u32 };
        let cut = ((s.start * SRF) as u32, (s.end * SRF) as u32);
        Self { sound: s.id, free, len, semis: semis as i8, cut, edit: s.rhythm.as_ref().map_or(0, |r| r.mark()) }
    }
}

/// Ce qu'on a compris d'un fichier importé.
pub struct Import {
    pub from: PathBuf,
    pub name: String,
    pub kind: Kind,
    pub beats: f64,
    pub key: Option<u8>,
    pub tonal: bool,
    pub clip: Clip,
}

/// Une chanson écoutée pour en trouver le tempo.
pub struct Found {
    pub name: String,
    pub tempo: Option<Tempo>,
    pub key: Option<(u8, bool, f32)>,
    pub clip: Clip,
}

pub enum Done {
    Decoded(u32, Result<Clip, String>),
    Rendered(Key, Clip),
    Imported(Result<Import, String>),
    Found(Result<Found, String>),
    Check(Clip),
    Mp3(Result<(), String>),
    Font(u32, Result<Font, String>),
    /// Une banque pour la nappe tenue.
    Drone(usize, Result<Drone, String>),
}

struct Job {
    prio: u32,
    seq: u64,
    key: Option<Key>,
    run: Box<dyn FnOnce() -> Done + Send>,
}

type Queue = Arc<(Mutex<Vec<Job>>, Condvar)>;

pub struct Jobs {
    queue: Queue,
    seq: u64,
    tx: Sender<Done>,
    pub done: Receiver<Done>,
    wake: eframe::egui::Context,
}

impl Jobs {
    pub fn new(wake: eframe::egui::Context) -> Self {
        let (tx, done) = channel();
        let queue: Queue = Default::default();
        // On laisse toujours des cœurs libres au son et à l'écran.
        let n = std::thread::available_parallelism().map(|n| n.get() / 3).unwrap_or(1).clamp(1, 4);
        for _ in 0..n {
            let (queue, tx, wake) = (queue.clone(), tx.clone(), wake.clone());
            std::thread::spawn(move || {
                calm();
                loop {
                    let job = {
                        let mut q = queue.0.lock().unwrap();
                        loop {
                            let best = (0..q.len()).min_by_key(|i| (q[*i].prio, q[*i].seq));
                            match best {
                                Some(i) => break q.swap_remove(i),
                                None => q = queue.1.wait(q).unwrap(),
                            }
                        }
                    };
                    let r = (job.run)();
                    if tx.send(r).is_err() {
                        return;
                    }
                    wake.request_repaint();
                }
            });
        }
        Self { queue, seq: 0, tx, done, wake }
    }

    fn push(&mut self, prio: u32, key: Option<Key>, run: impl FnOnce() -> Done + Send + 'static) {
        self.seq += 1;
        self.queue.0.lock().unwrap().push(Job { prio, seq: self.seq, key, run: Box::new(run) });
        self.queue.1.notify_one();
    }

    /// Oublie les mises au tempo pas encore commencées ; rend leurs clés.
    pub fn drop_renders(&mut self) -> Vec<Key> {
        let mut q = self.queue.0.lock().unwrap();
        let keys = q.iter().filter_map(|j| j.key).collect();
        q.retain(|j| j.key.is_none());
        keys
    }

    pub fn decode(&mut self, prio: u32, id: u32, path: PathBuf) {
        self.push(prio, None, move || Done::Decoded(id, guarded(&path).map(Arc::new)));
    }

    pub fn font(&mut self, prio: u32, id: u32, path: PathBuf, tone: Option<String>) {
        self.push(prio, None, move || Done::Font(id, font(&path, tone.as_deref())));
    }
    pub fn drone(&mut self, n: usize, path: PathBuf) {
        self.push(0, None, move || {
            let f = || font(&path, Some("0:0"));
            let all = f().and_then(|a| Ok(Box::new([a, f()?, f()?])));
            Done::Drone(n, all)
        });
    }

    pub fn render(&mut self, prio: u32, key: Key, sound: Sound, raw: Clip) {
        self.push(prio, Some(key), move || Done::Rendered(key, Arc::new(render(&key, &sound, &raw))));
    }

    /// Calcule un rythme écrit. Sans la banque de tambours, il est déclaré illisible.
    pub fn beat(&mut self, prio: u32, key: Key, sound: Sound, kit: Option<PathBuf>) {
        self.push(prio, Some(key), move || match played(&sound, kit.as_deref(), key.len as usize) {
            Ok(v) => Done::Rendered(key, Arc::new(v)),
            Err(e) => Done::Decoded(key.sound, Err(e)),
        });
    }

    /// Le même, pour un rythme posé sur une touche d'effet.
    pub fn beat_raw(&mut self, prio: u32, key: Key, sound: Sound, kit: Option<PathBuf>) {
        self.push(prio, None, move || Done::Decoded(key.sound, played(&sound, kit.as_deref(), key.len as usize).map(Arc::new)));
    }

    pub fn import(&mut self, path: PathBuf, as_kind: Option<Kind>) {
        self.push(5, None, move || Done::Imported(import(path, as_kind)));
    }

    pub fn mp3(&mut self, take: PathBuf) {
        self.push(6, None, move || Done::Mp3(crate::recorder::to_mp3(&crate::recorder::mix(&take), &crate::recorder::mp3(&take))));
    }

    pub fn find_in_file(&mut self, path: PathBuf) {
        self.push(1, None, move || {
            let name = crate::vst::title(&path);
            Done::Found(guarded(&path).map(|d| look(name, d)))
        });
    }

    pub fn listen(&mut self, source: Source, seconds: f32, rec: Arc<Recording>) {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let r = audio_out::record(source, seconds, &rec).and_then(|d| {
                let peak = d.iter().fold(0f32, |m, f| m.max(f[0].abs()).max(f[1].abs()));
                match (peak < 0.002, source) {
                    (true, Source::Micro) => Err("Le micro n'entend rien".into()),
                    (true, Source::Pc) => Err("Le PC ne joue rien en ce moment".into()),
                    _ => Ok(look(if source == Source::Micro { "Écoute au micro" } else { "Son du PC" }.into(), d)),
                }
            });
            let _ = tx.send(Done::Found(r));
            wake.request_repaint();
        });
    }

    /// La chanson avec des clics posés au tempo trouvé, pour juger à l'oreille.
    pub fn check(&mut self, song: Clip, bpm: f64, first: f64) {
        self.push(0, None, move || Done::Check(Arc::new(with_clicks(&song, bpm, first))));
    }
}

/// Un fichier tordu ne doit pas emporter le fil de calcul.
fn guarded(path: &Path) -> Result<Vec<Frame>, String> {
    std::panic::catch_unwind(|| audio_file::decode(path)).unwrap_or_else(|_| Err("Fichier illisible".into()))
}

fn font(path: &Path, tone: Option<&str>) -> Result<Font, String> {
    std::panic::catch_unwind(|| sf2::plug(path, tone)).unwrap_or_else(|_| Err("Banque illisible".into()))
}

#[cfg(windows)]
fn calm() {
    use windows_sys::Win32::System::Threading::*;
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}
#[cfg(not(windows))]
fn calm() {}

pub fn played(s: &Sound, kit: Option<&Path>, len: usize) -> Result<Vec<Frame>, String> {
    let r = s.rhythm.as_ref().ok_or("ce son n'est pas un rythme")?;
    crate::rhythm::render(r, kit.ok_or("il manque la banque « tambours » dans le dossier Banques")?, len)
}

pub fn render(key: &Key, s: &Sound, raw: &[Frame]) -> Vec<Frame> {
    let (a, b) = s.range(raw.len());
    let src = &raw[a..b];
    if !key.free {
        return stretch::render_loop(src, key.len as usize, key.semis as f32);
    }
    let round = seamless(src);
    if key.semis == 0 { round } else { stretch::render_loop(&round, round.len(), key.semis as f32) }
}

/// Fond sans couture : la fin se fond dans le début.
fn seamless(src: &[Frame]) -> Vec<Frame> {
    let x = (2 * SR as usize).min(src.len() / 4);
    let mut out = src[x..].to_vec();
    let n = out.len();
    for j in 0..x {
        let t = (j as f32 + 0.5) / x as f32 * std::f32::consts::FRAC_PI_2;
        for c in 0..2 {
            out[n - x + j][c] = out[n - x + j][c] * t.cos() + src[j][c] * t.sin();
        }
    }
    out
}

fn import(from: PathBuf, as_kind: Option<Kind>) -> Result<Import, String> {
    let name = crate::vst::title(&from);
    let data = guarded(&from).map_err(|e| format!("{name} : {e}"))?;
    let sec = data.len() as f64 / SRF;
    if sec < 0.02 {
        return Err(format!("{name} : fichier vide"));
    }
    let said = analysis::bpm_in_name(&name);
    let low = name.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| low.contains(x));
    let kind = as_kind.unwrap_or(if said.is_some() || has(&["loop", "boucle", "groove"]) {
        Kind::Boucle
    } else if has(&["pad", "nappe", "ambian", "drone", "fond", "texture"]) {
        Kind::Fond
    } else if sec < 3.0 || has(&["riser", "impact", "crash", "fx", "swell"]) {
        Kind::Effet
    } else if sec > 45.0 {
        Kind::Fond
    } else {
        Kind::Boucle
    });
    let found = if kind == Kind::Boucle && said.is_none() { analysis::tempo(&data).map(|t| t.bpm) } else { None };
    let beats = if kind == Kind::Boucle { analysis::loop_beats(sec, said, found) } else { 0.0 };
    let drums = has(&["drum", "batterie", "perc", "beat", "kick", "snare", "hat", "tambour", "cajon", "shaker"]);
    let key = if kind == Kind::Effet || drums { None } else { analysis::key(&data).filter(|k| k.2 > 0.35) };
    // Une boucle en La mineur se range avec Do : c'est la tonalité majeure qui sert de repère.
    let key = key.map(|(n, minor, _)| if minor { (n + 3) % 12 } else { n });
    Ok(Import { from, name, kind, beats, tonal: key.is_some(), key, clip: Arc::new(data) })
}

fn look(name: String, data: Vec<Frame>) -> Found {
    Found { name, tempo: analysis::tempo(&data), key: analysis::key(&data), clip: Arc::new(data) }
}

fn with_clicks(song: &[Frame], bpm: f64, first: f64) -> Vec<Frame> {
    let step = 60.0 / bpm;
    let from = (song.len() as f64 / SRF * 0.25).min(30.0);
    let start = first + ((from - first) / step).ceil().max(0.0) * step;
    let a = ((start * SRF) as usize).min(song.len());
    let b = (a + 20 * SR as usize).min(song.len());
    let mut out: Vec<Frame> = song[a..b].iter().map(|f| [f[0] * 0.6, f[1] * 0.6]).collect();
    let mut t = 0.0;
    while ((t * SRF) as usize) < out.len() {
        let p = (t * SRF) as usize;
        for (i, f) in out[p..].iter_mut().take(1900).enumerate() {
            let x = i as f32 / SR as f32;
            let v = (x * 1500.0 * std::f32::consts::TAU).sin() * (-x * 110.0).exp() * 0.5;
            f[0] += v;
            f[1] += v;
        }
        t += step;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_fond_tourne_sans_couture() {
        // Une sinusoïde qui ne retombe pas juste : la jonction brute claquerait.
        let src: Vec<Frame> = (0..SR as usize * 9 + 777).map(|i| [(i as f32 * 0.021).sin() * 0.5; 2]).collect();
        let r = seamless(&src);
        let n = r.len();
        let jump = (0..n).map(|i| (r[(i + 1) % n][0] - r[i][0]).abs()).fold(0f32, f32::max);
        assert!(jump < 0.03, "saut de {jump}");
    }
}
