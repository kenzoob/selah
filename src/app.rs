//! La fenêtre : onglets, clavier, et ce que chaque écran doit retenir.

use crate::core::Core;
use crate::model::*;
use crate::ui::{choix, instruments, louange, picker, play, record, settings, sounds, style, tempo};
use crate::ui::style::*;
use eframe::egui::*;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Play,
    Instruments,
    Sounds,
    Tempo,
    Record,
    Settings,
}
const TABS: [(Tab, &str); 6] = [
    (Tab::Play, "Jouer"),
    (Tab::Instruments, "Sons"),
    (Tab::Sounds, "Loops"),
    (Tab::Tempo, "Tempo"),
    (Tab::Record, "Enregistrer"),
    (Tab::Settings, "Réglages"),
];

pub struct App {
    pub core: Core,
    pub tab: Tab,
    pub picker: Option<picker::Picker>,
    /// La page pour changer de son, quand elle est ouverte.
    pub choice: Option<choix::Choice>,
    /// Paroles ou ordre du culte, ouverts sous les huit sons.
    pub page: louange::Page,
    pub sounds: sounds::State,
    pub plugs: instruments::State,
    /// Mesure affichée : celle qui joue, pas celle qui attend.
    pub meter: Meter,
    /// Dans Réglages : la page des boutons MIDI est ouverte.
    pub buttons: bool,
    pub piano: instruments::Piano,
    /// La touche que tient la souris sur le clavier dessiné.
    pub finger: Option<u8>,
    azerty: bool,
    theme: Option<(bool, u32)>,
    typing: bool,
    #[cfg(debug_assertions)]
    shots: Option<crate::shots::Shots>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, core: Core) -> Self {
        style::install(&cc.egui_ctx);
        Self {
            core,
            tab: Tab::Play,
            picker: None,
            choice: None,
            page: Default::default(),
            sounds: Default::default(),
            plugs: Default::default(),
            meter: Meter::default(),
            buttons: false,
            piano: Default::default(),
            finger: None,
            azerty: azerty(),
            theme: None,
            typing: false,
            #[cfg(debug_assertions)]
            shots: crate::shots::Shots::from_env(),
        }
    }

    /// Lettres imprimées sur les touches des pistes et des effets, selon le clavier.
    pub fn letters(&self) -> ([&'static str; 8], [&'static str; 8]) {
        if self.is_azerty() {
            (["A", "Z", "E", "R", "T", "Y", "U", "I"], ["Q", "S", "D", "F", "G", "H", "J", "K"])
        } else {
            (["Q", "W", "E", "R", "T", "Y", "U", "I"], ["A", "S", "D", "F", "G", "H", "J", "K"])
        }
    }
    pub fn is_azerty(&self) -> bool {
        self.core.project.settings.azerty.unwrap_or(self.azerty)
    }

    /// Rend vrai si la touche a servi.
    pub fn key(&mut self, ctx: &Context, key: Key, physical: Option<Key>, repeat: bool, m: Modifiers) -> bool {
        const DIGITS: [Key; PATCHES] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8];
        const SONGS: [Key; PRESETS] = [Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::F10];
        const ROW1: [Key; 8] = [Key::Q, Key::W, Key::E, Key::R, Key::T, Key::Y, Key::U, Key::I];
        const ROW2: [Key; 8] = [Key::A, Key::S, Key::D, Key::F, Key::G, Key::H, Key::J, Key::K];
        let c = &mut self.core;
        if m.command {
            if key == Key::Z && !repeat {
                c.undo();
                return true;
            }
            return false;
        }
        if m.alt {
            return false;
        }
        // Ces quatre-là se répètent quand on garde le doigt dessus.
        match key {
            Key::ArrowUp => c.nudge_bpm(1.0),
            Key::ArrowDown => c.nudge_bpm(-1.0),
            Key::ArrowRight if !repeat => c.nudge_key(1),
            Key::ArrowLeft if !repeat => c.nudge_key(-1),
            _ => {
                if repeat {
                    return true;
                }
                let p = physical.unwrap_or(key);
                if let Some(n) = DIGITS.iter().position(|k| *k == p || *k == key) {
                    c.set_voice(n);
                } else if let Some(n) = SONGS.iter().position(|k| *k == key) {
                    c.recall(n);
                } else if key == Key::M {
                    c.live.click = !c.live.click;
                } else if self.tab == Tab::Instruments && self.piano.down(&c.midi, p) {
                    // Dans cet onglet, les lettres sont un piano.
                } else if let Some(i) = ROW1.iter().position(|k| *k == p) {
                    if c.live.tracks[i].sound.is_some() {
                        c.live.tracks[i].on = !c.live.tracks[i].on;
                    }
                } else if let Some(i) = ROW2.iter().position(|k| *k == p) {
                    c.shot(i);
                } else {
                    match key {
                        Key::Space => c.play_stop(),
                        Key::Enter => c.tap(),
                        Key::Backspace => c.fade_out(),
                        // En attente d'un bouton MIDI, Échap renonce au lieu de couper le son.
                        Key::Escape if c.midi.learning().is_some() => c.midi.learn(None),
                        Key::Escape => c.silence(),
                        Key::Plus => c.transpose(1),
                        Key::Minus => c.transpose(-1),
                        Key::PageUp => c.turn_page(-1),
                        Key::PageDown => c.turn_page(1),
                        Key::F11 => {
                            let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
                        }
                        _ => return false,
                    }
                }
            }
        }
        true
    }

    fn header(&mut self, ui: &mut Ui, r: Rect) {
        let l = look(ui);
        let mut c = Cut(r.shrink2(vec2(14.0, 0.0)));
        for (tab, name) in TABS {
            let w = width(ui, name, T) + 28.0;
            let b = c.left(w);
            let resp = ui.interact(b, Id::new(("tab", name)), Sense::click());
            if resp.clicked() {
                self.tab = tab;
            }
            let on = self.tab == tab;
            let color = if on || resp.hovered() { l.text } else { l.soft };
            text(ui, b, Align2::CENTER_CENTER, name, body(T), color);
            if tab == Tab::Record && self.core.recording() {
                ui.painter().circle_filled(pos2(b.min.x + 5.0, b.center().y), 4.0, l.accent);
            }
            if on {
                let y = b.max.y - 1.5;
                ui.painter().hline(b.min.x + 14.0..=b.max.x - 14.0, y, Stroke::new(3.0, l.text));
            }
        }
        // À droite, l'état : la phrase dit ce qui ne va pas, sinon elle rassure en gris.
        let core = &self.core;
        let (t, bad) = match (&core.toast, &core.out) {
            (Some(t), _) => (t.text.clone(), t.bad),
            (_, None) => ("Pas de carte son".into(), true),
            (_, Some(o)) => {
                let mut t = o.name.split(" (").next().unwrap_or(&o.name).to_owned();
                if let Some(ms) = o.latency_ms() {
                    t += &format!(" · {ms:.0} ms");
                }
                // Sur l'écran Jouer, le clavier a déjà sa place.
                if self.tab != Tab::Play
                    && let Some((p, _)) = core.board()
                {
                    t += &format!(" · {}", core.board_name(&p));
                }
                (t, false)
            }
        };
        c.skip(vec2(24.0, 0.0));
        text(ui, c.0, Align2::RIGHT_CENTER, &t, body(T_SMALL), if bad { l.bad } else if core.toast.is_some() { l.text } else { l.soft });
    }

    pub fn import_dialog(&mut self, kind: Option<Kind>, track: Option<usize>) {
        if let Some(f) = rfd::FileDialog::new().add_filter("Sons et loops", &crate::audio_file::EXTENSIONS).set_title("Ajouter des sons").pick_files() {
            self.core.import(f, kind, track);
        }
    }

    fn dropped(&mut self, ctx: &Context) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        if files.is_empty() {
            return;
        }
        match self.tab {
            Tab::Tempo => self.core.find_in_file(files[0].clone()),
            // Lâchée sur l'écran de jeu, une loop va droit dans la première piste libre.
            Tab::Play if files.len() == 1 && self.core.at.is_some() && self.core.live.tracks.iter().any(|t| t.sound.is_none()) => {
                let free = self.core.live.tracks.iter().position(|t| t.sound.is_none());
                self.core.import(files, Some(Kind::Boucle), free);
            }
            _ => {
                self.core.import(files, None, None);
                self.tab = Tab::Sounds;
            }
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut RawInput) {
        #[cfg(debug_assertions)]
        crate::shots::mouse(raw);
        // Pendant qu'on écrit un nom ou qu'une fenêtre est ouverte, le clavier ne joue pas.
        if self.typing || self.picker.is_some() || self.choice.is_some() || Popup::is_any_open(ctx) {
            self.piano.quiet(&self.core.midi);
            return;
        }
        let mut events = std::mem::take(&mut raw.events);
        events.retain(|e| match e {
            Event::Key { key, physical_key, pressed: false, .. } => {
                self.piano.up(&self.core.midi, physical_key.unwrap_or(*key));
                true
            }
            Event::WindowFocused(false) => {
                self.piano.quiet(&self.core.midi);
                true
            }
            Event::Key { key, physical_key, pressed, repeat, modifiers } => {
                !(*pressed && self.key(ctx, *key, *physical_key, *repeat, *modifiers))
            }
            _ => true,
        });
        raw.events = events;
    }

    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        let s = &self.core.project.settings;
        let want = (s.light, (s.zoom * 100.0) as u32);
        if self.theme != Some(want) {
            self.theme = Some(want);
            ctx.set_theme(if s.light { Theme::Light } else { Theme::Dark });
            ctx.set_zoom_factor(s.zoom.clamp(0.7, 2.0));
        }
        self.dropped(ctx);
        self.core.tick();
        if self.tab != Tab::Instruments {
            self.piano.quiet(&self.core.midi);
            if self.choice.is_none() {
                self.core.trying = None;
            }
        }
        // Le clavier dessiné n'est plus là pour relâcher sa touche.
        if (self.tab != Tab::Play || self.core.project.settings.loops_open || self.page != louange::Page::None)
            && let Some(k) = self.finger.take()
        {
            self.core.midi.send([0x80, k, 0]);
        }
        if !self.core.armed() {
            self.meter = self.core.live.meter;
        }
        // Les touches s'allument sous les doigts : l'écran suit de près dès qu'on joue.
        let c = &self.core;
        let busy = c.playing() || c.fading() || c.previewing.is_some() || c.status.keys() != 0;
        let ms = if busy { 25 } else if self.tab == Tab::Play { 45 } else { 80 };
        ctx.request_repaint_after(Duration::from_millis(ms));
        #[cfg(debug_assertions)]
        if let Some(mut s) = self.shots.take() {
            if s.step(self, ctx) {
                self.shots = Some(s);
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let l = look(ui);
        let full = ui.ctx().content_rect();
        ui.painter().rect_filled(full, 0.0, l.bg);
        let mut c = Cut(full);
        let head = c.top(44.0);
        ui.painter().rect_filled(head, 0.0, l.panel);
        self.header(ui, head);
        let area = c.0.shrink(14.0);
        match self.tab {
            Tab::Play => play::show(self, ui, area),
            Tab::Sounds => sounds::show(self, ui, area),
            Tab::Instruments => instruments::show(self, ui, area),
            Tab::Tempo => tempo::show(self, ui, area),
            Tab::Record => record::show(self, ui, area),
            Tab::Settings => settings::show(self, ui, area),
        }
        picker::show(self, ui.ctx());
        choix::show(self, ui.ctx());
        if ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) {
            ui.painter().rect_stroke(full.shrink(4.0), BIG, Stroke::new(3.0, l.accent), StrokeKind::Inside);
        }
        self.typing = ui.ctx().text_edit_focused();
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.core.close();
    }
}

#[cfg(windows)]
fn azerty() -> bool {
    // France et Belgique ; ailleurs, les touches sont rangées comme sur un QWERTY.
    let l = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout(0) } as usize;
    matches!((l >> 16) & 0xFFFF, 0x040C | 0x080C)
}
#[cfg(not(windows))]
fn azerty() -> bool {
    std::env::var("LANG").is_ok_and(|l| l.starts_with("fr_FR") || l.starts_with("fr_BE"))
}
