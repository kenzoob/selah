//! Enregistrer ce qui se joue, et brancher un micro ou une guitare.

use super::settings::{Rows, choose, open_path};
use super::style::*;
use super::style::text;
use crate::app::App;
use crate::model::*;
use crate::recorder;
use eframe::egui::*;
use std::sync::atomic::Ordering::Relaxed;

pub fn clock(s: f32) -> String {
    format!("{}:{:02}", s as u32 / 60, s as u32 % 60)
}

pub fn show(app: &mut App, ui: &mut Ui, area: Rect) {
    let mut c = Cut(area);
    let left = c.left(400.0);
    c.skip(vec2(14.0, 0.0));
    input(app, ui, left);
    takes(app, ui, c.0);
}

fn input(app: &mut App, ui: &mut Ui, area: Rect) {
    let l = look(ui);
    panel(ui, area);
    let mut r = Rows::new(area.shrink(18.0), l, 112.0);
    r.title(ui, "Micro ou guitare");
    let mut all: Vec<(Option<String>, String)> = vec![(None, "Aucune entrée".into())];
    all.extend(app.core.inputs.iter().map(|(id, n, _)| (Some(id.clone()), n.clone())));
    let s = &mut app.core.project.settings;
    if s.input.is_some() && !all.iter().any(|x| x.0 == s.input) {
        all.push((s.input.clone(), "Débranchée".into()));
    }
    choose(ui, r.row(ui, "Entrée"), "entree", &mut s.input, &all);
    let channels = app.core.inputs.iter().find(|x| Some(&x.0) == s.input.as_ref()).map_or(0, |x| x.2);
    if channels > 1 {
        let v: Vec<(u16, String)> = (0..channels).map(|i| (i, format!("Prise {}", i + 1))).collect();
        choose(ui, r.row(ui, "Prise"), "prise", &mut s.input_channel, &v);
    }
    if s.input.is_none() {
        para(
            ui,
            r.c.0,
            "Choisis une entrée pour chanter ou jouer d'un instrument par-dessus. Une carte son USB branchée apparaît ici toute seule.",
            T,
            l.soft,
        );
        return;
    }
    let v = r.row(ui, "Niveau reçu");
    level(ui, v.shrink2(vec2(0.0, 11.0)), app.core.status.input());
    let v = r.row(ui, "Volume");
    volume(ui, v, "", &mut s.input_db, true);
    let v = r.row(ui, "Réverb");
    let p = (s.input_reverb * 100.0).round();
    slide(ui, v, "", &mut s.input_reverb, 0.25, &format!("{p:.0} %"), true);
    r.c.skip(vec2(0.0, 4.0));
    let b = r.c.top(28.0);
    tick(ui, b, "M'entendre dans la sortie", &mut s.input_heard);
    r.c.skip(vec2(0.0, 6.0));
    let b = r.c.top(28.0);
    tick(ui, b, "Réglage voix : coupe les graves, tient le niveau", &mut s.input_voice);
    r.c.skip(vec2(0.0, 12.0));
    let st = &app.core.status;
    let (t, bad) = if let Some(e) = &app.core.input_error {
        (e.clone(), true)
    } else if s.input_heard {
        let ms = st.input_delay() * 1000.0 + app.core.out.as_ref().and_then(|o| o.latency_ms()).unwrap_or(0.0);
        let gaps = st.input_gaps.load(Relaxed);
        let g = if gaps > 0 { format!(" {gaps} coupures : prends une réactivité plus grande dans Réglages.") } else { String::new() };
        (format!("Retard entre l'entrée et la sortie : environ {ms:.0} ms.{g} Avec le micro du PC et ses haut-parleurs, ça va siffler : mets un casque."), false)
    } else {
        ("L'entrée est enregistrée même si tu ne t'entends pas.".into(), false)
    };
    para(ui, r.c.0, &t, T_SMALL, if bad { l.bad } else { l.soft });
}

fn takes(app: &mut App, ui: &mut Ui, area: Rect) {
    let l = look(ui);
    panel(ui, area);
    let mut c = Cut(area.shrink(18.0));
    let mut h = Cut(c.top(64.0));
    let on = app.core.recording();
    let b = h.left(190.0).shrink2(vec2(0.0, 8.0));
    if button(ui, b, if on { "Arrêter" } else { "Enregistrer" }, if on { Tone::Lit } else { Tone::Plain }).clicked() {
        app.core.record_toggle();
    }
    h.skip(vec2(18.0, 0.0));
    let secs = app.core.rec.as_ref().map_or(0.0, |r| r.seconds());
    let w = text(ui, h.0, Align2::LEFT_CENTER, &clock(secs), digits(38.0), if on { l.accent } else { l.faint });
    h.skip(vec2(w + 24.0, 0.0));
    if !on {
        let r = h.0.shrink2(vec2(0.0, 18.0));
        tick(ui, r, "Aussi une piste par famille de sons", &mut app.core.project.settings.multitrack)
            .on_hover_text("Clavier, boucles, fonds, effets et micro chacun dans son fichier WAV, en plus du mélange");
    }
    c.skip(vec2(0.0, 8.0));
    let mut f = Cut(c.bottom(H));
    if button(ui, f.right(170.0), "Ouvrir le dossier", Tone::Plain).clicked() {
        let d = app.core.store.takes();
        let _ = std::fs::create_dir_all(&d);
        if let Err(e) = open_path(&d) {
            app.core.warn(e.to_string());
        }
    }
    text(ui, f.0, Align2::LEFT_CENTER, "Le clic n'est jamais dans l'enregistrement.", body(T_SMALL), l.soft);
    c.0.max.y -= 10.0;
    if app.core.takes.is_empty() {
        para(ui, c.0, "Rien d'enregistré pour l'instant. Tout ce que tu joues sort en WAV, puis en MP3 si tu veux l'envoyer.", T, l.soft);
        return;
    }
    let list = app.core.takes.clone();
    ui.scope_builder(UiBuilder::new().max_rect(c.0).id_salt("prises"), |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let w = ui.available_width() - 10.0;
            for t in &list {
                let r = ui.allocate_exact_size(vec2(w, 50.0), Sense::hover()).0;
                ui.painter().hline(r.x_range(), r.max.y, Stroke::new(1.0, l.line));
                let mut r = Cut(r.shrink2(vec2(0.0, 8.0)));
                if button(ui, r.right(150.0), "Mettre en loop", Tone::Quiet).on_hover_text("L'ajoute à tes loops, onglet Loops").clicked() {
                    app.core.import(vec![recorder::mix(&t.dir)], Some(Kind::Boucle), None);
                }
                r.0.max.x -= GAP;
                let busy = app.core.converting.as_deref() == Some(&*t.dir);
                let label = if busy { "En cours…" } else if t.mp3 { "MP3 prêt" } else { "Faire un MP3" };
                let b = r.right(116.0);
                if button(ui, b, label, if t.mp3 { Tone::Quiet } else { Tone::Plain }).clicked() && !busy {
                    if t.mp3 {
                        let _ = open_path(&t.dir);
                    } else {
                        app.core.export_mp3(&t.dir);
                    }
                }
                r.0.max.x -= GAP;
                if button(ui, r.right(80.0), "Écouter", Tone::Plain).clicked()
                    && let Err(e) = open_path(&recorder::mix(&t.dir))
                {
                    app.core.warn(e.to_string());
                }
                r.0.max.x -= 14.0;
                let n = match t.stems {
                    0 => clock(t.seconds),
                    1 => format!("{}, 1 piste", clock(t.seconds)),
                    n => format!("{}, {n} pistes", clock(t.seconds)),
                };
                let w = width(ui, &n, T_SMALL) + 12.0;
                text(ui, r.right(w), Align2::RIGHT_CENTER, &n, body(T_SMALL), l.soft);
                let mut j = text::LayoutJob::simple_singleline(t.name.clone(), body(T), l.text);
                j.wrap = text::TextWrapping::truncate_at_width(r.0.width());
                let g = ui.painter().layout_job(j);
                ui.painter().galley(pos2(r.0.min.x, r.0.center().y - g.size().y / 2.0), g, l.text);
            }
        });
    });
}
