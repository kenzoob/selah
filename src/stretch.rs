//! Étire une boucle à un autre tempo sans changer la note, et la transpose si besoin.
//! Moteur : Signalsmith Stretch (C++, licence MIT), dans `vendor/`.

use crate::audio_file::Frame;
use crate::model::SR;
use std::ffi::c_void;

unsafe extern "C" {
    fn signalsmith_stretch_create_preset_default(ch: i32, sr: f32) -> *mut c_void;
    fn signalsmith_stretch_destroy(h: *mut c_void);
    fn signalsmith_stretch_input_latency(h: *mut c_void) -> usize;
    fn signalsmith_stretch_output_latency(h: *mut c_void) -> usize;
    fn signalsmith_stretch_set_transpose_factor_semitones(h: *mut c_void, semis: f32, limit: f32);
    fn signalsmith_stretch_process(h: *mut c_void, i: *mut f32, il: usize, o: *mut f32, ol: usize);
}

struct Stretch(*mut c_void);
impl Drop for Stretch {
    fn drop(&mut self) {
        unsafe { signalsmith_stretch_destroy(self.0) }
    }
}

/// Rend un tour complet de la boucle `src` en `out_len` échantillons, raccord compris.
pub fn render_loop(src: &[Frame], out_len: usize, semis: f32) -> Vec<Frame> {
    let (l, m) = (src.len(), out_len.max(1));
    if l == 0 {
        return vec![[0.0; 2]; m];
    }
    if l == m && semis == 0.0 {
        return src.to_vec();
    }
    let st = unsafe { Stretch(signalsmith_stretch_create_preset_default(2, SR as f32)) };
    let (il, ol) = unsafe {
        if semis != 0.0 {
            signalsmith_stretch_set_transpose_factor_semitones(st.0, semis, 8000.0 / SR as f32);
        }
        (signalsmith_stretch_input_latency(st.0), signalsmith_stretch_output_latency(st.0))
    };
    let ratio = l as f64 / m as f64;
    // La boucle est servie en rond ; on jette le temps de chauffe et on prend un tour entier.
    let delay = il as f64 / ratio + ol as f64;
    let warm = SR as f64 * 0.5;
    let turns = ((warm - delay).max(0.0) / m as f64).ceil().max(1.0);
    let first = (delay + turns * m as f64).round() as usize;
    let tail = (SR as usize / 100).min(m / 4);
    let need = first + m + tail;

    const B: usize = 512;
    let mut out: Vec<Frame> = Vec::with_capacity(m + tail);
    let mut ibuf = vec![0f32; ((B as f64 * ratio).ceil() as usize + 2) * 2];
    let mut obuf = vec![0f32; B * 2];
    let (mut done, mut fed) = (0usize, 0usize);
    while done < need {
        let n = B.min(need - done);
        let want = ((done + n) as f64 * ratio).round() as usize;
        let ni = want - fed;
        for k in 0..ni {
            let f = src[(fed + k) % l];
            ibuf[k * 2] = f[0];
            ibuf[k * 2 + 1] = f[1];
        }
        unsafe { signalsmith_stretch_process(st.0, ibuf.as_mut_ptr(), ni, obuf.as_mut_ptr(), n) };
        for k in 0..n {
            if done + k >= first {
                out.push([obuf[k * 2], obuf[k * 2 + 1]]);
            }
        }
        fed = want;
        done += n;
    }
    for i in 0..tail {
        let t = (i as f32 + 0.5) / tail as f32;
        let e = out[m + i];
        for c in 0..2 {
            out[i][c] = e[c] * (1.0 - t) + out[i][c] * t;
        }
    }
    out.truncate(m);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn onsets(d: &[Frame]) -> Vec<usize> {
        // Position du maximum dans chaque quart de boucle.
        let q = d.len() / 4;
        (0..4)
            .map(|k| {
                // fenêtre centrée sur le temps attendu
                let c = k * q;
                (0..q)
                    .map(|j| (c + j + d.len() - q / 2) % d.len())
                    .max_by(|a, b| d[*a][0].abs().total_cmp(&d[*b][0].abs()))
                    .unwrap()
            })
            .collect()
    }

    /// Un coup court sur chaque temps doit rester sur chaque temps après étirement.
    #[test]
    fn les_coups_restent_sur_le_temps() {
        let l = 96_000; // 4 temps à 120
        let mut src = vec![[0f32; 2]; l];
        for k in 0..4 {
            for j in 0..600 {
                let v = (j as f32 * 0.4).sin() * (-(j as f32) / 120.0).exp();
                src[k * l / 4 + j] = [v, v];
            }
        }
        let base = onsets(&src);
        for bpm in [90.0, 105.0, 132.0, 150.0] {
            let m = (4.0 * 60.0 / bpm * SR as f64).round() as usize;
            let out = render_loop(&src, m, 0.0);
            assert_eq!(out.len(), m);
            for (k, p) in onsets(&out).iter().enumerate() {
                let want = (base[k] as f64 * m as f64 / l as f64).round() as i64;
                let mut d = *p as i64 - want;
                if d > m as i64 / 2 {
                    d -= m as i64;
                }
                let ms = d as f64 * 1000.0 / SR as f64;
                println!("{bpm} temps {k} : {ms:.1} ms");
                assert!(ms.abs() < 12.0, "{bpm} : temps {k} décalé de {ms:.1} ms");
            }
        }
    }

    fn freq(d: &[Frame]) -> f64 {
        let mut z = 0;
        for w in d.windows(2) {
            if w[0][0] <= 0.0 && w[1][0] > 0.0 {
                z += 1;
            }
        }
        z as f64 * SR as f64 / d.len() as f64
    }

    #[test]
    fn note_gardee_et_transposee_sans_clac() {
        let l = 48_000;
        let src: Vec<Frame> = (0..l)
            .map(|i| {
                let v = (i as f32 * 220.0 * std::f32::consts::TAU / SR as f32).sin() * 0.5;
                [v, v]
            })
            .collect();
        for (m, semis, want) in [(60_000, 0.0, 220.0), (40_000, 0.0, 220.0), (48_000, 3.0, 261.63), (52_000, -5.0, 164.81)] {
            let out = render_loop(&src, m, semis);
            let f = freq(&out);
            assert!((f / want - 1.0).abs() < 0.012, "{m} {semis}: {f} au lieu de {want}");
            let step = |a: Frame, b: Frame| (a[0] - b[0]).abs();
            let normal = out.windows(2).map(|w| step(w[0], w[1])).fold(0f32, f32::max);
            let seam = step(out[m - 1], out[0]);
            assert!(seam <= normal * 1.5, "raccord {seam} contre {normal}");
        }
    }
}
