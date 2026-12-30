//! L'écran de jeu. Un seul chef : les huit sons du clavier, un chiffre chacun.

use super::choix::{Choice, Place};
use super::jeu;
use super::louange::{self, Page};
use super::picker::{Picker, Target};
use super::style::*;
use super::style::text;
use crate::app::{App, Tab};
use crate::model::*;
use eframe::egui::*;

pub fn show(app: &mut App, ui: &mut Ui, area: Rect) {
    let mut c = Cut(area);
    let strip = c.bottom(60.0);
    c.0.max.y -= 10.0;
    let head = c.top(H);
    voices_head(app, ui, head);
    c.skip(vec2(0.0, 8.0));
    if app.core.at.is_none() && matches!(app.page, Page::Words { .. }) {
        app.page = Page::None;
    }
    if app.page != Page::None {
        let r = c.top((c.0.height() * 0.17).clamp(72.0, 110.0));
        voices(app, ui, r);
        c.skip(vec2(0.0, 10.0));
        match app.page {
            Page::Words { edit } => louange::words(app, ui, c.0, edit),
            _ => louange::order(app, ui, c.0),
        }
        return transport(app, ui, strip);
    }
    let open = app.core.project.settings.loops_open;
    if open {
        let r = c.top((c.0.height() * 0.22).clamp(80.0, 140.0));
        voices(app, ui, r);
        c.skip(vec2(0.0, 8.0));
        let head = c.top(H);
        board_head(app, ui, head);
        c.skip(vec2(0.0, 6.0));
        let r = c.top((c.0.height() * 0.2).clamp(58.0, 110.0));
        board(app, ui, r);
        c.skip(vec2(0.0, 8.0));
        current(app, ui, c.0);
    } else {
        let free = c.0.height() - jeu::TALL - 24.0;
        let r = c.top((free * 0.42).clamp(96.0, 220.0));
        voices(app, ui, r);
        c.skip(vec2(0.0, 10.0));
        let r = c.top(jeu::TALL);
        jeu::show(app, ui, r);
        c.skip(vec2(0.0, 14.0));
        jeu::keyboard(app, ui, c.0);
    }
    transport(app, ui, strip);
}

fn voices_head(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    let mut c = Cut(r);
    let w = text(ui, c.0, Align2::LEFT_CENTER, "Mes sons", body(T_BIG), l.text);
    c.skip(vec2(w + 20.0, 0.0));
    jeu::badge(app, ui, &mut c);
    if app.core.at.is_some() {
        c.0.max.x -= GAP;
        let on = matches!(app.page, Page::Words { .. });
        if button(ui, c.right(82.0), "Paroles", if on { Tone::Lit } else { Tone::Plain }).on_hover_text("Les paroles et les accords de cette louange").clicked() {
            app.page = if on { Page::None } else { Page::Words { edit: false } };
        }
    }
    if app.core.at.is_some() {
        c.0.max.x -= 16.0;
        let label = "Propres à cette louange";
        let name = format!("pour « {} »", app.core.live.name);
        let own = app.core.own_voices();
        if own {
            let w = text(ui, c.0, Align2::LEFT_CENTER, &name, body(T), l.soft);
            c.skip(vec2(w + 16.0, 0.0));
        }
        let mut on = own;
        let r = c.left((width(ui, label, T) + 46.0).min(c.0.width()));
        if tick(ui, r, label, &mut on)
            .on_hover_text("Décoché : les huit sons sont les mêmes partout. Coché : cette louange a les siens.")
            .clicked()
        {
            app.core.set_own_voices(on);
        }
    }
}

/// Les huit sons du clavier. On en change d'un chiffre, sans couper la note tenue.
fn voices(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    let mut hit = None;
    let (mut open, mut tune, mut empty) = (None, None, None);
    let mut swap = None;
    let mut learn = None;
    let mode = app.core.hands().mode;
    let second = app.core.second().map(|p| p.id);
    for n in 0..PATCHES {
        let cell = grid(r, 8, 1, 10.0, n);
        let id = app.core.voices().get(n).copied().flatten();
        let patch = id.and_then(|id| app.core.project.patches.iter().find(|p| p.id == id));
        let on = app.core.voice == n && patch.is_some();
        let other = !on && id.is_some() && id == second;
        let resp = ui.interact(cell, Id::new(("son", n)), Sense::click_and_drag());
        let corner = Rect::from_min_size(pos2(cell.max.x - 38.0, cell.min.y), vec2(38.0, 38.0));
        let more = ui.interact(corner, Id::new(("son-menu", n)), Sense::click());
        let bound = app.core.bind_of(Act::Voice(n as u8)).map(|b| b.label());
        let on_corner = more.contains_pointer();
        if patch.is_some() && !on_corner && pressed(ui, &resp) {
            hit = Some(n);
        }
        if patch.is_some() {
            resp.dnd_set_drag_payload(Voice(n));
        }
        let over = resp.dnd_hover_payload::<Voice>().is_some_and(|v| v.0 != n);
        if let Some(from) = resp.dnd_release_payload::<Voice>() {
            swap = Some((from.0, n));
        }
        let mut menu = |ui: &mut Ui| {
            ui.set_max_width(260.0);
            if ui.button("Changer ce son").clicked() {
                open = Some(n);
                ui.close();
            }
            if id.is_some() && ui.button("Régler ce son").clicked() {
                tune = id;
                ui.close();
            }
            if ui.button("Relier à un bouton de mon clavier").clicked() {
                learn = Some(n);
                ui.close();
            }
            if id.is_some() && ui.button("Vider cette place").clicked() {
                empty = Some(n);
                ui.close();
            }
        };
        Popup::menu(&more).show(&mut menu);
        resp.context_menu(&mut menu);
        if patch.is_none() && resp.clicked() && !on_corner {
            open = Some(n);
        }

        let fill = if on { l.accent } else if patch.is_some() { l.panel } else { l.bg };
        let line = if on || over { l.accent } else if other { l.text } else if resp.hovered() { l.soft } else if patch.is_some() { l.panel } else { l.line };
        ui.painter().rect(cell, BIG, fill, Stroke::new(if over || other { 2.0 } else { 1.0 }, line), StrokeKind::Inside);
        let (ink, soft) = if on { (l.ink, l.ink) } else if patch.is_some() { (l.text, l.soft) } else { (l.faint, l.faint) };
        let m = corner.center();
        let tint = if on_corner { ink } else { soft };
        for d in [-6.0, 0.0, 6.0] {
            ui.painter().circle_filled(m + vec2(d, 0.0), 1.7, tint);
        }
        let mut c = Cut(cell.shrink2(vec2(13.0, 8.0)));
        let big = (cell.height() * 0.42).clamp(32.0, 84.0);
        let top = c.top(big);
        let w = text(ui, top, Align2::LEFT_CENTER, &(n + 1).to_string(), digits(big), ink);
        let part = if on { jeu::tag(mode, 0) } else if other { jeu::tag(mode, 1) } else { "" };
        if let Some(b) = Some(part).filter(|p| !p.is_empty()).or(bound.as_deref()) {
            let mut t = top;
            t.min.x += w + 8.0;
            text(ui, t, Align2::LEFT_CENTER, b, body(T_SMALL), soft);
        }
        let Some(p) = patch else {
            text(ui, c.0, Align2::LEFT_CENTER, "Choisir un son", body(T), l.faint);
            continue;
        };
        let broken = p.layers.iter().any(|y| app.core.rack_errors.contains_key(&y.slot));
        let job = |size| {
            let mut j = text::LayoutJob::simple(p.name.clone(), body(size), ink, c.0.width());
            j.wrap.max_rows = 2;
            ui.painter().layout_job(j)
        };
        let g = job(T_BIG);
        // Un nom long descend d'une taille plutôt que d'être coupé.
        let g = if g.elided || g.size().y > c.0.height() { job(T) } else { g };
        let y = c.0.center().y - g.size().y / 2.0;
        ui.painter().galley(pos2(c.0.min.x, y), g, ink);
        if broken {
            text(ui, cell.shrink(6.0), Align2::RIGHT_BOTTOM, "en panne", body(T_SMALL), l.bad);
        }
    }
    if let Some(n) = empty {
        app.core.put_voice(n, None);
    }
    if tune.is_some() {
        app.tab = Tab::Instruments;
        app.core.trying = tune;
    }
    if let Some(n) = open {
        app.choice = Some(Choice::open(app, Place::Voice(n)));
    } else if let Some((a, b)) = swap {
        app.core.swap_voices(a, b);
    } else if let Some(n) = hit {
        app.core.set_voice(n);
    }
    if let Some(n) = learn {
        app.core.midi.learn(Some(Act::Voice(n as u8)));
        app.core.say(format!("Appuie sur le bouton de ton clavier pour le son {}", n + 1));
    }
}
struct Voice(usize);

/// En bas, tout ce qui touche au rythme, et la porte vers les louanges et leurs loops.
fn transport(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    panel(ui, r);
    let mut c = Cut(r.shrink2(vec2(10.0, 8.0)));
    let playing = app.core.playing();
    let slim = vec2(0.0, 5.0);

    let b = c.left(64.0);
    if button(ui, b, "", if playing { Tone::Lit } else { Tone::Plain }).on_hover_text("Espace").clicked() {
        app.core.play_stop();
    }
    play_icon(ui, b.center(), 17.0, playing, if playing { l.ink } else { l.text });
    c.skip(vec2(12.0, 0.0));

    // La mesure : un chiffre par temps, celui qu'on joue s'allume.
    let m = app.meter;
    let beat = app.core.status.beat();
    let n = m.beats as usize;
    let now = (beat.rem_euclid(n as f64)) as usize;
    let mut beats = Cut(c.left(124.0));
    for i in 0..n {
        let b = grid(beats.0, n, 1, 4.0, i).shrink2(slim);
        let on = playing && i == now;
        let fresh = 1.0 - beat.rem_euclid(1.0) as f32;
        if on {
            ui.painter().rect_filled(b, SMALL, l.accent.gamma_multiply(0.45 + 0.55 * fresh));
        } else {
            ui.painter().rect_stroke(b, SMALL, Stroke::new(1.0, l.line), StrokeKind::Inside);
        }
        let count = playing && beat < 0.0;
        text(ui, b, Align2::CENTER_CENTER, &(i + 1).to_string(), digits(18.0), if on { l.ink } else if count { l.tint } else { l.faint });
    }
    beats.skip(Vec2::ZERO);
    c.skip(vec2(14.0, 0.0));

    let live = app.core.live.bpm;
    let shown = if live.fract().abs() < 0.05 { format!("{live:.0}") } else { format!("{live:.1}") };
    if let Some(d) = stepper(ui, c.left(136.0), "tempo", &shown) {
        app.core.nudge_bpm(d);
    }
    c.skip(vec2(GAP, 0.0));
    let tap = button(ui, c.left(60.0).shrink2(slim), "Taper", Tone::Plain).on_hover_text("Tape en rythme, ici ou sur Entrée");
    if pressed(ui, &tap) {
        app.core.tap();
    }
    c.skip(vec2(14.0, 0.0));
    if let Some(d) = stepper(ui, c.left(124.0), "tonalité", NOTES[app.core.live.key as usize]) {
        app.core.nudge_key(d as i32);
    }
    c.skip(vec2(14.0, 0.0));
    let r = c.left(66.0).shrink2(slim);
    meter_choice(ui, r, &mut app.core.live.meter);
    c.skip(vec2(GAP, 0.0));
    let on = app.core.live.click;
    if button(ui, c.left(52.0).shrink2(slim), "Clic", if on { Tone::Lit } else { Tone::Plain }).on_hover_text("M").clicked() {
        app.core.live.click = !on;
    }

    // Une page ouverte se referme d'abord : « Loops » mène toujours aux loops.
    let open = app.core.project.settings.loops_open && app.page == Page::None;
    let door = button(ui, c.right(84.0), "Loops", if open { Tone::Lit } else { Tone::Plain });
    if door.on_hover_text(if open { "Revenir au clavier" } else { "Tes louanges, leurs loops et leurs effets" }).clicked() {
        app.core.project.settings.loops_open = !open;
        app.page = Page::None;
    }
    c.0.max.x -= 12.0;
    for i in 0..2 {
        let r = c.right(5.0);
        c.0.max.x -= 2.0;
        ui.painter().rect_filled(r, 1.0, l.line);
        let p = app.core.status.peak(1 - i);
        let v = if p <= 0.001 { 0.0 } else { (1.0 + 20.0 * p.log10() / 54.0).clamp(0.0, 1.0) };
        let mut f = r;
        f.min.y = f.max.y - r.height() * v;
        ui.painter().rect_filled(f, 1.0, if app.core.status.limit() < 0.7 { l.bad } else { l.accent });
    }
    c.0.max.x -= 10.0;
    if button(ui, c.right(74.0).shrink2(slim), "Couper", Tone::Plain).on_hover_text("Échap : tout s'arrête net").clicked() {
        app.core.silence();
    }
    c.0.max.x -= GAP;
    let fading = app.core.fading();
    if button(ui, c.right(62.0).shrink2(slim), "Fondu", if fading { Tone::Lit } else { Tone::Plain })
        .on_hover_text("Retour arrière : tout s'éteint doucement")
        .clicked()
    {
        app.core.fade_out();
    }
    c.0.max.x -= GAP;
    let on = app.core.live.pad.on;
    if button(ui, c.right(62.0).shrink2(slim), "Nappe", if on { Tone::Lit } else { Tone::Plain })
        .on_hover_text("Un accord doux et continu dans la tonalité, sous ce que tu joues")
        .clicked()
    {
        app.core.live.pad.on = !on;
    }
}

pub fn meter_choice(ui: &mut Ui, r: Rect, m: &mut Meter) {
    ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
        ComboBox::from_id_salt(("mesure", r.min.x as i32)).width(r.width()).selected_text(m.label()).show_ui(ui, |ui| {
            for (x, n) in Meter::ALL {
                ui.selectable_value(m, x, n);
            }
        });
    });
}

/// − valeur + ; rend le pas demandé.
fn stepper(ui: &mut Ui, r: Rect, name: &str, value: &str) -> Option<f64> {
    let l = look(ui);
    let mut c = Cut(r);
    let mut out = None;
    if button(ui, c.left(30.0).shrink2(vec2(0.0, 5.0)), "−", Tone::Plain).clicked() {
        out = Some(-1.0);
    }
    if button(ui, c.right(30.0).shrink2(vec2(0.0, 5.0)), "+", Tone::Plain).clicked() {
        out = Some(1.0);
    }
    let cap = c.bottom(14.0);
    text(ui, cap, Align2::CENTER_CENTER, name, body(11.0), l.soft);
    text(ui, c.0, Align2::CENTER_CENTER, value, digits(24.0), l.text);
    out
}

fn board_head(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    let mut c = Cut(r);
    let n = app.core.project.banks.len();
    let b = app.core.bank;
    if app.core.edit {
        let r = c.left(200.0);
        ui.place(r, TextEdit::singleline(&mut app.core.project.banks[b].name).vertical_align(Align::Center).margin(Margin::symmetric(9, 0)));
        c.skip(vec2(GAP, 0.0));
    } else {
        let name = app.core.project.banks[b].name.clone();
        let w = text(ui, c.0, Align2::LEFT_CENTER, &name, body(T_BIG), l.text);
        c.skip(vec2(w + 16.0, 0.0));
    }
    if n > 1 {
        for (i, s) in [(-1, "‹"), (1, "›")] {
            if button(ui, c.left(30.0), s, Tone::Quiet).on_hover_text(if i < 0 { "Page haut" } else { "Page bas" }).clicked() {
                app.core.turn_page(i);
            }
        }
        c.skip(vec2(6.0, 0.0));
        let w = text(ui, c.0, Align2::LEFT_CENTER, &format!("{} sur {n}", b + 1), body(T_SMALL), l.soft);
        c.skip(vec2(w + 12.0, 0.0));
    }
    if app.core.edit {
        if chip(ui, &mut c, "Nouvelle page", Tone::Quiet).clicked() {
            app.core.add_bank();
        }
        if n > 1 && chip(ui, &mut c, "Effacer la page", Tone::Quiet).clicked() {
            app.core.remove_bank();
        }
        if let Some(u) = app.core.can_undo().map(|u| format!("Annuler : {u}"))
            && chip(ui, &mut c, &u, Tone::Quiet).on_hover_text("Ctrl + Z").clicked()
        {
            app.core.undo();
        }
    }
    if !app.core.edit {
        let n = app.core.order().len();
        let t = if n == 0 { "Ordre du culte".to_owned() } else { format!("Ordre du culte · {n}") };
        if chip(ui, &mut c, &t, Tone::Quiet).on_hover_text("Choisir les louanges de ce culte et passer de l'une à l'autre dans l'ordre").clicked() {
            app.page = Page::Order;
        }
        if let Some(t) = app.core.next_song().map(|n| format!("Ensuite : {n}")) {
            let w = text(ui, c.0, Align2::LEFT_CENTER, &t, body(T_SMALL), l.soft);
            c.skip(vec2(w + 12.0, 0.0));
        }
    }
    let on = app.core.edit;
    let r = c.right(96.0);
    if button(ui, r, if on { "Terminé" } else { "Modifier" }, if on { Tone::Lit } else { Tone::Plain }).clicked() {
        // Ce qu'on a bougé en jouant n'entre pas dans la louange sans le dire.
        if !on && app.core.modified() {
            app.core.revert();
        }
        app.core.edit = !on;
    }
    c.0.max.x -= 12.0;
    let ready = app.core.ready();
    let t = if on {
        "Chaque changement est enregistré dans la louange choisie".into()
    } else if let Some(n) = app.core.loading() {
        format!("Chargement de {n}…")
    } else if ready < 1.0 {
        format!("Préparation des sons {:.0} %", ready * 100.0)
    } else {
        String::new()
    };
    text(ui, c.0, Align2::RIGHT_CENTER, &t, body(T_SMALL), l.soft);
}

enum Do {
    Recall(usize),
    Create(usize, bool),
    Clear(usize),
    Swap(usize, usize),
    Edit(usize),
}

fn board(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    let mut act = None;
    let edit = app.core.edit;
    let armed = app.core.armed();
    let blink = app.core.status.beat().rem_euclid(1.0) < 0.5;
    for n in 0..PRESETS {
        let cell = grid(r, PRESETS, 1, 8.0, n);
        let at = app.core.at == Some((app.core.bank, n));
        let p = app.core.project.banks[app.core.bank].presets[n].as_ref();
        let id = Id::new(("plaque", n));
        let resp = ui.interact(cell, id, if edit { Sense::click_and_drag() } else { Sense::click() });
        // En jouant, le preset part dès que le doigt appuie, sans attendre qu'il se relève.
        let hit = if edit { resp.clicked() } else { pressed(ui, &resp) };
        if hit {
            act = Some(if p.is_none() && edit { Do::Create(n, false) } else { Do::Recall(n) });
        }
        if edit && p.is_some() {
            resp.dnd_set_drag_payload(n);
        }
        let over = edit && resp.dnd_hover_payload::<usize>().is_some();
        if let Some(from) = resp.dnd_release_payload::<usize>() {
            act = Some(Do::Swap(*from, n));
        }
        let some = p.is_some();
        resp.context_menu(|ui| {
            if some && ui.button("Modifier cette louange").clicked() {
                act = Some(Do::Edit(n));
            }
            if !some && ui.button("Nouvelle louange").clicked() {
                act = Some(Do::Create(n, false));
            }
            if ui.button(if some { "Remplacer par une copie de ce qui joue" } else { "Copier ici ce qui joue" }).clicked() {
                act = Some(Do::Create(n, true));
            }
            if some && ui.button("Effacer").clicked() {
                act = Some(Do::Clear(n));
            }
        });

        let lit = at && !(armed && !blink);
        let (fill, line, ink, soft) = match (p.is_some(), at) {
            (true, true) if lit => (l.accent, l.accent, l.ink, l.ink),
            (true, _) => (l.panel, if at || over { l.accent } else if resp.hovered() { l.soft } else { l.panel }, l.text, l.soft),
            (false, _) => (l.bg, if over { l.accent } else if resp.hovered() { l.soft } else { l.line }, l.faint, l.faint),
        };
        ui.painter().rect(cell, BIG, fill, Stroke::new(if at || over { 2.0 } else { 1.0 }, line), StrokeKind::Inside);
        let mut c = Cut(cell.shrink2(vec2(10.0, 7.0)));
        let top = c.top(15.0);
        text(ui, top, Align2::LEFT_CENTER, &format!("F{}", n + 1), body(T_SMALL), soft);
        let Some(p) = p else {
            if edit {
                text(ui, c.0, Align2::LEFT_CENTER, "Nouvelle", body(T), l.soft);
            }
            continue;
        };
        text(ui, top, Align2::RIGHT_CENTER, &format!("{:.0}  {}", p.bpm, NOTES[p.key as usize]), body(T_SMALL), soft);
        let mut j = text::LayoutJob::simple(p.name.clone(), body(T), ink, c.0.width());
        j.wrap.max_rows = 2;
        let g = ui.painter().layout_job(j);
        ui.painter().galley(pos2(c.0.min.x, c.0.center().y - g.size().y / 2.0), g, ink);
    }
    match act {
        Some(Do::Recall(n)) => app.core.recall(n),
        Some(Do::Create(n, copy)) => app.core.create(n, copy),
        Some(Do::Clear(n)) => app.core.clear(n),
        Some(Do::Swap(a, b)) => app.core.swap(a, b),
        Some(Do::Edit(n)) => {
            app.core.edit = true;
            app.core.recall(n);
        }
        None => {}
    }
}

fn current(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    panel(ui, r);
    if app.core.edit {
        ui.painter().rect_stroke(r, BIG, Stroke::new(1.5, l.accent), StrokeKind::Inside);
    }
    let mut c = Cut(r.shrink(14.0));
    let head = c.top(H);
    c.skip(vec2(0.0, 10.0));
    title(app, ui, head);
    let side = c.right((c.0.width() * 0.27).clamp(250.0, 380.0));
    c.0.max.x -= 18.0;
    ui.painter().vline(c.0.max.x + 9.0, side.y_range(), Stroke::new(1.0, l.line));
    let shots = c.bottom(40.0);
    c.0.max.y -= 10.0;
    tracks(app, ui, c.0);
    shot_row(app, ui, shots);
    extras(app, ui, side);
}

fn title(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    let mut c = Cut(r);
    if app.core.edit && app.core.at.is_some() {
        let live = &mut app.core.live;
        let edit = |t| TextEdit::singleline(t).vertical_align(Align::Center).margin(Margin::symmetric(9, 0));
        ui.place(c.left(240.0), edit(&mut live.name).hint_text("Nom de la louange"));
        c.skip(vec2(GAP, 0.0));
        let start = c.right(200.0);
        c.0.max.x -= 14.0;
        ui.place(c.0, edit(&mut live.note).hint_text("Pense-bête : qui commence, quand couper…"));
        tick(ui, start, "Démarre tout seul", &mut live.autostart).on_hover_text("Rappeler cette louange lance la musique sans appuyer sur Espace");
        return;
    }
    if app.core.at.is_none() {
        text(ui, r, Align2::LEFT_CENTER, "F1 à F10 rappellent une louange : son tempo, sa tonalité, ses loops", body(T_BIG), l.soft);
        return;
    }
    if app.core.modified() {
        if button(ui, c.right(80.0), "Garder", Tone::Plain).on_hover_text("Enregistre ces changements dans la louange").clicked() {
            app.core.keep();
        }
        c.0.max.x -= GAP;
        if button(ui, c.right(80.0), "Revenir", Tone::Plain).on_hover_text("Remet la louange comme elle est enregistrée").clicked() {
            app.core.revert();
        }
        c.0.max.x -= 12.0;
        let w = text(ui, c.0, Align2::RIGHT_CENTER, "modifié", body(T_SMALL), l.soft);
        c.0.max.x -= w + 12.0;
    }
    let live = &app.core.live;
    let w = text(ui, c.0, Align2::LEFT_CENTER, &live.name, body(T_BIG), l.text);
    c.skip(vec2(w + 18.0, 0.0));
    text(ui, c.0, Align2::LEFT_CENTER, &live.note, body(T), l.soft);
}

fn tracks(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    let letters = app.letters().0;
    let edit = app.core.edit;
    for i in 0..TRACKS {
        let cell = grid(r, 4, 2, 10.0, i);
        let t = app.core.live.tracks[i].clone();
        let name = t.sound.and_then(|id| app.core.project.sound(id)).map(|s| s.name.clone());
        let on = t.on && name.is_some();
        let mut c = Cut(cell);
        let vol = c.bottom(24.0);
        c.0.max.y -= 6.0;
        let top = c.0;
        let resp = ui.interact(top, Id::new(("piste", i)), Sense::click());
        ui.painter().rect(
            top,
            SMALL,
            if on { l.accent } else { l.bg },
            Stroke::new(1.0, if on { l.accent } else if resp.hovered() { l.soft } else { l.line }),
            StrokeKind::Inside,
        );
        let ink = if on { l.ink } else if name.is_some() { l.text } else { l.faint };
        cap(ui, pos2(top.min.x + 20.0, top.center().y), letters[i], on);
        let mut tr = top;
        tr.min.x += 38.0;
        tr.max.x -= 8.0;
        let label = match &name {
            Some(n) if app.core.track_waiting(i) && app.core.at.is_some() => format!("{n} …"),
            Some(n) => n.clone(),
            None if edit => "Choisir une loop".into(),
            None => "vide".into(),
        };
        text(ui, tr, Align2::LEFT_CENTER, &label, body(T), ink);
        if resp.clicked() {
            // La lettre allume ou éteint ; le nom, en modification, ouvre le choix du son.
            let on_cap = resp.interact_pointer_pos().is_some_and(|p| p.x < top.min.x + 38.0);
            if name.is_none() || (edit && !on_cap) {
                app.picker = Some(Picker::new(Target::Track(i)));
            } else {
                app.core.live.tracks[i].on = !t.on;
            }
        }
        if name.is_some() {
            resp.context_menu(|ui| {
                if ui.button("Changer de son").clicked() {
                    app.picker = Some(Picker::new(Target::Track(i)));
                }
                if ui.button("Vider la piste").clicked() {
                    app.core.live.tracks[i] = Track::default();
                }
            });
            volume(ui, vol, "", &mut app.core.live.tracks[i].gain_db, on);
            let p = app.core.status.track(i);
            if p > 0.001 {
                level(ui, Rect::from_min_size(pos2(vol.min.x + 2.0, vol.max.y - 3.0), vec2(vol.width() - 4.0, 2.0)), p);
            }
        }
    }
}

fn shot_row(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    let letters = app.letters().1;
    let lit = app.core.status.shots.load(std::sync::atomic::Ordering::Relaxed);
    let edit = app.core.edit;
    for i in 0..SHOTS {
        let b = grid(r, 8, 1, GAP, i);
        let name = app.core.live.shots[i].and_then(|id| app.core.project.sound(id)).map(|s| s.name.clone());
        let on = lit & (1 << i) != 0;
        let resp = ui.interact(b, Id::new(("effet", i)), Sense::click());
        let ink = if on { l.ink } else if name.is_some() { l.text } else { l.faint };
        let line = if on { l.accent } else if resp.hovered() { l.soft } else { l.line };
        ui.painter().rect(b, SMALL, if on { l.accent } else { l.bg }, Stroke::new(1.0, line), StrokeKind::Inside);
        cap(ui, pos2(b.min.x + 18.0, b.center().y), letters[i], on);
        let mut t = b;
        t.min.x += 34.0;
        t.max.x -= 5.0;
        let label = name.clone().unwrap_or_else(|| if edit { "Effet".into() } else { String::new() });
        text(ui, t, Align2::LEFT_CENTER, &label, body(T_SMALL), ink);
        let press = pressed(ui, &resp);
        if name.is_some() && !edit {
            if press {
                app.core.shot(i);
            }
        } else if resp.clicked() {
            app.picker = Some(Picker::new(Target::Shot(i)));
        }
        resp.context_menu(|ui| {
            if ui.button("Choisir un effet").clicked() {
                app.picker = Some(Picker::new(Target::Shot(i)));
            }
            if name.is_some() && ui.button("Vider").clicked() {
                app.core.live.shots[i] = None;
            }
        });
    }
}

fn extras(app: &mut App, ui: &mut Ui, r: Rect) {
    ui.scope_builder(UiBuilder::new().max_rect(r).id_salt("cote"), |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let w = ui.available_width();
            let row = |ui: &mut Ui, h: f32| ui.allocate_exact_size(vec2(w, h), Sense::hover()).0;
            ui.spacing_mut().item_spacing.y = 7.0;

            let live = &mut app.core.live;
            let mut c = Cut(row(ui, 28.0));
            tick(ui, c.left(w - 124.0), "Nappe tenue", &mut live.pad.on).on_hover_text("Un accord doux et continu dans la tonalité de la louange");
            ui.scope_builder(UiBuilder::new().max_rect(c.0), |ui| {
                ui.spacing_mut().interact_size.y = 28.0;
                let mut t = (live.pad.timbre as usize).min(TIMBRES.len() - 1);
                ComboBox::from_id_salt("timbre").width(124.0).selected_text(TIMBRES[t]).show_ui(ui, |ui| {
                    for (i, n) in TIMBRES.iter().enumerate().skip(3).chain(TIMBRES.iter().enumerate().take(3)) {
                        ui.selectable_value(&mut t, i, *n);
                    }
                });
                live.pad.timbre = t as u8;
            });
            let on = live.pad.on;
            let r = row(ui, 24.0);
            volume(ui, r, "Volume", &mut live.pad.gain_db, on);
            let pc = |v: f32| format!("{:.0} %", v * 100.0);
            let mut f = (live.fx.filter + 1.0) / 2.0;
            let name = if live.fx.filter < -0.02 { "étouffé" } else if live.fx.filter > 0.02 { "aminci" } else { "neutre" };
            let r = row(ui, 24.0);
            if slide(ui, r, "Filtre", &mut f, 0.5, name, live.fx.filter.abs() > 0.02).changed() {
                let v = f * 2.0 - 1.0;
                live.fx.filter = if v.abs() < 0.03 { 0.0 } else { v };
            }
            let v = live.fx.reverb;
            let r = row(ui, 24.0);
            slide(ui, r, "Réverb", &mut live.fx.reverb, 0.0, &pc(v), v > 0.0);
            let v = live.fx.echo;
            let r = row(ui, 24.0);
            slide(ui, r, "Écho", &mut live.fx.echo, 0.0, &pc(v), v > 0.0);
            for s in app.core.project.rack.iter().filter(|s| s.role == crate::model::Role::Effet) {
                let mut u = app.core.live.rack_use(s.id);
                let mut c = Cut(row(ui, 24.0));
                let b = c.left(w * 0.5);
                tick(ui, b, &s.name, &mut u.on);
                c.skip(vec2(GAP, 0.0));
                volume(ui, c.0, "", &mut u.gain_db, u.on);
                app.core.live.set_rack(u);
            }
        });
    });
}
