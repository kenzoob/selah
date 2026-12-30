//! Essais de l'écran, en développement seulement : joue un scénario et garde des captures.
//! SELAH_SHOTS=dossier lance le scénario, puis ferme la fenêtre.
//! Avec SELAH_PILOTE en plus, rien n'est joué d'ici : l'état est écrit dans etat.txt, et un
//! programme extérieur envoie de vraies frappes. Il dépose shot.txt pour une capture, fin.txt pour finir.

use crate::app::{App, Tab};
use crate::model::{Act, Bind, Mode};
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
    /// La souris va là ; le bouton s'enfonce, se relâche, ou ne bouge pas.
    Mouse(f32, f32, Option<bool>),
    Shot(&'static str),
    Size(f32, f32),
}

static MOUSE: Mutex<Vec<Event>> = Mutex::new(vec![]);

/// Glisse les gestes du scénario parmi ceux de la vraie souris.
pub fn mouse(raw: &mut RawInput) {
    raw.events.append(&mut MOUSE.lock().unwrap());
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
        // L'écran Jouer seul, avec un clavier imaginaire et des touches tenues.
        fn keys(a: &mut App, k: &[u8]) {
            for n in 0..128 {
                a.core.midi.send([0x80, n, 0]);
            }
            k.iter().for_each(|n| a.core.midi.send([0x90, *n, 90]));
        }
        fn plug(a: &mut App, port: &str) {
            a.core.boards.insert(port.into(), crate::clavier::Board::from_port(port));
            a.core.midi.fake = Some(port.into());
        }
        let todo = if std::env::var_os("SELAH_ECRAN").is_some() { vec![
            Size(1280.0, 780.0),
            Wait(700),
            Ready,
            Run(|a| a.core.project.settings.master_db = -40.0),
            Shot("a-seul"),
            Run(|a| { plug(a, "PSR-E473"); keys(a, &[60, 64, 67, 71]); a.core.midi.send([0xB0, 64, 90]); }),
            Wait(350),
            Shot("b-un-son"),
            Run(|a| { a.core.set_mode(Mode::Dual); a.core.part = 1; a.core.set_voice(3); a.core.tone = (-0.4, 0.3); keys(a, &[57, 60, 64]); }),
            Wait(350),
            Shot("c-dual"),
            Run(|a| { a.core.live.key = 1; keys(a, &[58, 62, 65, 68]); }),
            Wait(300),
            Shot("c2-alterations"),
            Run(|a| a.core.live.key = 0),
            Run(|a| { plug(a, "DGX-670"); a.core.set_mode(Mode::Split); a.core.transpose(2); a.core.live.chords = true; keys(a, &[43, 67, 71, 74]); }),
            Wait(350),
            Shot("d-split"),
            Size(1120.0, 640.0),
            Run(|a| { a.core.knob = Some((Bind { port: "x".into(), kind: 0xB0, chan: 0, num: 21, bank: 0, act: Act::Cutoff }, 60, Instant::now())); }),
            Wait(500),
            Shot("e-petit"),
            Run(|a| { a.core.set_mode(Mode::Simple); a.core.project.settings.loops_open = true; a.core.recall(2); }),
            Wait(3600),
            Shot("f-loops-petit"),
            Size(1280.0, 780.0),
            Run(|a| a.core.silence()),
            Wait(500),
            Shot("g-loops"),
            Run(|a| { a.core.project.settings.loops_open = false; a.core.project.settings.light = true; a.core.set_mode(Mode::Split); keys(a, &[48, 64, 67]); }),
            Wait(500),
            Shot("h-clair"),
            Size(1600.0, 900.0),
            Run(|a| a.core.project.settings.light = false),
            Wait(500),
            Shot("i-grand"),
            // Les gestes, un par un, avec ce qu'ils ont changé.
            Size(1280.0, 780.0),
            Run(|a| { keys(a, &[]); a.core.midi.send([0xB0, 64, 0]); a.core.hands_mut().at = 55; a.core.set_mode(Mode::Split); a.core.part = 0; }),
            Wait(500),
            Mouse(494.0, 464.0, Some(true)),
            Mouse(530.0, 464.0, None),
            Mouse(578.0, 464.0, None),
            Mouse(578.0, 464.0, Some(false)),
            Run(|a| eprintln!("split 55 -> {}", a.core.hands().at)),
            Mouse(630.0, 670.0, Some(true)),
            Wait(200),
            Run(|a| eprintln!("souris sur une touche: {:?} allumees={:b}", a.finger, a.core.status.keys().count_ones())),
            Shot("j-souris"),
            Mouse(630.0, 670.0, Some(false)),
            Wait(200),
            Run(|a| eprintln!("relachee: {:?} allumees={}", a.finger, a.core.status.keys().count_ones())),
            Mouse(500.0, 330.0, Some(true)),
            Mouse(500.0, 330.0, Some(false)),
            Mouse(724.0, 180.0, Some(true)),
            Mouse(724.0, 180.0, Some(false)),
            Run(|a| eprintln!("part={} son={} second={:?}", a.core.part, a.core.voice, a.core.second().map(|p| p.name.clone()))),
            Shot("k-gauche-cordes"),
            Mouse(596.0, 357.0, Some(true)),
            Mouse(596.0, 357.0, Some(false)),
            Wait(200),
            Run(|a| { let c = crate::ui::choix::Choice::open(a, crate::ui::choix::Place::Voice(0)); a.choice = Some(c); }),
            Wait(300),
            Shot("l-choix"),
            Run(|a| a.choice = None),
            Run(|a| {
                let id = a.core.project.sounds.iter().find(|s| s.name == "Alujo").map(|s| s.id);
                a.sounds.chosen = id;
                a.tab = crate::app::Tab::Sounds;
                if let Some(id) = id { a.core.preview(id); }
            }),
            Wait(1500),
            Shot("n-grille"),
            Run(|a| { eprintln!("position d'écoute {:?}", a.sounds.chosen.and_then(|i| a.core.preview_at(i))); a.core.stop_preview(); a.tab = crate::app::Tab::Play; }),
            Mouse(1240.0, 560.0, Some(true)),
            Mouse(1240.0, 560.0, Some(false)),
            Wait(200),
            Mouse(1100.0, 75.0, Some(true)),
            Mouse(1100.0, 75.0, Some(false)),
            Wait(300),
            Shot("m-fiche-clavier"),
            Mouse(700.0, 700.0, Some(true)),
            Mouse(700.0, 700.0, Some(false)),
            Mouse(214.0, 418.0, Some(true)),
            Mouse(214.0, 418.0, Some(false)),
            Wait(300),
            Shot("m2-arpege"),
            Mouse(700.0, 700.0, Some(true)),
            Mouse(700.0, 700.0, Some(false)),
            Wait(200),
            Run(|a| {
                let b = a.core.project.banks.iter().position(|b| b.presets.iter().flatten().count() > 3).unwrap_or(0);
                a.core.bank = b;
                a.core.recall(0);
                a.core.set_words(WORDS.into(), 0);
                let l: Vec<_> = (0..4).filter(|k| a.core.project.banks[b].presets[*k].is_some()).map(|k| (b, k)).collect();
                a.core.set_order(&l);
                a.core.toast = None;
                a.page = crate::ui::louange::Page::Words { edit: false };
            }),
            Wait(300),
            Shot("o-paroles"),
            Run(|a| { a.core.set_words(WORDS.into(), 2); a.core.project.settings.words_size = 0.0; }),
            Wait(300),
            Shot("p-paroles-grand"),
            Run(|a| a.core.project.settings.light = true),
            Size(1120.0, 640.0),
            Wait(500),
            Shot("p2-paroles-petit"),
            Run(|a| a.page = crate::ui::louange::Page::Words { edit: true }),
            Wait(300),
            Shot("q-paroles-ecrire"),
            Run(|a| a.page = crate::ui::louange::Page::Order),
            Wait(300),
            Shot("r-ordre"),
            Run(|a| { a.page = Default::default(); a.core.project.settings.loops_open = true; }),
            Wait(300),
            Shot("s-loops-ordre"),
            Run(|a| { a.core.project.settings.loops_open = false; a.tab = crate::app::Tab::Instruments; }),
            Wait(300),
            Shot("t-mes-sons"),
            Run(|a| a.tab = crate::app::Tab::Settings),
            Wait(300),
            Shot("u-reglages"),
            Run(|a| a.buttons = true),
            Wait(300),
            Shot("u2-mon-clavier"),
        ] } else if pilot { vec![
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
                Some(Do::Mouse(x, y, press)) => {
                    let pos = pos2(x, y);
                    let mut q = MOUSE.lock().unwrap();
                    q.push(Event::PointerMoved(pos));
                    if let Some(pressed) = press {
                        q.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
                    }
                    drop(q);
                    self.until = Instant::now() + Duration::from_millis(120);
                    return true;
                }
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

const WORDS: &str = "Refrain :\nSol          Ré/Fa#\nMon âme chante ton nom\nMim          Do\nToi qui relèves les petits\nSol        Ré7      Sol\nToi qui fais lever le jour\n\nCouplet 1 :\n[Sol]Ma voix se lève avec le [Do]matin\n[Ré]Et mes mains s'ouvrent [Sol]vers toi\n[Mim]La nuit s'en va, je [Do]marche encore\n[Ré]Tu me tiens par la [Sol]main\n\nCouplet 2 :\n[Sol]Quand le chemin se fait [Do]long\n[Ré]Ta parole éclaire mes [Sol]pas\n[Mim]Je n'ai plus peur, je [Do]chante encore\n[Ré]Ta bonté ne finit [Sol]pas\n\nPont :\nDo Ré | Sol x2\n";
