//! La page pour changer de son : les familles à gauche, les sons au milieu, les places 1 à 8 en haut.

use super::style::*;
use super::style::text;
use crate::app::App;
use crate::luxe::FAMILIES;
use crate::model::*;
use eframe::egui::*;
use std::time::{Duration, Instant};

/// Où va le son choisi.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    Voice(usize),
    Second,
}

pub struct Choice {
    to: Place,
    /// Ce qui s'y trouvait à l'ouverture, pour revenir en arrière.
    before: Option<u32>,
    filter: String,
    family: &'static str,
    fresh: bool,
    phrase: Option<Phrase>,
}

/// Quelques notes jouées par Selah pour faire entendre un son.
struct Phrase {
    patch: u32,
    family: &'static str,
    start: Option<Instant>,
    asked: Instant,
    next: usize,
    down: Vec<u8>,
}

const ALL: &str = "Tous les sons";
const FAVORITES: &str = "Mes favoris";
const MIXES: &str = "Mélanges";
const MINE: &str = "Mes VST et banques";
const MADE: &str = "Sons calculés";

/// La famille où ranger un son.
pub fn family(p: &Project, x: &Patch) -> &'static str {
    let mut slots = x.layers.iter().filter_map(|y| p.rack.iter().find(|s| s.id == y.slot));
    match (slots.next(), slots.next()) {
        (Some(_), Some(_)) => MIXES,
        (Some(s), None) => s.luxe().map_or(if s.built_in().is_some() { MADE } else { MINE }, |l| l.family()),
        _ => MINE,
    }
}

/// Les sons rangés par famille, dans l'ordre de la page. Les familles vides n'y sont pas.
pub fn shelves(p: &Project, filter: &str) -> Vec<(&'static str, Vec<(u32, String)>)> {
    let words: Vec<String> = filter.split_whitespace().map(plain).collect();
    let mut v: Vec<(&'static str, Vec<(u32, String)>)> = FAMILIES.iter().copied().chain([MIXES, MINE, MADE]).map(|f| (f, vec![])).collect();
    for x in &p.patches {
        let f = family(p, x);
        let hay = plain(&format!("{} {f}", x.name));
        if words.iter().all(|w| hay.contains(w.as_str()))
            && let Some((_, list)) = v.iter_mut().find(|(n, _)| *n == f)
        {
            list.push((x.id, x.name.clone()));
        }
    }
    v.retain(|(_, list)| !list.is_empty());
    v
}

/// Sans accents ni majuscules : « nappe » trouve « Nappe étoilée », « choeur » trouve « Chœur ».
fn plain(t: &str) -> String {
    t.chars()
        .flat_map(char::to_lowercase)
        .flat_map(|c| {
            let s = match c {
                'à' | 'â' | 'ä' | 'á' => "a",
                'é' | 'è' | 'ê' | 'ë' => "e",
                'î' | 'ï' => "i",
                'ô' | 'ö' => "o",
                'ù' | 'û' | 'ü' | 'ú' => "u",
                'ç' => "c",
                'œ' => "oe",
                c => return vec![c],
            };
            s.chars().collect()
        })
        .collect()
}

/// Le son d'avant ou d'après, dans la même famille.
pub fn neighbour(p: &Project, id: u32, step: i32) -> Option<u32> {
    let f = family(p, p.patch(id)?);
    let (_, list) = shelves(p, "").into_iter().find(|(n, _)| *n == f)?;
    let at = list.iter().position(|(x, _)| *x == id)? as i32;
    Some(list[(at + step).rem_euclid(list.len() as i32) as usize].0)
}

/// Met un son à sa place et le joue tout de suite.
pub fn put(app: &mut App, to: Place, id: u32) {
    match to {
        Place::Second => app.core.set_second(id),
        Place::Voice(n) => {
            let was = std::mem::replace(&mut app.core.part, 0);
            app.core.put_voice(n, Some(id));
            app.core.set_voice(n);
            app.core.part = was;
        }
    }
}

impl Choice {
    pub fn open(app: &App, to: Place) -> Self {
        let before = now(app, to);
        let p = &app.core.project;
        let family = before.and_then(|id| p.patch(id)).map_or(FAMILIES[0], |x| family(p, x));
        Self { to, before, filter: String::new(), family, fresh: true, phrase: None }
    }
}

fn now(app: &App, to: Place) -> Option<u32> {
    match to {
        Place::Second => app.core.second().map(|p| p.id),
        Place::Voice(n) => app.core.voices().get(n).copied().flatten(),
    }
}

/// Les notes à jouer selon la famille : début et fin en millisecondes, note, force.
fn notes(family: &str) -> &'static [(u32, u32, u8, u8)] {
    match family {
        "Nappes" | "Cordes et chœurs" | "Orgues" => &[(0, 2600, 48, 80), (0, 2600, 60, 80), (0, 2600, 64, 80), (0, 2600, 67, 80), (2600, 5200, 53, 80), (2600, 5200, 60, 80), (2600, 5200, 65, 80), (2600, 5200, 69, 80)],
        "Basses" => &[(0, 420, 36, 100), (450, 700, 43, 90), (720, 960, 45, 90), (980, 1700, 48, 100), (1750, 2700, 36, 104)],
        "Percussions" => &[(0, 200, 60, 105), (300, 450, 60, 70), (450, 650, 64, 95), (750, 950, 67, 110), (1050, 1200, 62, 75), (1200, 1400, 60, 100), (1500, 1900, 55, 110)],
        "Marimba et cloches" => &[(0, 300, 60, 90), (180, 480, 64, 85), (360, 660, 67, 95), (540, 840, 72, 100), (720, 1020, 76, 95), (900, 1200, 79, 90), (1080, 2600, 84, 105), (1080, 2600, 72, 90)],
        _ => &[(0, 850, 48, 74), (0, 850, 60, 84), (0, 850, 64, 78), (0, 850, 67, 92), (900, 1300, 69, 86), (1300, 1700, 67, 78), (1750, 3400, 41, 78), (1750, 3400, 57, 78), (1750, 3400, 60, 84), (1750, 3400, 65, 98)],
    }
}

impl Phrase {
    fn stop(&mut self, app: &mut App) {
        for k in self.down.drain(..) {
            app.core.midi.send([0x80, k, 0]);
        }
    }
    /// Vrai tant qu'il reste des notes. Attend que le son soit chargé avant de commencer.
    fn step(&mut self, app: &mut App) -> bool {
        if self.start.is_none() {
            if !app.core.loaded(self.patch) {
                return self.asked.elapsed() < Duration::from_secs(12);
            }
            self.start = Some(Instant::now());
        }
        let t = self.start.map_or(0, |s| s.elapsed().as_millis() as u32);
        let score = notes(self.family);
        for (_, end, k, _) in &score[..self.next] {
            if *end <= t && let Some(i) = self.down.iter().position(|d| d == k) && !score[..self.next].iter().any(|n| n.2 == *k && n.0 <= t && n.1 > t) {
                self.down.swap_remove(i);
                app.core.midi.send([0x80, *k, 0]);
            }
        }
        while let Some((at, _, k, force)) = score.get(self.next).filter(|n| n.0 <= t) {
            let _ = at;
            app.core.midi.send([0x90, *k, *force]);
            self.down.push(*k);
            self.next += 1;
        }
        self.next < score.len() || !self.down.is_empty()
    }
}

fn hear(app: &mut App, c: &mut Choice, id: u32) {
    if let Some(mut p) = c.phrase.take() {
        p.stop(app);
        if p.patch == id {
            return;
        }
    }
    let p = &app.core.project;
    let Some(x) = p.patch(id) else { return };
    let f = match family(p, x) {
        MIXES if x.name.contains("Marimba") => "Marimba et cloches",
        f => f,
    };
    c.phrase = Some(Phrase { patch: id, family: f, start: None, asked: Instant::now(), next: 0, down: vec![] });
    app.core.trying = Some(id);
}

fn star(ui: &Ui, c: Pos2, r: f32, full: bool, color: Color32) {
    let p: Vec<Pos2> = (0..10)
        .map(|i| {
            let a = i as f32 * std::f32::consts::PI / 5.0 - std::f32::consts::FRAC_PI_2;
            c + Vec2::angled(a) * if i % 2 == 0 { r } else { r * 0.45 }
        })
        .collect();
    if full {
        // Une étoile n'est pas convexe : cinq pointes et un cœur.
        for i in 0..5 {
            let k = i * 2;
            ui.painter().add(Shape::convex_polygon(vec![p[(k + 9) % 10], p[k], p[k + 1]], color, Stroke::NONE));
        }
        ui.painter().add(Shape::convex_polygon((0..5).map(|i| p[i * 2 + 1]).collect(), color, Stroke::NONE));
    } else {
        ui.painter().add(Shape::closed_line(p, Stroke::new(1.2, color)));
    }
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut c) = app.choice.take() else { return };
    if let Some(mut p) = c.phrase.take() {
        if p.step(app) {
            c.phrase = Some(p);
            ctx.request_repaint_after(Duration::from_millis(10));
        } else {
            p.stop(app);
            app.core.trying = None;
        }
    }
    let l = if app.core.project.settings.light { &LIGHT } else { &DARK };
    let mut close = false;
    let mut picked = None;
    let mut listen = None;
    let mut fav = None;
    let frame = Frame::new().fill(l.panel).stroke(Stroke::new(1.0, l.line)).corner_radius(BIG).inner_margin(18.0);
    let screen = ctx.content_rect();
    let size = vec2((screen.width() - 90.0).min(1180.0), (screen.height() - 90.0).min(760.0));
    let m = Modal::new(Id::new("choix-son")).frame(frame).show(ctx, |ui| {
        let mut r = Cut(ui.allocate_exact_size(size, Sense::hover()).0);
        let mut h = Cut(r.top(H));
        if button(ui, h.right(96.0), "Terminé", Tone::Plain).clicked() {
            close = true;
        }
        h.0.max.x -= 12.0;
        let title = match c.to {
            Place::Voice(_) => "Choisir un son",
            Place::Second if app.core.hands().mode == Mode::Split => "Son de la main gauche",
            Place::Second => "Deuxième son",
        };
        let w = text(ui, h.0, Align2::LEFT_CENTER, title, body(T_BIG), l.text);
        h.skip(vec2(w + 18.0, 0.0));
        let field = ui.place(h.0, TextEdit::singleline(&mut c.filter).hint_text("Chercher : marimba, piano, cordes…").vertical_align(Align::Center).margin(Margin::symmetric(9, 0)));
        if c.fresh {
            field.request_focus();
            c.fresh = false;
        }
        r.skip(vec2(0.0, 12.0));

        // Les huit places : on passe de l'une à l'autre sans quitter la page.
        if let Place::Voice(n) = c.to {
            let strip = r.top(46.0);
            r.skip(vec2(0.0, 14.0));
            for i in 0..PATCHES {
                let cell = grid(strip, PATCHES, 1, 6.0, i);
                let resp = ui.interact(cell, Id::new(("place", i)), Sense::click());
                let on = i == n;
                let line = if on { l.accent } else if resp.hovered() { l.soft } else { l.line };
                ui.painter().rect(cell, SMALL, l.bg, Stroke::new(if on { 2.0 } else { 1.0 }, line), StrokeKind::Inside);
                let mut k = Cut(cell.shrink2(vec2(9.0, 0.0)));
                text(ui, k.left(17.0), Align2::LEFT_CENTER, &(i + 1).to_string(), digits(21.0), if on { l.accent } else { l.soft });
                let name = now(app, Place::Voice(i)).and_then(|id| app.core.project.patch(id)).map(|p| p.name.clone());
                text(ui, k.0, Align2::LEFT_CENTER, name.as_deref().unwrap_or("vide"), body(T_SMALL), if name.is_some() { l.text } else { l.faint });
                if resp.clicked() && !on {
                    let next = Choice::open(app, Place::Voice(i));
                    (c.to, c.before, c.family) = (next.to, next.before, next.family);
                    c.filter.clear();
                    if app.core.voices().get(i).copied().flatten().is_some() {
                        app.core.set_voice(i);
                    }
                }
            }
        }

        let mut foot = Cut(r.bottom(H));
        r.0.max.y -= 10.0;
        let here = now(app, c.to);
        if let Some(old) = c.before.filter(|b| Some(*b) != here).and_then(|b| app.core.project.patch(b)) {
            let (id, name) = (old.id, old.name.clone());
            if chip(ui, &mut foot, &format!("Remettre {name}"), Tone::Plain).clicked() {
                picked = Some(id);
            }
        }
        if chip(ui, &mut foot, "Ajouter un VST ou une banque…", Tone::Quiet).clicked() {
            app.tab = crate::app::Tab::Instruments;
            app.plugs = super::instruments::State::adding();
            close = true;
        }
        let tip = if app.core.board().is_some() { "Clique un son, puis joue sur ton clavier" } else { "Clique un son pour l'entendre et le prendre" };
        text(ui, foot.0, Align2::RIGHT_CENTER, tip, body(T_SMALL), l.soft);

        let searching = !c.filter.trim().is_empty();
        let shelf = shelves(&app.core.project, &c.filter);
        let stars = app.core.project.settings.favorites.clone();
        let liked: Vec<(u32, String)> = stars.iter().filter_map(|id| app.core.project.patch(*id)).map(|p| (p.id, p.name.clone())).collect();
        let side = r.left(196.0);
        r.skip(vec2(16.0, 0.0));
        let total: usize = shelf.iter().map(|s| s.1.len()).sum();
        ui.scope_builder(UiBuilder::new().max_rect(side).id_salt("familles"), |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let w = ui.available_width() - 6.0;
                let heads = [(FAVORITES, liked.len()), (ALL, total)];
                for (name, n) in heads.into_iter().chain(shelf.iter().map(|(f, v)| (*f, v.len()))) {
                    let (row, resp) = ui.allocate_exact_size(vec2(w, 33.0), Sense::click());
                    let on = c.family == name && !searching;
                    if on || resp.hovered() {
                        ui.painter().rect_filled(row, SMALL, if on { l.line } else { l.raised });
                    }
                    let row = row.shrink2(vec2(10.0, 0.0));
                    text(ui, row, Align2::RIGHT_CENTER, &n.to_string(), body(T_SMALL), l.soft);
                    text(ui, row.with_max_x(row.max.x - 26.0), Align2::LEFT_CENTER, name, body(T), if on { l.text } else { l.soft });
                    if resp.clicked() {
                        c.family = name;
                        c.filter.clear();
                    }
                }
            });
        });
        let groups: Vec<(&str, Vec<(u32, String)>)> = if searching || c.family == ALL {
            shelf
        } else if c.family == FAVORITES {
            vec![(FAVORITES, liked)]
        } else {
            shelf.into_iter().filter(|(f, _)| *f == c.family).collect()
        };
        ui.scope_builder(UiBuilder::new().max_rect(r.0).id_salt(("rayon", c.family)), |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let w = ui.available_width() - 10.0;
                let cols = ((w / 250.0) as usize).max(2);
                if groups.iter().all(|g| g.1.is_empty()) {
                    let t = if searching { "Aucun son ne porte ce nom" } else { "Touche l'étoile d'un son pour le retrouver ici" };
                    let row = ui.allocate_exact_size(vec2(w, 60.0), Sense::hover()).0;
                    text(ui, row, Align2::LEFT_CENTER, t, body(T), l.soft);
                }
                for (name, list) in &groups {
                    if groups.len() > 1 {
                        let row = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover()).0;
                        text(ui, row, Align2::LEFT_BOTTOM, name, body(T_SMALL), l.soft);
                    }
                    for line in list.chunks(cols) {
                        let row = ui.allocate_exact_size(vec2(w, 54.0), Sense::hover()).0;
                        for (i, (id, name)) in line.iter().enumerate() {
                            let cell = grid(row, cols, 1, 8.0, i);
                            let resp = ui.interact(cell, Id::new(("prendre", *id)), Sense::click());
                            let on = here == Some(*id);
                            let mut k = Cut(cell);
                            let play = k.left(44.0);
                            let mark = k.right(38.0);
                            let p = ui.interact(play, Id::new(("entendre", *id)), Sense::click()).on_hover_text("Écouter sans le prendre");
                            let s = ui.interact(mark, Id::new(("etoile", *id)), Sense::click()).on_hover_text("Mettre dans mes favoris");
                            let fill = if on { l.accent } else if resp.hovered() || p.hovered() || s.hovered() { l.raised } else { l.bg };
                            ui.painter().rect_filled(cell, BIG, fill);
                            let (ink, soft) = if on { (l.ink, l.ink) } else { (l.text, l.soft) };
                            let going = c.phrase.as_ref().is_some_and(|x| x.patch == *id);
                            play_icon(ui, play.center(), 13.0, going, if p.hovered() || going { ink } else { soft });
                            let good = stars.contains(id);
                            star(ui, mark.center(), 8.0, good, if good || s.hovered() { ink } else { soft.gamma_multiply(0.6) });
                            let bad = app.core.project.patch(*id).is_some_and(|x| x.layers.iter().any(|y| app.core.rack_errors.contains_key(&y.slot)));
                            text(ui, k.0, Align2::LEFT_CENTER, name, body(16.0), if bad { l.bad } else { ink });
                            if p.clicked() {
                                listen = Some(*id);
                            } else if s.clicked() {
                                fav = Some(*id);
                            } else if resp.clicked() {
                                picked = Some(*id);
                            }
                        }
                    }
                }
            });
        });
    });
    if let Some(id) = fav {
        let v = &mut app.core.project.settings.favorites;
        match v.iter().position(|x| *x == id) {
            Some(i) => drop(v.remove(i)),
            None => v.push(id),
        }
    }
    if let Some(id) = listen {
        let going = c.phrase.is_some();
        hear(app, &mut c, id);
        if going && c.phrase.is_none() {
            app.core.trying = None;
        }
    }
    if let Some(id) = picked {
        if let Some(mut p) = c.phrase.take() {
            p.stop(app);
        }
        app.core.trying = None;
        put(app, c.to, id);
        // Sans clavier branché, le son choisi se fait entendre tout seul.
        if app.core.board().is_none() && c.to != Place::Second {
            hear(app, &mut c, id);
        }
    }
    if close || m.should_close() {
        if let Some(mut p) = c.phrase.take() {
            p.stop(app);
        }
        app.core.trying = None;
    } else {
        app.choice = Some(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chercher_sans_accent_et_voisin_dans_la_famille() {
        assert_eq!(plain("Chœur ÉTOILÉ"), "choeur etoile");
        let mut p = Project::default();
        let mut v = vec![];
        for l in crate::luxe::ALL.iter().filter(|l| l.family() == "Marimba et cloches") {
            let id = p.new_id();
            p.rack.push(Slot { id, name: l.name.into(), path: l.path(), class_id: Some(l.class()), role: crate::model::Role::Instrument, insert: Insert::default() });
            let x = p.new_id();
            p.patches.push(Patch { id: x, name: l.name.into(), layers: vec![Layer { slot: id, ..Default::default() }], program: None });
            v.push(x);
        }
        assert!(v.len() > 5);
        assert_eq!(neighbour(&p, v[0], 1), Some(v[1]));
        assert_eq!(neighbour(&p, v[0], -1), v.last().copied());
        let s = shelves(&p, "MARIMBA cloches");
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].1.len(), v.len(), "la famille compte dans la recherche");
        assert!(shelves(&p, "rien du tout").is_empty());
    }
}
