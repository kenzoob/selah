//! Deux pages sous les huit sons : les paroles de la louange, et l'ordre du culte.

use super::jeu::signed;
use super::style::text;
use super::style::*;
use crate::app::App;
use crate::model::*;
use crate::paroles::{self, Line};
use eframe::egui::*;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Page {
    #[default]
    None,
    Words {
        edit: bool,
    },
    Order,
}

const EXAMPLE: &str = "Écris ou colle tes paroles ici.\n\nLes accords se mettent sur la ligne au-dessus :\n\nSol          Ré\nMon âme chante ton nom\n\nou entre crochets, dans les mots :\n\n[Sol]Mon âme chante ton [Ré]nom";

pub fn words(app: &mut App, ui: &mut Ui, r: Rect, edit: bool) {
    let l = look(ui);
    panel(ui, r);
    let mut c = Cut(r.shrink(14.0));
    let mut h = Cut(c.top(H));
    c.skip(vec2(0.0, 12.0));
    if button(ui, h.right(84.0), "Fermer", Tone::Quiet).on_hover_text("Revenir au clavier ou aux loops").clicked() {
        app.page = Page::None;
    }
    h.0.max.x -= GAP;
    if button(ui, h.right(84.0), if edit { "Terminé" } else { "Écrire" }, if edit { Tone::Lit } else { Tone::Plain }).clicked() {
        if !edit {
            app.core.before_words();
        }
        app.page = Page::Words { edit: !edit };
    }
    h.0.max.x -= 20.0;
    let (words, shift) = (app.core.live.words.clone(), app.core.live.words_shift);
    if !edit && !words.is_empty() {
        let s = &mut app.core.project.settings.words_size;
        let shown = ui.data(|d| d.get_temp(Id::new(SHOWN))).unwrap_or(24.0f32);
        if button(ui, h.right(34.0), "A+", Tone::Plain).on_hover_text("Écrire plus gros").clicked() {
            *s = (shown + 2.0).min(48.0);
        }
        h.0.max.x -= 4.0;
        if button(ui, h.right(34.0), "A−", Tone::Plain).on_hover_text("Écrire plus petit").clicked() {
            *s = (shown - 2.0).max(14.0);
        }
        if *s > 0.0 {
            h.0.max.x -= 4.0;
            if button(ui, h.right(84.0), "Tout voir", Tone::Plain).on_hover_text("La plus grande taille qui montre toute la louange").clicked() {
                *s = 0.0;
            }
        }
        h.0.max.x -= 20.0;
        let mut to = shift;
        if button(ui, h.right(34.0), "+", Tone::Plain).clicked() {
            to += 1;
        }
        text(ui, h.right(44.0), Align2::CENTER_CENTER, &signed(shift as i32), digits(20.0), if shift != 0 { l.tint } else { l.text });
        if button(ui, h.right(34.0), "−", Tone::Plain).clicked() {
            to -= 1;
        }
        text(ui, h.0, Align2::RIGHT_CENTER, "Accords  ", body(T), l.soft);
        h.0.max.x -= width(ui, "Accords  ", T) + 12.0;
        if to != shift {
            app.core.set_words(words.clone(), to % 12);
        }
    }
    let w = text(ui, h.0, Align2::LEFT_CENTER, &app.core.live.name, body(T_BIG), l.text);
    h.skip(vec2(w + 18.0, 0.0));
    if let Some(n) = app.core.next_song() {
        text(ui, h.0, Align2::LEFT_CENTER, &format!("Ensuite : {n}"), body(T), l.soft);
    }

    if edit {
        let mut t = words;
        ui.scope_builder(UiBuilder::new().max_rect(c.0).id_salt("paroles"), |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let e = ui.add(
                    TextEdit::multiline(&mut t)
                        .font(FontId::monospace(16.0))
                        .hint_text(EXAMPLE)
                        .margin(Margin::same(12))
                        .min_size(c.0.size())
                        .desired_width(f32::INFINITY),
                );
                if e.changed() {
                    app.core.set_words(t, shift);
                }
            });
        });
        return;
    }
    if words.trim().is_empty() {
        let mut m = Cut(Rect::from_center_size(c.0.center(), vec2(c.0.width().min(460.0), 90.0)));
        text(ui, m.top(36.0), Align2::CENTER_CENTER, "Pas encore de paroles pour cette louange", body(T), l.soft);
        m.skip(vec2(0.0, 8.0));
        let b = Rect::from_center_size(m.top(H).center(), vec2(170.0, H));
        if button(ui, b, "Écrire les paroles", Tone::Plain).clicked() {
            app.core.before_words();
            app.page = Page::Words { edit: true };
        }
        return;
    }
    sheet(ui, c.0, &paroles::read(&words, shift), app.core.project.settings.words_size);
}

/// La taille affichée, pour que A+ et A− partent de ce qu'on voit.
const SHOWN: &str = "taille-des-paroles";

/// Une ligne posée : le texte, ses accords et leur place, sa hauteur.
struct Row {
    text: Arc<Galley>,
    chords: Vec<(f32, Arc<Galley>)>,
    head: bool,
    h: f32,
    w: f32,
}

/// La feuille, en colonnes s'il y a la place : sur scène, on ne fait pas défiler.
fn sheet(ui: &mut Ui, r: Rect, lines: &[Line], wish: f32) {
    let l = look(ui);
    let build = |ui: &Ui, wrap: f32, size: f32| -> Vec<Row> {
        let small = size * 0.86;
        let p = ui.painter();
        lines
            .iter()
            .map(|x| match x {
                Line::Blank => Row { text: p.layout_no_wrap(String::new(), body(size), l.text), chords: vec![], head: false, h: size * 0.7, w: 0.0 },
                Line::Part(t) => {
                    let g = p.layout_no_wrap(t.clone(), body(small), l.soft);
                    Row { h: g.size().y + 5.0, w: g.size().x, text: g, chords: vec![], head: true }
                }
                Line::Song { chords, text } => {
                    let g = p.layout(text.clone(), body(size), l.text, if chords.is_empty() { wrap } else { f32::INFINITY });
                    let n = text.chars().count();
                    let space = size * 0.3;
                    let mut end = -10.0f32;
                    let chords: Vec<_> = chords
                        .iter()
                        .map(|(at, c)| {
                            let k = p.layout_no_wrap(c.clone(), body(small), l.tint);
                            let x = g.pos_from_cursor(text::CCursor::new((*at).min(n))).min.x + at.saturating_sub(n) as f32 * space;
                            // Deux accords serrés ne se marchent pas dessus.
                            let x = x.max(end + size * 0.4);
                            end = x + k.size().x;
                            (x, k)
                        })
                        .collect();
                    let top = if chords.is_empty() { 0.0 } else { small * 1.2 };
                    let h = top + if text.is_empty() { 0.0 } else { g.size().y };
                    Row { w: g.size().x.max(end), text: g, chords, head: false, h: h + 3.0 }
                }
            })
            .collect()
    };
    let gap = 40.0;
    let widest = |rows: &[Row]| rows.iter().map(|x| x.w).fold(80.0, f32::max);
    let pack = |rows: &[Row]| -> Option<Vec<usize>> {
        // Autant de colonnes que la largeur en accepte, pas plus qu'il n'en faut.
        let n = (((r.width() + gap) / (widest(rows) + gap)) as usize).clamp(1, 4);
        let (mut cuts, mut y) = (vec![0], 0.0);
        for (i, x) in rows.iter().enumerate() {
            // Un titre ne reste pas seul en bas.
            let need = x.h + if x.head { rows.get(i + 1).map_or(0.0, |x| x.h) } else { 0.0 };
            if y + need > r.height() && y > 0.0 {
                cuts.push(i);
                y = 0.0;
            }
            y += x.h;
        }
        (cuts.len() <= n).then_some(cuts)
    };
    let mut size = wish.clamp(14.0, 48.0);
    if wish <= 0.0 {
        // La plus grande taille qui montre tout ; trop long pour ça : une taille lisible, à faire défiler.
        size = (17..=40).rev().map(|s| s as f32).find(|s| pack(&build(ui, r.width(), *s)).is_some()).unwrap_or(22.0);
    }
    ui.data_mut(|d| d.insert_temp(Id::new(SHOWN), size));
    let small = size * 0.86;
    let rows = build(ui, r.width(), size);
    let widest = widest(&rows);
    let draw = |ui: &Ui, rows: &[Row], at: Pos2| {
        let mut y = at.y;
        for x in rows {
            for (dx, g) in &x.chords {
                ui.painter().galley(pos2(at.x + dx, y), g.clone(), l.tint);
            }
            let top = if x.chords.is_empty() { 0.0 } else { small * 1.2 };
            ui.painter().galley(pos2(at.x, y + top), x.text.clone(), l.text);
            y += x.h;
        }
    };
    if let Some(cuts) = pack(&rows) {
        let w = (widest + gap).min((r.width() + gap) / cuts.len() as f32);
        for (i, a) in cuts.iter().enumerate() {
            let b = cuts.get(i + 1).copied().unwrap_or(rows.len());
            draw(ui, &rows[*a..b], r.min + vec2(w * i as f32, 0.0));
        }
        return;
    }
    ui.scope_builder(UiBuilder::new().max_rect(r).id_salt("feuille"), |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let h = rows.iter().map(|x| x.h).sum::<f32>() + size;
            let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
            draw(ui, &rows, at.min);
        });
    });
}

/// L'ordre du culte : à gauche la liste, à droite de quoi la remplir.
pub fn order(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    panel(ui, r);
    let mut c = Cut(r.shrink(14.0));
    let mut h = Cut(c.top(H));
    c.skip(vec2(0.0, 10.0));
    let was = app.core.order();
    let mut list = was.clone();
    if button(ui, h.right(84.0), "Fermer", Tone::Quiet).clicked() {
        app.page = Page::None;
    }
    h.0.max.x -= GAP;
    if !list.is_empty() && button(ui, h.right(84.0), "Vider", Tone::Plain).on_hover_text("Vide la liste. Les louanges, elles, restent.").clicked() {
        list.clear();
    }
    let w = text(ui, h.0, Align2::LEFT_CENTER, "Ordre du culte", body(T_BIG), l.text);
    h.skip(vec2(w + 18.0, 0.0));
    h.0.max.x -= 14.0;
    text(ui, h.0, Align2::LEFT_CENTER, "« Louange suivante » suit cette liste. Glisse une ligne pour la déplacer.", body(T_SMALL), l.soft);

    let left = c.left(c.0.width() * 0.55 - 10.0);
    c.skip(vec2(20.0, 0.0));
    ui.painter().vline(c.0.min.x - 10.0, c.0.y_range(), Stroke::new(1.0, l.line));
    let mut go = None;
    let song = |app: &App, (b, k): (usize, usize)| {
        let p = app.core.project.banks[b].presets[k].as_ref()?;
        Some((p.name.clone(), format!("{:.0}  {}", p.bpm, NOTES[p.key as usize])))
    };
    if list.is_empty() {
        text(ui, left, Align2::CENTER_CENTER, "Clique sur une louange à droite pour commencer", body(T), l.soft);
    }
    ui.scope_builder(UiBuilder::new().max_rect(left).id_salt("ordre"), |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let w = ui.available_width() - 8.0;
            for (i, at) in was.iter().enumerate() {
                let Some((name, info)) = song(app, *at) else { continue };
                let (r, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
                let mut k = Cut(r);
                let x = k.right(34.0);
                let resp = ui.interact(k.0, Id::new(("culte", i)), Sense::click_and_drag());
                resp.dnd_set_drag_payload(i);
                let over = resp.dnd_hover_payload::<usize>().is_some_and(|f| *f != i);
                let on = app.core.at == Some(*at);
                ui.painter().rect(r, SMALL, if on { l.accent } else { l.bg }, Stroke::new(1.0, if on || over { l.accent } else if resp.hovered() { l.soft } else { l.line }), StrokeKind::Inside);
                let (ink, soft) = if on { (l.ink, l.ink) } else { (l.text, l.soft) };
                k.skip(vec2(12.0, 0.0));
                text(ui, k.left(30.0), Align2::LEFT_CENTER, &(i + 1).to_string(), digits(19.0), soft);
                text(ui, k.right(84.0), Align2::RIGHT_CENTER, &info, body(T_SMALL), soft);
                k.0.max.x -= 8.0;
                text(ui, k.0, Align2::LEFT_CENTER, &name, body(T), ink);
                if let Some(from) = resp.dnd_release_payload::<usize>() {
                    let y = list.remove(*from);
                    list.insert(i, y);
                }
                if resp.clicked() {
                    go = Some(*at);
                }
                let rm = ui.interact(x, Id::new(("culte-non", i)), Sense::click()).on_hover_text("Retirer de la liste");
                text(ui, x, Align2::CENTER_CENTER, "×", body(18.0), if on { l.ink } else if rm.hovered() { l.text } else { l.soft });
                if rm.clicked() {
                    list.retain(|y| y != at);
                }
            }
        });
    });
    ui.scope_builder(UiBuilder::new().max_rect(c.0).id_salt("reserve"), |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let w = ui.available_width() - 8.0;
            for (b, bank) in app.core.project.banks.iter().enumerate() {
                let free: Vec<_> = (0..PRESETS).filter(|k| bank.presets[*k].is_some() && !was.contains(&(b, *k))).collect();
                if free.is_empty() {
                    continue;
                }
                let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
                text(ui, r, Align2::LEFT_CENTER, &bank.name, body(T_SMALL), l.soft);
                for k in free {
                    let Some((name, info)) = song(app, (b, k)) else { continue };
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, SMALL, l.raised);
                    }
                    let mut x = Cut(r.shrink2(vec2(10.0, 0.0)));
                    text(ui, x.right(90.0), Align2::RIGHT_CENTER, &info, body(T_SMALL), l.soft);
                    text(ui, x.0, Align2::LEFT_CENTER, &name, body(T), l.text);
                    if resp.on_hover_text("Ajouter à la suite").clicked() {
                        list.push((b, k));
                    }
                }
            }
        });
    });
    if list != was {
        app.core.set_order(&list);
    } else if let Some((b, k)) = go {
        app.core.bank = b;
        app.core.recall(k);
    }
}
