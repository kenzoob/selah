//! La grille d'un rythme : une ligne par tambour, une case par frappe, à retoucher pendant que ça tourne.

use super::style::*;
use super::style::text;
use crate::app::App;
use crate::rhythm::{Line, Rhythm, VOICES};
use eframe::egui::*;

#[derive(Default)]
pub struct State {
    /// Quelles mesures on regarde, deux à la fois.
    page: usize,
    /// Le geste en cours : la ligne et ce qu'on pose dans les cases.
    paint: Option<(usize, u8)>,
    /// Une retouche est en cours : un seul pas d'annulation pour tout le geste.
    busy: bool,
}

const NAME: f32 = 176.0;
const ROW: f32 = 33.0;

fn voices(ui: &mut Ui, now: Option<u8>) -> Option<u8> {
    let mut pick = None;
    for (family, hits) in VOICES {
        ui.menu_button(family, |ui| {
            for (n, name) in hits {
                if ui.selectable_label(now == Some(*n), *name).clicked() {
                    pick = Some(*n);
                    ui.close();
                }
            }
        });
    }
    pick
}

pub fn show(app: &mut App, ui: &mut Ui, area: Rect, id: u32) {
    let l = look(ui);
    let Some(old) = app.core.project.sound(id).and_then(|s| s.rhythm.clone()) else { return };
    let mut r = old.clone();
    let mut c = Cut(area);

    // Tempo, mesures, binaire ou ternaire.
    let mut top = Cut(c.top(H));
    let mut bpm = r.bpm as f32;
    let v = ui.place(top.left(104.0), DragValue::new(&mut bpm).range(40.0..=240.0).speed(0.3).max_decimals(0).prefix("Tempo "));
    v.on_hover_text("Le tempo d'écoute ici. Dans une louange, le rythme suit le tempo de la louange.");
    r.bpm = bpm as f64;
    top.skip(vec2(16.0, 0.0));
    for (n, name) in [(1, "1 mesure"), (2, "2"), (4, "4"), (8, "8")] {
        if chip(ui, &mut top, name, if r.bars == n { Tone::Lit } else { Tone::Plain }).on_hover_text("Allonger répète ce qui est déjà écrit").clicked() {
            r.set_bars(n);
        }
    }
    top.skip(vec2(12.0, 0.0));
    for (n, name, tip) in [(3, "Ternaire", "12/8 : alujo, dundun, agbadja"), (4, "Binaire", "4/4 : jùjú, fuji, highlife")] {
        if chip(ui, &mut top, name, if r.steps == n { Tone::Lit } else { Tone::Plain }).on_hover_text(tip).clicked() {
            r.set_steps(n);
        }
    }
    c.skip(vec2(0.0, 12.0));

    let mut foot = Cut(c.bottom(H));
    c.0.max.y -= 10.0;
    let help = c.bottom(18.0);
    text(ui, help, Align2::LEFT_CENTER, "Clic : ajoute ou enlève une frappe. Clic droit : plus ou moins fort. Glisse pour en poser plusieurs.", body(T_SMALL), l.soft);
    c.0.max.y -= 8.0;

    // Deux mesures à la fois : des cases assez larges pour le doigt.
    let bar = r.steps as usize * 4;
    let pages = (r.bars as usize).div_ceil(2);
    let at = app.core.preview_at(id).map(|x| (x * r.cells() as f32) as usize);
    app.sounds.grid.page = app.sounds.grid.page.min(pages - 1);
    if pages > 1 {
        let mut p = Cut(c.top(26.0));
        c.skip(vec2(0.0, 6.0));
        p.skip(vec2(NAME, 0.0));
        for i in 0..pages {
            let cell = p.left(118.0);
            p.skip(vec2(6.0, 0.0));
            let tone = if i == app.sounds.grid.page { Tone::Plain } else { Tone::Quiet };
            if button(ui, cell, &format!("Mesures {} et {}", i * 2 + 1, i * 2 + 2), tone).clicked() {
                app.sounds.grid.page = i;
            }
            if at.is_some_and(|a| a / (bar * 2) == i) {
                ui.painter().hline(cell.x_range().shrink(6.0), cell.max.y, Stroke::new(2.0, l.accent));
            }
        }
    }
    let from = app.sounds.grid.page * 2 * bar;
    let show = (r.cells() - from).min(2 * bar);
    let cells = |row: Rect| Rect::from_min_max(pos2(row.min.x + NAME, row.min.y), pos2(row.max.x - 40.0, row.max.y));
    let cell = |row: Rect, i: usize| {
        let (z, w) = (cells(row), cells(row).width() / show as f32);
        Rect::from_min_size(pos2(z.min.x + w * i as f32, z.min.y), vec2(w, z.height())).shrink2(vec2(1.5, 2.0))
    };
    let mut head = c.top(20.0);
    head.max.x -= 10.0;
    for i in 0..show / r.steps as usize {
        let k = cell(head, i * r.steps as usize);
        let first = i % 4 == 0;
        let t = if first { format!("{}", (from + i * r.steps as usize) / bar + 1) } else { format!(".{}", i % 4 + 1) };
        text(ui, k.with_max_x(k.min.x + 30.0), Align2::LEFT_CENTER, &t, body(T_SMALL), if first { l.text } else { l.soft });
    }

    let (mut gone, mut double) = (None, None);
    let (down, mouse) = ui.input(|i| (i.pointer.primary_down(), i.pointer.interact_pos()));
    if !down {
        app.sounds.grid.paint = None;
    }
    let family = |v: u8| VOICES.iter().position(|(_, h)| h.iter().any(|(n, _)| *n == v));
    ui.scope_builder(UiBuilder::new().max_rect(c.0).id_salt("lignes"), |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let w = ui.available_width() - 10.0;
            for (n, line) in r.lines.iter_mut().enumerate() {
                let row = ui.allocate_exact_size(vec2(w, ROW), Sense::hover()).0;
                let tag = row.with_max_x(row.min.x + NAME - 8.0).shrink2(vec2(0.0, 2.0));
                let b = button(ui, tag, "", Tone::Quiet).on_hover_text("Changer de tambour, son volume, sa hauteur");
                text(ui, tag.shrink2(vec2(6.0, 0.0)), Align2::LEFT_CENTER, &line.name(), body(T_SMALL + 1.0), if line.on { l.text } else { l.faint });
                Popup::menu(&b).close_behavior(PopupCloseBehavior::CloseOnClickOutside).id(Id::new(("ligne", id, n))).show(|ui| {
                    ui.set_min_width(210.0);
                    ui.horizontal(|ui| {
                        ui.label("Volume");
                        ui.add(DragValue::new(&mut line.gain_db).range(-24.0..=12.0).speed(0.1).max_decimals(1).suffix(" dB"));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Hauteur");
                        ui.add(DragValue::new(&mut line.tune).range(-12..=12).speed(0.05).suffix(" demi-tons"));
                    });
                    ui.separator();
                    ui.label("Changer de tambour");
                    if let Some(v) = voices(ui, Some(line.voice)) {
                        line.voice = v;
                    }
                    ui.separator();
                    if ui.button("Copier cette ligne").clicked() {
                        double = Some(n);
                        ui.close();
                    }
                    if ui.button("Vider cette ligne").clicked() {
                        line.hits.fill(0);
                        ui.close();
                    }
                    if ui.button("Enlever cette ligne").clicked() {
                        gone = Some(n);
                        ui.close();
                    }
                });

                let z = cells(row);
                let resp = ui.interact(z, Id::new(("cases", id, n)), Sense::click_and_drag());
                let step = z.width() / show as f32;
                let under = mouse.filter(|m| z.x_range().contains(m.x)).map(|m| (((m.x - z.min.x) / step) as usize).min(show - 1));
                if let Some(i) = under {
                    let h = &mut line.hits[from + i];
                    if resp.is_pointer_button_down_on() && down {
                        let (_, v) = *app.sounds.grid.paint.get_or_insert((n, if *h == 0 { 2 } else { 0 }));
                        // On repasse sur une frappe déjà réglée sans perdre sa force.
                        if (v == 0) != (*h == 0) {
                            *h = v;
                        }
                    }
                    if resp.secondary_clicked() {
                        *h = *h % 3 + 1;
                    }
                }
                let lead = family(line.voice) == Some(0);
                for i in 0..show {
                    let k = cell(row, i);
                    let h = line.hits[from + i];
                    let beat = (i / r.steps as usize) % 2 == 0;
                    let hot = resp.hovered() && under == Some(i);
                    ui.painter().rect(k, SMALL, if beat { l.raised } else { l.bg }, Stroke::new(1.0, if hot { l.soft } else { l.line }), StrokeKind::Inside);
                    if h > 0 {
                        let tall = [0.0, 0.42, 0.72, 1.0][h as usize];
                        let ink = if lead { l.accent } else { l.text };
                        let mut f = k.shrink(1.0);
                        f.min.y = f.max.y - f.height() * tall;
                        ui.painter().rect_filled(f, SMALL - 1.0, if line.on { ink } else { l.faint });
                    }
                    if at == Some(from + i) {
                        ui.painter().rect_stroke(k, SMALL, Stroke::new(2.0, l.text), StrokeKind::Outside);
                    }
                }
                let m = Rect::from_min_max(pos2(row.max.x - 34.0, row.min.y + 3.0), pos2(row.max.x, row.max.y - 3.0));
                if button(ui, m, "", Tone::Quiet).on_hover_text(if line.on { "Couper cette ligne" } else { "Remettre cette ligne" }).clicked() {
                    line.on = !line.on;
                }
                if line.on {
                    ui.painter().circle_filled(m.center(), 5.0, l.soft);
                } else {
                    ui.painter().circle_stroke(m.center(), 5.0, Stroke::new(1.5, l.soft));
                }
            }
            if r.lines.is_empty() {
                let row = ui.allocate_exact_size(vec2(w, 70.0), Sense::hover()).0;
                text(ui, row, Align2::CENTER_CENTER, "Rythme vide : ajoute un premier tambour en bas", body(T), l.soft);
            }
        });
    });

    let add = button(ui, foot.left(180.0), "Ajouter un tambour", Tone::Plain);
    Popup::menu(&add).id(Id::new(("ajout", id))).show(|ui| {
        if let Some(v) = voices(ui, None) {
            r.lines.push(Line { voice: v, hits: vec![0; r.cells()], ..Default::default() });
        }
    });
    foot.skip(vec2(16.0, 0.0));
    let w = (foot.0.width() - 2.0 * GAP) / 2.0;
    let mut h = r.human;
    let shown = format!("{:.0} %", h * 100.0);
    slide(ui, foot.left(w), "Jeu humain", &mut h, 0.35, &shown, false).on_hover_text("À 0 c'est une machine. Plus haut, les frappes respirent comme une vraie main.");
    r.human = h;
    foot.skip(vec2(GAP, 0.0));
    if r.steps == 4 {
        let mut s = r.swing;
        let shown = format!("{:.0} %", s * 100.0);
        slide(ui, foot.left(w), "Balancement", &mut s, 0.0, &shown, false).on_hover_text("Retarde un peu les contretemps");
        r.swing = s;
    }

    if let Some(n) = gone {
        r.lines.remove(n);
    } else if let Some(n) = double {
        let x = r.lines[n].clone();
        r.lines.insert(n + 1, x);
    }
    let g = &mut app.sounds.grid;
    if r != old {
        if !std::mem::replace(&mut g.busy, down) {
            app.core.snapshot("retouche du rythme");
        }
        app.core.set_rhythm(id, r);
    } else if !down {
        g.busy = false;
    }
    if at.is_some() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
    }
}
