//! Sous les huit sons : ce que font les deux mains, et le clavier tel qu'il est branché.

use super::choix::{Choice, Place, neighbour, put};
use super::style::*;
use super::style::text;
use crate::app::{App, Tab};
use crate::clavier;
use crate::model::*;
use eframe::egui::*;
use std::time::Duration;

/// Une hauteur de ligne pour tout le panneau : les trois colonnes s'alignent.
const ROW: f32 = 28.0;
/// Les amplitudes de pitch qu'on trouve sur les claviers.
pub const BENDS: [u8; 7] = [1, 2, 3, 4, 5, 7, 12];
const STEP: f32 = 34.0;
pub const TALL: f32 = STEP * 3.0 + ROW + 24.0;

pub fn signed(v: i32) -> String {
    if v > 0 { format!("+{v}") } else { v.to_string().replace('-', "−") }
}
/// Do3 est le Do du milieu, comme sur les Yamaha.
fn note(k: u8) -> String {
    format!("{}{}", NOTES[k as usize % 12], k as i32 / 12 - 2)
}
/// La couleur d'une partie : la même sur sa carte, son panneau et ses touches.
pub fn paint(l: &Look, part: usize) -> Color32 {
    if part == 0 { l.accent } else { l.text }
}
/// Le nom d'une partie, ou rien quand un seul son joue.
pub fn part_name(mode: Mode, part: usize) -> &'static str {
    match (mode, part) {
        (Mode::Simple, _) => "",
        (Mode::Split, 0) => "main droite",
        (Mode::Split, _) => "main gauche",
        (Mode::Dual, 0) => "son principal",
        (Mode::Dual, _) => "deuxième son",
    }
}

/// La même chose en un mot, pour les petites cartes.
pub fn tag(mode: Mode, part: usize) -> &'static str {
    match (mode, part) {
        (Mode::Simple, _) => "",
        (Mode::Split, 0) => "droite",
        (Mode::Split, _) => "gauche",
        (Mode::Dual, 0) => "son 1",
        (Mode::Dual, _) => "son 2",
    }
}

/// Nom à gauche, − valeur + à droite.
fn counter(ui: &mut Ui, r: Rect, name: &str, value: &str, lit: bool) -> Option<i8> {
    let l = look(ui);
    let mut c = Cut(r);
    let mut out = None;
    if button(ui, c.right(34.0), "+", Tone::Plain).clicked() {
        out = Some(1);
    }
    text(ui, c.right(44.0), Align2::CENTER_CENTER, value, digits(20.0), if lit { l.tint } else { l.text });
    if button(ui, c.right(34.0), "−", Tone::Plain).clicked() {
        out = Some(-1);
    }
    text(ui, c.0, Align2::LEFT_CENTER, name, body(T), l.text);
    out
}

pub fn show(app: &mut App, ui: &mut Ui, r: Rect) {
    panel(ui, r);
    let mut c = Cut(r.shrink(12.0));
    let left = c.left(244.0);
    c.skip(vec2(18.0, 0.0));
    let right = c.right(262.0);
    c.0.max.x -= 18.0;
    how(app, ui, left);
    parts(app, ui, c.0);
    colour(app, ui, right);
}

/// Un son, dual, split, transposition, octave, accords.
fn how(app: &mut App, ui: &mut Ui, r: Rect) {
    let row = |i: usize| Rect::from_min_size(r.min + vec2(0.0, STEP * i as f32), vec2(r.width(), ROW));
    let mode = app.core.hands().mode;
    for (i, (m, name, tip)) in [
        (Mode::Simple, "Un son", "Un seul son sur tout le clavier"),
        (Mode::Dual, "Dual", "Deux sons ensemble sous les mêmes doigts"),
        (Mode::Split, "Split", "Un son pour la main gauche, un autre pour la droite"),
    ]
    .into_iter()
    .enumerate()
    {
        let b = grid(row(0), 3, 1, 6.0, i);
        if button(ui, b, name, if mode == m { Tone::Lit } else { Tone::Plain }).on_hover_text(tip).clicked() {
            app.core.set_mode(m);
        }
    }
    let t = app.core.live.transpose as i32;
    if let Some(d) = counter(ui, row(1), "Transposition", &signed(t), t != 0) {
        app.core.transpose(d);
    }
    let o = app.core.live.octave as i32;
    if let Some(d) = counter(ui, row(2), "Octave", &signed(o), o != 0) {
        app.core.octave(d);
    }
    let key = NOTES[app.core.live.key as usize];
    let live = &mut app.core.live;
    let tone = |on| if on { Tone::Lit } else { Tone::Plain };
    if button(ui, grid(row(3), 3, 1, 6.0, 0), "Accords", tone(live.chords))
        .on_hover_text(format!("Une seule touche joue l'accord entier, juste en {key}. En split, seulement à la main gauche."))
        .clicked()
    {
        live.chords = !live.chords;
    }
    if button(ui, grid(row(3), 3, 1, 6.0, 1), "Tenir", tone(live.hold))
        .on_hover_text("L'accord continue quand tu lèves les mains, jusqu'au suivant. En split, seulement à la main gauche.")
        .clicked()
    {
        live.hold = !live.hold;
    }
    let was = live.arp.on;
    let arp = button(ui, grid(row(3), 3, 1, 6.0, 2), "Arpège", tone(was))
        .on_hover_text("Les notes de l'accord sortent une par une, sur le tempo. En split, seulement à la main gauche.");
    if arp.clicked() {
        live.arp.on = !was;
    }
    // L'allumer montre ses réglages ; ils se referment d'un clic ailleurs.
    let id = Id::new("arpege");
    if arp.clicked() && !was {
        Popup::open_id(ui.ctx(), id);
    }
    Popup::from_response(&arp).id(id).open_memory(None).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(230.0);
        ui.spacing_mut().button_padding = vec2(9.0, 5.0);
        let a = &mut live.arp;
        ui.label("Sens");
        ui.horizontal(|ui| {
            for (w, t) in [(Way::Up, "Monte"), (Way::Down, "Descend"), (Way::Both, "Monte et descend")] {
                ui.selectable_value(&mut a.way, w, t);
            }
        });
        ui.label("Notes par temps");
        ui.horizontal(|ui| {
            for n in [1, 2, 3, 4, 6] {
                ui.selectable_value(&mut a.rate, n, n.to_string());
            }
        });
        ui.label("Octaves");
        ui.horizontal(|ui| {
            for n in [1, 2, 3] {
                ui.selectable_value(&mut a.octaves, n, n.to_string());
            }
        });
    });
}

/// Les quatre réglages que portent les molettes de la plupart des claviers.
fn colour(app: &mut App, ui: &mut Ui, r: Rect) {
    let row = |i: usize| Rect::from_min_size(r.min + vec2(0.0, STEP * i as f32), vec2(r.width(), ROW));
    let pc = |v: f32| format!("{:.0} %", v * 100.0);
    volume(ui, row(0), "Volume", &mut app.core.project.settings.keys_db, true);
    let v = app.core.project.settings.keys_reverb;
    slide(ui, row(1), "Réverb", &mut app.core.project.settings.keys_reverb, 0.0, &pc(v), v > 0.0);
    let v = app.core.tone.0;
    let name = if v == 0.0 { "neutre".into() } else { format!("{} %", signed((v * 100.0).round() as i32)) };
    let mut p = (v + 1.0) / 2.0;
    if slide(ui, row(2), "Cutoff", &mut p, 0.5, &name, v != 0.0).on_hover_text("À gauche le son se ferme, à droite il s'éclaircit").changed() {
        let v = p * 2.0 - 1.0;
        app.core.tone.0 = if v.abs() < 0.024 { 0.0 } else { v };
    }
    let v = app.core.tone.1;
    slide(ui, row(3), "Résonance", &mut app.core.tone.1, 0.0, &pc(v), v > 0.0);
}

fn parts(app: &mut App, ui: &mut Ui, r: Rect) {
    match app.core.hands().mode {
        Mode::Simple => part(app, ui, r, 0),
        // La main gauche à gauche ; en dual, le son principal d'abord.
        m => {
            let order = if m == Mode::Split { [1, 0] } else { [0, 1] };
            for (i, p) in order.into_iter().enumerate() {
                part(app, ui, grid(r, 2, 1, 10.0, i), p);
            }
        }
    }
}

fn part(app: &mut App, ui: &mut Ui, r: Rect, n: usize) {
    let l = look(ui);
    let mode = app.core.hands().mode;
    let two = mode != Mode::Simple;
    let patch = if n == 0 { app.core.patch() } else { app.core.second() }.cloned();
    let chosen = two && app.core.part == n;
    let resp = ui.interact(r, Id::new(("partie", n)), if two { Sense::click() } else { Sense::hover() });
    let line = if chosen { paint(l, n) } else if two && resp.hovered() { l.soft } else { l.line };
    ui.painter().rect(r, BIG, l.bg, Stroke::new(if chosen { 2.0 } else { 1.0 }, line), StrokeKind::Inside);
    if resp.clicked() {
        app.core.part = n;
    }
    let mut c = Cut(r.shrink2(vec2(12.0, 9.0)));
    let mut head = Cut(c.top(18.0));
    let dot = head.left(16.0);
    ui.painter().circle_filled(dot.left_center() + vec2(4.0, 0.0), 4.0, paint(l, n));
    let cap = match part_name(mode, n) {
        "" => "Ce que tu joues".to_owned(),
        p => {
            let mut p = p.to_owned();
            p[..1].make_ascii_uppercase();
            p
        }
    };
    let w = text(ui, head.0, Align2::LEFT_CENTER, &cap, body(T_SMALL), l.soft);
    head.skip(vec2(w + 14.0, 0.0));
    let slots: Vec<&str> = patch
        .iter()
        .flat_map(|p| &p.layers)
        .filter_map(|y| app.core.project.rack.iter().find(|s| s.id == y.slot))
        .map(|s| s.name.as_str())
        .collect();
    let (note, bad) = if n == 1 && app.core.clash() {
        ("même instrument que l'autre son : il reste muet".to_owned(), true)
    } else if chosen {
        ("1 à 8 changent ce son".to_owned(), false)
    } else {
        // Le nom de l'instrument n'apprend rien quand c'est aussi celui du son.
        (slots.iter().filter(|s| patch.as_ref().is_some_and(|p| p.name != **s)).copied().collect::<Vec<_>>().join(" + "), false)
    };
    text(ui, head.0, Align2::RIGHT_CENTER, &note, body(T_SMALL), if bad { l.bad } else { l.soft });

    let foot = c.bottom(ROW);
    let mut mid = Cut(c.0);
    let place = if n == 0 { Place::Voice(app.core.voice) } else { Place::Second };
    let tall = ROW.min(mid.0.height());
    let side = |r: Rect| Rect::from_center_size(r.center(), vec2(r.width(), tall));
    let mut take = None;
    // Le son d'à côté, sans ouvrir de page.
    let next = side(mid.right(30.0));
    mid.0.max.x -= 4.0;
    let prev = side(mid.right(30.0));
    mid.0.max.x -= 8.0;
    for (r, step, tip) in [(prev, -1, "Le son d'avant dans la même famille"), (next, 1, "Le son suivant dans la même famille")] {
        let resp = button(ui, r, "", Tone::Quiet).on_hover_text(tip);
        let (o, d) = (r.center(), step as f32);
        let tint = if resp.hovered() { l.text } else { l.soft };
        ui.painter().add(Shape::convex_polygon(vec![o + vec2(-3.0 * d, -5.5), o + vec2(-3.0 * d, 5.5), o + vec2(4.0 * d, 0.0)], tint, Stroke::NONE));
        if resp.clicked() {
            take = patch.as_ref().and_then(|p| neighbour(&app.core.project, p.id, step));
        }
    }
    let name = patch.as_ref().map_or("Choisir un son", |p| p.name.as_str());
    let size = if two { 21.0 } else { 30.0 };
    let pick = ui.interact(side(mid.0), Id::new(("nom-du-son", n)), Sense::click()).on_hover_text("Changer de son");
    let tint = if pick.hovered() { l.accent } else if patch.is_some() { l.text } else { l.faint };
    text(ui, mid.0, Align2::LEFT_CENTER, name, body(size), tint);
    if pick.clicked() {
        app.choice = Some(Choice::open(app, place));
    }

    if two {
        let mut f = Cut(foot);
        let h = app.core.hands();
        let o = h.octave[n] as i32;
        if let Some(d) = counter(ui, f.left((f.0.width() * 0.52).clamp(150.0, 190.0)), "Oct.", &signed(o), o != 0) {
            let v = &mut app.core.hands_mut().octave[n];
            *v = (*v + d).clamp(-3, 3);
        }
        f.skip(vec2(10.0, 0.0));
        let mut g = h.gain_db[n];
        if volume(ui, f.0, "", &mut g, n == 0).on_hover_text("Le volume de ce son, pour l'équilibrer avec l'autre").changed() {
            app.core.hands_mut().gain_db[n] = g;
        }
    } else if let Some(p) = &patch {
        let mut f = Cut(foot);
        if chip(ui, &mut f, "Changer de son", Tone::Plain).on_hover_text("Tous les sons, rangés par famille").clicked() {
            app.choice = Some(Choice::open(app, place));
        }
        if chip(ui, &mut f, "Régler ce son", Tone::Plain).on_hover_text("Ouvre le VST et ses réglages").clicked() {
            app.tab = Tab::Instruments;
            app.core.trying = Some(p.id);
        }
    }
    if let Some(id) = take {
        put(app, place, id);
    }
}

/// Le clavier branché, son nom, sa taille et ses pédales.
pub fn badge(app: &mut App, ui: &mut Ui, c: &mut Cut) {
    let l = look(ui);
    let (sus, sost, soft) = app.core.status.pedals();
    let r = c.right(74.0);
    let b = Rect::from_center_size(pos2(r.max.x - 11.0, r.center().y), vec2(22.0, 10.0));
    ui.painter().rect_filled(b, 2.0, l.raised);
    ui.painter().rect_filled(Rect::from_min_size(b.min, vec2(b.width() * sus, b.height())), 2.0, l.accent);
    text(ui, r.with_max_x(b.min.x - 7.0), Align2::RIGHT_CENTER, "Pédale", body(T_SMALL), if sus > 0.0 { l.text } else { l.soft });
    ui.interact(r, Id::new("pedale"), Sense::hover()).on_hover_text("S'allume avec ta pédale. À l'envers ? Clique sur le nom du clavier.");
    for (on, name) in [(sost, "sostenuto"), (soft, "douce")] {
        if on {
            c.0.max.x -= 10.0;
            let w = width(ui, name, T_SMALL);
            text(ui, c.right(w + 2.0), Align2::RIGHT_CENTER, name, body(T_SMALL), l.tint);
        }
    }
    c.0.max.x -= 14.0;

    let Some((port, board)) = app.core.board().map(|(p, b)| (p, b.clone())) else {
        let t = "Branche ton clavier, il sera reconnu tout seul";
        let r = c.right(width(ui, t, T) + 4.0);
        text(ui, r, Align2::RIGHT_CENTER, t, body(T), l.soft);
        return;
    };
    let t = format!("{} · {} touches", app.core.board_name(&port), board.width());
    let r = c.right((width(ui, &t, T) + 44.0).min(380.0));
    let resp = button(ui, r, "", Tone::Plain).on_hover_text("Son nom, sa taille, sa pédale");
    ui.painter().circle_filled(r.left_center() + vec2(15.0, 0.0), 4.0, l.accent);
    text(ui, r.with_min_x(r.min.x + 27.0).with_max_x(r.max.x - 10.0), Align2::LEFT_CENTER, &t, body(T), l.text);
    let id = Id::new("clavier-nom");
    Popup::menu(&resp).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(300.0);
        let mut name = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| app.core.board_name(&port));
        ui.label("Son nom");
        let e = ui.add(TextEdit::singleline(&mut name).desired_width(280.0).margin(Margin::symmetric(9, 7)));
        if e.changed() {
            ui.data_mut(|d| d.insert_temp(id, name.clone()));
            let n = name.trim().to_owned();
            app.core.remember(&port, |k| k.name = (!n.is_empty()).then_some(n));
        }
        if e.lost_focus() {
            ui.data_mut(|d| d.remove::<String>(id));
        }
        ui.label("Nombre de touches");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding = vec2(8.0, 5.0);
            for (n, span) in clavier::sizes() {
                if ui.selectable_label(board.span == span, n.to_string()).clicked() {
                    app.core.remember(&port, |k| k.span = Some(span));
                }
            }
        });
        ui.separator();
        let mut solo = app.core.solo(&port);
        if ui.checkbox(&mut solo, "Ignorer l'accompagnement du clavier").on_hover_text("Ses styles et ses morceaux ne jouent pas dans Selah, seulement tes doigts").changed() {
            app.core.remember(&port, |k| k.solo = Some(solo));
        }
        let mut flip = app.core.known(&port).is_some_and(|k| k.flip);
        if ui.checkbox(&mut flip, "Ma pédale marche à l'envers").changed() {
            app.core.remember(&port, |k| k.flip = flip);
        }
        ui.separator();
        ui.label("Amplitude du pitch, en demi-tons");
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding = vec2(8.0, 5.0);
            for n in BENDS {
                ui.selectable_value(&mut app.core.project.settings.bend, n, n.to_string());
            }
        });
        let on = app.core.midi.learning() == Some(Act::Pitch);
        let bound = app.core.bind_of(Act::Pitch).map(|b| b.label());
        let t = match (&bound, on) {
            (_, true) => "Tourne la molette qui fera le pitch…".to_owned(),
            (Some(b), _) => format!("Pitch aussi sur {b}"),
            _ => "Mettre le pitch sur une autre molette".into(),
        };
        ui.horizontal(|ui| {
            if ui.selectable_label(on || bound.is_some(), t).on_hover_text("La molette de pitch de ton clavier marche déjà. Ici, tu peux en choisir une autre, ou un bouton rotatif.").clicked() {
                app.core.midi.learn((!on).then_some(Act::Pitch));
            }
            if bound.is_some() && ui.button("×").on_hover_text("Oublier cette molette").clicked() {
                app.core.unbind(Act::Pitch);
            }
        });
        ui.separator();
        if ui.button("Choisir ce que font ses boutons").clicked() {
            app.tab = Tab::Settings;
            app.buttons = true;
            ui.close();
        }
    });
}

/// Place d'une touche blanche ou noire dans le dessin.
struct Plan {
    r: Rect,
    from: i32,
    w: f32,
}
impl Plan {
    fn new(r: Rect, (a, b): (u8, u8)) -> Self {
        let n = Self::white(b) - Self::white(a) + 1;
        Self { r, from: Self::white(a), w: r.width() / n as f32 }
    }
    fn white(k: u8) -> i32 {
        [0, 0, 1, 1, 2, 3, 3, 4, 4, 5, 5, 6][k as usize % 12] + 7 * (k as i32 / 12)
    }
    fn black(k: u8) -> bool {
        matches!(k % 12, 1 | 3 | 6 | 8 | 10)
    }
    fn key(&self, k: u8) -> Rect {
        let x = self.r.min.x + (Self::white(k) - self.from) as f32 * self.w;
        if Self::black(k) {
            Rect::from_min_size(pos2(x + self.w * 0.7, self.r.min.y), vec2(self.w * 0.6, self.r.height() * 0.6))
        } else {
            Rect::from_min_size(pos2(x, self.r.min.y), vec2(self.w - 1.5, self.r.height()))
        }
    }
}

/// Le clavier du musicien, à sa taille. Les touches qu'il enfonce s'allument.
pub fn keyboard(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    let mut c = Cut(r);
    let head = c.top(24.0);
    c.skip(vec2(0.0, 6.0));
    let span = app.core.board().map_or((36, 96), |(_, b)| b.span);
    let h = app.core.hands();
    let mode = if app.core.second().is_some() { h.mode } else { Mode::Simple };
    let bands = c.top(12.0);
    c.skip(vec2(0.0, 3.0));
    let plan = Plan::new(c.0, span);
    let down = app.core.status.keys();

    // La souris joue aussi : pratique pour écouter un son sans clavier branché.
    let resp = ui.interact(c.0, Id::new("touches"), Sense::click_and_drag());
    let at = (pressed(ui, &resp) || resp.is_pointer_button_down_on()).then(|| ui.input(|i| i.pointer.interact_pos())).flatten();
    let hit = at.and_then(|q| {
        let on = |black: bool| (span.0..=span.1).find(|k| Plan::black(*k) == black && plan.key(*k).contains(q));
        on(true).or_else(|| on(false))
    });
    if hit != app.finger {
        if let Some(k) = app.finger {
            app.core.midi.send([0x80, k, 0]);
        }
        if let Some(k) = hit {
            app.core.midi.send([0x90, k, 96]);
        }
        app.finger = hit;
    }
    if at.is_some() {
        ui.ctx().request_repaint();
    }

    let dark = ui.visuals().dark_mode;
    let part_of = |k: u8| if mode == Mode::Split && k < h.at { 1 } else { 0 };
    for black in [false, true] {
        for k in (span.0..=span.1).filter(|k| Plan::black(*k) == black) {
            let q = plan.key(k).intersect(c.0);
            let on = down & (1 << k) != 0;
            let fill = if on { paint(l, part_of(k)) } else if !black { l.raised } else if dark { l.bg } else { l.soft };
            ui.painter().rect_filled(q, 3.0, fill);
            if black || (on && part_of(k) == 1) {
                ui.painter().rect_stroke(q, 3.0, Stroke::new(1.0, if on { l.ink } else { l.line }), StrokeKind::Inside);
            }
            // Sur fond clair, une touche noire tenue à gauche serait noire sur gris foncé : on la pointe.
            if on && black && !dark && part_of(k) == 1 {
                ui.painter().circle_filled(q.center_bottom() - vec2(0.0, 10.0), 3.5, l.bg);
            }
            if !black && k % 12 == 0 && plan.w > 15.0 {
                let ink = if !on { l.faint } else if part_of(k) == 0 { l.ink } else { l.bg };
                text(ui, q.with_min_y(q.max.y - 20.0).expand2(vec2(4.0, 0.0)), Align2::CENTER_CENTER, &note(k), body(11.0), ink);
            }
        }
    }

    // Une bande par son, au-dessus des touches qu'il occupe.
    let band = |x0: f32, x1: f32, y: f32, h: f32, part: usize| {
        ui.painter().rect_filled(Rect::from_min_max(pos2(x0, y), pos2(x1, y + h)), 2.0, paint(l, part));
    };
    let (x0, x1, y) = (bands.min.x, bands.max.x, bands.min.y);
    let at = h.at.clamp(span.0, span.1);
    let cut = plan.key(at).min.x;
    match mode {
        Mode::Simple => band(x0, x1, y + 6.0, 5.0, 0),
        Mode::Dual => {
            band(x0, x1, y, 5.0, 1);
            band(x0, x1, y + 6.5, 5.0, 0);
        }
        Mode::Split => {
            band(x0, (cut - 5.0).max(x0), y + 6.0, 5.0, 1);
            band((cut + 4.0).min(x1), x1, y + 6.0, 5.0, 0);
        }
    }
    let mut chord = Cut(head);
    if mode == Mode::Split {
        let t = format!("split sur {}", note(at));
        let w = width(ui, &t, T_SMALL) + 20.0;
        let x = (cut - w / 2.0).clamp(head.min.x, head.max.x - w);
        let tag = Rect::from_min_size(pos2(x, head.min.y), vec2(w, 22.0));
        // On attrape l'étiquette comme le trait.
        let grip = tag.union(Rect::from_center_size(pos2(cut - 0.5, bands.center().y), vec2(26.0, 40.0)));
        let g = ui.interact(grip, Id::new("point-split"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
        let g = g.on_hover_text("Glisse pour changer l'endroit où les deux mains se séparent");
        if g.dragged()
            && let Some(p) = g.interact_pointer_pos()
        {
            let far = |k: &u8| ((plan.key(*k).min.x - p.x).abs() * 10.0) as i32;
            if let Some(k) = (span.0 + 1..=span.1).min_by_key(far) {
                app.core.hands_mut().at = k;
            }
        }
        let hot = g.hovered() || g.dragged();
        ui.painter().vline(cut - 0.75, bands.min.y..=c.0.max.y, Stroke::new(2.0, l.text));
        ui.painter().rect(tag, SMALL, l.raised, Stroke::new(1.0, if hot { l.text } else { l.line }), StrokeKind::Inside);
        ui.painter().vline(cut - 0.75, tag.max.y..=bands.min.y, Stroke::new(2.0, l.text));
        text(ui, tag, Align2::CENTER_CENTER, &t, body(T_SMALL), l.text);
        chord.0.max.x = tag.min.x - 10.0;
    }
    if let Some(n) = clavier::chord(down) {
        text(ui, chord.0, Align2::LEFT_CENTER, &n, body(T_BIG), l.text);
    } else if mode != Mode::Split {
        text(ui, chord.0, Align2::LEFT_CENTER, "Le nom de l'accord s'affiche ici quand tu joues", body(T_SMALL), l.faint);
    }
    knob(app, ui, head);
}

/// Une molette que Selah ne connaît pas vient de tourner : on propose de lui donner un rôle.
fn knob(app: &mut App, ui: &mut Ui, r: Rect) {
    let Some((b, _, when)) = &app.core.knob else { return };
    let (label, when) = (b.label(), *when);
    let l = look(ui);
    let mut c = Cut(r);
    let resp = button(ui, c.right(92.0), "Relier à…", Tone::Plain);
    c.0.max.x -= 10.0;
    text(ui, c.0, Align2::RIGHT_CENTER, &format!("Cette molette ({label}) ne fait rien encore"), body(T_SMALL), l.text);
    let mut act = None;
    let open = Popup::menu(&resp).show(|ui| {
        for a in [Act::Cutoff, Act::Resonance, Act::KeysReverb, Act::VolKeys, Act::VolMaster, Act::Filter, Act::Reverb, Act::Echo] {
            if ui.button(a.name()).clicked() {
                act = Some(a);
                ui.close();
            }
        }
    });
    if let Some(a) = act {
        app.core.use_knob(a);
        app.core.say(format!("C'est fait : cette molette règle « {} »", a.name()));
    } else if open.is_none() && when.elapsed() > Duration::from_secs(12) {
        app.core.knob = None;
    }
}
