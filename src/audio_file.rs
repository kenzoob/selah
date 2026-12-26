//! Lecture des fichiers audio et mise à 48 kHz.

use crate::model::SR;
use std::path::Path;
use std::sync::Arc;

pub type Frame = [f32; 2];
pub type Clip = Arc<Vec<Frame>>;

pub const EXTENSIONS: [&str; 11] =
    ["wav", "mp3", "flac", "ogg", "m4a", "aac", "mp4", "aif", "aiff", "caf", "mka"];

pub fn decode(path: &Path) -> Result<Vec<Frame>, String> {
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::errors::Error;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::{FormatOptions, TrackType};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;

    let file = std::fs::File::open(path).map_err(|e| format!("fichier introuvable ({e})"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(e) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|_| "ce n'est pas un fichier audio que je sais lire".to_string())?;
    let track = format.default_track(TrackType::Audio).ok_or("aucune piste audio dedans")?;
    let id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|c| c.audio())
        .ok_or("format audio inconnu")?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|_| "ce format audio n'est pas pris en charge".to_string())?;

    let mut out: Vec<Frame> = Vec::new();
    let mut buf: Vec<f32> = Vec::new();
    let mut rate = 0u32;
    let mut bad = 0;
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            // Fin de fichier coupée net : on garde ce qui a été lu.
            Err(Error::IoError(_)) => break,
            Err(e) if out.is_empty() => return Err(format!("lecture impossible ({e})")),
            Err(_) => break,
        };
        if packet.track_id != id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(audio) => {
                let ch = audio.spec().channels().count().max(1);
                rate = audio.spec().rate();
                buf.resize(audio.samples_interleaved(), 0.0);
                audio.copy_to_slice_interleaved(&mut buf);
                out.extend(buf.chunks_exact(ch).map(|c| if ch == 1 { [c[0], c[0]] } else { [c[0], c[1]] }));
            }
            Err(Error::DecodeError(_)) if bad < 200 => bad += 1,
            Err(e) => {
                if out.is_empty() {
                    return Err(format!("lecture impossible ({e})"));
                }
                break;
            }
        }
    }
    if out.is_empty() || rate == 0 {
        return Err("le fichier est vide".into());
    }
    for f in &mut out {
        for s in f {
            if !s.is_finite() {
                *s = 0.0;
            }
        }
    }
    Ok(resample(&out, rate, SR))
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Changement de fréquence par sinc fenêtré (qualité studio, hors temps réel).
pub fn resample(src: &[Frame], from: u32, to: u32) -> Vec<Frame> {
    if from == to || src.is_empty() || from == 0 {
        return src.to_vec();
    }
    let g = gcd(from, to);
    let (num, den) = ((from / g) as u64, (to / g) as u64);
    let phases = den.min(4096) as usize;
    let ratio = to as f64 / from as f64;
    let cut = ratio.min(1.0) * 0.96;
    let half = (24.0 / ratio.min(1.0)).ceil() as i64;
    let taps = (half * 2) as usize;
    let bessel = |x: f64| {
        let (mut s, mut t, mut k) = (1.0, 1.0, 1.0);
        while t > 1e-10 * s {
            t *= (x / 2.0 / k) * (x / 2.0 / k);
            s += t;
            k += 1.0;
        }
        s
    };
    let beta = 8.5;
    let i0 = bessel(beta);
    let mut table = vec![0f32; phases * taps];
    for p in 0..phases {
        let frac = p as f64 / phases as f64;
        let row = &mut table[p * taps..(p + 1) * taps];
        let mut sum = 0.0;
        let mut vals = vec![0f64; taps];
        for (k, v) in vals.iter_mut().enumerate() {
            let x = (k as i64 - half + 1) as f64 - frac;
            let w = x / half as f64;
            if w.abs() < 1.0 {
                let y = std::f64::consts::PI * x * cut;
                let sinc = if y.abs() < 1e-9 { 1.0 } else { y.sin() / y };
                *v = sinc * bessel(beta * (1.0 - w * w).sqrt()) / i0;
                sum += *v;
            }
        }
        for (r, v) in row.iter_mut().zip(&vals) {
            *r = (*v / sum) as f32;
        }
    }
    let out_len = (src.len() as u64 * den / num) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len as u64 {
        let pos = i * num;
        let base = (pos / den) as i64;
        let phase = ((pos % den) * phases as u64 / den) as usize;
        let row = &table[phase * taps..(phase + 1) * taps];
        let first = base - half + 1;
        let (mut l, mut r) = (0f32, 0f32);
        for (k, c) in row.iter().enumerate() {
            let j = first + k as i64;
            if j >= 0 && (j as usize) < src.len() {
                let f = src[j as usize];
                l += f[0] * c;
                r += f[1] * c;
            }
        }
        out.push([l, r]);
    }
    out
}

/// Écrit un WAV 16 bits stéréo à 48 kHz.
pub fn write_wav(path: &Path, data: &[Frame]) -> Result<(), String> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: SR,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    for f in data {
        for s in f {
            w.write_sample((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).map_err(|e| e.to_string())?;
        }
    }
    w.finalize().map_err(|e| e.to_string())
}

/// Résumé (min, max) pour dessiner la forme d'onde.
pub fn overview(data: &[Frame], points: usize) -> Vec<(f32, f32)> {
    let n = data.len().max(1);
    (0..points)
        .map(|p| {
            let a = p * n / points;
            let b = ((p + 1) * n / points).max(a + 1).min(data.len());
            let step = ((b - a) / 256).max(1);
            data[a.min(data.len())..b].iter().step_by(step).fold((0f32, 0f32), |(lo, hi), f| {
                let m = (f[0] + f[1]) * 0.5;
                (lo.min(m), hi.max(m))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_changement_de_frequence_garde_la_note_et_la_duree() {
        let src: Vec<Frame> = (0..44100)
            .map(|i| {
                let v = (i as f32 * 1000.0 * std::f32::consts::TAU / 44100.0).sin() * 0.5;
                [v, v]
            })
            .collect();
        let out = resample(&src, 44100, 48000);
        assert_eq!(out.len(), 48000);
        let mut err = 0f32;
        for (i, f) in out.iter().enumerate().take(47000).skip(1000) {
            let want = (i as f64 * 1000.0 * std::f64::consts::TAU / 48000.0).sin() as f32 * 0.5;
            err = err.max((f[0] - want).abs());
        }
        assert!(err < 0.001, "écart {err}");
    }

    #[test]
    fn wav_aller_retour() {
        let p = std::env::temp_dir().join(format!("selah-{}.wav", std::process::id()));
        let d: Vec<Frame> = (0..4800).map(|i| [(i as f32 * 0.05).sin() * 0.7, 0.1]).collect();
        write_wav(&p, &d).unwrap();
        let r = decode(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!(r.len(), d.len());
        assert!(r.iter().zip(&d).all(|(a, b)| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3));
    }
}
