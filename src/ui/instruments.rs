//! Les sons du clavier : la liste, le réglage de chacun, et l'ajout d'un VST ou d'une banque.

use super::settings::choose;
use super::style::*;
use super::style::text;
use crate::app::App;
use crate::midi::Midi;
use crate::model::{Act, Insert, Layer, NOTES, PATCHES, Role};
use crate::{sf2, vst};
use eframe::egui::*;
use std::path::PathBuf;

#[derive(Default)]
pub struct State {
    /// À gauche : l'ajout au lieu de la liste.
    adding: bool,
    installed: Option<Vec<PathBuf>>,
    /// Banque .sf2 ouverte et ses sons.
    font: Option<(PathBuf, Vec<sf2::Tone>)>,
    filter: String,
    /// Fichier à lire, après avoir affiché « Lecture ».
    reading: Option<(PathBuf, u8)>,
    choice: Option<(PathBuf, Vec<(String, String, Role)>)>,
    error: Option<String>,
}
impl State {
    /// La page s'ouvre directement sur l'ajout.
    pub fn adding() -> Self {
        Self { adding: true, ..Default::default() }
    }
}

/// Touches physiques, de Do à Ré dièse au-dessus : la rangée du milieu fait les blanches.
const KEYS: [Key; 16] = [
    Key::A, Key::W, Key::S, Key::E, Key::D, Key::F, Key::T, Key::G, Key::Y, Key::H, Key::U, Key::J, Key::K, Key::O, Key::L, Key::P,
];

/// Le clavier du PC joue les instruments, pour essayer un son ou se passer de clavier MIDI.
#[derive(Default)]
pub struct Piano {
    octave: i32,
    held: [Option<u8>; 16],
    mouse: Option<usize>,
}

impl Piano {
    fn note(&mut self, midi: &Midi, i: usize, on: bool) {
        if let Some(n) = self.held[i].take() {
            midi.send([0x80, n, 0]);
        }
        if on {
            let n = (60 + 12 * self.octave + i as i32) as u8;
            self.held[i] = Some(n);
            midi.send([0x90, n, 100]);
        }
    }
    /// Rend vrai pour toute lettre : dans cet onglet, elles ne touchent pas aux pistes.
    pub fn down(&mut self, midi: &Midi, k: Key) -> bool {
        match k {
            Key::Z => self.shift(midi, -1),
            Key::X => self.shift(midi, 1),
            _ => match KEYS.iter().position(|x| *x == k) {
                Some(i) => self.note(midi, i, true),
                None => return matches!(k, Key::Q | Key::R | Key::I),
            },
        }
        true
    }
    pub fn up(&mut self, midi: &Midi, k: Key) {
        if let Some(i) = KEYS.iter().position(|x| *x == k) {
            self.note(midi, i, false);
        }
    }
    pub fn quiet(&mut self, midi: &Midi) {
        (0..16).for_each(|i| self.note(midi, i, false));
        self.mouse = None;
    }
    fn shift(&mut self, midi: &Midi, d: i32) {
        self.quiet(midi);
        self.octave = (self.octave + d).clamp(-3, 3);
    }
}

fn piano(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    let azerty = app.is_azerty();
    let mut c = Cut(r);
    let mut h = Cut(c.top(28.0));
    let p = &mut app.piano;
    let midi = &app.core.midi;
    if button(ui, h.right(34.0), "+", Tone::Quiet).on_hover_text("Une octave plus haut (touche X)").clicked() {
        p.shift(midi, 1);
    }
    let o = h.right(64.0);
    text(ui, o, Align2::CENTER_CENTER, &format!("Octave {}", p.octave + 4), body(T_SMALL), l.soft);
    if button(ui, h.right(34.0), "−", Tone::Quiet).on_hover_text(if azerty { "Une octave plus bas (touche W)" } else { "Une octave plus bas (touche Z)" }).clicked() {
        p.shift(midi, -1);
    }
    text(ui, h.0, Align2::LEFT_CENTER, "Dans cet onglet, les lettres de ton PC jouent ce son. Ton clavier MIDI aussi.", body(T_SMALL), l.soft);
    c.skip(vec2(0.0, 6.0));
    let r = c.0;
    let w = r.width() / 9.0;
    let place = |i: usize| {
        let (oct, n) = (i / 12, i % 12);
        let white = [0, 0, 1, 1, 2, 3, 3, 4, 4, 5, 5, 6][n] + 7 * oct;
        let x = r.min.x + white as f32 * w;
        if [1, 3, 6, 8, 10].contains(&n) {
            // La dernière noire dépasserait du bord : elle garde sa moitié gauche.
            let b = Rect::from_min_size(pos2(x + w * 0.7, r.min.y), vec2(w * 0.6, r.height() * 0.58));
            (b.intersect(r), true)
        } else {
            (Rect::from_min_size(pos2(x, r.min.y), vec2(w - 2.0, r.height())), false)
        }
    };
    let resp = ui.interact(r, Id::new("piano"), Sense::click_and_drag());
    // Un clic plus court qu'une image compte aussi : la note part, et s'arrête à l'image suivante.
    let at = (pressed(ui, &resp) || resp.is_pointer_button_down_on()).then(|| ui.input(|i| i.pointer.interact_pos())).flatten();
    if at.is_some() {
        ui.ctx().request_repaint();
    }
    let hit = at.and_then(|q| {
        let on = |black: bool| (0..16).find(|i| place(*i).1 == black && place(*i).0.contains(q));
        on(true).or_else(|| on(false))
    });
    if hit != p.mouse {
        if let Some(i) = p.mouse {
            p.note(midi, i, false);
        }
        if let Some(i) = hit {
            p.note(midi, i, true);
        }
        p.mouse = hit;
    }
    let names = if azerty { "QZSEDFTGYHUJKOLP" } else { "AWSEDFTGYHUJKOLP" };
    for black in [false, true] {
        for (i, n) in names.char_indices() {
            let (k, b) = place(i);
            if b != black {
                continue;
            }
            let on = p.held[i].is_some();
            let (fill, ink) = match (on, b) {
                (true, _) => (l.accent, l.bg),
                (_, true) => (l.bg, l.soft),
                _ => (l.raised, l.text),
            };
            ui.painter().rect_filled(k, SMALL, fill);
            if b {
                ui.painter().rect_stroke(k, SMALL, Stroke::new(1.0, l.line), StrokeKind::Inside);
            }
            text(ui, k.with_min_y(k.max.y - 24.0), Align2::CENTER_CENTER, &n.to_string(), body(T_SMALL), ink);
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui, area: Rect) {
    // Un son est toujours choisi : c'est lui qu'on entend et qu'on règle.
    let known = |id: u32| app.core.project.patches.iter().any(|p| p.id == id);
    if app.core.trying.is_none_or(|id| !known(id)) {
        app.core.trying = app.core.patch().map(|p| p.id).or(app.core.project.patches.first().map(|p| p.id));
    }
    let mut c = Cut(area);
    let left = c.left(320.0);
    c.skip(vec2(14.0, 0.0));
    if app.plugs.adding {
        add(app, ui, left);
    } else {
        sounds(app, ui, left);
    }
    detail(app, ui, c.0);
}

fn sounds(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    let mut c = Cut(r);
    let mut h = Cut(c.top(H));
    if button(ui, h.right(136.0), "Ajouter un son…", Tone::Plain).on_hover_text("Un VST3, ou un son pris dans une banque .sf2").clicked() {
        app.plugs = State::adding();
    }
    text(ui, h.0, Align2::LEFT_CENTER, "Mes sons", body(T_BIG), l.text);
    c.skip(vec2(0.0, 8.0));
    let id = Id::new("chercher-mes-sons");
    let mut find: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    if ui.place(c.top(H), TextEdit::singleline(&mut find).hint_text("Chercher : piano, marimba, nappe…").margin(Margin::symmetric(10, 8))).changed() {
        ui.data_mut(|d| d.insert_temp(id, find.clone()));
    }
    c.skip(vec2(0.0, 8.0));
    let shelves = super::choix::shelves(&app.core.project, &find);
    if shelves.iter().all(|s| s.1.is_empty()) {
        let r = c.top(60.0);
        text(ui, r, Align2::CENTER_CENTER, "Aucun son ne porte ce nom", body(T), l.soft);
    }
    let mut pick = None;
    ui.scope_builder(UiBuilder::new().max_rect(c.0).id_salt("sons"), |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let w = ui.available_width() - 10.0;
            let rows = shelves.iter().filter(|s| !s.1.is_empty()).flat_map(|(f, v)| std::iter::once((Some(*f), 0)).chain(v.iter().map(|x| (None, x.0))));
            for (family, id) in rows {
                if let Some(f) = family {
                    let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
                    text(ui, r.with_min_y(r.min.y + 6.0), Align2::LEFT_CENTER, f, body(T_SMALL), l.soft);
                    continue;
                }
                let Some(p) = app.core.project.patch(id) else { continue };
                let (r, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
                let on = app.core.trying == Some(p.id);
                if on || resp.hovered() {
                    ui.painter().rect_filled(r, SMALL, l.raised);
                }
                let r = r.shrink2(vec2(10.0, 0.0));
                let broken = p.layers.iter().any(|y| app.core.rack_errors.contains_key(&y.slot));
                text(ui, r, Align2::LEFT_CENTER, &p.name, body(T), if broken { l.bad } else { l.text });
                // Les touches qui le portent.
                let on_keys: Vec<_> = app.core.voices().iter().enumerate().filter(|(_, v)| **v == Some(p.id)).map(|(i, _)| (i + 1).to_string()).collect();
                text(ui, r, Align2::RIGHT_CENTER, &on_keys.join(" "), digits(17.0), l.tint);
                if resp.clicked() {
                    pick = Some(p.id);
                }
            }
        });
    });
    if pick.is_some() {
        app.core.trying = pick;
    }
}

fn add(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    let mut c = Cut(r);
    let mut h = Cut(c.top(H));
    if button(ui, h.right(80.0), "Retour", Tone::Quiet).clicked() {
        if app.plugs.font.is_some() || app.plugs.choice.is_some() {
            (app.plugs.font, app.plugs.choice) = (None, None);
        } else {
            app.plugs.adding = false;
        }
        return;
    }
    text(ui, h.0, Align2::LEFT_CENTER, "Ajouter un son", body(T_BIG), l.text);
    c.skip(vec2(0.0, 8.0));
    // La lecture bloque quelques secondes : l'écran le dit d'abord, elle part à l'image suivante.
    if let Some((path, frames)) = &mut app.plugs.reading {
        let line = c.top(24.0);
        text(ui, line, Align2::LEFT_CENTER, &format!("Lecture de {}…", vst::title(path)), body(T), l.tint);
        *frames += 1;
        if *frames > 3 {
            let path = path.clone();
            app.plugs.reading = None;
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("sf2")) {
                let path = app.core.keep_font(&path);
                match sf2::open(&path) {
                    Ok(f) => app.plugs.font = Some((path, sf2::tones(&f))),
                    Err(e) => app.plugs.error = Some(e),
                }
                return;
            }
            match vst::inside(&path) {
                Ok(mut v) if v.len() == 1 => {
                    let (name, class, role) = v.remove(0);
                    app.core.add_plugin(name, path, class, role);
                    app.plugs.adding = false;
                }
                Ok(v) if v.is_empty() => app.plugs.error = Some(format!("{} ne contient rien à jouer", vst::title(&path))),
                Ok(v) => app.plugs.choice = Some((path, v)),
                Err(e) => app.plugs.error = Some(e),
            }
        }
        ui.ctx().request_repaint();
        return;
    }
    if let Some(e) = &app.plugs.error {
        let h = para(ui, c.0, e, T_SMALL, l.bad);
        c.skip(vec2(0.0, h + 8.0));
    }
    if let Some((path, v)) = &app.plugs.font {
        let r = c.top(24.0);
        text(ui, r, Align2::LEFT_CENTER, &format!("{} sons dans {}", v.len(), vst::title(path)), body(T_SMALL), l.soft);
        let f = c.top(H);
        ui.place(f, TextEdit::singleline(&mut app.plugs.filter).hint_text("Chercher").vertical_align(Align::Center).margin(Margin::symmetric(9, 0)));
        c.skip(vec2(0.0, 6.0));
        let f = app.plugs.filter.to_lowercase();
        let v: Vec<_> = v.iter().filter(|t| f.is_empty() || t.name.to_lowercase().contains(&f)).collect();
        // On reste dans la banque : on en prend souvent plusieurs de suite.
        if let Some(i) = list(ui, c.0, &v.iter().map(|t| t.name.clone()).collect::<Vec<_>>()) {
            let (path, tone) = (path.clone(), v[i].clone());
            app.core.add_tone(path, &tone);
            app.core.trying = app.core.project.patches.last().map(|p| p.id);
        }
        return;
    }
    if let Some((path, v)) = app.plugs.choice.clone() {
        let h = Cut(c.top(28.0));
        text(ui, h.0, Align2::LEFT_CENTER, &format!("Dans {}", vst::title(&path)), body(T), l.soft);
        c.skip(vec2(0.0, 6.0));
        list(ui, c.0, &v.iter().map(|x| x.0.clone()).collect::<Vec<_>>()).inspect(|i| {
            let (name, class, role) = v[*i].clone();
            app.core.add_plugin(name, path.clone(), class, role);
            app.plugs.choice = None;
            app.plugs.adding = false;
        });
        return;
    }
    let mut b = Cut(c.top(H));
    let half = (b.0.width() - GAP) / 2.0;
    let mut open = None;
    if button(ui, b.left(half), "Banque .sf2…", Tone::Plain).on_hover_text("Un fichier SoundFont : pianos, cuivres, cordes… on en trouve des gratuits").clicked() {
        open = rfd::FileDialog::new().add_filter("SoundFont", &["sf2"]).pick_file();
    }
    b.skip(vec2(GAP, 0.0));
    if button(ui, b.0, "Autre VST3…", Tone::Plain).on_hover_text("Ouvrir un fichier .vst3 rangé ailleurs").clicked() {
        open = rfd::FileDialog::new().add_filter("VST3", &["vst3"]).pick_file();
    }
    if let Some(f) = open {
        (app.plugs.error, app.plugs.reading) = (None, Some((f, 0)));
    }
    c.skip(vec2(0.0, 12.0));
    let dir = app.core.store.root.join("Banques");
    let files = app
        .plugs
        .installed
        .get_or_insert_with(|| {
            // Les banques déjà gardées, puis les VST installés.
            let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sf2"))).collect();
            v.extend(vst::installed());
            v
        })
        .clone();
    if files.is_empty() {
        let dirs = vst::folders().iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n");
        para(ui, c.0, &format!("Aucun VST3 trouvé. J'ai regardé ici :\n{dirs}"), T, l.soft);
        return;
    }
    if files.len() > 12 {
        let f = c.top(H);
        ui.place(f, TextEdit::singleline(&mut app.plugs.filter).hint_text("Chercher").vertical_align(Align::Center).margin(Margin::symmetric(9, 0)));
        c.skip(vec2(0.0, 6.0));
    }
    let f = app.plugs.filter.to_lowercase();
    let files: Vec<_> = files.into_iter().filter(|p| f.is_empty() || vst::title(p).to_lowercase().contains(&f)).collect();
    if let Some(i) = list(ui, c.0, &files.iter().map(|p| vst::title(p)).collect::<Vec<_>>()) {
        app.plugs.error = None;
        app.plugs.reading = Some((files[i].clone(), 0));
    }
}

fn list(ui: &mut Ui, r: Rect, names: &[String]) -> Option<usize> {
    let l = look(ui);
    let mut out = None;
    ui.scope_builder(UiBuilder::new().max_rect(r).id_salt("vst"), |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let w = ui.available_width() - 10.0;
            for (i, n) in names.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(w, H), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, SMALL, l.raised);
                }
                let r = r.shrink2(vec2(10.0, 0.0));
                text(ui, r, Align2::LEFT_CENTER, n, body(T), l.text);
                text(ui, r, Align2::RIGHT_CENTER, "Prendre", body(T_SMALL), if resp.hovered() { l.tint } else { l.faint });
                if resp.clicked() {
                    out = Some(i);
                }
            }
        });
    });
    out
}

fn detail(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    panel(ui, r);
    let mut c = Cut(r.shrink(18.0));
    let r = c.bottom(150.0);
    piano(app, ui, r);
    c.0.max.y -= 14.0;
    let Some(i) = app.core.trying.and_then(|id| app.core.project.patches.iter().position(|p| p.id == id)) else {
        para(ui, c.0, "Aucun son. Ajoute un VST ou une banque .sf2 à gauche.", T, l.soft);
        return;
    };
    let mut p = app.core.project.patches[i].clone();

    let mut h = Cut(c.top(H));
    let mut gone = false;
    if button(ui, h.right(84.0), "Retirer", Tone::Quiet).on_hover_text("Ctrl + Z pour le remettre").clicked() {
        gone = true;
    }
    if button(ui, h.right(84.0), "Copier", Tone::Quiet).on_hover_text("Un second son qui part des mêmes réglages").clicked() {
        let id = app.core.new_patch(format!("{} 2", p.name), p.layers.clone());
        app.core.trying = Some(id);
        return;
    }
    h.0.max.x -= GAP;
    // Les huit chiffres d'abord ; le nom prend ce qui reste.
    let name = (h.0.width() - 96.0 - 32.0 * PATCHES as f32).clamp(120.0, 270.0);
    ui.place(h.left(name), TextEdit::singleline(&mut p.name).vertical_align(Align::Center).margin(Margin::symmetric(9, 0)));
    h.skip(vec2(16.0, 0.0));
    let w = text(ui, h.0, Align2::LEFT_CENTER, "Chiffre", body(T), l.soft);
    h.skip(vec2(w + 10.0, 0.0));
    for n in 0..PATCHES {
        let on = app.core.voices().get(n).copied().flatten() == Some(p.id);
        let b = h.left(29.0);
        h.skip(vec2(3.0, 0.0));
        if button(ui, b, &(n + 1).to_string(), if on { Tone::Lit } else { Tone::Plain }).on_hover_text("Le jouer avec ce chiffre").clicked() {
            app.core.put_voice(n, (!on).then_some(p.id));
        }
    }
    c.skip(vec2(0.0, 16.0));

    // Les couches : un ou plusieurs instruments, chacun sur sa partie du clavier.
    let all: Vec<(u32, String)> = app.core.project.rack.iter().filter(|s| s.role == Role::Instrument).map(|s| (s.id, s.name.clone())).collect();
    let head = Cut(c.top(20.0));
    let x = c.0.min.x;
    let cols = [(0.0, "Instrument"), (246.0, "Volume"), (430.0, "De la note"), (520.0, "à la note"), (606.0, "Hauteur")];
    for (dx, t) in cols {
        text(ui, head.0.with_min_x(x + dx), Align2::LEFT_CENTER, t, body(T_SMALL), l.soft);
    }
    c.skip(vec2(0.0, 4.0));
    let note = |n: f64, _: std::ops::RangeInclusive<usize>| format!("{} {}", NOTES[n as usize % 12], n as i32 / 12 - 1);
    let mut drop = None;
    let many = p.layers.len() > 1;
    for (k, y) in p.layers.iter_mut().enumerate() {
        let r = c.top(H);
        c.skip(vec2(0.0, 6.0));
        let at = |dx: f32, w: f32| Rect::from_min_size(pos2(x + dx, r.min.y), vec2(w, H));
        choose(ui, at(0.0, 238.0), &format!("instrument-{k}"), &mut y.slot, &all);
        volume(ui, at(246.0, 170.0).shrink2(vec2(0.0, 4.0)), "", &mut y.gain_db, true);
        let high = y.high;
        ui.place(at(430.0, 78.0), DragValue::new(&mut y.low).range(0..=high).speed(0.2).custom_formatter(note));
        let low = y.low;
        ui.place(at(520.0, 78.0), DragValue::new(&mut y.high).range(low..=127).speed(0.2).custom_formatter(note));
        ui.place(at(606.0, 78.0), DragValue::new(&mut y.shift).range(-36..=36).speed(0.1).custom_formatter(|v, _| match v as i32 {
            0 => "normale".into(),
            v if v % 12 == 0 => format!("{:+} oct.", v / 12),
            v => format!("{v:+}"),
        }));
        if many && button(ui, at(690.0, H), "×", Tone::Quiet).on_hover_text("Enlever cette couche").clicked() {
            drop = Some(k);
        }
        plug_line(app, ui, &mut c, y.slot);
    }
    if let Some(k) = drop {
        p.layers.remove(k);
    }
    c.skip(vec2(0.0, 4.0));
    let mut b = Cut(c.top(H));
    if p.layers.len() < 4 && !all.is_empty() {
        if chip(ui, &mut b, "Superposer un instrument", Tone::Plain).on_hover_text("Par exemple un piano avec des cordes dessous").clicked() {
            p.layers.push(Layer { slot: all[0].0, gain_db: -6.0, ..Default::default() });
        }
        if p.layers.len() == 1
            && chip(ui, &mut b, "Couper le clavier en deux", Tone::Plain).on_hover_text("La basse à gauche, ce son à droite ; le point de coupe se change après").clicked()
        {
            let bass = app.core.project.rack.iter().find(|s| s.built_in() == Some("basse")).map_or(all[0].0, |s| s.id);
            p.layers[0].low = 60;
            p.layers.push(Layer { slot: bass, high: 59, ..Default::default() });
        }
    }
    // Le numéro de programme : envoyé à un appareil, et attendu d'un clavier.
    let mut b = Cut(b.0);
    let x = b.right(86.0);
    let mut n = p.program.map_or(0, |n| n as i32 + 1);
    ui.place(x, DragValue::new(&mut n).range(0..=128).speed(0.2).custom_formatter(|v, _| if v < 1.0 { "aucun".into() } else { format!("{v:.0}") }));
    p.program = (n > 0).then(|| (n - 1) as u8);
    b.0.max.x -= 8.0;
    text(ui, b.0, Align2::RIGHT_CENTER, "Programme MIDI", body(T), l.soft);

    if p != app.core.project.patches[i] {
        app.core.project.patches[i] = p.clone();
    }
    c.skip(vec2(0.0, 14.0));
    effects(app, ui, c.0);
    if gone {
        app.core.remove_patch(p.id);
        app.core.say(format!("« {} » retiré, Ctrl + Z pour le remettre", p.name));
    }
}

/// Sous une couche, l'état de son VST : fenêtre, panne, chargement. Rien pour les sons de Selah.
fn plug_line(app: &mut App, ui: &mut Ui, c: &mut Cut, id: u32) {
    let l = look(ui);
    let Some(s) = app.core.project.rack.iter().find(|s| s.id == id).cloned() else { return };
    if s.built_in().is_some() {
        return;
    }
    let mut r = Cut(c.top(30.0));
    c.skip(vec2(0.0, 8.0));
    plug_buttons(app, ui, &mut r, s.id);
    let t = if let Some(e) = app.core.rack_errors.get(&id) {
        text(ui, r.0, Align2::LEFT_CENTER, e, body(T_SMALL), l.bad);
        return;
    } else if s.luxe().is_some() && !app.core.plugged(id) {
        "Se charge quand une louange s'en sert".into()
    } else if app.core.plugged(id) {
        if let Some(x) = s.luxe() { format!("Son de luxe, banque {}", x.file) } else if s.sf2() { format!("Son de la banque {}", vst::title(&s.path)) } else { "VST chargé, prêt à jouer".into() }
    } else if app.core.loading() == Some(&s.name) {
        "Chargement…".into()
    } else {
        "En attente".into()
    };
    text(ui, r.0, Align2::LEFT_CENTER, &t, body(T_SMALL), l.soft);
}

/// À gauche de la ligne : montrer la fenêtre, réessayer, fermer pour de bon.
fn plug_buttons(app: &mut App, ui: &mut Ui, r: &mut Cut, id: u32) {
    if app.core.rack_errors.contains_key(&id) {
        if chip(ui, r, "Réessayer", Tone::Plain).clicked() {
            app.core.retry_plugin(id);
        }
    } else if let Some(p) = app.core.rack.iter_mut().find(|p| p.id == id)
        && p.has_editor()
    {
        let open = p.is_open();
        let mut failed = None;
        if chip(ui, r, if open { "Fermer sa fenêtre" } else { "Ouvrir sa fenêtre" }, if open { Tone::Lit } else { Tone::Plain })
            .on_hover_text("À faire avant le culte : l'ouverture coupe son son un instant.")
            .clicked()
        {
            if open {
                p.close();
            } else if let Err(e) = p.open() {
                failed = Some(e);
            }
        }
        if let Some(e) = failed {
            app.core.warn(e);
        }
    }
    // Un son de luxe se charge et se décharge tout seul.
    if app.core.project.rack.iter().any(|s| s.id == id && s.luxe().is_some()) {
        return;
    }
    if chip(ui, r, "Décharger", Tone::Quiet).on_hover_text("Le retire de Selah et libère sa mémoire").clicked() {
        app.core.remove_plugin(id);
    }
}

/// Les VST d'effet : où ils s'appliquent, et leur dosage dans la louange en cours.
fn effects(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    let v: Vec<_> = app.core.project.rack.iter().filter(|s| s.role == Role::Effet).cloned().collect();
    let mut c = Cut(r);
    let line = c.0.min.y;
    if v.is_empty() {
        if let Some(n) = app.core.voices().iter().position(|v| *v == app.core.trying && v.is_some()) {
            let t = match app.core.bind_of(Act::Voice(n as u8)) {
                Some(b) => format!("Chiffre {} du PC, ou {} sur ton clavier.", n + 1, b.label()),
                None => format!("Chiffre {} du PC. Pour le relier à un bouton de ton clavier : Réglages, Mon clavier MIDI.", n + 1),
            };
            para(ui, c.0, &t, T_SMALL, l.soft);
        }
        return;
    }
    ui.painter().hline(c.0.x_range(), line, Stroke::new(1.0, l.line));
    c.skip(vec2(0.0, 8.0));
    let r = c.top(26.0);
    let who = &app.core.live.name;
    let t = if who.is_empty() { "Effets VST".into() } else { format!("Effets VST pour « {who} »") };
    text(ui, r, Align2::LEFT_CENTER, &t, body(T), l.text);
    ui.scope_builder(UiBuilder::new().max_rect(c.0).id_salt("effets"), |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let w = ui.available_width() - 10.0;
            for s in &v {
                let mut r = Cut(ui.allocate_exact_size(vec2(w, H), Sense::hover()).0);
                let mut u = app.core.live.rack_use(s.id);
                tick(ui, r.left(190.0), &s.name, &mut u.on);
                r.skip(vec2(GAP, 0.0));
                volume(ui, r.left(130.0).shrink2(vec2(0.0, 4.0)), "", &mut u.gain_db, u.on);
                app.core.live.set_rack(u);
                r.skip(vec2(GAP, 0.0));
                let mut i = s.insert;
                choose(ui, r.left(150.0), &format!("sur-{}", s.id), &mut i, &Insert::ALL.map(|(x, n)| (x, n.to_owned())));
                if let Some(x) = app.core.project.rack.iter_mut().find(|x| x.id == s.id) {
                    x.insert = i;
                }
                r.skip(vec2(GAP, 0.0));
                plug_buttons(app, ui, &mut r, s.id);
                if let Some(e) = app.core.rack_errors.get(&s.id) {
                    text(ui, r.0, Align2::LEFT_CENTER, e, body(T_SMALL), l.bad);
                }
            }
        });
    });
}
