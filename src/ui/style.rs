//! Toute l'apparence tient ici : couleurs, tailles, et les quelques pièces dont les écrans sont faits.
//!
//! L'idée : le tableau de cantiques accroché au mur de l'église. Fond sombre qui n'éblouit pas,
//! chiffres ivoire, et une seule couleur, l'ambre, réservée à ce qui joue ou est allumé.

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::*;
use std::sync::Arc;

pub struct Look {
    pub bg: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub line: Color32,
    pub text: Color32,
    pub soft: Color32,
    pub faint: Color32,
    pub accent: Color32,
    /// L'accent quand il écrit : plus sombre sur fond clair, pour se lire de loin.
    pub tint: Color32,
    pub ink: Color32,
    pub bad: Color32,
}

pub const DARK: Look = Look {
    bg: Color32::from_rgb(0x16, 0x1A, 0x19),
    panel: Color32::from_rgb(0x1F, 0x25, 0x23),
    raised: Color32::from_rgb(0x2B, 0x33, 0x30),
    line: Color32::from_rgb(0x3E, 0x48, 0x44),
    text: Color32::from_rgb(0xE9, 0xE4, 0xD6),
    soft: Color32::from_rgb(0xA8, 0xAF, 0xA7),
    faint: Color32::from_rgb(0x7D, 0x86, 0x80),
    accent: Color32::from_rgb(0xF2, 0xB6, 0x32),
    tint: Color32::from_rgb(0xF2, 0xB6, 0x32),
    ink: Color32::from_rgb(0x1C, 0x17, 0x08),
    bad: Color32::from_rgb(0xE8, 0x7A, 0x5D),
};
pub const LIGHT: Look = Look {
    bg: Color32::from_rgb(0xDD, 0xD9, 0xCE),
    panel: Color32::from_rgb(0xEC, 0xE9, 0xE0),
    raised: Color32::from_rgb(0xFB, 0xF9, 0xF3),
    line: Color32::from_rgb(0xB9, 0xB4, 0xA5),
    text: Color32::from_rgb(0x1B, 0x20, 0x1E),
    soft: Color32::from_rgb(0x4B, 0x52, 0x4D),
    faint: Color32::from_rgb(0x6C, 0x72, 0x6B),
    accent: Color32::from_rgb(0xEB, 0xA8, 0x1C),
    tint: Color32::from_rgb(0x8A, 0x57, 0x00),
    ink: Color32::from_rgb(0x1C, 0x17, 0x08),
    bad: Color32::from_rgb(0xA8, 0x36, 0x1B),
};

/// Deux arrondis, pas plus : les grandes pièces et les petites.
pub const BIG: f32 = 8.0;
pub const SMALL: f32 = 4.0;
/// Hauteur des commandes qu'on touche.
pub const H: f32 = 34.0;
pub const GAP: f32 = 8.0;

pub const T_SMALL: f32 = 12.5;
pub const T: f32 = 14.5;
pub const T_BIG: f32 = 19.0;

pub fn look(ui: &Ui) -> &'static Look {
    if ui.visuals().dark_mode { &DARK } else { &LIGHT }
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn digits(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("chiffres".into()))
}

pub fn install(ctx: &Context) {
    let mut f = FontDefinitions::default();
    f.font_data.insert("instrument".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/InstrumentSans.ttf"))));
    f.font_data.insert("anton".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/Anton.ttf"))));
    // Le dièse et le bémol manquent aux deux autres : dessinés pour Selah.
    f.font_data.insert("alterations".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/Alterations.ttf"))));
    let text = f.families.get_mut(&FontFamily::Proportional).unwrap();
    text.insert(0, "instrument".into());
    text.insert(1, "alterations".into());
    f.families.get_mut(&FontFamily::Monospace).unwrap().push("alterations".into());
    let mut chiffres = f.families[&FontFamily::Proportional].clone();
    chiffres.insert(0, "anton".into());
    f.families.insert(FontFamily::Name("chiffres".into()), chiffres);
    ctx.set_fonts(f);
    for (theme, l) in [(Theme::Dark, &DARK), (Theme::Light, &LIGHT)] {
        let mut v = if theme == Theme::Dark { Visuals::dark() } else { Visuals::light() };
        v.panel_fill = l.bg;
        v.window_fill = l.panel;
        v.window_stroke = Stroke::new(1.0, l.line);
        v.window_corner_radius = BIG.into();
        v.menu_corner_radius = BIG.into();
        v.window_shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(90) };
        v.popup_shadow = v.window_shadow;
        v.extreme_bg_color = l.raised;
        v.text_edit_bg_color = Some(l.raised);
        v.override_text_color = Some(l.text);
        v.weak_text_color = Some(l.faint);
        v.selection.bg_fill = l.accent.gamma_multiply(0.45);
        v.selection.stroke = Stroke::new(1.0, l.accent);
        v.hyperlink_color = l.text;
        let w = &mut v.widgets;
        for (s, fill, line) in [
            (&mut w.noninteractive, l.panel, l.line),
            (&mut w.inactive, l.raised, l.line),
            (&mut w.hovered, l.raised, l.soft),
            (&mut w.active, l.raised, l.accent),
            (&mut w.open, l.raised, l.accent),
        ] {
            s.bg_fill = fill;
            s.weak_bg_fill = fill;
            s.bg_stroke = Stroke::new(1.0, line);
            s.fg_stroke = Stroke::new(1.0, l.text);
            s.corner_radius = SMALL.into();
            s.expansion = 0.0;
        }
        ctx.set_visuals_of(theme, v);
    }
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, body(T_SMALL)),
            (TextStyle::Body, body(T)),
            (TextStyle::Button, body(T)),
            (TextStyle::Heading, body(T_BIG)),
            (TextStyle::Monospace, body(T)),
        ]
        .into();
        s.spacing.item_spacing = vec2(GAP, GAP);
        s.spacing.button_padding = vec2(12.0, 7.0);
        s.spacing.interact_size.y = H;
        s.spacing.combo_height = 420.0;
        s.spacing.menu_margin = Margin::same(8);
        s.spacing.window_margin = Margin::same(20);
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.6;
    });
}

/// Découpe un rectangle au fur et à mesure.
pub struct Cut(pub Rect);
impl Cut {
    pub fn top(&mut self, h: f32) -> Rect {
        let r = Rect::from_min_size(self.0.min, vec2(self.0.width(), h));
        self.0.min.y = (self.0.min.y + h).min(self.0.max.y);
        r
    }
    pub fn bottom(&mut self, h: f32) -> Rect {
        let r = Rect::from_min_max(pos2(self.0.min.x, self.0.max.y - h), self.0.max);
        self.0.max.y = (self.0.max.y - h).max(self.0.min.y);
        r
    }
    pub fn left(&mut self, w: f32) -> Rect {
        let r = Rect::from_min_size(self.0.min, vec2(w, self.0.height()));
        self.0.min.x += w;
        r
    }
    pub fn right(&mut self, w: f32) -> Rect {
        let r = Rect::from_min_max(pos2(self.0.max.x - w, self.0.min.y), self.0.max);
        self.0.max.x -= w;
        r
    }
    pub fn skip(&mut self, v: Vec2) {
        self.0.min += v;
    }
}

pub fn grid(r: Rect, cols: usize, rows: usize, gap: f32, i: usize) -> Rect {
    let w = (r.width() - gap * (cols - 1) as f32) / cols as f32;
    let h = (r.height() - gap * (rows - 1) as f32) / rows as f32;
    let (c, l) = ((i % cols) as f32, (i / cols) as f32);
    Rect::from_min_size(r.min + vec2(c * (w + gap), l * (h + gap)), vec2(w, h))
}

/// Une ligne de texte coupée proprement si elle déborde. Rend la largeur écrite.
pub fn text(ui: &Ui, r: Rect, at: Align2, t: &str, font: FontId, color: Color32) -> f32 {
    let mut job = LayoutJob::simple_singleline(t.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width(r.width().max(1.0));
    let g = ui.painter().layout_job(job);
    let p = at.align_size_within_rect(g.size(), r);
    let w = g.size().x;
    ui.painter().galley(p.min, g, color);
    w
}
/// Un paragraphe.
pub fn para(ui: &Ui, r: Rect, t: &str, size: f32, color: Color32) -> f32 {
    let g = ui.painter().layout(t.to_owned(), body(size), color, r.width());
    let h = g.size().y;
    ui.painter().with_clip_rect(r.intersect(ui.clip_rect())).galley(r.min, g, color);
    h
}
pub fn width(ui: &Ui, t: &str, size: f32) -> f32 {
    ui.painter().layout_no_wrap(t.to_owned(), body(size), Color32::WHITE).size().x
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Plain,
    /// Allumé, ou l'action principale.
    Lit,
    Quiet,
}

pub fn button(ui: &mut Ui, r: Rect, label: &str, tone: Tone) -> Response {
    let l = look(ui);
    let id = ui.id().with(("b", r.min.x as i32, r.min.y as i32));
    let resp = ui.interact(r, id, Sense::click());
    let hot = resp.hovered() && ui.is_enabled();
    let (fill, line, ink) = match tone {
        Tone::Lit => (l.accent, l.accent, l.ink),
        Tone::Plain => (l.raised, if hot { l.soft } else { l.line }, l.text),
        Tone::Quiet => (if hot { l.raised } else { Color32::TRANSPARENT }, Color32::TRANSPARENT, if hot { l.text } else { l.soft }),
    };
    let r2 = if resp.is_pointer_button_down_on() { r.shrink(1.0) } else { r };
    ui.painter().rect(r2, SMALL, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    text(ui, r2.shrink2(vec2(6.0, 0.0)), Align2::CENTER_CENTER, label, body(T), ink);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    resp
}

/// Bouton de la largeur de son texte, posé à gauche du découpage.
pub fn chip(ui: &mut Ui, c: &mut Cut, label: &str, tone: Tone) -> Response {
    let r = c.left(width(ui, label, T) + 26.0);
    c.skip(vec2(GAP, 0.0));
    button(ui, r, label, tone)
}

pub fn tick(ui: &mut Ui, r: Rect, label: &str, on: &mut bool) -> Response {
    let l = look(ui);
    let id = ui.id().with(("t", r.min.x as i32, r.min.y as i32));
    let resp = ui.interact(r, id, Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    let b = Rect::from_center_size(pos2(r.min.x + 17.0, r.center().y), vec2(34.0, 18.0));
    let x = ui.ctx().animate_bool_with_time(id, *on, 0.08);
    ui.painter().rect(b, 9.0, if *on { l.accent } else { l.raised }, Stroke::new(1.0, if *on { l.accent } else { l.faint }), StrokeKind::Inside);
    ui.painter().circle_filled(pos2(b.min.x + 9.0 + 16.0 * x, b.center().y), 5.5, if *on { l.ink } else { l.soft });
    let mut t = r;
    t.min.x = b.max.x + 10.0;
    text(ui, t, Align2::LEFT_CENTER, label, body(T), l.text);
    let state = *on;
    resp.widget_info(|| WidgetInfo::selected(WidgetType::CheckBox, true, state, label));
    resp
}

/// Réglette : on glisse de gauche à droite, double-clic pour revenir au point de départ.
/// Un simple clic ne change rien, pour ne pas faire sauter un volume en plein chant.
pub fn slide(ui: &mut Ui, r: Rect, label: &str, pos: &mut f32, home: f32, value: &str, lit: bool) -> Response {
    let l = look(ui);
    let id = ui.id().with(("s", r.min.x as i32, r.min.y as i32));
    let resp = ui.interact(r, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
    let mut done = false;
    if resp.dragged() {
        let fine = if ui.input(|i| i.modifiers.shift) { 0.2 } else { 1.0 };
        let d = resp.drag_delta().x / r.width() * fine;
        if d != 0.0 {
            *pos = (*pos + d).clamp(0.0, 1.0);
            done = true;
        }
    }
    if resp.double_clicked() {
        *pos = home;
        done = true;
    }
    let p = ui.painter();
    let hot = resp.hovered() || resp.dragged();
    p.rect(r, SMALL, l.raised, Stroke::new(1.0, if hot { l.soft } else { l.line }), StrokeKind::Inside);
    let inner = r.shrink(1.0);
    let x = inner.min.x + inner.width() * *pos;
    let fill = if lit { l.accent.gamma_multiply(0.38) } else { l.line };
    p.rect_filled(Rect::from_min_max(inner.min, pos2(x, inner.max.y)), SMALL - 1.0, fill);
    p.vline(x.clamp(inner.min.x + 1.0, inner.max.x - 1.0), inner.y_range(), Stroke::new(2.0, if lit { l.accent } else { l.soft }));
    let t = r.shrink2(vec2(9.0, 0.0));
    let w = text(ui, t, Align2::RIGHT_CENTER, value, body(T_SMALL), l.text);
    let mut t2 = t;
    t2.max.x -= w + 6.0;
    text(ui, t2, Align2::LEFT_CENTER, label, body(T_SMALL), l.text);
    let mut resp = resp;
    if done {
        resp.mark_changed();
    }
    resp
}

/// Course du volume : plus fine autour de 0 dB.
pub fn volume(ui: &mut Ui, r: Rect, label: &str, v: &mut f32, lit: bool) -> Response {
    let to = |v: f32| 1.0 - ((6.0 - v.clamp(-60.0, 6.0)) / 66.0).sqrt();
    let mut p = to(*v);
    let t = if *v <= -59.0 { "muet".into() } else { format!("{:+.0} dB", *v).replace("+0", "0").replace("-0 ", "0 ").replace('-', "−") };
    let resp = slide(ui, r, label, &mut p, to(0.0), &t, lit);
    if resp.changed() {
        *v = 6.0 - 66.0 * (1.0 - p).powi(2);
        if resp.double_clicked() {
            *v = 0.0;
        }
    }
    resp
}

/// Une touche du clavier dessinée.
pub fn cap(ui: &Ui, center: Pos2, label: &str, lit: bool) {
    let l = look(ui);
    let w = (width(ui, label, T_SMALL) + 12.0).max(22.0);
    let r = Rect::from_center_size(center, vec2(w, 22.0));
    let c = if lit { l.ink } else { l.soft };
    ui.painter().rect_stroke(r, SMALL, Stroke::new(1.0, c.gamma_multiply(0.7)), StrokeKind::Inside);
    text(ui, r, Align2::CENTER_CENTER, label, body(T_SMALL), c);
}

pub fn panel(ui: &Ui, r: Rect) {
    ui.painter().rect_filled(r, BIG, look(ui).panel);
}

/// Niveau sonore, horizontal.
pub fn level(ui: &Ui, r: Rect, peak: f32) {
    let l = look(ui);
    ui.painter().rect_filled(r, 1.0, l.line);
    let v = if peak <= 0.001 { 0.0 } else { 1.0 + 20.0 * peak.log10() / 48.0 }.clamp(0.0, 1.0);
    if v > 0.0 {
        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * v, r.height())), 1.0, l.accent);
    }
}

pub fn play_icon(ui: &Ui, c: Pos2, s: f32, playing: bool, color: Color32) {
    if playing {
        ui.painter().rect_filled(Rect::from_center_size(c, vec2(s, s)), 1.0, color);
    } else {
        let h = s * 0.62;
        let pts = vec![pos2(c.x - h * 0.75, c.y - h), pos2(c.x + h, c.y), pos2(c.x - h * 0.75, c.y + h)];
        ui.painter().add(Shape::convex_polygon(pts, color, Stroke::NONE));
    }
}

/// Vrai à l'instant où le doigt appuie. On ne passe pas par `is_pointer_button_down_on` :
/// un appui bref, relâché pendant une image lente, y serait perdu.
pub fn pressed(ui: &Ui, r: &Response) -> bool {
    r.contains_pointer() && ui.input(|i| i.pointer.primary_pressed())
}
