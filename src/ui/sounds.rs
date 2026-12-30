//! La réserve de sons : tout ce qu'on a importé, et le réglage de chacun.

use super::picker::{KINDS, matching, sound_row};
use super::style::*;
use crate::app::App;
use crate::audio_file::overview;
use crate::model::*;
use eframe::egui::*;

#[derive(Default)]
pub struct State {
    pub chosen: Option<u32>,
    filter: String,
    /// Dessin du son choisi, gardé tant qu'on ne change pas de son ni de largeur.
    wave: Option<(u32, usize, Vec<(f32, f32)>)>,
    pub grid: super::grille::State,
}

pub fn show(app: &mut App, ui: &mut Ui, area: Rect) {
    let l = look(ui);
    let mut c = Cut(area);
    let mut left = Cut(c.left(380.0));
    c.skip(vec2(14.0, 0.0));
    let mut h = Cut(left.top(H));
    if button(ui, h.right(104.0), "Ajouter…", Tone::Lit).clicked() {
        app.import_dialog(None, None);
    }
    h.0.max.x -= GAP;
    ui.place(h.0, TextEdit::singleline(&mut app.sounds.filter).hint_text("Chercher").vertical_align(Align::Center).margin(Margin::symmetric(9, 0)));
    left.skip(vec2(0.0, 6.0));
    let foot = left.bottom(24.0);
    let gift = left.bottom(H);
    if button(ui, gift, "Remettre les loops de Selah", Tone::Quiet).on_hover_text("Compas, lofi, louange, alujo : remet celles qui manquent dans ta réserve").clicked() {
        app.core.snapshot("loops de Selah");
        let core = &mut app.core;
        let all = crate::demo::fill(&mut core.project, &core.store).and_then(|n| Ok(n + crate::upgrade::loops(&mut core.project, &core.store)? + crate::upgrade::rhythms(&mut core.project, &core.store)));
        match all {
            Ok(0) => app.core.say("Elles y sont déjà toutes"),
            Ok(n) => app.core.say(format!("{n} sons remis")),
            Err(e) => app.core.warn(e),
        }
    }
    left.0.max.y -= 6.0;
    let t = match app.core.importing {
        0 => "Tu peux aussi déposer des fichiers dans la fenêtre".into(),
        1 => "Lecture d'un son…".into(),
        n => format!("Lecture de {n} sons…"),
    };
    text(ui, foot, Align2::LEFT_CENTER, &t, body(T_SMALL), l.soft);
    ui.scope_builder(UiBuilder::new().max_rect(left.0).id_salt("reserve"), |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let w = ui.available_width() - 10.0;
            let mut made = None;
            // Les rythmes à écrire d'abord, puis les fichiers.
            let groups = std::iter::once((Kind::Boucle, "Rythmes", true)).chain(KINDS.map(|(k, n)| (k, n, false)));
            for (kind, name, written) in groups {
                let mut v = matching(app, &app.sounds.filter, kind);
                v.retain(|s| s.rhythm.is_some() == written);
                if v.is_empty() && !written {
                    continue;
                }
                let r = ui.allocate_exact_size(vec2(w, if written { H } else { 30.0 }), Sense::hover()).0;
                text(ui, r, Align2::LEFT_CENTER, &format!("{name}  {}", v.len()), body(T_SMALL), l.soft);
                if written {
                    let b = button(ui, r.with_min_x(r.max.x - 140.0).shrink2(vec2(0.0, 2.0)), "Écrire un rythme", Tone::Plain);
                    Popup::menu(&b).show(|ui| {
                        for (name, r) in crate::rhythm::models() {
                            if ui.button(name).clicked() {
                                made = Some((name, r));
                            }
                        }
                        ui.separator();
                        if ui.button("Grille vide").clicked() {
                            made = Some(("Mon rythme", crate::rhythm::Rhythm { steps: 3, ..Default::default() }));
                        }
                    });
                }
                for s in v {
                    let r = ui.allocate_exact_size(vec2(w, 32.0), Sense::hover()).0;
                    if sound_row(app, ui, r, &s, app.sounds.chosen == Some(s.id)).clicked() {
                        app.sounds.chosen = Some(s.id);
                    }
                }
            }
            if let Some((name, r)) = made {
                app.sounds.chosen = Some(app.core.new_rhythm(name, r));
            }
        });
    });
    panel(ui, c.0);
    let inner = c.0.shrink(18.0);
    if app.sounds.chosen.is_none_or(|id| app.core.project.sound(id).is_none()) {
        app.sounds.chosen = app.core.project.sounds.first().map(|s| s.id);
    }
    match app.sounds.chosen {
        Some(id) => detail(app, ui, inner, id),
        None => {
            text(ui, inner, Align2::CENTER_CENTER, "Aucun son pour l'instant. Ajoute tes boucles, tes fonds, tes effets.", body(T), l.soft);
        }
    }
}

fn detail(app: &mut App, ui: &mut Ui, r: Rect, id: u32) {
    let l = look(ui);
    let Some(old) = app.core.project.sound(id).cloned() else { return };
    let mut s = old.clone();
    let mut c = Cut(r);

    let mut h = Cut(c.top(H));
    let on = app.core.previewing == Some(id);
    let b = h.left(44.0);
    if button(ui, b, "", if on { Tone::Lit } else { Tone::Plain }).on_hover_text("Écouter").clicked() {
        app.core.preview(id);
    }
    play_icon(ui, b.center(), 13.0, on, if on { l.ink } else { l.text });
    h.skip(vec2(GAP, 0.0));
    if button(ui, h.right(84.0), "Retirer", Tone::Quiet).on_hover_text("Le fichier reste dans le dossier Sons").clicked() {
        app.core.remove_sound(id);
        app.core.say("Son retiré, Ctrl + Z pour le remettre");
        return;
    }
    h.0.max.x -= GAP;
    if let Some(x) = &old.rhythm {
        if button(ui, h.right(84.0), "Copier", Tone::Quiet).on_hover_text("En faire une version à toi sans toucher à celle-ci").clicked() {
            app.sounds.chosen = Some(app.core.new_rhythm(&old.name, x.clone()));
            return;
        }
        h.0.max.x -= GAP;
    }
    ui.place(h.0, TextEdit::singleline(&mut s.name).vertical_align(Align::Center).margin(Margin::symmetric(9, 0)));
    c.skip(vec2(0.0, 14.0));
    if old.rhythm.is_some() {
        let v = c.bottom(H);
        c.0.max.y -= 10.0;
        volume(ui, v, "Volume du rythme", &mut s.gain_db, true);
        if s != old {
            let regain = s.gain_db != old.gain_db;
            if let Some(x) = app.core.project.sound_mut(id) {
                *x = s;
            }
            if regain {
                app.core.regain(id);
            }
        }
        return super::grille::show(app, ui, c.0, id);
    }

    let wave = c.top((c.0.height() * 0.34).clamp(110.0, 260.0));
    waveform(app, ui, wave, &mut s);
    c.skip(vec2(0.0, 6.0));
    let info = c.top(20.0);
    text(ui, info, Align2::LEFT_CENTER, &format!("de {:.2} s à {:.2} s", s.start, s.stop()), body(T_SMALL), l.soft);
    let n = app.core.uses(id);
    let t = match n {
        0 => "dans aucune louange".into(),
        1 => "dans 1 louange".into(),
        n => format!("dans {n} louanges"),
    };
    text(ui, info, Align2::RIGHT_CENTER, &t, body(T_SMALL), l.soft);
    c.skip(vec2(0.0, 14.0));

    let row = |c: &mut Cut, name: &str| {
        let mut r = Cut(c.top(H));
        c.skip(vec2(0.0, 10.0));
        text(ui, r.left(110.0), Align2::LEFT_CENTER, name, body(T), l.soft);
        r
    };
    let mut k = row(&mut c, "Type");
    let mut rows = Vec::new();
    if s.kind == Kind::Boucle {
        rows.push(row(&mut c, "Longueur"));
    }
    if s.kind != Kind::Effet {
        rows.push(row(&mut c, "Tonalité"));
    }
    rows.push(row(&mut c, "Volume"));
    let mut rows = rows.into_iter();

    for (x, n, tip) in [
        (Kind::Boucle, "Boucle", "Tourne en suivant le tempo de la louange"),
        (Kind::Fond, "Fond", "Tourne librement, sans suivre le tempo"),
        (Kind::Effet, "Effet", "Joué une fois quand on appuie"),
    ] {
        if chip(ui, &mut k, n, if s.kind == x { Tone::Lit } else { Tone::Plain }).on_hover_text(tip).clicked() {
            s.kind = x;
        }
    }
    if old.kind == Kind::Boucle {
        let mut r = rows.next().unwrap();
        for (n, f) in [("÷ 2", 0.5), ("× 2", 2.0)] {
            if chip(ui, &mut r, n, Tone::Plain).clicked() {
                s.beats = (s.beats * f).clamp(0.5, 1024.0);
            }
        }
        let v = ui.place(r.left(110.0), DragValue::new(&mut s.beats).range(0.5..=1024.0).speed(0.05).max_decimals(2).suffix(" temps"));
        v.on_hover_text("Combien de temps dure cette boucle, du début à la fin");
        r.skip(vec2(14.0, 0.0));
        text(ui, r.0, Align2::LEFT_CENTER, &format!("donc jouée à l'origine à {:.1}", s.bpm()), body(T), l.soft);
    }
    if old.kind != Kind::Effet {
        let mut r = rows.next().unwrap();
        let mut pick = s.key;
        ui.scope_builder(UiBuilder::new().max_rect(r.left(130.0)).id_salt("ton"), |ui| {
            ComboBox::from_id_salt("tonalite").width(122.0).selected_text(pick.map(|k| NOTES[k as usize]).unwrap_or("inconnue")).show_ui(ui, |ui| {
                ui.selectable_value(&mut pick, None, "inconnue");
                for (i, n) in NOTES.iter().enumerate() {
                    ui.selectable_value(&mut pick, Some(i as u8), *n);
                }
            });
        });
        s.key = pick;
        r.skip(vec2(GAP, 0.0));
        tick(ui, r.0, "Suit la tonalité de la louange", &mut s.tonal).on_hover_text("À laisser éteint pour une batterie ou une percussion");
    }
    let mut r = rows.next().unwrap();
    volume(ui, r.left(320.0), "", &mut s.gain_db, true);

    if s != old {
        let regain = s.gain_db != old.gain_db;
        if let Some(x) = app.core.project.sound_mut(id) {
            *x = s;
        }
        if regain {
            app.core.regain(id);
        }
    }
}

fn waveform(app: &mut App, ui: &mut Ui, r: Rect, s: &mut Sound) {
    let l = look(ui);
    ui.painter().rect_filled(r, SMALL, l.bg);
    let points = r.width() as usize;
    if app.sounds.wave.as_ref().is_none_or(|w| w.0 != s.id || w.1 != points) {
        if let Some(clip) = app.core.need_raw(s.id) {
            app.sounds.wave = Some((s.id, points, overview(&clip, points)));
        } else {
            let bad = app.core.broken.get(&s.id);
            text(ui, r, Align2::CENTER_CENTER, bad.map_or("Lecture…", |b| b), body(T_SMALL), if bad.is_some() { l.bad } else { l.soft });
            return;
        }
    }
    let w = &app.sounds.wave.as_ref().unwrap().2;
    let len = s.length.max(0.01);
    let at = |t: f64| r.min.x + (t / len) as f32 * r.width();
    let (a, b) = (at(s.start), at(s.stop()));
    let mid = r.center().y;
    let top = w.iter().fold(0.05f32, |m, v| m.max(v.0.abs()).max(v.1.abs()));
    let k = r.height() * 0.46 / top;
    for (i, (lo, hi)) in w.iter().enumerate() {
        let x = r.min.x + i as f32 + 0.5;
        let color = if x >= a && x <= b { l.text } else { l.faint };
        ui.painter().vline(x, mid - hi * k..=(mid - lo * k).max(mid - hi * k + 1.0), Stroke::new(1.0, color));
    }
    if s.kind == Kind::Boucle && s.beats <= 64.0 {
        for i in 1..s.beats as usize {
            let x = a + (b - a) * i as f32 / s.beats as f32;
            ui.painter().vline(x, r.max.y - 8.0..=r.max.y, Stroke::new(1.0, l.soft));
        }
    }
    for (which, x) in [("debut", a), ("fin", b)] {
        let grip = Rect::from_center_size(pos2(x, mid), vec2(18.0, r.height()));
        let resp = ui.interact(grip, Id::new(("borne", which)), Sense::drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
        let hot = resp.hovered() || resp.dragged();
        ui.painter().vline(x, r.y_range(), Stroke::new(if hot { 3.0 } else { 2.0 }, l.accent));
        if let (true, Some(p)) = (resp.dragged(), resp.interact_pointer_pos()) {
            let t = ((p.x - r.min.x) / r.width()).clamp(0.0, 1.0) as f64 * len;
            if which == "debut" {
                s.start = t.min(s.stop() - 0.05).max(0.0);
            } else {
                s.end = t.max(s.start + 0.05);
            }
        }
    }
}
