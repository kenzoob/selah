//! Essais de l'écran, en développement seulement : joue un scénario et garde des captures.
//! SELAH_SHOTS=dossier lance le scénario, puis ferme la fenêtre.
//! Avec SELAH_PILOTE en plus, rien n'est joué d'ici : l'état est écrit dans etat.txt, et un
//! programme extérieur envoie de vraies frappes. Il dépose shot.txt pour une capture, fin.txt pour finir.

use crate::app::{App, Tab};
use eframe::egui::*;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

enum Do {
    Wait(u64),
    Ready,
    Press(Key),
    Tab(Tab),
    Run(fn(&mut App)),
    Shot(&'static str),
    Size(f32, f32),
}

pub struct Shots {
    dir: PathBuf,
    todo: std::vec::IntoIter<Do>,
    until: Instant,
    ready: bool,
    pilot: bool,
    waiting: Option<(String, Arc<Mutex<Option<Arc<ColorImage>>>>)>,
}

impl Shots {
    pub fn from_env() -> Option<Self> {
        let dir = PathBuf::from(std::env::var_os("SELAH_SHOTS")?);
        use Do::*;
        let pilot = std::env::var_os("SELAH_PILOTE").is_some();
        let todo = if pilot { vec![
            Size(1280.0, 720.0),
            Wait(700),
            Ready,
            Run(|a| {
                a.core.project.settings.master_db = -30.0;
                if let Some(d) = std::env::var_os("SELAH_PLUGS") {
                    let f = PathBuf::from(d).join("Synthe.vst3");
                    let (n, c, r) = crate::vst::inside(&f).unwrap().remove(0);
                    a.core.add_plugin(n, f, c, r);
                }
            }),
        ] } else { vec![
            Size(1280.0, 720.0),
            Wait(700),
            Ready,
            Shot("01-depart"),
            Press(Key::F3),
            Wait(3400),
            Press(Key::Num5),
            Wait(150),
            Shot("02-joue"),
            Press(Key::F4),
            Wait(150),
            Shot("03-attend"),
            Wait(4000),
            Press(Key::W),
            Press(Key::A),
            Press(Key::ArrowUp),
            Wait(200),
            Shot("04-modifie"),
            Run(|a| {
                a.core.revert();
                a.core.edit = true;
            }),
            Wait(300),
            Shot("05-edition"),
            Run(|a| a.picker = Some(crate::ui::picker::Picker::new(crate::ui::picker::Target::Track(1)))),
            Wait(400),
            Shot("06-choix"),
            Run(|a| {
                a.picker = None;
                a.core.edit = false;
            }),
            Press(Key::Escape),
            Tab(crate::app::Tab::Sounds),
            Wait(700),
            Shot("07-sons"),
            Tab(crate::app::Tab::Instruments),
            Wait(300),
            Shot("08-instruments"),
            Run(|a| {
                let p = a.core.project.patches[0].clone();
                let mut y = p.layers.clone();
                y.push(crate::model::Layer { slot: a.core.project.rack[4].id, low: 0, high: 59, shift: 12, gain_db: -6.0 });
                a.core.trying = Some(a.core.new_patch("Piano et cordes".into(), y));
            }),
            Wait(300),
            Shot("08b-couches"),
            Tab(crate::app::Tab::Record),
            Run(|a| a.core.record_toggle()),
            Wait(1800),
            Shot("08c-enregistre"),
            Run(|a| a.core.record_toggle()),
            Wait(600),
            Shot("08d-enregistre"),
            Tab(crate::app::Tab::Tempo),
            Wait(200),
            Shot("09-tempo-vide"),
            Run(|a| {
                let f = std::fs::read_dir(a.core.store.sounds()).unwrap().flatten().map(|e| e.path()).max_by_key(|p| p.metadata().map_or(0, |m| m.len()));
                a.core.find_in_file(f.unwrap());
            }),
            Wait(6000),
            Shot("10-tempo"),
            Tab(crate::app::Tab::Settings),
            Wait(200),
            Shot("11-reglages"),
            Run(|a| {
                a.buttons = true;
                a.core.midi.learn(Some(crate::model::Act::Voice(1)));
            }),
            Wait(200),
            Shot("11b-boutons"),
            Run(|a| {
                a.buttons = false;
                a.core.midi.learn(None);
            }),
            Run(|a| a.core.project.settings.light = true),
            Tab(crate::app::Tab::Play),
            Press(Key::F2),
            Press(Key::Space),
            Wait(2500),
            Shot("12-clair"),
            Size(1600.0, 900.0),
            Wait(500),
            Shot("13-grand"),
            Press(Key::Escape),
            Wait(300),
        ]};
        Some(Self { dir, todo: todo.into_iter(), until: Instant::now(), ready: false, pilot, waiting: None })
    }

    fn shoot(&mut self, n: String, ctx: &Context) {
        let slot = Arc::new(Mutex::new(None));
        self.waiting = Some((n, slot.clone()));
        ctx.request_screenshot(move |img| *slot.lock().unwrap() = Some(img));
    }

    pub fn step(&mut self, app: &mut App, ctx: &Context) -> bool {
        if let Some((name, slot)) = &self.waiting {
            let Some(img) = slot.lock().unwrap().take() else { return true };
            let mut out = format!("P6\n{} {}\n255\n", img.size()[0], img.size()[1]).into_bytes();
            img.pixels().iter().for_each(|p| out.extend_from_slice(&p.to_array()[..3]));
            std::fs::write(self.dir.join(format!("{name}.ppm")), out).unwrap();
            self.waiting = None;
        }
        if self.ready {
            if app.core.ready() < 1.0 {
                return true;
            }
            self.ready = false;
        }
        while Instant::now() >= self.until {
            match self.todo.next() {
                None if self.pilot => {
                    if self.dir.join("fin.txt").exists() {
                        self.pilot = false;
                        continue;
                    }
                    let shot = self.dir.join("shot.txt");
                    if let Ok(n) = std::fs::read_to_string(&shot) {
                        let _ = std::fs::remove_file(&shot);
                        self.shoot(n.trim().to_owned(), ctx);
                        return true;
                    }
                    let c = &app.core;
                    let s = &c.status;
                    let state = serde_json::json!({
                        "son": app.core.voice + 1,
                        "transpose": app.core.live.transpose,
                        "octave": app.core.live.octave,
                        "accords": app.core.live.chords,
                        "enreg": app.core.recording(),
                        "apprend": app.core.midi.learning().map(|a| a.name()),
                        "essai": app.core.trying,
                        "joue": c.playing(), "modifie": c.modified(), "attend": c.armed(), "nom": c.live.name, "bpm": c.live.bpm, "ton": c.live.key,
                        "clic": c.live.click, "pistes": c.live.tracks.iter().map(|t| t.on).collect::<Vec<_>>(),
                        "effets": s.shots.load(std::sync::atomic::Ordering::Relaxed), "crete": s.peak(0), "onglet": app.tab as u8,
                        "midi": s.midi.load(std::sync::atomic::Ordering::Relaxed), "baisse": c.fading(),
                        "vst": c.rack.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), "ouverts": c.rack.iter().map(|p| p.is_open()).collect::<Vec<_>>(),
                        "erreurs": c.rack_errors, "trouve": c.found.as_ref().map(|f| (f.name.clone(), f.tempo.as_ref().map(|t| t.bpm))),
                        "souci": c.find_error, "ppp": ctx.pixels_per_point(), "charge": s.load(), "coupures": s.xruns.load(std::sync::atomic::Ordering::Relaxed),
                    });
                    let tmp = self.dir.join("etat.tmp");
                    let _ = std::fs::write(&tmp, state.to_string());
                    let _ = std::fs::rename(tmp, self.dir.join("etat.txt"));
                    ctx.request_repaint_after(Duration::from_millis(30));
                    return true;
                }
                None => {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return false;
                }
                Some(Do::Wait(ms)) => self.until = Instant::now() + Duration::from_millis(ms),
                Some(Do::Ready) => {
                    self.ready = true;
                    return true;
                }
                Some(Do::Press(k)) => {
                    app.key(ctx, k, Some(k), false, Modifiers::NONE);
                }
                Some(Do::Tab(t)) => app.tab = t,
                Some(Do::Run(f)) => f(app),
                Some(Do::Size(w, h)) => ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(w, h))),
                Some(Do::Shot(n)) => {
                    self.shoot(n.to_owned(), ctx);
                    return true;
                }
            }
        }
        true
    }
}
