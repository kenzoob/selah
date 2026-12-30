//! Le travail : copier, télécharger, faire les raccourcis, et tout défaire.

use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellLink};
use windows::core::{GUID, HSTRING, Interface};
use windows_registry::CURRENT_USER;

pub const VERSION: &str = env!("SELAH_VERSION");
const LISTE: &str = "fichiers-installes.txt";
const MORCEAU: &str = "sons.part";
const SORTIE: &str = "Desinstaller.exe";
const SORTIE_TEMP: &str = "selah-desinstaller.exe";
const SANS_FENETRE: u32 = 0x0800_0000;
/// Sans rien recevoir pendant tout ce temps, on rend la main.
const PATIENCE: Duration = Duration::from_secs(120);

static ANGLAIS: OnceLock<bool> = OnceLock::new();
pub fn langue(anglais: Option<bool>) {
    let _ = ANGLAIS.set(anglais.unwrap_or_else(|| unsafe { GetUserDefaultUILanguage() } & 0x3FF != 0x0C));
}
pub fn t(fr: &'static str, en: &'static str) -> &'static str {
    if *ANGLAIS.get_or_init(|| false) { en } else { fr }
}
pub fn mo(o: u64) -> String {
    let m = o as f64 / 1e6;
    if m < 1000.0 { format!("{m:.0} {}", t("Mo", "MB")) } else { format!("{:.1} {}", m / 1000.0, t("Go", "GB")).replace('.', t(",", ".")) }
}

#[derive(Clone, Debug)]
pub struct Choix {
    pub dossier: PathBuf,
    pub sons: bool,
    pub bureau: bool,
    pub menu: bool,
}

#[derive(Debug, PartialEq)]
pub enum Fin {
    Fini,
    /// Selah est là, mais pas les grands sons.
    SansSons(String),
    Ouvert,
    Echec(String),
}

#[derive(Clone, Default)]
pub struct Etape {
    pub texte: &'static str,
    pub fait: u64,
    pub total: u64,
}
#[derive(Clone, Default)]
pub struct Suivi {
    pub etape: Arc<Mutex<Etape>>,
    pub stop: Arc<AtomicBool>,
}
impl Suivi {
    fn debut(&self, texte: &'static str, total: u64) {
        *self.etape.lock().unwrap() = Etape { texte, fait: 0, total };
    }
    fn fait(&self, n: u64) {
        self.etape.lock().unwrap().fait = n;
    }
    fn arret(&self) -> Result<(), String> {
        if self.stop.load(Relaxed) { Err(t("Arrêté.", "Stopped.").into()) } else { Ok(()) }
    }
}

/// Où écrire. `SELAH_ESSAI` met tout dans un dossier à part, pour essayer sans rien toucher du PC.
struct Lieux {
    bureau: PathBuf,
    menu: PathBuf,
    programmes: PathBuf,
    cle: String,
}
fn lieux() -> Lieux {
    const CLE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\";
    if let Some(e) = std::env::var_os("SELAH_ESSAI").map(PathBuf::from) {
        return Lieux { bureau: e.join("Bureau"), menu: e.join("Menu"), programmes: e.join("Programs"), cle: format!("{CLE}Selah-essai-{}", e.file_name().unwrap_or_default().display()) };
    }
    Lieux { bureau: connu(&FOLDERID_Desktop), menu: connu(&FOLDERID_Programs), programmes: connu(&FOLDERID_LocalAppData).join("Programs"), cle: format!("{CLE}Selah") }
}
fn connu(id: &GUID) -> PathBuf {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).expect("dossier Windows introuvable");
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s.into()
    }
}

/// Un paquet de grands sons : trop lourd pour ce fichier, il vient de GitHub ou d'un zip posé à côté.
pub struct Sons {
    url: &'static str,
    taille: u64,
    empreinte: &'static str,
    /// Ce qui est déjà téléchargé, pour reprendre après une coupure.
    part: String,
    fichiers: Vec<(&'static str, u64)>,
}
/// Un paquet par version : une mise à jour ne prend que les sons qui manquent.
pub fn sons() -> Vec<Sons> {
    let mut paquets: Vec<Sons> = vec![];
    let mut l = include_str!("../sons.txt").lines();
    while let Some(ligne) = l.next() {
        if ligne.starts_with("https:") {
            let (taille, empreinte) = l.next().unwrap().split_once(' ').unwrap();
            let part = if paquets.is_empty() { MORCEAU.into() } else { format!("sons-{}.part", paquets.len() + 1) };
            paquets.push(Sons { url: ligne, taille: taille.parse().unwrap(), empreinte, part, fichiers: vec![] });
        } else if let Some((n, f)) = ligne.split_once(' ') {
            paquets.last_mut().unwrap().fichiers.push((f, n.parse().unwrap()));
        }
    }
    paquets
}
/// Les paquets qui manquent dans ce dossier.
pub fn manquants(dossier: &Path) -> Vec<Sons> {
    sons().into_iter().filter(|s| !s.presents(dossier)).collect()
}
pub fn a_prendre(dossier: &Path) -> u64 {
    manquants(dossier).iter().map(|s| s.reste_a_prendre(dossier)).sum()
}
impl Sons {
    fn presents(&self, dossier: &Path) -> bool {
        self.fichiers.iter().filter(|(f, _)| f.ends_with(".sf2")).all(|(f, n)| fs::metadata(dossier.join(f)).is_ok_and(|m| m.len() == *n))
    }
    fn ouverts(&self) -> u64 {
        self.fichiers.iter().map(|f| f.1).sum()
    }
    /// Le zip complet, posé à côté de l'installateur : rien à télécharger.
    fn a_cote(&self) -> Option<PathBuf> {
        let p = std::env::current_exe().ok()?.with_file_name(self.url.rsplit('/').next()?);
        fs::metadata(&p).is_ok_and(|m| m.len() == self.taille).then_some(p)
    }
    fn commence(&self, dossier: &Path) -> u64 {
        fs::metadata(dossier.join(&self.part)).map_or(0, |m| m.len()).min(self.taille)
    }
    fn reste_a_prendre(&self, dossier: &Path) -> u64 {
        if self.a_cote().is_some() { 0 } else { self.taille - self.commence(dossier) }
    }
}

/// Le dossier d'une installation déjà faite par ce programme.
pub fn deja() -> Option<PathBuf> {
    let d: PathBuf = CURRENT_USER.open(lieux().cle).ok()?.get_string("InstallLocation").ok()?.into();
    d.join("Selah.exe").exists().then_some(d)
}
pub fn par_defaut() -> Choix {
    let l = lieux();
    let dossier = deja().unwrap_or_else(|| l.programmes.join("Selah"));
    let neuf = !dossier.join("Selah.exe").exists();
    Choix { sons: true, bureau: neuf || l.bureau.join("Selah.lnk").exists(), menu: neuf || l.menu.join("Selah.lnk").exists(), dossier }
}
/// Jamais en vrac dans un dossier qui sert à autre chose.
pub fn dans(d: PathBuf) -> PathBuf {
    let d = std::path::absolute(&d).unwrap_or(d);
    if d.file_name().is_some_and(|n| n.eq_ignore_ascii_case("selah")) { d } else { d.join("Selah") }
}

type Zip = zip::ZipArchive<File>;
/// Selah et ses loops sont collés à la fin de cet exécutable.
fn contenu() -> Result<Zip, String> {
    let f = std::env::current_exe().and_then(File::open).map_err(|e| e.to_string())?;
    Zip::new(f).map_err(|_| t("Ce fichier est incomplet. Télécharge-le à nouveau.", "This file is incomplete. Download it again.").into())
}
/// Rien à dire si le contenu est entier.
pub fn defaut() -> Option<String> {
    contenu().err()
}
/// La copie laissée dans le dossier de Selah ne sert qu'à désinstaller.
pub fn est_la_sortie() -> bool {
    std::env::current_exe().is_ok_and(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(SORTIE) || n.eq_ignore_ascii_case(SORTIE_TEMP)))
}
fn poids(z: &mut Zip) -> u64 {
    (0..z.len()).filter_map(|i| z.by_index_raw(i).ok().map(|f| f.size())).sum()
}

/// (place qu'il faut, place libre)
pub fn place(c: &Choix) -> (u64, u64) {
    let mut besoin = contenu().map_or(0, |mut z| poids(&mut z)) + 20_000_000;
    if c.sons {
        let m = manquants(&c.dossier);
        // Chaque zip est effacé avant de passer au suivant.
        besoin += m.iter().map(Sons::ouverts).sum::<u64>() + m.iter().map(|s| s.reste_a_prendre(&c.dossier)).max().unwrap_or(0);
    }
    let mut libre = u64::MAX;
    if let Some(d) = c.dossier.ancestors().find(|d| d.is_dir()) {
        let _ = unsafe { GetDiskFreeSpaceExW(&HSTRING::from(d.as_os_str()), Some(&mut libre), None, None) };
    }
    (besoin, libre)
}

fn occupe(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(32 | 33))
}
/// Selah tourne-t-il depuis ce dossier ?
fn ouvert(dossier: &Path) -> bool {
    File::options().write(true).open(dossier.join("Selah.exe")).is_err_and(|e| occupe(&e))
}
fn dire(e: io::Error) -> String {
    match e.raw_os_error() {
        Some(5) => t("Windows refuse d'écrire dans ce dossier. Choisis-en un autre.", "Windows won't let me write to this folder. Pick another one.").into(),
        Some(112 | 39) => t("Le disque est plein.", "The disk is full.").into(),
        _ => e.to_string(),
    }
}

fn liste(dossier: &Path) -> BTreeSet<String> {
    fs::read_to_string(dossier.join(LISTE)).unwrap_or_default().lines().map(str::to_owned).collect()
}
/// On note chaque fichier avant de l'écrire : seuls ceux-là partiront à la désinstallation.
fn noter(dossier: &Path, noms: impl IntoIterator<Item = String>) -> io::Result<()> {
    let mut l = liste(dossier);
    l.extend(noms);
    fs::write(dossier.join(LISTE), l.into_iter().collect::<Vec<_>>().join("\n"))
}

fn sortir(mut z: Zip, dossier: &Path, s: &Suivi) -> Result<(), String> {
    let noms: Vec<String> = z.file_names().filter_map(|n| Some(n.ok()?.into_owned())).filter(|n| !n.ends_with('/')).collect();
    noter(dossier, noms).map_err(dire)?;
    let (mut fait, mut buf) = (0, vec![0; 1 << 18]);
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let but = dossier.join(f.enclosed_name().ok_or("nom de fichier refusé")?);
        let tmp = but.with_extension("nouveau");
        fs::create_dir_all(but.parent().unwrap()).map_err(dire)?;
        let r = (|| {
            let mut o = File::create(&tmp).map_err(dire)?;
            loop {
                s.arret()?;
                let n = f.read(&mut buf).map_err(dire)?;
                if n == 0 {
                    break;
                }
                o.write_all(&buf[..n]).map_err(dire)?;
                fait += n as u64;
                s.fait(fait);
            }
            drop(o);
            fs::rename(&tmp, &but).map_err(dire)
        })();
        if r.is_err() {
            let _ = fs::remove_file(&tmp);
            return r;
        }
    }
    Ok(())
}

pub fn installer(c: &Choix, s: &Suivi) -> Fin {
    let d = &c.dossier;
    if ouvert(d) {
        return Fin::Ouvert;
    }
    let (besoin, libre) = place(c);
    if besoin > libre {
        return Fin::Echec(format!("{} {} / {}.", t("Pas assez de place sur le disque :", "Not enough room on the disk:"), mo(libre), mo(besoin)));
    }
    if let Err(e) = selah(c, s) {
        return Fin::Echec(e);
    }
    // Déjà là, même posés à la main : ce sont les nôtres, ils partiront avec le reste.
    for g in sons().iter().filter(|g| g.presents(d)) {
        let _ = noter(d, g.fichiers.iter().map(|f| f.0.to_owned()));
    }
    let r = if c.sons { manquants(d).iter().try_for_each(|g| grands_sons(g, d, s)) } else { Ok(()) };
    let _ = inscrire(d);
    match r {
        Ok(()) => Fin::Fini,
        Err(e) => Fin::SansSons(e),
    }
}

fn selah(c: &Choix, s: &Suivi) -> Result<(), String> {
    let d = &c.dossier;
    let mut z = contenu()?;
    let debut = z.offset();
    s.debut(t("Copie de Selah", "Copying Selah"), poids(&mut z));
    fs::create_dir_all(d).map_err(dire)?;
    noter(d, ["selah.ico", SORTIE].map(str::to_owned).into_iter().chain(sons().into_iter().map(|g| g.part))).map_err(dire)?;
    sortir(z, d, s)?;
    fs::write(d.join("selah.ico"), include_bytes!("../selah.ico")).map_err(dire)?;
    // Pour désinstaller, ce même programme, sans ce qu'il transportait.
    let moi = File::open(std::env::current_exe().map_err(dire)?).map_err(dire)?;
    let mut o = File::create(d.join(SORTIE)).map_err(dire)?;
    io::copy(&mut moi.take(debut), &mut o).map_err(dire)?;
    drop(o);
    let l = lieux();
    for (oui, ou) in [(c.bureau, l.bureau), (c.menu, l.menu)] {
        let p = ou.join("Selah.lnk");
        if oui {
            raccourci(&p, d).map_err(|e| e.message())?;
        } else if p.exists() {
            fs::remove_file(p).map_err(dire)?;
        }
    }
    inscrire(d).map_err(|e| e.message())
}

fn raccourci(p: &Path, d: &Path) -> windows::core::Result<()> {
    let _ = fs::create_dir_all(p.parent().unwrap());
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(d.join("Selah.exe").as_os_str()))?;
        l.SetWorkingDirectory(&HSTRING::from(d.as_os_str()))?;
        l.SetIconLocation(&HSTRING::from(d.join("selah.ico").as_os_str()), 0)?;
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(p.as_os_str()), true)
    }
}

/// La ligne « Selah » dans les Applications installées de Windows.
fn inscrire(d: &Path) -> windows_registry::Result<()> {
    let k = CURRENT_USER.create(lieux().cle)?;
    let sortie = format!("\"{}\" --desinstaller", d.join(SORTIE).display());
    let poids: u64 = liste(d).iter().filter_map(|f| fs::metadata(d.join(f)).ok()).map(|m| m.len()).sum();
    for (n, v) in [
        ("DisplayName", "Selah".to_owned()),
        ("DisplayVersion", VERSION.to_owned()),
        ("Publisher", "kenzoob".to_owned()),
        ("DisplayIcon", d.join("selah.ico").display().to_string()),
        ("InstallLocation", d.display().to_string()),
        ("QuietUninstallString", format!("{sortie} --silencieux")),
        ("UninstallString", sortie),
        ("URLInfoAbout", "https://github.com/kenzoob/selah".to_owned()),
    ] {
        k.set_string(n, &v)?;
    }
    k.set_u32("EstimatedSize", (poids / 1024) as u32)?;
    k.set_u32("NoModify", 1)?;
    k.set_u32("NoRepair", 1)
}

fn grands_sons(g: &Sons, d: &Path, s: &Suivi) -> Result<(), String> {
    let part = d.join(&g.part);
    let a_cote = g.a_cote();
    let abimes = if a_cote.is_some() {
        t("Le zip des sons posé à côté est abîmé. Enlève-le, je les téléchargerai.", "The sounds zip next to this file is damaged. Remove it and I'll download them.")
    } else {
        t("Les sons reçus sont abîmés.", "The sounds arrived damaged.")
    };
    let zip = match a_cote {
        Some(p) => p,
        None => {
            telecharger(g, d, s)?;
            part.clone()
        }
    };
    s.debut(t("Vérification des sons", "Checking the sounds"), g.taille);
    let (mut f, mut h, mut buf, mut fait) = (File::open(&zip).map_err(dire)?, Sha256::new(), vec![0; 1 << 20], 0);
    loop {
        s.arret()?;
        let n = f.read(&mut buf).map_err(dire)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        fait += n as u64;
        s.fait(fait);
    }
    if format!("{:x}", h.finalize()) != g.empreinte {
        let _ = fs::remove_file(&part);
        return Err(abimes.into());
    }
    s.debut(t("Mise en place des sons", "Setting up the sounds"), g.ouverts());
    f.rewind().map_err(dire)?;
    sortir(Zip::new(f).map_err(|e| e.to_string())?, d, s)?;
    let _ = fs::remove_file(&part);
    Ok(())
}

pub fn telechargement() -> &'static str {
    t("Téléchargement des sons", "Downloading the sounds")
}

/// Avec le `curl` de Windows. Une coupure ne fait rien perdre : on repart de ce qui est déjà là.
fn telecharger(g: &Sons, d: &Path, s: &Suivi) -> Result<(), String> {
    let part = d.join(&g.part);
    let ici = || fs::metadata(&part).map_or(0, |m| m.len());
    if ici() > g.taille {
        let _ = fs::remove_file(&part);
    }
    s.debut(telechargement(), g.taille);
    let curl = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32\\curl.exe");
    let url = std::env::var("SELAH_SONS_URL").map_or(g.url.into(), |u| format!("{u}/{}", g.url.rsplit('/').next().unwrap()));
    let mut dernier = Instant::now();
    while ici() < g.taille {
        let avant = ici();
        let mut p = Command::new(&curl)
            .args(["-sSLf", "--connect-timeout", "20", "--speed-limit", "200", "--speed-time", "40", "-C", "-", "-o", &g.part, &url])
            .current_dir(d)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(SANS_FENETRE)
            .spawn()
            .map_err(dire)?;
        while p.try_wait().map_err(dire)?.is_none() {
            s.fait(ici());
            if s.arret().is_err() {
                let _ = p.kill();
                let _ = p.wait();
                return s.arret();
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        if ici() > avant {
            dernier = Instant::now();
        } else if dernier.elapsed() > PATIENCE {
            return Err(t("La connexion ne passe pas.", "The connection isn't working.").into());
        }
        if ici() < g.taille {
            for _ in 0..20 {
                s.arret()?;
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    Ok(())
}

/// Un programme ne peut pas s'effacer lui-même : une copie dans les fichiers temporaires s'en charge.
pub fn relais(args: &[String]) -> bool {
    let (Ok(moi), Some(d)) = (std::env::current_exe(), deja()) else { return false };
    if moi.parent().and_then(|p| p.canonicalize().ok()) != d.canonicalize().ok() {
        return false;
    }
    let copie = std::env::temp_dir().join(SORTIE_TEMP);
    fs::copy(&moi, &copie).is_ok() && Command::new(copie).args(args).current_dir(std::env::temp_dir()).spawn().is_ok()
}

/// N'enlève que ce qui a été installé. Les fichiers ajoutés à la main et `Documents\Selah` restent.
pub fn desinstaller() -> Fin {
    let Some(d) = deja() else { return Fin::Echec(t("Selah n'est pas installé.", "Selah isn't installed.").into()) };
    if ouvert(&d) {
        return Fin::Ouvert;
    }
    let mut dossiers = BTreeSet::from([d.clone()]);
    for f in liste(&d) {
        let r = Path::new(&f);
        if r.as_os_str().is_empty() || !r.components().all(|c| matches!(c, Component::Normal(_))) {
            continue;
        }
        let p = d.join(r);
        dossiers.extend(p.parent().map(Path::to_path_buf));
        for essai in 0.. {
            match fs::remove_file(&p) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => {
                    if essai == 25 {
                        return Fin::Echec(format!("{} : {}", p.display(), dire(e)));
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                _ => break,
            }
        }
    }
    let _ = fs::remove_file(d.join(LISTE));
    for d in dossiers.iter().rev() {
        let _ = fs::remove_dir(d); // seulement s'il est vide
    }
    let l = lieux();
    for p in [l.bureau, l.menu] {
        let _ = fs::remove_file(p.join("Selah.lnk"));
    }
    let _ = CURRENT_USER.remove_tree(l.cle);
    Fin::Fini
}
