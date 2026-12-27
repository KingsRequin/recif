//! Les renommages en lot qu'une coupure a laissés entre leurs deux noms (`recif_sys::operations::Carnet`) : l'instance
//! les reprend à son lancement, sur un ouvrier. Elle seule a un carnet : un second Récif, une fenêtre d'essai ou les
//! essais n'y touchent pas.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

use recif_core::format::{accorder, elements};
use recif_core::lot::Paire;
use recif_sys::operations::{Carnet, Reparation};

use crate::actions::chantier::{Suite, noms_changes};
use crate::incidents::{signaler, sur_la_boucle};
use crate::liaison::actions::appliquer;
use crate::{journal, ouvriers, vie};

thread_local! {
    static CARNET: RefCell<Option<Arc<Carnet>>> = const { RefCell::new(None) };
}

/// Lit le carnet, avant la boucle de Slint. Seule l'`instance` l'ouvre : elle est la seule à mener des lots qui comptent.
pub fn charger(fichier: Option<PathBuf>, instance: bool) {
    let Some(fichier) = fichier.filter(|_| instance) else {
        return;
    };
    CARNET.set(Some(Arc::new(Carnet::lire(fichier))));
}

/// Où un renommage en lot note ce qu'il met en route.
pub fn carnet() -> Option<Arc<Carnet>> {
    CARNET.with_borrow(Clone::clone)
}

/// Rend un nom à ce qui est resté en route, sans attendre, et le dit ; `puis` se fait après, sur le fil de l'interface.
pub fn reparer(puis: fn()) {
    let Some(carnet) = carnet().filter(|carnet| carnet.a_reparer()) else {
        return puis();
    };
    let travail = move || {
        let fait = carnet.reparer();
        journal::info(format_args!(
            "Renommage en lot inachevé : {} ancien(s) nom(s) rendu(s), {} nouveau(x) donné(s), {} nom(s) provisoire(s) \
             gardé(s), dont {} sur un partage ; {} élément(s) sans rien de neuf",
            fait.rendus,
            fait.avances.len(),
            fait.restes.len() + fait.partages.len(),
            fait.partages.len(),
            fait.tus
        ));
        sur_la_boucle(
            || "la suite d'un renommage inachevé",
            move || {
                recevoir(fait);
                puis();
            },
        );
    };
    if let Err(e) = ouvriers::lancer("recif-lots-coupes", travail) {
        signaler(format_args!(
            "Impossible de reprendre un renommage en lot coupé, son ouvrier n'a pas pu naître : {e}"
        ));
        puis();
    }
}

/// Ce qui suivait un nom provisoire suit le nom retrouvé, et l'utilisateur sait ce qu'il en est.
fn recevoir(fait: Reparation) {
    let avis = avis(&fait);
    appliquer(suites(fait.deplaces));
    if let Some(avis) = avis {
        vie::dire_des_que_possible_puis(avis, remis);
    }
}

/// Un bloc fermé : les déplacements d'une autre opération, derrière dans le même tour, n'en sont pas.
fn suites(deplaces: Vec<Paire>) -> Vec<Suite> {
    let suivre = |(ancien, nouveau)| Suite::Deplace { ancien, nouveau };
    let bloc = deplaces.into_iter().map(suivre);
    // Elle ne porte rien : l'appli relit si le chantier travaille.
    bloc.chain([Suite::Occupation]).collect()
}

/// Une fenêtre montre l'avis : le carnet n'a plus à le redire.
fn remis() {
    let Some(carnet) = carnet() else {
        return;
    };
    if let Err(e) = ouvriers::lancer("recif-lots-coupes", move || carnet.remis()) {
        journal::avertissement(format_args!(
            "Un renommage en lot repris se redira au prochain lancement : {e}"
        ));
    }
}

/// Rien d'un disque absent ou endormi, ni de ce qui est déjà dit.
fn avis(fait: &Reparation) -> Option<String> {
    let noms = |paires: &[Paire], verbe, autres| noms_changes(paires, paires.len(), verbe, autres);
    let provisoires = ["a aussi un nom provisoire", "ont aussi un nom provisoire"];
    let rendus = (fait.rendus > 0).then(|| {
        let ont = accorder(fait.rendus as u64, "a repris son", "ont repris leur");
        format!("{} {ont} ancien nom", elements(fait.rendus))
    });
    let phrases = [
        rendus,
        noms(
            &fait.avances,
            "s'appelle maintenant",
            ["a aussi changé de nom", "ont aussi changé de nom"],
        ),
        noms(&fait.restes, "s'appelle encore", provisoires),
        noms(&fait.partages, "s'appelle peut-être encore", provisoires)
            .map(|phrase| format!("sur un partage réseau, {phrase}")),
    ];
    let phrases: Vec<_> = phrases.into_iter().flatten().collect();
    (!phrases.is_empty())
        .then(|| format!("Un renommage n'était pas fini : {}.", phrases.join(" ; ")))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Duration;

    use recif_core::chemin::CleDeChemin;
    use recif_core::pages::{Element, IdPage, Pages};

    use super::*;
    use crate::incidents::boucle_d_essai;
    use crate::pages;

    fn paires(noms: &[(&str, &str)]) -> Vec<Paire> {
        let chemin = |nom: &str| PathBuf::from(r"C:\d").join(nom);
        noms.iter().map(|(a, b)| (chemin(a), chemin(b))).collect()
    }

    fn dit(fait: &Reparation) -> Option<String> {
        avis(fait).map(|avis| avis.replace(['\u{2068}', '\u{2069}'], ""))
    }

    #[test]
    fn l_avis_dit_ce_que_chacun_est_devenu() {
        let muet = Reparation {
            tus: 3,
            ..Reparation::default()
        };
        assert_eq!(dit(&muet), None);
        let rendus = Reparation { rendus: 2, ..muet };
        assert_eq!(
            dit(&rendus).unwrap(),
            "Un renommage n'était pas fini : 2 éléments ont repris leur ancien nom."
        );
        let tout = Reparation {
            rendus: 1,
            avances: paires(&[("a", "b"), ("b", "c"), ("c", "d"), ("d", "e")]),
            restes: paires(&[("x", "~r1-0")]),
            partages: paires(&[("y", "~r1-1")]),
            ..Reparation::default()
        };
        assert_eq!(
            dit(&tout).unwrap(),
            "Un renommage n'était pas fini : 1 élément a repris son ancien nom ; « a » s'appelle maintenant « b », \
             « b » s'appelle maintenant « c », « c » s'appelle maintenant « d », et 1 autre a aussi changé de nom ; \
             « x » s'appelle encore « ~r1-0 » ; sur un partage réseau, « y » s'appelle peut-être encore « ~r1-1 »."
        );
    }

    /// Une fiche restée sur le nom provisoire suivrait sinon un chemin mort.
    #[test]
    fn les_pages_suivent_le_nom_retrouve() {
        pages::lues(Pages::default());
        let deplaces = paires(&[("~r1-0", "a")]);
        let page = IdPage::projets();
        pages::changer(|p| p.ajouter(&page, [Element::nouveau(&deplaces[0].0, true)])).unwrap();
        recevoir(Reparation {
            deplaces,
            rendus: 1,
            ..Reparation::default()
        });
        let ici = pages::avec(|p| CleDeChemin::de(&*p.page(&page).unwrap().elements[0].chemin));
        assert_eq!(ici.unwrap(), CleDeChemin::de(r"C:\d\a"));
        pages::lacher();
    }

    /// Deux blocs qui se suivent dans un même tour ne se fondent pas.
    #[test]
    fn les_deplacements_ferment_leur_bloc() {
        let suites = suites(paires(&[("~r1-0", "a"), ("~r1-1", "b")]));
        let deplace = |suite: &Suite| matches!(suite, Suite::Deplace { .. });
        let ouverts: Vec<_> = suites.iter().map(deplace).collect();
        assert_eq!(ouverts, [true, true, false]);
    }

    /// Le ménage des archives cherche ses dossiers provisoires par leur chemin : il ne les trouverait pas dans un dossier
    /// encore entre ses deux noms, et les oublierait.
    #[test]
    fn la_suite_attend_que_les_noms_soient_rendus() {
        thread_local! {
            static VU: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
            static ICI: RefCell<PathBuf> = RefCell::default();
        }
        fn regarder() {
            let la = ICI.with_borrow(|ici| ici.join("a").exists());
            VU.with_borrow_mut(|vu| vu.push(la));
        }
        let boucle = boucle_d_essai::tenir();
        reparer(regarder);
        assert_eq!(VU.take(), [false], "rien à reprendre : tout de suite");

        let dossier = tempfile::tempdir().unwrap();
        ICI.replace(dossier.path().to_owned());
        fs::create_dir(dossier.path().join("~r1-0")).unwrap();
        let chemin = |nom: &str| dossier.path().join(nom).to_str().unwrap().to_owned();
        let entree = format!(
            r#"[{{ "origine": {:?}, "provisoire": {:?}, "voulu": {:?} }}]"#,
            chemin("a"),
            chemin("~r1-0"),
            chemin("b")
        );
        let fichier = dossier.path().join("lots.json");
        fs::write(&fichier, entree).unwrap();
        charger(Some(fichier), true);
        assert!(carnet().unwrap().a_reparer());
        reparer(regarder);
        while VU.with_borrow(Vec::is_empty) {
            boucle.recv_timeout(Duration::from_secs(60)).unwrap()();
        }
        assert_eq!(VU.take(), [true], "après les noms");
        CARNET.set(None);
    }

    /// Un second Récif ou une fenêtre d'essai laisse tout tel quel : le lot est peut-être en cours.
    #[test]
    fn seule_l_instance_ouvre_le_carnet() {
        let dossier = tempfile::tempdir().unwrap();
        let fichier = dossier.path().join("lots.json");
        fs::write(&fichier, "[{").unwrap();
        charger(Some(fichier.clone()), false);
        assert!(carnet().is_none());
        assert_eq!(fs::read_to_string(&fichier).unwrap(), "[{");
        charger(Some(fichier.clone()), true);
        assert!(!carnet().unwrap().a_reparer());
        assert!(!fichier.exists());
        assert!(dossier.path().join("lots.json.bak").exists());
        CARNET.set(None);
    }
}
