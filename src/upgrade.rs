//! La version 1.1 : les sons de luxe, les vraies nappes et les nouvelles boucles entrent dans
//! un projet existant. Ce que tu as choisi toi-même ne bouge pas.

use crate::luxe::{self, ALL, Luxe};
use crate::model::*;
use crate::rhythm::{self, Rhythm};
use std::path::Path;

pub const VERSION: u32 = 4;
const LIGHT: &str = " léger";

/// Fichier, nom affiché, temps. Le tempo est dans le nom du fichier.
pub const LOOPS: [(&str, &str, f64); 15] = [
    ("Ballade douce 4-4 68 bpm", "Ballade douce", 16.0),
    ("Ballade pleine 4-4 68 bpm", "Ballade pleine", 16.0),
    ("Montee aux toms 4-4 68 bpm", "Montée aux toms", 16.0),
    ("Shaker et tambourin 4-4 72 bpm", "Shaker et tambourin", 16.0),
    ("Louange douce 4-4 124 bpm", "Louange douce", 16.0),
    ("Louange pleine 4-4 124 bpm", "Louange pleine", 16.0),
    ("Trois temps doux 3-4 74 bpm", "Trois temps doux", 12.0),
    ("Trois temps plein 3-4 74 bpm", "Trois temps plein", 12.0),
    ("Trois temps tambourin 3-4 74 bpm", "Trois temps tambourin", 12.0),
    ("Six-huit doux 50 bpm", "Six-huit doux", 8.0),
    ("Six-huit plein 50 bpm", "Six-huit plein", 8.0),
    ("Louange africaine 12-8 104 bpm", "Louange africaine", 16.0),
    ("Compas direct 4-4 116 bpm", "Compas direct", 16.0),
    ("Compas love 4-4 92 bpm", "Compas love studio", 16.0),
    ("Twoubadou 4-4 100 bpm", "Twoubadou", 16.0),
];

/// Copie les boucles livrées dans la réserve. Renvoie combien ont été ajoutées.
pub fn loops(p: &mut Project, store: &Store) -> Result<usize, String> {
    let Some(dir) = luxe::loops(&store.root, p.settings.luxe.as_deref()) else { return Ok(0) };
    let mut n = 0;
    for (stem, name, beats) in LOOPS {
        let file = format!("{stem}.wav");
        if p.sounds.iter().any(|s| s.file == file) {
            continue;
        }
        let to = store.sounds().join(&file);
        if !to.exists() {
            std::fs::copy(dir.join(&file), &to).map_err(|e| format!("{file} : {e}"))?;
        }
        let bpm: f64 = stem.rsplit(' ').nth(1).and_then(|b| b.parse().ok()).unwrap_or(80.0);
        let id = p.new_id();
        p.sounds.push(Sound { id, name: name.into(), file, kind: Kind::Boucle, beats, length: beats * 60.0 / bpm, ..Default::default() });
        n += 1;
    }
    Ok(n)
}

/// Fait passer le projet aux nouveaux sons, une seule fois. Faux s'il n'y a rien à faire ou
/// si les dossiers livrés avec Selah sont introuvables.
pub fn run(p: &mut Project, store: &Store) -> Result<bool, String> {
    if p.version >= VERSION {
        return Ok(false);
    }
    let (root, last) = (store.root.as_path(), p.settings.luxe.clone());
    let have = |l: &Luxe| luxe::bank(l.file, root, last.as_deref()).is_some();
    // Déjà en 1.1 : on ajoute seulement ce qui manque, à la fin.
    if p.rack.iter().any(|s| s.luxe().is_some()) {
        if !ALL[luxe::OLD..].iter().any(have) {
            return Ok(false);
        }
        store.keep("projet-avant-1.2.json").map_err(|e| e.to_string())?;
        let mut q = p.clone();
        for l in ALL[luxe::OLD..].iter().filter(|l| have(l)) {
            if slot(&q, l.name).is_none() {
                let x = simple(&mut q, l);
                q.patches.push(x);
            }
        }
        stage(&mut q);
        q.version = VERSION;
        q.repair();
        *p = q;
        return Ok(true);
    }
    if luxe::home(root, last.as_deref()).is_none() || luxe::loops(root, last.as_deref()).is_none() {
        return Ok(false);
    }
    store.keep("projet-avant-1.1.json").map_err(|e| e.to_string())?;
    let mut q = p.clone();
    loops(&mut q, store)?;
    sounds(&mut q, have);
    songs(&mut q);
    stage(&mut q);
    q.version = VERSION;
    q.repair();
    *p = q;
    Ok(true)
}

fn slot(p: &Project, name: &str) -> Option<u32> {
    let l = ALL.iter().find(|l| l.name == name)?;
    p.rack.iter().find(|s| s.path == l.path() && s.class_id.as_deref() == Some(&l.class())).map(|s| s.id)
}

/// L'instrument et le son simple qui le joue, repris s'ils existent déjà.
fn simple(p: &mut Project, l: &Luxe) -> Patch {
    let id = slot(p, l.name).unwrap_or_else(|| {
        let id = p.new_id();
        p.rack.push(Slot { id, name: l.name.into(), path: l.path(), class_id: Some(l.class()), role: Role::Instrument, insert: Insert::Instruments });
        id
    });
    match alone(p, id) {
        Some(i) => p.patches.remove(i),
        None => Patch { id: p.new_id(), name: l.name.into(), layers: vec![Layer { slot: id, ..Default::default() }], program: None },
    }
}

/// Les mélanges, les rythmes de tambour et leur page de louanges.
fn stage(p: &mut Project) {
    let mixes = [
        ("Piano et louange", "Piano Headroom", "Nappe louange", -9.0),
        ("Piano et cordes d'église", "Piano Headroom doux", "Cordes d'église", -9.0),
        ("Piano FM et nappe", "Piano FM chorus", "Nappe analogique", -9.0),
        ("Marimba et kalimba", "Marimba", "Kalimba", -6.0),
    ];
    for (name, a, b, gain_db) in mixes {
        let (Some(a), Some(b)) = (slot(p, a), slot(p, b)) else { continue };
        if !p.patches.iter().any(|x| x.name == name) {
            let layers = vec![Layer { slot: a, ..Default::default() }, Layer { slot: b, gain_db, ..Default::default() }];
            let id = p.new_id();
            p.patches.push(Patch { id, name: name.into(), layers, program: None });
        }
    }
    if ALL.iter().filter(|l| l.file == "tambours").all(|l| slot(p, l.name).is_none()) {
        return;
    }
    let ids: Vec<(u32, &str, Rhythm)> = rhythm::models().into_iter().map(|(name, r)| (rhythm(p, name, r.clone()), name, r)).collect();
    let patch = |n: &str| p.patches.iter().find(|x| x.name == n).map(|x| x.id);
    let voices = ["Piano de scène", "Orgue", "Marimba", "Balafon", "Fanfare", "Guitare électrique", "Basse aux doigts", "Talking drum"].map(patch);
    let mut presets: Vec<_> = ids
        .iter()
        .filter(|(_, name, _)| *name != "Cloche et shekere")
        .map(|(id, name, r)| {
            let mut q = Preset { name: (*name).into(), bpm: r.bpm, ..Default::default() };
            q.tracks[0] = Track { sound: Some(*id), gain_db: -4.0, on: true };
            q.voices.iter_mut().zip(voices).for_each(|(a, b)| *a = b);
            Some(q)
        })
        .collect();
    presets.resize(PRESETS, None);
    p.banks.push(Bank { name: "Talking drum".into(), presets });
}

/// Remet les rythmes de Selah qui manquent. Rien si la banque de tambours est absente.
pub fn rhythms(p: &mut Project, store: &Store) -> usize {
    if luxe::bank("tambours", &store.root, p.settings.luxe.as_deref()).is_none() {
        return 0;
    }
    let before = p.sounds.len();
    for (name, r) in rhythm::models() {
        rhythm(p, name, r);
    }
    p.sounds.len() - before
}

/// Ajoute un rythme écrit, sauf s'il y est déjà.
pub fn rhythm(p: &mut Project, name: &str, r: Rhythm) -> u32 {
    if let Some(s) = p.sounds.iter().find(|s| s.name == name && s.rhythm.is_some()) {
        return s.id;
    }
    let id = p.new_id();
    p.sounds.push(Sound { id, name: name.into(), beats: r.beats(), length: r.beats() * 60.0 / r.bpm, rhythm: Some(r), ..Default::default() });
    id
}

/// Le son simple qui ne joue que cet instrument.
fn alone(p: &Project, slot: u32) -> Option<usize> {
    p.patches.iter().position(|x| matches!(x.layers[..], [Layer { slot: s, .. }] if s == slot))
}

fn sounds(p: &mut Project, have: impl Fn(&Luxe) -> bool) {
    // Les touches encore réglées comme au premier jour, avant que les noms changent.
    let first = [
        ("Grand piano", "Grand piano"),
        ("Piano électrique", "Rhodes"),
        ("Orgue", "Orgue"),
        ("Fanfare", "Fanfare"),
        ("Cordes", "Cordes"),
        ("Chœur", "Chœur ambiant"),
        ("Piano et cordes", "Piano et nappe"),
        ("Rhodes lofi", "Rhodes lofi"),
    ];
    let ours = |p: &Project, id: u32| {
        p.patch(id).is_some_and(|x| x.layers.iter().all(|l| p.rack.iter().any(|s| s.id == l.slot && s.built_in().is_some())))
    };
    let swap: Vec<Option<&str>> = (0..p.voices.len())
        .map(|i| {
            let (old, new) = first.get(i)?;
            let id = p.voices[i]?;
            (ours(p, id) && p.patch(id)?.name == *old).then_some(*new)
        })
        .collect();

    adopt(p);

    let taken = ["Piano et nappe", "Piano et cordes"];
    let clash = |n: &str| taken.contains(&n) || ALL.iter().any(|l| l.name == n);
    let light: Vec<u32> = p.patches.iter().filter(|x| clash(&x.name) && ours(p, x.id)).map(|x| x.id).collect();
    p.patches.iter_mut().filter(|x| light.contains(&x.id)).for_each(|x| x.name += LIGHT);
    p.rack.iter_mut().filter(|s| s.built_in().is_some() && clash(&s.name)).for_each(|s| s.name += LIGHT);

    // Les nouveaux passent en tête de liste.
    let mut head = vec![];
    for l in ALL.iter().filter(|l| have(l)) {
        let x = simple(p, l);
        head.push(x);
    }
    let mixes = [
        ("Piano et nappe", "Piano doux", "Nappe chaude", -9.0),
        ("Piano et cordes", "Grand piano", "Cordes lentes", -8.0),
        ("Rhodes et nappe", "Rhodes de scène", "Nappe claire", -9.0),
        ("Piano et chœur", "Piano feutré", "Chœur ambiant", -9.0),
    ];
    for (name, a, b, gain_db) in mixes {
        let layers = [(a, 0.0), (b, gain_db)].into_iter();
        let layers = layers.filter_map(|(n, gain_db)| Some(Layer { slot: slot(p, n)?, gain_db, ..Default::default() })).collect();
        head.push(Patch { id: p.new_id(), name: name.into(), layers, program: None });
    }
    head.append(&mut p.patches);
    p.patches = head;

    for (i, name) in swap.into_iter().enumerate() {
        if let Some(name) = name {
            p.voices[i] = p.patches.iter().find(|x| x.name == name).map(|x| x.id).or(p.voices[i]);
        }
    }
    for q in p.banks.iter_mut().flat_map(|b| b.presets.iter_mut().flatten()) {
        q.pad.timbre = match q.pad.timbre {
            0 => 3,
            1 => 4,
            t => t,
        };
    }
}

/// Les banques déjà ajoutées à la main deviennent les nôtres : le même fichier ne se charge
/// pas deux fois. Elles gagnent leur volume réglé ; les mélanges gardent leur équilibre.
fn adopt(p: &mut Project) {
    let mut done = vec![];
    for i in 0..p.rack.len() {
        let s = &p.rack[i];
        let file = Path::new(&s.path);
        let Some(l) = s.class_id.as_deref().and_then(|c| luxe::find(file, c)).filter(|l| s.path != l.path()) else { continue };
        let id = s.id;
        // Ajoutée deux fois : une seule reste.
        if slot(p, l.name).is_some() {
            continue;
        }
        (p.rack[i].path, p.rack[i].name) = (l.path(), l.name.into());
        if let Some(n) = alone(p, id) {
            p.patches[n].name = l.name.into();
        }
        done.push((id, l.gain_db));
    }
    for x in &mut p.patches {
        let Some(gain) = x.layers.iter().find_map(|l| done.iter().find(|d| d.0 == l.slot)).map(|d| d.1) else { continue };
        if x.layers.len() < 2 {
            continue;
        }
        for l in x.layers.iter_mut().filter(|l| !done.iter().any(|d| d.0 == l.slot)) {
            l.gain_db += gain;
        }
        // Ce nom revient au son simple.
        if ALL.iter().any(|l| l.name == x.name)
            && let Some(other) = x.layers.iter().find_map(|l| p.rack.iter().find(|s| s.id == l.slot && s.name != x.name))
        {
            x.name = format!("{} et {}", x.name, other.name.to_lowercase());
        }
    }
}

/// Une page de louanges prêtes, après les tiennes.
fn songs(p: &mut Project) {
    let sound = |f: &str| p.sounds.iter().find(|s| s.file.starts_with(f)).map(|s| s.id);
    let patch = |n: &str| p.patches.iter().find(|x| x.name == n).map(|x| x.id);
    let shots = ["Montée", "Cymbale.", "Cymbale à l'envers", "Impact", "Carillon"].map(sound);
    let song = |name: &str, note: &str, bpm: f64, meter: usize, key: u8, tracks: &[(&str, f32, bool)], pad: Option<(u8, f32)>, voices: &[&str]| {
        let mut q = Preset { name: name.into(), note: note.into(), bpm, meter: Meter::ALL[meter].0, key, ..Default::default() };
        for (t, (s, gain_db, on)) in q.tracks.iter_mut().zip(tracks) {
            *t = Track { sound: sound(s), gain_db: *gain_db, on: *on };
        }
        q.shots.iter_mut().zip(shots).for_each(|(a, b)| *a = b);
        if let Some((timbre, gain_db)) = pad {
            q.pad = Pad { on: true, timbre, gain_db };
        }
        q.voices.iter_mut().zip(voices).for_each(|(a, b)| *a = patch(b));
        q
    };
    let slow = ["Piano doux", "Rhodes de scène", "Piano et nappe", "Violoncelles", "Cordes lentes", "Chœur ambiant", "Nappe céleste", "Glockenspiel"];
    let bright = ["Piano de scène", "Rhodes chorus", "Orgue", "Fanfare", "Trompette", "Grand synthé", "Pluck clair", "Cloches"];
    let compas = ["Grand électrique 80", "Lead compas", "Synthé cuivré", "Fanfare", "Sax ténor", "Rhodes phaser", "Orgue", "Grand piano"];
    let low = |f, g| (f, g, false);
    let on = |f, g| (f, g, true);
    let list = vec![
        song("Adoration 4/4", "Pleine et toms : à ouvrir au refrain", 68.0, 0, 2, &[on("Ballade douce", -4.0), low("Ballade pleine", -4.0), low("Montee aux toms", -6.0)], Some((3, -9.0)), &slow),
        song("Adoration 3/4", "Trois temps plein : à ouvrir au refrain", 74.0, 1, 7, &[on("Trois temps doux", -4.0), low("Trois temps plein", -4.0), low("Trois temps tambourin", -10.0)], Some((4, -10.0)), &slow),
        song("Adoration 6/8", "", 50.0, 3, 4, &[on("Six-huit doux", -4.0), low("Six-huit plein", -4.0)], Some((6, -11.0)), &slow),
        song("Intimité", "Shaker et nappe, sans batterie", 72.0, 0, 9, &[on("Shaker et tambourin", -10.0)], Some((5, -7.0)), &slow),
        song("Louange 4/4", "", 124.0, 0, 9, &[low("Louange douce", -4.0), on("Louange pleine", -4.0)], None, &bright),
        song("Louange africaine", "", 104.0, 4, 5, &[on("Louange africaine", -4.0)], None, &bright),
        song("Compas direct", "Basse et guitare : à ouvrir si tu joues sans musiciens", 116.0, 0, 0, &[on("Compas direct", -3.0), low("Basse compas", -4.0), low("Guitare compas", -9.0)], None, &compas),
        song("Compas love", "", 92.0, 0, 5, &[on("Compas love 4-4", -3.0), low("Basse compas", -4.0)], Some((3, -15.0)), &compas),
        song("Twoubadou", "", 100.0, 0, 7, &[on("Twoubadou", -3.0), low("Basse compas", -4.0)], None, &compas),
    ];
    let mut presets: Vec<_> = list.into_iter().map(Some).collect();
    presets.resize(PRESETS, None);
    p.banks.push(Bank { name: "Louanges".into(), presets });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un projet déjà utilisé, avec un piano ajouté à la main, choisi et mélangé.
    /// SELAH_LIVRAISON=dossier
    #[test]
    #[ignore]
    fn le_projet_garde_ses_choix() {
        let dir = std::env::temp_dir().join(format!("selah-maj-{}", std::process::id()));
        let store = Store::at(dir.clone()).unwrap();
        let mut p = crate::demo::project(&store).unwrap();
        let mut add = |name: &str, class: &str, more: Option<Layer>| {
            let slot = p.new_id();
            p.rack.push(Slot { id: slot, name: name.into(), path: "D:/ici/pianos.sf2".into(), class_id: Some(class.into()), ..Default::default() });
            let id = p.new_id();
            let layers = [Layer { slot, ..Default::default() }].into_iter().chain(more).collect();
            p.patches.push(Patch { id, name: name.into(), layers, program: None });
            (slot, id)
        };
        let (_, soft) = add("Piano doux", "0:1", None);
        let (grand, mix) = add("Grand piano", "0:0", Some(Layer { slot: 13, gain_db: -6.0, ..Default::default() }));
        p.voices[0] = Some(soft);
        let page = p.banks[0].clone();
        store.save(&p).unwrap();
        let before = std::fs::read(dir.join("projet.json")).unwrap();

        assert!(run(&mut p, &store).unwrap());
        assert_eq!(std::fs::read(dir.join("projet-avant-1.1.json")).unwrap(), before);
        assert_eq!(p.voices[0], Some(soft), "le choix de la touche 1");
        let names: Vec<_> = p.voices.iter().map(|v| p.patch(v.unwrap()).unwrap().name.as_str()).collect();
        assert_eq!(names, ["Piano doux", "Rhodes", "Orgue", "Fanfare", "Cordes", "Chœur ambiant", "Piano et nappe", "Rhodes lofi"]);
        let m = p.patch(mix).unwrap();
        assert_eq!((m.name.as_str(), m.layers[0].slot, m.layers[1].gain_db), ("Grand piano et cloches", grand, 0.5));
        assert_eq!(slot(&p, "Grand piano"), Some(grand));
        assert_eq!(p.rack.iter().filter(|s| s.luxe().is_some()).count(), ALL.len());
        let mut names: Vec<_> = p.patches.iter().map(|x| &x.name).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n, "deux sons du même nom");
        assert!(p.patches.iter().all(|x| !x.layers.is_empty()));
        // Sa page est la même, aux nappes près.
        let mut mine = p.banks[0].clone();
        for (a, b) in mine.presets.iter_mut().flatten().zip(page.presets.iter().flatten()) {
            assert!(a.pad.timbre >= 3 || a.pad.timbre == 2);
            a.pad.timbre = b.pad.timbre;
        }
        assert!(mine == page);
        let filled: Vec<_> = p.banks[1].presets.iter().flatten().map(|q| q.tracks.iter().flat_map(|t| t.sound).count()).collect();
        assert_eq!(filled, [3, 3, 2, 1, 2, 1, 3, 2, 2]);
        for q in p.banks[1].presets.iter().flatten() {
            assert!(q.tracks.iter().any(|t| t.on && t.sound.is_some()) && q.voices.iter().all(|v| v.is_some()), "{}", q.name);
        }
        for s in p.sounds.iter().filter(|s| LOOPS.iter().any(|l| s.file.starts_with(l.0))) {
            let len = hound::WavReader::open(store.sounds().join(&s.file)).unwrap().duration() as f64 / SRF;
            assert!((len - s.length).abs() < 1e-4, "{} : {len} / {}", s.file, s.length);
        }
        assert!(!run(&mut p, &store).unwrap());
        store.save(&p).unwrap();
        let back = store.load().0.unwrap();
        let (a, b) = (serde_json::to_string_pretty(&back).unwrap(), serde_json::to_string_pretty(&p).unwrap());
        for (a, b) in a.lines().zip(b.lines()).filter(|(a, b)| a != b) {
            println!("relu {a} / écrit {b}");
        }
        assert!(a == b);
        assert_eq!(loops(&mut p, &store).unwrap(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
