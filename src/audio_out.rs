//! Carte son : lecture, reprise après débranchement, et enregistrement (micro ou son du PC).

use crate::audio_file::{Frame, resample};
use crate::engine::Engine;
use crate::model::SR;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, FromSample, Sample, SampleFormat, SizedSample, StreamConfig};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Output {
    _stream: cpal::Stream,
    pub name: String,
    pub rate: u32,
    pub channels: u16,
    /// Taille du tampon en échantillons, si la carte l'annonce.
    pub buffer: Option<u32>,
    lost: Arc<AtomicBool>,
}

impl Output {
    pub fn lost(&self) -> bool {
        self.lost.load(Relaxed)
    }
    pub fn latency_ms(&self) -> Option<f32> {
        self.buffer.map(|b| b as f32 * 1000.0 / self.rate as f32)
    }
}

/// Sorties disponibles : (identifiant, nom).
pub fn outputs() -> Vec<(String, String)> {
    let host = cpal::default_host();
    let Ok(list) = host.output_devices() else { return vec![] };
    list.filter_map(|d| Some((d.id().ok()?.to_string(), name(&d)))).collect()
}

fn name(d: &cpal::Device) -> String {
    d.description().map(|x| x.name().to_string()).unwrap_or_else(|_| "Carte son".into())
}

/// Ouvre la sortie demandée, ou celle par défaut si elle a disparu.
pub fn open(engine: &Arc<Mutex<Engine>>, wanted: Option<&str>, buffer: u32) -> Result<Output, String> {
    let host = cpal::default_host();
    let device = wanted
        .and_then(|w| w.parse().ok())
        .and_then(|id| host.device_by_id(&id))
        .filter(|d| d.supports_output())
        .or_else(|| host.default_output_device())
        .ok_or("Aucune sortie son trouvée")?;
    let def = device.default_output_config().map_err(|e| e.to_string())?;
    let format = def.sample_format();
    let mut last = String::new();
    // Du plus exigeant au plus tolérant.
    for (rate, size) in [
        (SR, BufferSize::Fixed(buffer)),
        (def.sample_rate(), BufferSize::Fixed(buffer)),
        (def.sample_rate(), BufferSize::Default),
    ] {
        let cfg = StreamConfig { channels: def.channels(), sample_rate: rate, buffer_size: size };
        let lost = Arc::new(AtomicBool::new(false));
        let r = match format {
            SampleFormat::F32 => build::<f32>(&device, cfg, engine, &lost),
            SampleFormat::I16 => build::<i16>(&device, cfg, engine, &lost),
            SampleFormat::I32 => build::<i32>(&device, cfg, engine, &lost),
            SampleFormat::U16 => build::<u16>(&device, cfg, engine, &lost),
            SampleFormat::F64 => build::<f64>(&device, cfg, engine, &lost),
            other => return Err(format!("Format de carte son non géré : {other}")),
        };
        match r {
            Ok(s) => {
                let buffer = s.buffer_size().ok();
                return Ok(Output { _stream: s, name: name(&device), rate, channels: def.channels(), buffer, lost });
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn build<T: SizedSample + FromSample<f32> + Send + 'static>(
    device: &cpal::Device,
    cfg: StreamConfig,
    engine: &Arc<Mutex<Engine>>,
    lost: &Arc<AtomicBool>,
) -> Result<cpal::Stream, String> {
    let (engine, lost) = (engine.clone(), lost.clone());
    let status = engine.lock().unwrap_or_else(|e| e.into_inner()).status.clone();
    let (ch, rate) = (cfg.channels as usize, cfg.sample_rate);
    let s = device
        .build_output_stream(
            cfg,
            move |out: &mut [T], _: &cpal::OutputCallbackInfo| match engine.try_lock() {
                Ok(mut e) => e.fill(out, ch, rate),
                Err(_) => out.fill(T::from_sample(0f32)),
            },
            move |e| match e.kind() {
                ErrorKind::Xrun => {
                    status.xruns.fetch_add(1, Relaxed);
                }
                ErrorKind::RealtimeDenied => {}
                _ => lost.store(true, Relaxed),
            },
            Some(Duration::from_secs(3)),
        )
        .map_err(|e| e.to_string())?;
    s.play().map_err(|e| e.to_string())?;
    Ok(s)
}

/// Entrées disponibles : (identifiant, nom, nombre de canaux).
pub fn inputs() -> Vec<(String, String, u16)> {
    let host = cpal::default_host();
    let Ok(list) = host.input_devices() else { return vec![] };
    list.filter_map(|d| Some((d.id().ok()?.to_string(), name(&d), d.default_input_config().ok()?.channels()))).collect()
}

/// Une entrée ouverte pour jouer : micro, guitare…
pub struct In {
    _stream: cpal::Stream,
    pub name: String,
    pub rate: u32,
    lost: Arc<AtomicBool>,
}
impl In {
    pub fn lost(&self) -> bool {
        self.lost.load(Relaxed)
    }
}

/// Ouvre un canal de l'entrée demandée ; le son arrive dans la réserve rendue.
pub fn open_input(wanted: &str, channel: u16, buffer: u32) -> Result<(In, rtrb::Consumer<f32>), String> {
    let host = cpal::default_host();
    let device = wanted
        .parse()
        .ok()
        .and_then(|id| host.device_by_id(&id))
        .filter(|d| d.supports_input())
        .ok_or("cette entrée n'est plus branchée")?;
    let def = device.default_input_config().map_err(|e| e.to_string())?;
    let mut last = String::new();
    for (rate, size) in [
        (SR, BufferSize::Fixed(buffer)),
        (def.sample_rate(), BufferSize::Fixed(buffer)),
        (def.sample_rate(), BufferSize::Default),
    ] {
        let cfg = StreamConfig { channels: def.channels(), sample_rate: rate, buffer_size: size };
        let lost = Arc::new(AtomicBool::new(false));
        let (tx, rx) = rtrb::RingBuffer::new(rate as usize / 2);
        let r = match def.sample_format() {
            SampleFormat::F32 => feed::<f32>(&device, cfg, channel, tx, &lost),
            SampleFormat::I16 => feed::<i16>(&device, cfg, channel, tx, &lost),
            SampleFormat::I32 => feed::<i32>(&device, cfg, channel, tx, &lost),
            SampleFormat::U16 => feed::<u16>(&device, cfg, channel, tx, &lost),
            other => return Err(format!("format non géré : {other}")),
        };
        match r {
            Ok(s) => return Ok((In { _stream: s, name: name(&device), rate, lost }, rx)),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn feed<T: SizedSample + Send + 'static>(
    d: &cpal::Device,
    cfg: StreamConfig,
    channel: u16,
    mut tx: rtrb::Producer<f32>,
    lost: &Arc<AtomicBool>,
) -> Result<cpal::Stream, String>
where
    f32: FromSample<T>,
{
    let lost = lost.clone();
    let ch = cfg.channels.max(1) as usize;
    let c = (channel as usize).min(ch - 1);
    let s = d
        .build_input_stream(
            cfg,
            move |x: &[T], _: &cpal::InputCallbackInfo| {
                for f in x.chunks_exact(ch) {
                    let _ = tx.push(f32::from_sample(f[c]));
                }
            },
            move |e| {
                if !matches!(e.kind(), ErrorKind::Xrun | ErrorKind::RealtimeDenied) {
                    lost.store(true, Relaxed);
                }
            },
            Some(Duration::from_secs(3)),
        )
        .map_err(|e| e.to_string())?;
    s.play().map_err(|e| e.to_string())?;
    Ok(s)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    Micro,
    /// Ce que le PC est en train de jouer (YouTube, un lecteur…). Windows seulement.
    Pc,
}

/// Suivi d'un enregistrement en cours.
#[derive(Default)]
pub struct Recording {
    pub stop: AtomicBool,
    level: AtomicU32,
}
impl Recording {
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Relaxed))
    }
}

/// Enregistre `seconds` secondes (bloquant : à lancer dans un fil à part).
pub fn record(source: Source, seconds: f32, state: &Arc<Recording>) -> Result<Vec<Frame>, String> {
    let host = cpal::default_host();
    let (device, cfg) = match source {
        Source::Micro => {
            let d = host.default_input_device().ok_or("Aucun micro trouvé")?;
            let c = d.default_input_config().map_err(|e| e.to_string())?;
            (d, c)
        }
        Source::Pc => {
            // Sous Windows, ouvrir la sortie en entrée donne ce qu'elle joue.
            let d = host.default_output_device().ok_or("Aucune sortie son trouvée")?;
            let c = d.default_output_config().map_err(|e| e.to_string())?;
            (d, c)
        }
    };
    let data = Arc::new(Mutex::new(Vec::<Frame>::new()));
    let failed = Arc::new(AtomicBool::new(false));
    let rate = cfg.sample_rate();
    let stream = match cfg.sample_format() {
        SampleFormat::F32 => listen::<f32>(&device, &cfg, &data, state, &failed),
        SampleFormat::I16 => listen::<i16>(&device, &cfg, &data, state, &failed),
        SampleFormat::I32 => listen::<i32>(&device, &cfg, &data, state, &failed),
        SampleFormat::U16 => listen::<u16>(&device, &cfg, &data, state, &failed),
        f => return Err(format!("Format non géré : {f}")),
    }?;
    let t0 = Instant::now();
    while t0.elapsed().as_secs_f32() < seconds && !state.stop.load(Relaxed) && !failed.load(Relaxed) {
        std::thread::sleep(Duration::from_millis(30));
    }
    drop(stream);
    let raw = std::mem::take(&mut *data.lock().unwrap_or_else(|e| e.into_inner()));
    if raw.len() < rate as usize {
        return Err(match source {
            Source::Micro => "Le micro n'a rien envoyé".into(),
            Source::Pc => "Le PC ne jouait rien".into(),
        });
    }
    Ok(if rate == SR { raw } else { resample(&raw, rate, SR) })
}

fn listen<T: SizedSample + Send + 'static>(
    d: &cpal::Device,
    cfg: &cpal::SupportedStreamConfig,
    data: &Arc<Mutex<Vec<Frame>>>,
    state: &Arc<Recording>,
    failed: &Arc<AtomicBool>,
) -> Result<cpal::Stream, String>
where
    f32: FromSample<T>,
{
    let (data, state, failed) = (data.clone(), state.clone(), failed.clone());
    let ch = cfg.channels().max(1) as usize;
    let s = d
        .build_input_stream(
            cfg.config(),
            move |x: &[T], _: &cpal::InputCallbackInfo| {
                let mut peak = 0f32;
                if let Ok(mut v) = data.lock() {
                    for f in x.chunks_exact(ch) {
                        let l = f32::from_sample(f[0]);
                        let r = if ch > 1 { f32::from_sample(f[1]) } else { l };
                        peak = peak.max(l.abs()).max(r.abs());
                        v.push([l, r]);
                    }
                }
                let old = state.level() * 0.9;
                state.level.store(peak.max(old).to_bits(), Relaxed);
            },
            move |e| {
                if !matches!(e.kind(), ErrorKind::Xrun | ErrorKind::RealtimeDenied) {
                    failed.store(true, Relaxed);
                }
            },
            Some(Duration::from_secs(3)),
        )
        .map_err(|e| e.to_string())?;
    s.play().map_err(|e| e.to_string())?;
    Ok(s)
}
