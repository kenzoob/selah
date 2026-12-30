//! Les réglages, en deux colonnes, et le rappel des touches.

use super::style::*;
use crate::app::App;
use crate::model::*;
use eframe::egui::*;

pub fn choose<T: PartialEq + Clone>(ui: &mut Ui, r: Rect, id: &str, v: &mut T, all: &[(T, String)]) {
    ui.scope_builder(UiBuilder::new().max_rect(r).id_salt(id), |ui| {
        let now = all.iter().find(|x| x.0 == *v).map_or("", |x| &x.1).to_owned();
        ComboBox::from_id_salt(id).width(r.width() - 8.0).selected_text(now).truncate().show_ui(ui, |ui| {
            for (x, n) in all {
                ui.selectable_value(v, x.clone(), n);
            }
        });
    });
}

pub struct Rows<'a> {
    pub c: Cut,
    l: &'a Look,
    /// Largeur des noms à gauche.
    name: f32,
}
impl<'a> Rows<'a> {
    pub fn new(r: Rect, l: &'a Look, name: f32) -> Self {
        Self { c: Cut(r), l, name }
    }
    pub fn title(&mut self, ui: &Ui, t: &str) {
        let r = self.c.top(28.0);
        text(ui, r, Align2::LEFT_CENTER, t, body(T_BIG), self.l.text);
        self.c.skip(vec2(0.0, 6.0));
    }
    pub fn row(&mut self, ui: &Ui, name: &str) -> Rect {
        let mut r = Cut(self.c.top(30.0));
        self.c.skip(vec2(0.0, 6.0));
        text(ui, r.left(self.name), Align2::LEFT_CENTER, name, body(T), self.l.soft);
        r.0
    }
    pub fn gap(&mut self) {
        self.c.skip(vec2(0.0, 16.0));
    }
}

pub fn show(app: &mut App, ui: &mut Ui, area: Rect) {
    let mut c = Cut(area);
    let mut h = Cut(c.top(H));
    c.skip(vec2(0.0, 10.0));
    for (on, name) in [(false, "Général"), (true, "Mon clavier MIDI")] {
        if chip(ui, &mut h, name, if app.buttons == on { Tone::Lit } else { Tone::Plain }).clicked() {
            app.buttons = on;
        }
    }
    if app.buttons { midi(app, ui, c.0) } else { general(app, ui, c.0) }
}

fn general(app: &mut App, ui: &mut Ui, area: Rect) {
    let l = look(ui);
    let third = (area.width() - 28.0) / 3.0;
    let (one, two, three) = (grid(area, 3, 1, 14.0, 0), grid(area, 3, 1, 14.0, 1), grid(area, 3, 1, 14.0, 2));
    for r in [one, two, three] {
        panel(ui, r);
    }
    debug_assert!(third > 0.0);

    let mut r = Rows::new(one.shrink(18.0), l, 140.0);
    r.title(ui, "Son");
    let mut devices: Vec<(Option<String>, String)> = vec![(None, "Celle du système".into())];
    devices.extend(app.core.devices.iter().map(|(id, n)| (Some(id.clone()), n.clone())));
    let ch = app.core.out.as_ref().map_or(0, |o| o.channels);
    let s = &mut app.core.project.settings;
    if let Some(d) = &s.device
        && !devices.iter().any(|x| x.0.as_ref() == Some(d))
    {
        devices.push((s.device.clone(), "Débranchée".into()));
    }
    choose(ui, r.row(ui, "Sortie"), "sortie", &mut s.device, &devices);
    let sizes = [64, 128, 256, 512, 1024].map(|b| (b, format!("{b} · {:.0} ms", b as f32 / 48.0)));
    choose(ui, r.row(ui, "Réactivité"), "tampon", &mut s.buffer, &sizes);
    let v = r.row(ui, "Volume général");
    volume(ui, v, "", &mut s.master_db, true);
    if let Some(o) = &app.core.out {
        let t = format!("En vrai : {} Hz, {} sorties{}. Si ça grésille, prends un nombre plus grand.", o.rate, o.channels, o.latency_ms().map(|m| format!(", {m:.0} ms")).unwrap_or_default());
        let h = para(ui, r.c.0, &t, T_SMALL, l.soft);
        r.c.skip(vec2(0.0, h));
    }
    r.gap();
    r.title(ui, "Clic");
    let mut outs = vec![(ClickOut::Partout, "Partout".to_owned()), (ClickOut::Gauche, "À gauche seulement".into())];
    if ch >= 4 || s.click_out == ClickOut::Sorties34 {
        outs.push((ClickOut::Sorties34, "Sorties 3 et 4".into()));
    }
    choose(ui, r.row(ui, "Où"), "clic", &mut s.click_out, &outs);
    let v = r.row(ui, "Volume");
    volume(ui, v, "", &mut s.click_db, true);
    let b = r.c.top(28.0);
    tick(ui, b, "Marquer aussi les demi-temps", &mut s.click_sub);
    r.c.skip(vec2(0.0, 6.0));
    let b = r.c.top(28.0);
    tick(ui, b, "Compter une mesure avant de partir", &mut s.count_in);
    r.c.skip(vec2(0.0, 6.0));
    if s.click_out == ClickOut::Gauche {
        para(ui, r.c.0, "La musique sort à droite, en mono. Avec un câble en Y : la droite va à la sono, la gauche à l'oreille du batteur.", T_SMALL, l.soft);
    }

    let mut r = Rows::new(two.shrink(18.0), l, 140.0);
    r.title(ui, "Changement de louange");
    let q = [(Quantize::Mesure, "À la mesure".to_owned()), (Quantize::Temps, "Au temps".into()), (Quantize::Direct, "Tout de suite".into())];
    choose(ui, r.row(ui, "Quand"), "quand", &mut s.quantize, &q);
    let v = r.row(ui, "Fondu des nappes");
    ui.place(v, Slider::new(&mut s.crossfade, 0.2..=12.0).suffix(" s").max_decimals(1));
    let v = r.row(ui, "Fondu de fin");
    ui.place(v, Slider::new(&mut s.fade_out, 0.5..=20.0).suffix(" s").max_decimals(1));
    r.gap();
    r.title(ui, "Affichage");
    let row = r.row(ui, "Fond");
    let b = Cut(row).left(90.0);
    let mut c = Cut(row);
    if button(ui, b, "Sombre", if s.light { Tone::Plain } else { Tone::Lit }).clicked() {
        s.light = false;
    }
    c.skip(vec2(90.0 + GAP, 0.0));
    if button(ui, c.left(90.0), "Clair", if s.light { Tone::Lit } else { Tone::Plain }).clicked() {
        s.light = true;
    }
    let zooms = [0.8f32, 0.9, 1.0, 1.1, 1.25, 1.5].map(|z| (z, format!("{:.0} %", z * 100.0)));
    choose(ui, r.row(ui, "Taille"), "taille", &mut s.zoom, &zooms);
    choose(ui, r.row(ui, "Clavier"), "clavier", &mut s.azerty, &[(None, "Automatique".into()), (Some(true), "AZERTY".into()), (Some(false), "QWERTY".into())]);
    let foot = Cut(two.shrink(18.0)).bottom(H);
    if button(ui, foot, "Ouvrir le dossier de Selah", Tone::Plain).on_hover_text(app.core.store.root.display().to_string()).clicked() {
        let e = open_path(&app.core.store.root);
        if let Err(e) = e {
            app.core.warn(e.to_string());
        }
    }

    let mut r = Rows::new(three.shrink(18.0), l, 140.0);
    r.title(ui, "Touches");
    let (a, b) = app.letters();
    let keys = [
        ("1 … 8".to_owned(), "Changer de son"),
        ("F1 … F10".into(), "Changer de louange"),
        ("Espace".into(), "Lancer, arrêter"),
        (format!("{} … {}", a[0], a[7]), "Allumer ou éteindre une piste"),
        (format!("{} … {}", b[0], b[7]), "Jouer un effet"),
        ("M".into(), "Clic"),
        ("Entrée".into(), "Taper le tempo"),
        ("Haut, bas".into(), "Tempo + 1, − 1"),
        ("Droite, gauche".into(), "Tonalité de la louange"),
        ("+ , −".into(), "Transposer le clavier"),
        ("Retour arrière".into(), "Tout éteindre en fondu"),
        ("Échap".into(), "Tout couper net"),
        ("Page haut, bas".into(), "Page de louanges"),
        ("Ctrl + Z".into(), "Annuler"),
        ("F11".into(), "Plein écran"),
    ];
    for (k, what) in keys {
        let mut x = Cut(r.c.top(27.0));
        text(ui, x.left(122.0), Align2::LEFT_CENTER, &k, body(T), l.text);
        text(ui, x.0, Align2::LEFT_CENTER, what, body(T), l.soft);
    }
}

pub fn open_path(p: &std::path::Path) -> std::io::Result<()> {
    let app = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    std::process::Command::new(app).arg(p).spawn().map(|_| ())
}

/// Le clavier branché : ce qu'on écoute, ce qu'on lui envoie, et ce que font ses boutons.
fn midi(app: &mut App, ui: &mut Ui, area: Rect) {
    let l = look(ui);
    let mut c = Cut(area);
    let left = c.left(400.0);
    c.skip(vec2(14.0, 0.0));
    panel(ui, left);
    panel(ui, c.0);

    let mut r = Rows::new(left.shrink(18.0), l, 140.0);
    r.title(ui, "Branché");
    if app.core.midi.ports.is_empty() {
        let h = para(ui, r.c.0, "Aucun clavier pour l'instant. Branche-le en USB quand tu veux, son nom s'affiche ici tout seul.", T, l.soft);
        r.c.skip(vec2(0.0, h + 6.0));
    }
    let s = &mut app.core.project.settings;
    for p in app.core.midi.ports.clone() {
        let mut on = !s.midi_off.contains(&p);
        let b = r.c.top(28.0);
        if tick(ui, b, &p, &mut on).clicked() {
            s.midi_off.retain(|x| *x != p);
            if !on {
                s.midi_off.push(p);
            }
        }
    }
    r.gap();
    r.title(ui, "Jeu");
    let t = [(0.7, "Léger".to_owned()), (1.0, "Normal".into()), (1.4, "Lourd".into())];
    choose(ui, r.row(ui, "Toucher"), "toucher", &mut s.touch, &t);
    let t = super::jeu::BENDS.map(|n| (n, if n == 12 { "Une octave".to_owned() } else { format!("{n} demi-ton{}", if n > 1 { "s" } else { "" }) }));
    choose(ui, r.row(ui, "Pitch"), "pitch", &mut s.bend, &t);
    let v = r.row(ui, "Accordage");
    let la = |c: i8| 440.0 * 2f32.powf(c as f32 / 1200.0);
    let mut p = (s.tune as f32 + 50.0) / 100.0;
    if slide(ui, v, "", &mut p, 0.5, &format!("La {:.1} Hz", la(s.tune)), s.tune != 0)
        .on_hover_text("Pour s'accorder sur un orgue ou un piano qui n'est pas à 440. Double-clic pour revenir.")
        .changed()
    {
        s.tune = (p * 100.0 - 50.0).round() as i8;
    }
    let v = [(Programs::Sons, "Change le son".to_owned()), (Programs::Louanges, "Change la louange".into()), (Programs::Rien, "Ne fait rien".into())];
    choose(ui, r.row(ui, "Touches de son"), "programmes", &mut s.programs, &v);
    r.gap();
    r.title(ui, "Sortie MIDI");
    let mut outs = vec![(None, "Aucune".to_owned())];
    outs.extend(app.core.midi.outs.iter().map(|o| (Some(o.clone()), o.clone())));
    if s.midi_out.is_some() && !outs.iter().any(|o| o.0 == s.midi_out) {
        outs.push((s.midi_out.clone(), "Débranchée".into()));
    }
    choose(ui, r.row(ui, "Envoyer vers"), "midi-out", &mut s.midi_out, &outs);
    para(ui, r.c.0, "Quand tu changes de son, Selah envoie son numéro de programme à cet appareil. Le numéro se règle dans l'onglet Sons.", T_SMALL, l.soft);

    let mut c = Cut(c.0.shrink(18.0));
    let h = c.top(28.0);
    text(ui, h, Align2::LEFT_CENTER, "Ce que font tes boutons", body(T_BIG), l.text);
    c.skip(vec2(0.0, 4.0));
    let h = para(ui, c.0, "Clique sur une action, puis appuie sur le bouton de ton clavier qui doit la faire. Un curseur ou une molette marche pour les volumes et les effets.", T, l.soft);
    c.skip(vec2(0.0, h + 12.0));
    let waiting = app.core.midi.learning();
    ui.scope_builder(UiBuilder::new().max_rect(c.0).id_salt("boutons"), |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let w = ui.available_width() - 10.0;
            let all = Act::all();
            let rows = all.len().div_ceil(2);
            let area = ui.allocate_exact_size(vec2(w, rows as f32 * 38.0), Sense::hover()).0;
            for (i, a) in all.into_iter().enumerate() {
                let cell = Rect::from_min_size(
                    area.min + vec2((i / rows) as f32 * (w / 2.0 + 7.0), (i % rows) as f32 * 38.0),
                    vec2(w / 2.0 - 7.0, H),
                );
                if !ui.is_rect_visible(cell) {
                    continue;
                }
                let on = waiting == Some(a);
                let bound = app.core.bind_of(a).map(|b| b.label());
                let mut c = Cut(cell);
                if bound.is_some() {
                    let x = c.right(H);
                    if button(ui, x, "×", Tone::Quiet).on_hover_text("Oublier ce bouton").clicked() {
                        app.core.unbind(a);
                    }
                }
                let resp = ui.interact(c.0, Id::new(("apprendre", i)), Sense::click());
                if on || resp.hovered() {
                    ui.painter().rect_filled(c.0, SMALL, if on { l.accent } else { l.raised });
                }
                let r = c.0.shrink2(vec2(10.0, 0.0));
                text(ui, r, Align2::LEFT_CENTER, &a.name(), body(T), if on { l.ink } else { l.text });
                let (t, col) = match (&bound, on) {
                    (_, true) => ("Appuie sur ton bouton…", l.ink),
                    (Some(b), _) => (b.as_str(), l.accent),
                    _ => ("Apprendre", if resp.hovered() { l.soft } else { l.faint }),
                };
                text(ui, r, Align2::RIGHT_CENTER, t, body(T_SMALL), col);
                if resp.clicked() {
                    app.core.midi.learn((!on).then_some(a));
                }
            }
        });
    });
}
