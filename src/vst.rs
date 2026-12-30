//! Instruments et effets VST3.
//!
//! Chaque plugin est partagé entre le fil audio et l'interface. Le fil audio n'attend jamais :
//! si l'interface tient le plugin (ouverture de sa fenêtre), le bloc passe sans lui.

use crate::audio_file::Frame;
use crate::engine::{BLOCK, Plug};
use crate::model::{Role, SRF};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vst3_host::{AudioBuffers, ControlLink, MidiEvent, Plugin, PluginWindow, Vst3Host};

pub struct Loaded {
    pub id: u32,
    pub name: String,
    /// Rôle réel : un plugin sans entrée audio est un instrument, quoi qu'annonce sa fiche.
    pub role: Role,
    plugin: Arc<Mutex<Plugin>>,
    link: Option<ControlLink>,
    window: Option<PluginWindow>,
    save_at: Option<Instant>,
}

/// Ce que le moteur tient : le même plugin, avec ses tampons à lui.
struct Voice {
    plugin: Arc<Mutex<Plugin>>,
    buf: AudioBuffers,
    queue: Vec<[u8; 3]>,
    /// Molette de pitch, −8192 à 8191, et décalage qui accorde l'instrument.
    pitch: (i32, i32),
    clock: (f64, f64, (i32, i32), bool),
    effect: bool,
}

/// Où chercher les VST3 sur ce système.
pub fn folders() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut v = vec![];
    if cfg!(windows) {
        v.extend(env("CommonProgramFiles").map(|p| p.join("VST3")));
        v.extend(env("LOCALAPPDATA").map(|p| p.join("Programs/Common/VST3")));
    } else if cfg!(target_os = "macos") {
        v.push("/Library/Audio/Plug-Ins/VST3".into());
        v.extend(env("HOME").map(|p| p.join("Library/Audio/Plug-Ins/VST3")));
    } else {
        v.extend(env("HOME").map(|p| p.join(".vst3")));
        v.push("/usr/lib/vst3".into());
        v.push("/usr/local/lib/vst3".into());
    }
    v
}

/// Les `.vst3` installés. Ne les ouvre pas : un plugin abîmé ne bloque pas la liste.
pub fn installed() -> Vec<PathBuf> {
    fn walk(d: &Path, depth: u8, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vst3")) {
                out.push(p);
            } else if p.is_dir() && depth < 4 {
                walk(&p, depth + 1, out);
            }
        }
    }
    let mut out = vec![];
    folders().iter().for_each(|f| walk(f, 0, &mut out));
    out.sort_by_key(|p| title(p).to_lowercase());
    out.dedup();
    out
}

pub fn title(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Ce qu'un fichier contient : (nom, classe, rôle).
pub fn inside(path: &Path) -> Result<Vec<(String, String, Role)>, String> {
    let f = vst3_host::discovery::list_plugin_classes(path).map_err(|e| e.to_string())?;
    let v: Vec<_> = f
        .classes
        .into_iter()
        .filter(|c| c.category == "Audio Module Class")
        .map(|c| {
            let inst = c.sub_categories.iter().any(|s| s.starts_with("Instrument"));
            (c.name, c.class_id, if inst { Role::Instrument } else { Role::Effet })
        })
        .collect();
    if v.is_empty() { Err("Aucun instrument ni effet dans ce fichier".into()) } else { Ok(v) }
}

/// Charge un plugin (fil principal) et rend aussi sa moitié pour le moteur.
pub fn load(id: u32, path: &Path, class: Option<&str>, role: Role, state: &Path) -> Result<(Loaded, Box<dyn Plug>, Option<String>), String> {
    let err = |e: vst3_host::Error| e.to_string();
    let mut host = Vst3Host::builder()
        .sample_rate(SRF)
        .block_size(BLOCK)
        .with_process_isolation(false)
        .build()
        .map_err(err)?;
    let mut p = match class {
        Some(c) => host.load_plugin_class(path, c),
        None => host.load_plugin(path),
    }
    .map_err(err)?;
    let mut note = None;
    if state.exists()
        && let Err(e) = p.load_vstpreset(state)
    {
        note = Some(format!("Réglages de l'instrument non relus : {e}"));
    }
    p.start_processing().map_err(err)?;
    let name = p.info().name.clone();
    let role = if p.info().audio_inputs == 0 { Role::Instrument } else { role };
    let link = p.control_link();
    let plugin = Arc::new(Mutex::new(p));
    let voice = Voice {
        plugin: plugin.clone(),
        buf: AudioBuffers::new(2, 2, BLOCK, SRF),
        queue: Vec::with_capacity(512),
        pitch: (0, 0),
        clock: (120.0, 0.0, (4, 4), false),
        effect: role == Role::Effet,
    };
    Ok((Loaded { id, name, role, plugin, link, window: None, save_at: None }, Box::new(voice), note))
}

impl Loaded {
    pub fn has_editor(&self) -> bool {
        self.link.as_ref().is_some_and(|l| l.has_editor())
    }

    pub fn is_open(&self) -> bool {
        self.window.as_ref().is_some_and(|w| w.is_open())
    }

    pub fn open(&mut self) -> Result<(), String> {
        if self.is_open() {
            return Ok(());
        }
        let link = self.link.clone().map(|l| (l, self.name.clone()));
        let mut w = PluginWindow::with_link(self.plugin.clone(), link);
        w.open().map_err(|e| e.to_string())?;
        self.window = Some(w);
        Ok(())
    }

    pub fn close(&mut self) {
        if let Some(mut w) = self.window.take() {
            w.close();
        }
    }

    /// Fait vivre la fenêtre et garde les réglages. À appeler à chaque image.
    pub fn service(&mut self, state: &Path) {
        if let Some(w) = &self.window {
            let _ = w.service_platform_events();
            if w.closed_by_user() || !w.is_open() {
                self.close();
                self.save(state);
            }
        }
        if let Some(l) = &self.link {
            let _ = l.service();
            if l.take_dirty() && self.save_at.is_none() {
                self.save_at = Some(Instant::now() + Duration::from_secs(20));
            }
        }
        if self.save_at.is_some_and(|t| Instant::now() > t) {
            self.save(state);
        }
    }

    pub fn save(&mut self, state: &Path) {
        self.save_at = None;
        let Some(l) = &self.link else { return };
        let tmp = state.with_extension("tmp");
        if l.save_vstpreset(&tmp).is_ok() {
            let _ = std::fs::rename(&tmp, state);
        }
    }
}

impl Plug for Voice {
    /// Un VST garde l'amplitude réglée chez lui. L'accordage passe par sa molette, qui va presque
    /// toujours de −2 à +2 demi-tons.
    fn tune(&mut self, _: f32, cents: f32) {
        let by = (cents * 40.96) as i32;
        if by != self.pitch.1 {
            self.pitch.1 = by;
            let v = self.pitch.0 + 8192;
            self.midi([0xE0, (v & 127) as u8, (v >> 7) as u8]);
        }
    }

    fn midi(&mut self, mut msg: [u8; 3]) {
        if msg[0] & 0xF0 == 0xE0 {
            self.pitch.0 = (msg[1] as i32 | (msg[2] as i32) << 7) - 8192;
            let v = (self.pitch.0 + self.pitch.1 + 8192).clamp(0, 16383);
            (msg[1], msg[2]) = ((v & 127) as u8, (v >> 7) as u8);
        }
        if self.queue.len() < self.queue.capacity() {
            self.queue.push(msg);
        }
    }

    fn transport(&mut self, bpm: f64, quarters: f64, sig: (i32, i32), playing: bool) {
        self.clock = (bpm, quarters, sig, playing);
    }

    fn process(&mut self, out: &mut [Frame]) -> bool {
        let Ok(mut p) = self.plugin.try_lock() else { return false };
        let (bpm, quarters, sig, playing) = self.clock;
        let _ = p.set_tempo(bpm);
        let _ = p.set_time_signature(sig.0, sig.1);
        let _ = p.set_playing(playing);
        let samples = (quarters.max(0.0) * 60.0 / bpm.max(1.0) * SRF) as i64;
        let _ = p.set_transport_position(vst3_host::TransportPosition { samples, quarter_notes: quarters.max(0.0) });
        for m in self.queue.drain(..) {
            if let Some(e) = MidiEvent::from_midi_bytes(&m) {
                let _ = p.send_midi_event(e);
            }
        }
        for c in 0..2 {
            for (i, f) in out.iter().enumerate() {
                self.buf.inputs[c][i] = if self.effect { f[c] } else { 0.0 };
                self.buf.outputs[c][i] = 0.0;
            }
        }
        if p.process_audio(&mut self.buf).is_err() {
            return false;
        }
        for (i, f) in out.iter_mut().enumerate() {
            for c in 0..2 {
                let v = self.buf.outputs[c][i];
                // Un plugin qui déraille ne doit pas contaminer la réverbération.
                f[c] = if v.is_finite() { v.clamp(-8.0, 8.0) } else { 0.0 };
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Charge pour de vrai les VST de cette machine et leur fait jouer une note.
    #[test]
    #[ignore]
    fn vst_de_la_machine() {
        let list = installed();
        println!("trouvés : {list:?}");
        for path in list {
            let t = std::time::Instant::now();
            let classes = match inside(&path) {
                Ok(c) => c,
                Err(e) => {
                    println!("{} illisible : {e}", title(&path));
                    continue;
                }
            };
            println!("{} : {classes:?} en {:?}", title(&path), t.elapsed());
            let Some((name, class, role)) = classes.into_iter().next() else { continue };
            let t = std::time::Instant::now();
            let state = std::env::temp_dir().join("selah-essai-vst.state");
            match load(1, &path, Some(&class), role, &state) {
                Ok((mut p, plug, note)) => {
                    println!("{name} chargé en {:?}, écran : {}, note : {note:?}", t.elapsed(), p.has_editor());
                    let t = std::time::Instant::now();
                    p.save(&state);
                    println!("réglages : {:?} octets en {:?}", std::fs::metadata(&state).map(|m| m.len()), t.elapsed());
                    drop(plug);
                    drop(p);
                    println!("fermé proprement");
                }
                Err(e) => println!("{name} refuse : {e}"),
            }
            let _ = std::fs::remove_file(&state);
        }
    }

    fn hz(b: &[Frame]) -> f64 {
        let ups = b.windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count();
        ups as f64 * SRF / b.len() as f64
    }

    /// SELAH_PLUGS : dossier avec Synthe.vst3 (sinus) et Gain.vst3 (moitié), faits pour l'essai.
    #[test]
    #[ignore]
    fn le_son_passe_dans_les_vst() {
        let dir = PathBuf::from(std::env::var_os("SELAH_PLUGS").unwrap());
        let none = dir.join("absent.state");
        let (p, mut synth, _) = load(1, &dir.join("Synthe.vst3"), None, Role::Effet, &none).unwrap();
        assert_eq!(p.role, Role::Instrument);
        let mut run = |m: Option<[u8; 3]>, plug: &mut Box<dyn Plug>| {
            if let Some(m) = m {
                plug.midi(m);
            }
            let mut all = vec![];
            for _ in 0..200 {
                let mut b = vec![[0.0f32; 2]; BLOCK];
                assert!(plug.process(&mut b));
                all.extend(b);
            }
            all
        };
        let peak = |b: &[Frame]| b.iter().fold(0.0f32, |a, f| a.max(f[0].abs()).max(f[1].abs()));
        assert_eq!(peak(&run(None, &mut synth)), 0.0);
        for n in [69u8, 60] {
            let b = run(Some([0x90, n, 100]), &mut synth);
            let want = 440.0 * 2f64.powf((n as f64 - 69.0) / 12.0);
            println!("note {n} : {:.1} Hz (attendu {want:.1}), crête {:.2}", hz(&b), peak(&b));
            assert!((hz(&b) - want).abs() < 6.0);
            run(Some([0x80, n, 0]), &mut synth);
        }
        assert_eq!(peak(&run(None, &mut synth)), 0.0, "la note reste coincée");
        let (g, mut gain, _) = load(2, &dir.join("Gain.vst3"), None, Role::Effet, &none).unwrap();
        assert_eq!(g.role, Role::Effet);
        let mut b = vec![[0.4f32, -0.4]; BLOCK];
        assert!(gain.process(&mut b));
        println!("effet : 0.4 -> {:?}", b[BLOCK - 1]);
        assert!((b[BLOCK - 1][0] - 0.2).abs() < 1e-4 && (b[BLOCK - 1][1] + 0.2).abs() < 1e-4);
    }
}
