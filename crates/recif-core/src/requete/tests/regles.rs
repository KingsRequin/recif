//! Les requêtes, lancées sur des éléments tirés au hasard, rendent ce que Récif montrerait lui-même.

use essais_par_regles::prelude::*;

use super::*;
use crate::texte::{Motif, replie};

/// Les noms de Windows et des programmes, leurs voisins, et des dossiers ordinaires.
const DOSSIERS: &[&str] = &[
    "Windows",
    "WINDOWS.old",
    "Program Files",
    "Program Files (x86)",
    "ProgramData",
    "AppData",
    "node_modules",
    "target",
    "target2",
    ".git",
    ".gitignore",
    "$Recycle.Bin",
    "System Volume Information",
    "a",
    "é",
    "e",
    "a b",
    "x!",
];
const NOMS: &[&str] = &[
    "a",
    "ab",
    "É.png",
    "a.PNG",
    "b a.pdf",
    "ba.mp3",
    "target",
    ".git",
    "Windows",
    "a(1).txt",
    "b.png.bak",
];

fn chemin() -> impl Strategy<Value = String> {
    let disque = prop::sample::select(vec!["C:", "D:"]);
    let dossiers = vec(prop::sample::select(DOSSIERS), 0..4);
    (disque, dossiers, prop::sample::select(NOMS)).prop_map(|(disque, mut dossiers, nom)| {
        dossiers.insert(0, disque);
        dossiers.push(nom);
        dossiers.join("\\")
    })
}

proptest! {
    #![proptest_config(reglages(1024))]

    #[test]
    fn chaque_element_va_a_son_etage(
        chemins in vec((chemin(), any::<bool>(), 0..8u32), 1..8),
        remonter in 1..4usize,
        texte in "[abé*?.\\\\!(1 ]{0,4}",
        filtres in vec(prop::sample::select(&FAMILLES[..]), 0..3),
        partout: bool,
        voir_caches: bool,
    ) {
        // Le dossier montré porte le premier élément : le tirage y trouve toujours quelque chose.
        let dossier = Path::new(&chemins[0].0).ancestors().skip(remonter)
            .find(|d| d.is_absolute()).unwrap_or(Path::new(r"C:\")).to_owned();
        let portee = if partout { Portee::Partout } else { Portee::Ici };
        let voulue = recherche(&texte, portee, &filtres);
        let motif = Motif::new(&texte);
        let etages = etages(&voulue, &dossier, voir_caches);
        for (chemin, est_dossier, attributs) in &chemins {
            let element = Path::new(chemin);
            let relatif = element.strip_prefix(&dossier).ok().map(|r| r.to_str().unwrap());
            let entree = Entree {
                nom: element.file_name().unwrap().into(),
                est_dossier: *est_dossier,
                ..Entree::default()
            };
            let compare = if partout { Some(chemin.as_str()) } else { relatif };
            let exclu = element.components().any(|c| {
                let nom = replie(&c.as_os_str().to_string_lossy());
                nom == "$recycle.bin" || nom == "system volume information"
            });
            let montre = !(motif.est_vide() && voulue.filtres.est_vide())
                && !exclu
                && attr::est_montre(*attributs, voir_caches)
                && voulue.filtres.montre(&entree)
                // Un enfant direct du dossier montré est à lui.
                && (partout || relatif.is_some_and(|r| r.contains('\\')))
                && compare.is_some_and(|c| motif.trouve_dans(&entree.nom.to_string_lossy(), c));
            let attendu = montre.then(|| match (est_technique(element), partout) {
                (true, true) => Endroit::Technique,
                (true, false) if !est_technique(&dossier) => Endroit::Technique,
                (_, true) => Endroit::Courant,
                (_, false) => Endroit::SousDossiers,
            });
            let fin = if *est_dossier { "\\" } else { "" };
            let rendu = endroit_de(&etages, &format!("{chemin}{fin}"), *attributs);
            prop_assert_eq!(rendu, attendu, "{} dans {:?}", chemin, dossier);
        }
    }

    /// Un nom à lettres liées se trouve par sa forme dépliée comme par la sienne.
    #[test]
    fn un_nom_se_trouve_sous_chacune_de_ses_ecritures(nom in "[œæßoeasx]{1,9}") {
        let chemin = format!(r"E:\{nom}");
        for texte in [replie(&nom), nom] {
            let etages = etages(&recherche(&texte, Portee::Partout, &[]), Path::new(DOSSIER), false);
            prop_assert_eq!(endroit_de(&etages, &chemin, 0), Some(Endroit::Courant), "{}", texte);
        }
    }
}
