//! Trouver le tempo d'une chanson. Le chef : le nombre.

use super::style::*;
use crate::app::App;
use crate::audio_out::Source;
use crate::core::{LISTEN_SECONDS, Listening};
use crate::model::*;
use eframe::egui::*;

pub fn show(app: &mut App, ui: &mut Ui, area: Rect) {
    let mut c = Cut(area);
    let left = c.left(380.0);
    c.skip(vec2(14.0, 0.0));
    ways(app, ui, left);
    panel(ui, c.0);
    result(app, ui, c.0.shrink(24.0));
}

fn ways(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    let mut c = Cut(r);
    let busy = !matches!(app.core.listening, Listening::No);
    let mut way = |c: &mut Cut, ui: &mut Ui, name: &str, how: &str| {
        let b = c.top(46.0);
        let resp = button(ui, b, name, Tone::Plain);
        c.skip(vec2(0.0, 6.0));
        let h = para(ui, c.0, how, T_SMALL, l.soft);
        c.skip(vec2(0.0, h + 20.0));
        resp.clicked()
    };
    let file = way(&mut c, ui, "Choisir un fichier…", "MP3, WAV, M4A, OGG, FLAC. Tu peux aussi le déposer dans la fenêtre.");
    let pc = way(&mut c, ui, "Écouter ce que joue le PC", "Lance la chanson dans ton navigateur ou ton lecteur, puis appuie ici : douze secondes suffisent.");
    let mic = way(&mut c, ui, "Écouter au micro", "Pour une chanson qui passe dans la pièce, ou un batteur qui joue.");
    if !busy {
        if file && let Some(f) = rfd::FileDialog::new().add_filter("Chansons", &crate::audio_file::EXTENSIONS).pick_file() {
            app.core.find_in_file(f);
        }
        if pc || mic {
            app.core.silence();
            app.core.stop_preview();
            app.core.listen(if pc { Source::Pc } else { Source::Micro });
        }
    }
    let b = c.top(92.0);
    let resp = button(ui, b, "", Tone::Plain);
    if pressed(ui, &resp) {
        app.core.tap();
    }
    let mut t = Cut(b.shrink(12.0));
    let n = app.core.taps();
    let bpm = if n > 1 { format!("{:.1}", app.core.live.bpm) } else { "Taper le tempo".into() };
    let first = t.top(38.0);
    text(ui, first, Align2::CENTER_CENTER, &bpm, if n > 1 { digits(32.0) } else { body(T) }, l.text);
    let hint = if n > 1 { format!("{n} coups, déjà réglé dans la louange qui joue") } else { "En rythme, ici ou sur la touche Entrée".into() };
    text(ui, t.0, Align2::CENTER_CENTER, &hint, body(T_SMALL), l.soft);
}

fn result(app: &mut App, ui: &mut Ui, r: Rect) {
    let l = look(ui);
    match &app.core.listening {
        Listening::Record { source, rec, since } => {
            let t = since.elapsed().as_secs_f32();
            let mut c = Cut(Rect::from_center_size(r.center(), vec2(r.width().min(460.0), 150.0)));
            let name = if *source == Source::Pc { "J'écoute le PC" } else { "J'écoute au micro" };
            let left = (LISTEN_SECONDS - t).max(0.0).ceil();
            let h = c.top(30.0);
            text(ui, h, Align2::CENTER_CENTER, &format!("{name}, encore {left:.0} s"), body(T_BIG), l.text);
            c.skip(vec2(0.0, 14.0));
            let bar = c.top(6.0);
            ui.painter().rect_filled(bar, 3.0, l.line);
            ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * (t / LISTEN_SECONDS).min(1.0), 6.0)), 3.0, l.accent);
            c.skip(vec2(0.0, 8.0));
            let lv = c.top(4.0);
            level(ui, lv, rec.level());
            c.skip(vec2(0.0, 18.0));
            let quiet = t > 2.0 && rec.level() < 0.002;
            if quiet {
                text(ui, c.0, Align2::CENTER_BOTTOM, "Je n'entends rien pour l'instant", body(T_SMALL), l.bad);
            }
            let b = Rect::from_center_size(pos2(c.0.center().x, c.0.min.y + 17.0), vec2(110.0, H));
            if button(ui, b, "Arrêter là", Tone::Plain).clicked() {
                app.core.stop_listening();
            }
            return;
        }
        Listening::Compute => {
            text(ui, r, Align2::CENTER_CENTER, "Je cherche le tempo…", body(T_BIG), l.soft);
            return;
        }
        Listening::No => {}
    }
    if let Some(e) = &app.core.find_error {
        text(ui, r, Align2::CENTER_CENTER, e, body(T), l.bad);
        return;
    }
    let Some(f) = &app.core.found else {
        text(ui, r, Align2::CENTER_CENTER, "Le tempo et la tonalité s'afficheront ici", body(T), l.soft);
        return;
    };
    let mut c = Cut(r);
    let h = c.top(26.0);
    text(ui, h, Align2::LEFT_CENTER, &f.name, body(T_BIG), l.text);
    let Some(t) = f.tempo.clone() else {
        text(ui, c.0, Align2::CENTER_CENTER, "Pas de rythme assez net pour donner un tempo. Essaie de le taper.", body(T), l.soft);
        return;
    };
    let key = f.key;
    let big = (c.0.height() * 0.42).clamp(110.0, 230.0);
    let b = c.top(big);
    let shown = format!("{:.1}", t.bpm);
    let w = text(ui, b, Align2::LEFT_CENTER, shown.strip_suffix(".0").unwrap_or(&shown), digits(big * 0.8), l.text);
    let mut side = Cut(b);
    side.skip(vec2(w + 24.0, 0.0));
    let sure = if t.sure > 0.6 { "battements par minute" } else { "battements par minute, à vérifier à l'oreille" };
    text(ui, side.0, Align2::LEFT_CENTER, sure, body(T), l.soft);

    let mut set = None;
    let mut o = Cut(c.top(H));
    let w = text(ui, o.0, Align2::LEFT_CENTER, "Trop lent ou trop rapide ?", body(T), l.soft);
    o.skip(vec2(w + 14.0, 0.0));
    if t.bpm >= 60.0 && chip(ui, &mut o, "÷ 2", Tone::Plain).clicked() {
        set = Some(t.bpm / 2.0);
    }
    if t.bpm <= 130.0 && chip(ui, &mut o, "× 2", Tone::Plain).clicked() {
        set = Some(t.bpm * 2.0);
    }
    for x in t.others.iter().filter(|x| ((*x / t.bpm).log2().fract().abs() - 0.5).abs() < 0.47).take(2) {
        if chip(ui, &mut o, &format!("{x:.1}"), Tone::Plain).clicked() {
            set = Some(*x);
        }
    }
    if let (Some(v), Some(f)) = (set, &mut app.core.found)
        && let Some(t) = &mut f.tempo
    {
        t.bpm = v;
    }
    c.skip(vec2(0.0, 18.0));
    if let Some((k, minor, _)) = key {
        let r = c.top(24.0);
        let n = NOTES[k as usize];
        text(ui, r, Align2::LEFT_CENTER, &format!("Tonalité probable : {n} {}", if minor { "mineur" } else { "majeur" }), body(T), l.text);
        c.skip(vec2(0.0, 18.0));
    }
    let mut b = Cut(c.top(40.0));
    if chip(ui, &mut b, "Utiliser ce tempo", Tone::Lit).clicked() {
        app.core.live.bpm = ((t.bpm * 10.0).round() / 10.0).clamp(40.0, 240.0);
        let name = app.core.live.name.clone();
        app.core.say(if name.is_empty() { "Tempo réglé".into() } else { format!("Tempo de « {name} » réglé") });
    }
    if let Some((k, ..)) = key
        && chip(ui, &mut b, &format!("Jouer en {}", NOTES[k as usize]), Tone::Plain).clicked()
    {
        app.core.live.key = k;
        app.core.say(format!("Tonalité réglée sur {}", NOTES[k as usize]));
    }
    let on = app.core.previewing.is_some();
    if chip(ui, &mut b, if on { "Arrêter l'écoute" } else { "Vérifier à l'oreille" }, Tone::Plain)
        .on_hover_text("Rejoue la chanson avec des clics par-dessus")
        .clicked()
    {
        if on { app.core.stop_preview() } else { app.core.check_tempo(t.bpm) }
    }
}
