//! Le choix d'un son, le même pour les pistes et pour les effets.

use super::style::*;
use crate::app::App;
use crate::model::*;
use eframe::egui::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Target {
    Track(usize),
    Shot(usize),
}

pub struct Picker {
    to: Target,
    filter: String,
    kind: Option<Kind>,
    fresh: bool,
}

pub const KINDS: [(Kind, &str); 3] = [(Kind::Boucle, "Boucles"), (Kind::Fond, "Fonds"), (Kind::Effet, "Effets")];

impl Picker {
    pub fn new(to: Target) -> Self {
        let kind = if matches!(to, Target::Shot(_)) { Some(Kind::Effet) } else { None };
        Self { to, filter: String::new(), kind, fresh: true }
    }
}

/// Une ligne de son : écouter à gauche, nom, détail. Rend vrai si on a cliqué sur le nom.
pub fn sound_row(app: &mut App, ui: &mut Ui, r: Rect, s: &Sound, chosen: bool) -> Response {
    let l = look(ui);
    let mut c = Cut(r);
    let b = c.left(r.height());
    let resp = ui.interact(c.0, Id::new(("son", s.id, r.min.x as i32)), Sense::click());
    if chosen || resp.hovered() {
        ui.painter().rect_filled(r, SMALL, if chosen { l.line } else { l.raised });
    }
    let on = app.core.previewing == Some(s.id);
    let p = ui.interact(b, Id::new(("ecoute", s.id, r.min.x as i32)), Sense::click()).on_hover_text("Écouter");
    if p.clicked() {
        app.core.preview(s.id);
    }
    play_icon(ui, b.center(), 11.0, on, if on { l.accent } else if p.hovered() { l.text } else { l.soft });
    let bad = app.core.broken.contains_key(&s.id);
    let info = match (bad, s.kind) {
        (true, _) => "illisible".into(),
        (_, Kind::Boucle) => format!("{:.0}{}", s.bpm(), s.key.map(|k| format!(" · {}", NOTES[k as usize])).unwrap_or_default()),
        (_, Kind::Fond) => s.key.map(|k| NOTES[k as usize].to_owned()).unwrap_or_default(),
        (_, Kind::Effet) => format!("{:.1} s", s.span()),
    };
    c.0.max.x -= 8.0;
    let w = text(ui, c.0, Align2::RIGHT_CENTER, &info, body(T_SMALL), if bad { l.bad } else { l.soft });
    c.0.max.x -= w + 10.0;
    text(ui, c.0, Align2::LEFT_CENTER, &s.name, body(T), l.text);
    resp
}

/// Les sons dont le nom contient le filtre, rangés par nom.
pub fn matching(app: &App, filter: &str, kind: Kind) -> Vec<Sound> {
    let f = filter.trim().to_lowercase();
    let mut v: Vec<Sound> =
        app.core.project.sounds.iter().filter(|s| s.kind == kind && (f.is_empty() || s.name.to_lowercase().contains(&f))).cloned().collect();
    v.sort_by_key(|s| s.name.to_lowercase());
    v
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut p) = app.picker.take() else { return };
    let l = if app.core.project.settings.light { &LIGHT } else { &DARK };
    let mut close = false;
    let mut pick: Option<Option<u32>> = None;
    let frame = Frame::new().fill(l.panel).stroke(Stroke::new(1.0, l.line)).corner_radius(BIG).inner_margin(16.0);
    let m = Modal::new(Id::new("choix")).frame(frame).show(ctx, |ui| {
        let size = vec2(520.0, (ctx.content_rect().height() - 120.0).min(560.0));
        let r = ui.allocate_exact_size(size, Sense::hover()).0;
        let mut c = Cut(r);
        let mut h = Cut(c.top(H));
        let title = match p.to {
            Target::Track(i) => format!("Piste {}", app.letters().0[i]),
            Target::Shot(i) => format!("Effet {}", app.letters().1[i]),
        };
        let w = text(ui, h.0, Align2::LEFT_CENTER, &title, body(T_BIG), l.text);
        h.skip(vec2(w + 16.0, 0.0));
        let field = ui.place(h.0, TextEdit::singleline(&mut p.filter).hint_text("Chercher").vertical_align(Align::Center).margin(Margin::symmetric(9, 0)));
        if p.fresh {
            field.request_focus();
            p.fresh = false;
        }
        c.skip(vec2(0.0, 10.0));
        let mut k = Cut(c.top(28.0));
        if chip(ui, &mut k, "Tous", if p.kind.is_none() { Tone::Plain } else { Tone::Quiet }).clicked() {
            p.kind = None;
        }
        for (x, n) in KINDS {
            if chip(ui, &mut k, n, if p.kind == Some(x) { Tone::Plain } else { Tone::Quiet }).clicked() {
                p.kind = Some(x);
            }
        }
        c.skip(vec2(0.0, 8.0));
        let mut foot = Cut(c.bottom(H));
        c.0.max.y -= 12.0;
        if chip(ui, &mut foot, "Aucun son", Tone::Plain).clicked() {
            pick = Some(None);
        }
        if chip(ui, &mut foot, "Importer un fichier…", Tone::Plain).clicked() {
            match p.to {
                Target::Track(i) => app.import_dialog(p.kind, Some(i)),
                Target::Shot(_) => app.import_dialog(Some(Kind::Effet), None),
            }
            close = matches!(p.to, Target::Track(_));
        }
        if button(ui, foot.right(90.0), "Fermer", Tone::Quiet).clicked() {
            close = true;
        }
        let now = match p.to {
            Target::Track(i) => app.core.live.tracks[i].sound,
            Target::Shot(i) => app.core.live.shots[i],
        };
        ui.scope_builder(UiBuilder::new().max_rect(c.0), |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (kind, name) in KINDS {
                    if p.kind.is_some_and(|k| k != kind) {
                        continue;
                    }
                    let v = matching(app, &p.filter, kind);
                    if v.is_empty() {
                        continue;
                    }
                    let w = ui.available_width() - 10.0;
                    let r = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover()).0;
                    text(ui, r, Align2::LEFT_CENTER, name, body(T_SMALL), l.soft);
                    for s in v {
                        let r = ui.allocate_exact_size(vec2(w, 32.0), Sense::hover()).0;
                        if sound_row(app, ui, r, &s, now == Some(s.id)).clicked() {
                            pick = Some(Some(s.id));
                        }
                    }
                }
            });
        });
    });
    if let Some(id) = pick {
        match p.to {
            Target::Track(i) => {
                app.core.live.tracks[i].sound = id;
                app.core.live.tracks[i].on = id.is_some();
            }
            Target::Shot(i) => app.core.live.shots[i] = id,
        }
        close = true;
    }
    if close || m.should_close() {
        app.core.stop_preview();
    } else {
        app.picker = Some(p);
    }
}
