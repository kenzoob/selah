#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analysis;
mod app;
mod audio_file;
mod audio_out;
mod clavier;
mod core;
mod demo;
mod engine;
mod fx;
mod input;
mod jobs;
mod luxe;
mod midi;
mod paroles;
mod model;
mod pad;
mod recorder;
mod rhythm;
mod sf2;
#[cfg(debug_assertions)]
mod shots;
mod stretch;
mod synth;
mod ui;
mod upgrade;
mod vst;

use eframe::egui::{IconData, ViewportBuilder};

fn main() {
    let store = match model::Store::open() {
        Ok(s) => s,
        Err(e) => return sorry(&format!("Impossible d'ouvrir le dossier de Selah.\n{e}")),
    };
    // Deux fenêtres écriraient l'une sur l'autre.
    let lock = std::fs::File::create(store.root.join(".ouvert"));
    if let Ok(f) = &lock
        && matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock))
    {
        return sorry("Selah est déjà ouvert.");
    }
    let log = store.root.join("erreur.txt");
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let _ = std::fs::write(&log, format!("Selah {}\n{p}\n{}", env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture()));
        default(p);
    }));
    stay_awake();
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Selah")
            .with_app_id("selah")
            .with_inner_size([1280.0, 780.0])
            .with_min_inner_size([1120.0, 640.0])
            .with_icon(icon()),
        persist_window: true,
        ..Default::default()
    };
    let r = eframe::run_native("Selah", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, core::Core::new(store, cc.egui_ctx.clone()))))));
    if let Err(e) = r {
        sorry(&format!("La fenêtre n'a pas pu s'ouvrir.\n{e}"));
    }
}

fn sorry(t: &str) {
    rfd::MessageDialog::new().set_title("Selah").set_description(t).show();
}

/// Quatre barres, une par temps, la première allumée.
fn icon() -> IconData {
    const N: usize = 64;
    let mut rgba = vec![0; N * N * 4];
    for (i, p) in rgba.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i % N, i / N);
        let bar = (x >= 11 && x < 53).then(|| (x - 11) / 11).filter(|b| (x - 11) % 11 < 8 && y >= [12, 28, 22, 34][*b] && y < 52);
        p.copy_from_slice(match bar {
            Some(0) => &[0xF2, 0xA9, 0x3B, 255],
            Some(_) => &[0xEE, 0xE6, 0xD6, 255],
            None => &[0x1B, 0x1A, 0x18, 255],
        });
    }
    IconData { rgba, width: N as u32, height: N as u32 }
}

/// Ni mise en veille ni écran noir pendant le culte, et priorité au son.
#[cfg(windows)]
fn stay_awake() {
    use windows_sys::Win32::System::{Power::*, Threading::*};
    unsafe {
        SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
        SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS);
    }
}
#[cfg(not(windows))]
fn stay_awake() {}
