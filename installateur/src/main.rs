#![windows_subsystem = "windows"]
//! Installer Selah en un fichier.
//!
//! Sans fenêtre : `--silencieux`, avec `--sans-sons`, `--sans-bureau`, `--sans-menu`, `--dossier X`.
//! Rend 0 si tout est en place, 1 en cas d'échec, 2 s'il manque les grands sons, 3 si Selah est ouvert.

mod pose;
#[allow(dead_code, deprecated)]
#[path = "../../src/ui/style.rs"]
mod style;

use eframe::egui::*;
use pose::{Choix, Fin, Suivi, mo, t};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::Ordering::Relaxed;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use style::{GAP, T_SMALL, digits, look};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a = |n: &str| args.iter().any(|x| x == n);
    let apres = |n: &str| args.iter().position(|x| x == n).and_then(|i| args.get(i + 1)).cloned();
    pose::langue(apres("--langue").map(|l| l != "fr"));
    let enlever = a("--desinstaller") || pose::est_la_sortie();
    if enlever && pose::relais(&args) {
        return;
    }
    if !enlever && let Some(e) = pose::defaut() {
        if !a("--silencieux") {
            rfd::MessageDialog::new().set_title("Selah").set_description(e).show();
        }
        std::process::exit(1);
    }
    let mut choix = pose::par_defaut();
    if let Some(d) = apres("--dossier") {
        choix.dossier = pose::dans(PathBuf::from(d));
    }
    choix.sons &= !a("--sans-sons");
    choix.bureau &= !a("--sans-bureau");
    choix.menu &= !a("--sans-menu");
    if a("--silencieux") {
        let fin = if enlever { pose::desinstaller() } else { pose::installer(&choix, &Suivi::default()) };
        std::process::exit(match fin {
            Fin::Fini => 0,
            Fin::Echec(_) => 1,
            Fin::SansSons(_) => 2,
            Fin::Ouvert => 3,
        });
    }
    let titre = if enlever { t("Désinstaller Selah", "Uninstall Selah") } else { t("Installer Selah", "Install Selah") };
    let taille = if enlever { [520.0, 270.0] } else { [560.0, 500.0] };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_title(titre).with_inner_size(taille).with_resizable(false).with_maximize_button(false).with_icon(icone()),
        centered: true,
        ..Default::default()
    };
    let r = eframe::run_native("Selah-installateur", options, Box::new(move |cc| {
        style::install(&cc.egui_ctx);
        Ok(Box::new(Fenetre::new(choix, enlever)))
    }));
    if let Err(e) = r {
        rfd::MessageDialog::new().set_title("Selah").set_description(e.to_string()).show();
    }
}

fn barre(i: usize) -> (f32, f32) {
    (11.0 + 11.0 * i as f32, [12.0, 28.0, 22.0, 34.0][i])
}
fn icone() -> IconData {
    let mut rgba = Vec::with_capacity(64 * 64 * 4);
    for i in 0..64 * 64 {
        let (x, y) = ((i % 64) as f32, (i / 64) as f32);
        let b = (0..4).find(|b| (barre(*b).0..barre(*b).0 + 8.0).contains(&x) && (barre(*b).1..52.0).contains(&y));
        rgba.extend(match b {
            Some(0) => [0xF2, 0xA9, 0x3B, 255],
            Some(_) => [0xEE, 0xE6, 0xD6, 255],
            None => [0x1B, 0x1A, 0x18, 255u8],
        });
    }
    IconData { rgba, width: 64, height: 64 }
}

enum Etat {
    Choisir,
    Travail(Option<JoinHandle<Fin>>),
    Fini(Fin),
}
struct Fenetre {
    choix: Choix,
    enlever: bool,
    maj: bool,
    fixe: bool,
    presents: bool,
    prendre: u64,
    place: (u64, u64),
    suivi: Suivi,
    etat: Etat,
    fermer: bool,
    /// Début de l'étape en cours, pour estimer ce qui reste.
    depart: (&'static str, Instant, u64),
}

impl Fenetre {
    fn new(choix: Choix, enlever: bool) -> Self {
        let mut f = Self {
            enlever,
            maj: false,
            fixe: pose::deja().is_some(),
            presents: false,
            prendre: 0,
            place: (0, 0),
            suivi: Suivi::default(),
            etat: Etat::Choisir,
            fermer: false,
            depart: ("", Instant::now(), 0),
            choix,
        };
        f.mesurer();
        f
    }
    fn mesurer(&mut self) {
        self.maj = self.choix.dossier.join("Selah.exe").exists();
        self.presents = pose::manquants(&self.choix.dossier).is_empty();
        self.prendre = pose::a_prendre(&self.choix.dossier);
        self.place = pose::place(&self.choix);
    }
    fn partir(&mut self, ctx: &Context) {
        let (c, s, enlever, ctx) = (self.choix.clone(), self.suivi.clone(), self.enlever, ctx.clone());
        s.stop.store(false, Relaxed);
        self.etat = Etat::Travail(Some(std::thread::spawn(move || {
            let f = if enlever { pose::desinstaller() } else { pose::installer(&c, &s) };
            ctx.request_repaint();
            f
        })));
    }

    fn choisir(&mut self, ui: &mut Ui) {
        let l = look(ui);
        if self.enlever {
            ui.label(t("Le logiciel, ses sons et ses raccourcis vont partir.", "The app, its sounds and its shortcuts will be removed."));
            ui.label(RichText::new(t("Tes louanges et tes réglages restent dans Documents\\Selah.", "Your songs and settings stay in Documents\\Selah.")).color(l.soft));
            return;
        }
        ui.label(match (self.maj, self.presents) {
            (true, _) => t("Selah est déjà là : je le mets à jour. Tes louanges ne bougent pas.", "Selah is already here: this updates it. Your songs stay as they are."),
            _ => t("Pour jouer du clavier en direct, à l'église ou ailleurs.", "For playing keys live, at church or anywhere else. The app is in French."),
        });
        ui.add_space(GAP * 1.5);
        let mut change = false;
        let sous = |ui: &mut Ui, s: String| {
            let marge = Margin { left: 24, ..Margin::ZERO };
            Frame::new().inner_margin(marge).show(ui, |ui| ui.label(RichText::new(s).size(T_SMALL).color(l.soft)));
        };
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_enabled_ui(!self.presents, |ui| {
            let mut oui = self.choix.sons || self.presents;
            if ui.checkbox(&mut oui, t("Les grands sons", "The full sounds")).changed() {
                self.choix.sons = oui;
                change = true;
            }
        });
        sous(ui, match (self.presents, self.prendre) {
            (true, _) => t("Déjà installés.", "Already installed.").into(),
            (_, 0) => t("Trouvés à côté de ce fichier : rien à télécharger.", "Found next to this file: nothing to download.").into(),
            (_, n) => format!("{}\n{} {}", t("Pianos, cordes, cuivres, nappes, guitares, percussions.", "Pianos, strings, brass, pads, guitars, percussion."), mo(n), t("à télécharger. Sans eux, des sons plus légers.", "to download. Lighter sounds without them.")),
        });
        ui.add_space(GAP);
        ui.checkbox(&mut self.choix.bureau, t("Un raccourci sur le Bureau", "A shortcut on the Desktop"));
        ui.checkbox(&mut self.choix.menu, t("Selah dans le menu Démarrer", "Selah in the Start menu"));
        ui.add_space(GAP);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            if !self.fixe {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(t("Changer", "Change")).clicked()
                        && let Some(d) = rfd::FileDialog::new().set_title(t("Où installer Selah ?", "Where should Selah go?")).pick_folder()
                    {
                        self.choix.dossier = pose::dans(d);
                        change = true;
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| chemin(ui, &self.choix));
                });
            } else {
                chemin(ui, &self.choix);
            }
        });
        if change {
            self.mesurer();
        }
        let (besoin, libre) = self.place;
        let texte = format!("{} {}. {} {}.", t("Il faut", "Needs"), mo(besoin), t("Place libre :", "Free space:"), mo(libre));
        ui.label(RichText::new(texte).size(T_SMALL).color(if besoin > libre { l.bad } else { l.soft }));
    }

    fn travail(&mut self, ui: &mut Ui) {
        let l = look(ui);
        let e = self.suivi.etape.lock().unwrap().clone();
        if self.depart.0 != e.texte {
            self.depart = (e.texte, Instant::now(), e.fait);
        }
        ui.label(if self.enlever { t("Je range…", "Cleaning up…") } else { e.texte });
        if e.total == 0 {
            return;
        }
        ui.add_space(GAP);
        ui.add(ProgressBar::new(e.fait as f32 / e.total as f32).desired_height(10.0).corner_radius(style::SMALL).fill(l.accent));
        let (temps, gagne) = (self.depart.1.elapsed().as_secs_f64(), e.fait.saturating_sub(self.depart.2));
        let mut s = format!("{} / {}", mo(e.fait), mo(e.total));
        if temps > 5.0 && gagne > 0 {
            let min = (e.total - e.fait) as f64 / gagne as f64 * temps / 60.0;
            s += &if min < 1.0 { t(", moins d'une minute", ", less than a minute").to_owned() } else { format!(", {} {min:.0} min", t("encore", "about")) };
        }
        ui.label(RichText::new(s).size(T_SMALL).color(l.soft));
        if e.texte == pose::telechargement() {
            ui.add_space(GAP);
            ui.label(RichText::new(t("Si la connexion coupe, ça reprend là où ça s'est arrêté.", "If the connection drops, it picks up where it stopped.")).size(T_SMALL).color(l.soft));
        }
    }

    fn fini(&self, ui: &mut Ui, f: &Fin) {
        let l = look(ui);
        let (titre, suite) = match f {
            Fin::Fini if self.enlever => (t("Selah est désinstallé.", "Selah has been uninstalled."), t("Tes louanges sont toujours dans Documents\\Selah.", "Your songs are still in Documents\\Selah.").to_owned()),
            Fin::Fini => (t("Selah est installé.", "Selah is installed."), t("Branche ton clavier et joue.", "Plug in your keyboard and play.").to_owned()),
            Fin::SansSons(e) => (
                t("Selah est installé, mais pas encore les grands sons.", "Selah is installed, but not the full sounds yet."),
                format!("{e} {}", t("Tu peux déjà jouer avec les sons plus légers. Relance ce fichier plus tard : il reprendra où il s'est arrêté.", "You can already play with the lighter sounds. Run this file again later and it will pick up where it stopped.")),
            ),
            Fin::Ouvert => (t("Selah est ouvert.", "Selah is running."), t("Ferme-le, puis réessaie.", "Close it, then try again.").to_owned()),
            Fin::Echec(e) => (t("Ça n'a pas marché.", "That didn't work."), e.clone()),
        };
        ui.label(titre);
        ui.add_space(GAP);
        ui.label(RichText::new(suite).color(l.soft));
    }

    fn boutons(&mut self, ui: &mut Ui) {
        let l = look(ui);
        let fort = |s: &str| Button::new(RichText::new(s).color(l.ink)).fill(l.accent).stroke(Stroke::NONE);
        let fermer = |ui: &Ui| ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        match &self.etat {
            Etat::Choisir => {
                let nom = if self.enlever { t("Désinstaller", "Uninstall") } else if self.maj { t("Mettre à jour", "Update") } else { t("Installer", "Install") };
                if ui.add_enabled(self.enlever || self.place.0 <= self.place.1, fort(nom)).clicked() {
                    self.partir(ui.ctx());
                }
                if ui.button(t("Annuler", "Cancel")).clicked() {
                    fermer(ui);
                }
            }
            Etat::Travail(_) => {
                if !self.enlever && ui.add_enabled(!self.suivi.stop.load(Relaxed), Button::new(t("Arrêter", "Stop"))).clicked() {
                    self.suivi.stop.store(true, Relaxed);
                }
            }
            Etat::Fini(f) => {
                let (reprendre, ouvrir) = (matches!(f, Fin::SansSons(_) | Fin::Ouvert | Fin::Echec(_)), !self.enlever && matches!(f, Fin::Fini | Fin::SansSons(_)));
                if ouvrir && ui.add(fort(t("Ouvrir Selah", "Open Selah"))).clicked() {
                    let _ = Command::new(self.choix.dossier.join("Selah.exe")).current_dir(&self.choix.dossier).spawn();
                    fermer(ui);
                }
                if reprendre && ui.button(t("Réessayer", "Try again")).clicked() {
                    self.partir(ui.ctx());
                    return;
                }
                if ui.button(t("Fermer", "Close")).clicked() {
                    fermer(ui);
                }
            }
        }
    }
}

fn chemin(ui: &mut Ui, c: &Choix) {
    ui.add(Label::new(RichText::new(c.dossier.display().to_string()).size(T_SMALL)).truncate());
}

impl eframe::App for Fenetre {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        if let Etat::Travail(j) = &mut self.etat {
            if j.as_ref().is_some_and(|j| j.is_finished()) {
                let f = j.take().unwrap().join().unwrap_or(Fin::Echec("panne".into()));
                self.etat = Etat::Fini(f);
                if self.fermer {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            } else if ui.input(|i| i.viewport().close_requested()) {
                // Fermer en plein travail : on s'arrête proprement d'abord.
                self.fermer = true;
                self.suivi.stop.store(true, Relaxed);
                ui.ctx().send_viewport_cmd(ViewportCommand::CancelClose);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        }
        let l = look(ui);
        CentralPanel::default().frame(Frame::new().fill(l.bg).inner_margin(28)).show(ui, |ui| {
            Panel::bottom("bas").frame(Frame::NONE).show_separator_line(false).show(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.boutons(ui));
            });
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                for i in 0..4 {
                    let (x, y) = barre(i);
                    let k = 40.0 / 42.0;
                    let b = Rect::from_min_max(pos2((x - 11.0) * k, (y - 12.0) * k + 2.0), pos2((x - 3.0) * k, 40.0 * k + 2.0)).translate(r.min.to_vec2());
                    ui.painter().rect_filled(b, 1.0, if i == 0 { l.accent } else { l.text });
                }
                ui.label(RichText::new("Selah").font(digits(38.0)));
                ui.label(RichText::new(pose::VERSION).color(l.soft));
            });
            ui.add_space(GAP * 2.0);
            match std::mem::replace(&mut self.etat, Etat::Choisir) {
                Etat::Choisir => self.choisir(ui),
                Etat::Travail(j) => {
                    self.travail(ui);
                    self.etat = Etat::Travail(j);
                }
                Etat::Fini(f) => {
                    self.fini(ui, &f);
                    self.etat = Etat::Fini(f);
                }
            }
        });
    }
}
