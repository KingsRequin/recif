//! Des pages remplies, réordonnées et déplacées au hasard : ce qui s'écrit se relit à l'identique, et rien ne
//! se double ni ne se perd.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;

use essais_par_regles::prelude::*;

use super::fichier::analyser;
use super::*;

/// Un nom de dossier : court et souvent repris, très long, accentué, ou pas de l'Unicode valide.
fn nom() -> impl Strategy<Value = OsString> {
    prop_oneof![
        6 => "[ab]".prop_map(OsString::from),
        1 => "[c-é \"\\u{1F600}]{1,250}x".prop_map(|n| n.replace(['\\', '/'], "_").into()),
        1 => vec(prop_oneof![Just(0xD800_u16), Just(0xDC00), Just(0x61)], 1..5)
            .prop_map(|unites| OsString::from_wide(&unites)),
    ]
}

/// Un chemin entier : d'un disque, d'un partage, ou sous sa forme longue ; de plus de 260 caractères
/// parfois.
fn chemin() -> impl Strategy<Value = PathBuf> {
    let racine = prop::sample::select(vec![
        r"C:\",
        r"D:\",
        r"\\serveur\partage\",
        r"\\?\D:\",
        r"\\?\UNC\serveur\partage\",
    ]);
    (racine, vec(nom(), 0..5)).prop_map(|(racine, noms)| {
        let mut chemin = PathBuf::from(racine);
        chemin.extend(noms);
        chemin
    })
}

fn element() -> impl Strategy<Value = Element> {
    (chemin(), any::<bool>(), prop::option::of("\\PC{0,8}")).prop_map(
        |(chemin, est_dossier, nom)| Element {
            nom,
            ..Element::nouveau(chemin, est_dossier)
        },
    )
}

#[derive(Debug, Clone)]
enum Geste {
    Creer(String, usize, usize),
    Supprimer(usize),
    Ajouter(usize, Vec<Element>),
    /// Retire, puis remet si vrai.
    Retirer(usize, Vec<usize>, bool),
    Deplacer(usize, Vec<usize>, usize),
    Nommer(usize, usize, String),
    Suivre(Vec<(PathBuf, PathBuf)>),
    /// Supprime la page, puis la rend.
    Effacer(usize),
    Retoucher(usize, String, usize),
}

fn geste() -> impl Strategy<Value = Geste> {
    let rangs = || vec(0..8_usize, 1..4);
    prop_oneof![
        1 => ("\\PC{0,8}", 0..100_usize, 0..100_usize).prop_map(|(n, p, c)| Geste::Creer(n, p, c)),
        1 => (0..5_usize).prop_map(Geste::Supprimer),
        4 => (0..5_usize, vec(element(), 1..5)).prop_map(|(p, e)| Geste::Ajouter(p, e)),
        2 => (0..5_usize, rangs(), any::<bool>()).prop_map(|(p, r, a)| Geste::Retirer(p, r, a)),
        2 => (0..5_usize, rangs(), 0..9_usize).prop_map(|(p, r, v)| Geste::Deplacer(p, r, v)),
        2 => (0..5_usize, 0..8_usize, "\\PC{0,8}").prop_map(|(p, r, n)| Geste::Nommer(p, r, n)),
        2 => vec((chemin(), chemin()), 1..4).prop_map(Geste::Suivre),
        1 => (0..5_usize).prop_map(Geste::Effacer),
        1 => (0..5_usize, "\\PC{0,8}", 0..100_usize).prop_map(|(p, n, c)| Geste::Retoucher(p, n, c)),
    ]
}

/// La page de ce rang, et ses chemins à ces rangs.
fn vises(pages: &Pages, page: usize, rangs: &[usize]) -> (IdPage, Vec<PathBuf>) {
    let page = &pages.toutes()[page % pages.toutes().len()];
    let chemins = rangs.iter().filter_map(|&rang| page.elements.get(rang));
    (page.id.clone(), chemins.map(|e| e.chemin.clone()).collect())
}

fn tries(page: &Page) -> Vec<PathBuf> {
    let mut chemins: Vec<PathBuf> = page.elements.iter().map(|e| e.chemin.clone()).collect();
    chemins.sort();
    chemins
}

proptest! {
    #![proptest_config(reglages(400))]

    #[test]
    fn des_pages_restent_justes_et_se_relisent(gestes in vec(geste(), 1..25)) {
        let mut pages = Pages::default();
        let mut donnes = HashSet::new();
        for geste in gestes {
            let avant = pages.clone();
            match geste {
                Geste::Creer(nom, picto, couleur) => {
                    let picto = Picto::TOUS[picto % Picto::TOUS.len()];
                    let couleur = Couleur::TOUS[couleur % Couleur::TOUS.len()];
                    if let Some(id) = pages.creer(&nom, picto, couleur) {
                        prop_assert!(donnes.insert(id), "un identifiant a resservi");
                    }
                }
                _ if pages.toutes().is_empty() => continue,
                Geste::Supprimer(rang) => {
                    let (id, _) = vises(&pages, rang, &[]);
                    let supprimee = pages.supprimer(&id);
                    prop_assert_eq!(supprimee.as_ref(), avant.page(&id));
                    prop_assert!(pages.page(&id).is_none());
                }
                Geste::Ajouter(rang, elements) => {
                    let (id, _) = vises(&pages, rang, &[]);
                    let ajout = pages.ajouter(&id, elements);
                    let (page, seule) = (pages.page(&id).unwrap(), avant.page(&id).unwrap());
                    let deja = seule.elements.len();
                    let arrives = ajout.as_ref().map_or(0, Ajout::combien);
                    prop_assert_eq!(page.elements.len(), deja + arrives);
                    prop_assert_eq!(&page.elements[..deja], &seule.elements[..]);
                    if let Some(ajout) = ajout {
                        let mut defaites = pages.clone();
                        let defait = defaites.defaire(GesteDePage::Ajout(ajout));
                        prop_assert_eq!(defait, Defait::Fait);
                        prop_assert_eq!(&defaites, &avant);
                    }
                }
                Geste::Effacer(rang) => {
                    let (id, _) = vises(&pages, rang, &[]);
                    let suppression = pages.effacer(&id);
                    prop_assert!(suppression.is_some());
                    if let Some(suppression) = suppression {
                        let defait = pages.defaire(GesteDePage::Suppression(suppression));
                        prop_assert_eq!(defait, Defait::Fait);
                        prop_assert_eq!(&pages, &avant);
                    }
                }
                Geste::Retoucher(rang, nom, couleur) => {
                    let (id, _) = vises(&pages, rang, &[]);
                    let voulue = Apparence {
                        nom,
                        picto: Picto::Archives,
                        couleur: Couleur::TOUS[couleur % Couleur::TOUS.len()],
                    };
                    let retouche = pages.retoucher(&id, &voulue);
                    prop_assert_eq!(matches!(retouche, Ok(Some(_))), pages != avant);
                    if let Ok(Some(modification)) = retouche {
                        let mut defaites = pages.clone();
                        let defait = defaites.defaire(GesteDePage::Modification(modification));
                        prop_assert_eq!(defait, Defait::Fait);
                        prop_assert_eq!(&defaites, &avant);
                    }
                }
                Geste::Retirer(rang, rangs, annuler) => {
                    let (id, chemins) = vises(&pages, rang, &rangs);
                    let retrait = pages.retirer(&id, &chemins);
                    prop_assert_eq!(retrait.is_none(), chemins.is_empty());
                    if let Some(retrait) = retrait.filter(|_| annuler) {
                        let defait = pages.defaire(GesteDePage::Retrait(retrait));
                        prop_assert_eq!(defait, Defait::Fait);
                        prop_assert_eq!(&pages, &avant);
                    }
                }
                Geste::Deplacer(rang, rangs, vers) => {
                    let (id, chemins) = vises(&pages, rang, &rangs);
                    let ordre = pages.deplacer(&id, &chemins, vers);
                    prop_assert_eq!(ordre.is_some(), pages != avant);
                    let ensemble = |pages: &Pages| tries(pages.page(&id).unwrap());
                    prop_assert_eq!(ensemble(&pages), ensemble(&avant));
                    if let Some(ordre) = ordre {
                        let mut defaites = pages.clone();
                        let defait = defaites.defaire(GesteDePage::Ordre(ordre));
                        prop_assert_eq!(defait, Defait::Fait);
                        prop_assert_eq!(&defaites, &avant);
                    }
                }
                Geste::Nommer(rang, element, saisie) => {
                    let (id, chemins) = vises(&pages, rang, &[element]);
                    let nom = chemins.first().and_then(|c| pages.nommer(&id, c, &saisie));
                    prop_assert_eq!(nom.is_some(), pages != avant);
                    if let Some(nom) = nom {
                        let mut defaites = pages.clone();
                        let defait = defaites.defaire(GesteDePage::Nom(nom));
                        prop_assert_eq!(defait, Defait::Fait);
                        prop_assert_eq!(&defaites, &avant);
                    }
                }
                Geste::Suivre(paires) => {
                    let change = pages.suivre(&Deplacements::de(paires));
                    prop_assert_eq!(change, pages != avant);
                }
            }
            for page in pages.toutes() {
                prop_assert_eq!(page.cles().len(), page.elements.len(), "un doublon");
            }
        }
        let texte = serde_json::to_vec(&pages).unwrap();
        let (relues, constat) = analyser(&texte);
        prop_assert!(matches!(constat, Constat::Bon), "{:?}", constat);
        prop_assert_eq!(relues, pages);
    }
}
