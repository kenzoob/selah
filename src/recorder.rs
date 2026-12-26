//! Enregistrement de ce qu'on joue : le mélange, et chaque famille de sons dans son fichier.
//! Le moteur dépose les pistes dans une réserve ; un fil à part les écrit sur le disque.

use crate::audio_file::Frame;
use crate::engine::{STEMS, Stems};
use crate::fx::Limiter;
use crate::model::{SR, SRF};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::thread::JoinHandle;
use std::time::Duration;

const NAMES: [&str; STEMS] = ["Mélange", "Boucles", "Fonds", "Instruments", "Effets", "Voix"];
/// Deux secondes de réserve : le disque peut hésiter sans qu'on perde rien.
const RING: usize = 96_000;
/// Un WAV ne dépasse pas 4 Go : à 24 bits, cela fait un peu plus de 4 heures.
const MAX: u64 = 4 * 3600 * SR as u64;

pub struct Recorder {
    stop: Arc<AtomicBool>,
    frames: Arc<AtomicU64>,
    thread: Option<JoinHandle<Result<(), String>>>,
    pub dir: PathBuf,
}

/// Nom de dossier lisible, qui se range tout seul par date.
pub fn title(song: &str) -> String {
    let song: String = song.chars().filter(|c| !r#"\/:*?"<>|"#.contains(*c) && !c.is_control()).collect();
    let song = song.trim().trim_end_matches('.');
    let date = chrono::Local::now().format("%Y-%m-%d %Hh%M");
    if song.is_empty() { date.to_string() } else { format!("{date} {song}") }
}

type Wav = hound::WavWriter<std::io::BufWriter<std::fs::File>>;

fn wav(dir: &Path, i: usize) -> Result<Wav, String> {
    let spec = hound::WavSpec { channels: 2, sample_rate: SR, bits_per_sample: 24, sample_format: hound::SampleFormat::Int };
    hound::WavWriter::create(dir.join(format!("{}.wav", NAMES[i])), spec).map_err(|e| e.to_string())
}

fn put(w: &mut Wav, f: Frame) -> hound::Result<()> {
    for s in f {
        w.write_sample((s.clamp(-1.0, 1.0) * 8_388_607.0) as i32)?;
    }
    Ok(())
}

impl Recorder {
    /// Crée le dossier et les fichiers ; rend la réserve à donner au moteur.
    pub fn start(takes: &Path, song: &str, multi: bool) -> Result<(Self, rtrb::Producer<Stems>), String> {
        let base = title(song);
        let mut dir = takes.join(&base);
        let mut n = 2;
        while dir.exists() {
            dir = takes.join(format!("{base} ({n})"));
            n += 1;
        }
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut files = (0..if multi { STEMS } else { 1 }).map(|i| wav(&dir, i)).collect::<Result<Vec<_>, _>>()?;
        let (tx, mut rx) = rtrb::RingBuffer::<Stems>::new(RING);
        let (stop, frames) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let (s, count, d) = (stop.clone(), frames.clone(), dir.clone());
        let thread = std::thread::spawn(move || {
            let r = write(&mut rx, &mut files, &s, &count);
            let ends: Vec<_> = files.into_iter().map(|f| f.finalize()).collect();
            let peaks = r?;
            ends.into_iter().collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
            // Une piste restée muette n'apprend rien : pas de fichier vide.
            for i in (1..STEMS).filter(|i| multi && peaks[*i] < 1e-5) {
                let _ = std::fs::remove_file(d.join(format!("{}.wav", NAMES[i])));
            }
            Ok(())
        });
        Ok((Self { stop, frames, thread: Some(thread), dir }, tx))
    }

    pub fn seconds(&self) -> f32 {
        self.frames.load(Relaxed) as f32 / SRF as f32
    }

    /// Vrai si l'écriture s'est arrêtée seule (disque plein, durée maximale).
    pub fn ended(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| t.is_finished())
    }

    /// Le moteur doit avoir rendu sa réserve ou ne plus rien y mettre.
    pub fn finish(mut self) -> Result<PathBuf, String> {
        self.stop.store(true, Relaxed);
        self.thread.take().unwrap().join().map_err(|_| "écriture interrompue".to_string())??;
        Ok(std::mem::take(&mut self.dir))
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn write(rx: &mut rtrb::Consumer<Stems>, files: &mut [Wav], stop: &AtomicBool, count: &AtomicU64) -> Result<[f32; STEMS], String> {
    let mut peaks = [0f32; STEMS];
    // Le limiteur rend le son un peu plus tard : on saute ce retard pour garder les fichiers calés.
    let mut limiter = Limiter::new();
    let mut skip = Limiter::DELAY;
    let (mut n, mut saved) = (0u64, 0u64);
    let mut mix = |files: &mut [Wav], mut f: [Frame; 1]| -> hound::Result<()> {
        limiter.run(&mut f);
        if skip > 0 {
            skip -= 1;
            return Ok(());
        }
        put(&mut files[0], f[0])
    };
    let full = |e: hound::Error| format!("le disque n'a pas pu écrire ({e})");
    loop {
        let last = stop.load(Relaxed);
        while let Ok(s) = rx.pop() {
            mix(files, [s[0]]).map_err(full)?;
            for i in 1..files.len() {
                peaks[i] = peaks[i].max(s[i][0].abs()).max(s[i][1].abs());
                put(&mut files[i], s[i]).map_err(full)?;
            }
            n += 1;
        }
        count.store(n, Relaxed);
        if last || n >= MAX || rx.is_abandoned() {
            break;
        }
        // Une coupure de courant ne doit faire perdre que quelques secondes.
        if n - saved > 5 * SR as u64 {
            saved = n;
            for f in files.iter_mut() {
                f.flush().map_err(full)?;
            }
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    for _ in 0..Limiter::DELAY {
        mix(files, [[0.0; 2]]).map_err(full)?;
    }
    Ok(peaks)
}

/// Un dossier d'enregistrement déjà terminé.
#[derive(Clone, Debug)]
pub struct Take {
    pub dir: PathBuf,
    pub name: String,
    pub seconds: f32,
    /// Autres pistes que le mélange.
    pub stems: usize,
    pub mp3: bool,
}

/// Les enregistrements, du plus récent au plus ancien.
pub fn takes(root: &Path) -> Vec<Take> {
    let Ok(list) = std::fs::read_dir(root) else { return vec![] };
    let mut v: Vec<Take> = list
        .flatten()
        .filter_map(|e| {
            let dir = e.path();
            let mix = hound::WavReader::open(mix(&dir)).ok()?;
            let stems = NAMES[1..].iter().filter(|n| dir.join(format!("{n}.wav")).is_file()).count();
            Some(Take {
                name: e.file_name().to_string_lossy().into_owned(),
                seconds: mix.duration() as f32 / mix.spec().sample_rate as f32,
                stems,
                mp3: mp3(&dir).is_file(),
                dir,
            })
        })
        .collect();
    v.sort_by(|a, b| b.name.cmp(&a.name));
    v
}

pub fn mix(dir: &Path) -> PathBuf {
    dir.join(format!("{}.wav", NAMES[0]))
}
/// Le MP3 porte le nom du dossier : c'est lui qu'on envoie.
pub fn mp3(dir: &Path) -> PathBuf {
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    dir.join(format!("{name}.mp3"))
}

/// WAV vers MP3 à 192 kbit/s, sans charger le fichier en mémoire.
pub fn to_mp3(from: &Path, to: &Path) -> Result<(), String> {
    use mp3lame_encoder::{Bitrate, Builder, FlushGap, InterleavedPcm, Mode, Quality};
    use std::io::Write;
    let mut r = hound::WavReader::open(from).map_err(|e| e.to_string())?;
    let spec = r.spec();
    if spec.channels != 2 || spec.sample_format != hound::SampleFormat::Int {
        return Err("format de fichier inattendu".into());
    }
    let why = |e: mp3lame_encoder::BuildError| format!("encodeur MP3 : {e}");
    let mut enc = Builder::new()
        .ok_or("encodeur MP3 indisponible")?
        .with_num_channels(2)
        .and_then(|b| b.with_sample_rate(spec.sample_rate))
        .and_then(|b| b.with_brate(Bitrate::Kbps192))
        .and_then(|b| b.with_mode(Mode::JointStereo))
        .and_then(|b| b.with_quality(Quality::Good))
        .and_then(|b| b.build())
        .map_err(why)?;
    // Écrit à côté puis renommé : jamais de MP3 à moitié fait qui a l'air bon.
    let tmp = to.with_extension("part");
    let mut out = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let scale = 1.0 / (1i64 << (spec.bits_per_sample - 1)) as f32;
    let mut pcm: Vec<f32> = Vec::with_capacity(16_384);
    let mut bytes: Vec<u8> = Vec::new();
    let mut samples = r.samples::<i32>();
    loop {
        pcm.clear();
        for s in samples.by_ref().take(16_384) {
            pcm.push(s.map_err(|e| e.to_string())? as f32 * scale);
        }
        bytes.clear();
        let end = pcm.is_empty();
        if end {
            bytes.reserve(7200);
            enc.flush_to_vec::<FlushGap>(&mut bytes).map_err(|e| e.to_string())?;
        } else {
            bytes.reserve(pcm.len() * 5 / 4 + 7200);
            enc.encode_to_vec(InterleavedPcm(&pcm), &mut bytes).map_err(|e| e.to_string())?;
        }
        out.write_all(&bytes).map_err(|e| e.to_string())?;
        if end {
            break;
        }
    }
    drop(out);
    std::fs::rename(&tmp, to).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(p: &Path) -> Vec<f32> {
        hound::WavReader::open(p).unwrap().into_samples::<i32>().step_by(2).map(|s| s.unwrap() as f32 / 8_388_608.0).collect()
    }

    #[test]
    fn les_pistes_sont_calees_et_le_mp3_se_relit() {
        let root = std::env::temp_dir().join(format!("selah-prise-{}", std::process::id()));
        let (r, mut tx) = Recorder::start(&root, "Louange : l'aube ?", true).unwrap();
        let n = 5 * SR as usize;
        for i in 0..n {
            // Un coup toutes les demi-secondes, sur un son continu.
            let hit = if i % 24_000 < 40 { 0.8 } else { 0.0 };
            let voice = (i as f32 * 440.0 * std::f32::consts::TAU / SRF as f32).sin() * 0.1;
            let s: Stems = [[hit + voice; 2], [hit; 2], [0.0; 2], [voice; 2], [0.0; 2], [0.0; 2]];
            while tx.is_full() {
                std::thread::sleep(Duration::from_millis(1));
            }
            tx.push(s).unwrap();
        }
        drop(tx);
        let dir = r.finish().unwrap();
        assert!(!dir.file_name().unwrap().to_string_lossy().contains(':'));
        let t = takes(&root);
        assert_eq!((t.len(), t[0].stems, t[0].seconds), (1, 2, 5.0), "{t:?}");
        let (m, l) = (read(&mix(&dir)), read(&dir.join("Boucles.wav")));
        assert_eq!((m.len(), l.len()), (n, n));
        for k in 0..10 {
            let at = |v: &[f32]| (k * 24_000..(k + 1) * 24_000).find(|i| v[*i] > 0.5).unwrap();
            assert_eq!(at(&m), at(&l), "coup {k} décalé entre le mélange et la piste");
        }
        let out = mp3(&dir);
        to_mp3(&mix(&dir), &out).unwrap();
        let back = crate::audio_file::decode(&out).unwrap();
        assert!((back.len() as f32 / SRF as f32 - 5.0).abs() < 0.1, "{} échantillons", back.len());
        let rms = |v: &mut dyn Iterator<Item = f32>| (v.map(|x| x * x).sum::<f32>() / n as f32).sqrt();
        let (a, b) = (rms(&mut m.iter().copied()), rms(&mut back.iter().map(|f| f[0])));
        assert!((a / b - 1.0).abs() < 0.05, "{a} / {b}");
        assert!(takes(&root)[0].mp3);
        let _ = std::fs::remove_dir_all(root);
    }
}
