use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use recif_core::distant::Hote;

use super::*;
use crate::faux::{Geste, chemin};
use crate::{Annuaire, Faux};

fn jeton() -> Jeton {
    Jeton::new(Arc::default(), 0)
}

fn session(faux: &Faux, hote: &Hote) -> Box<dyn Lointain> {
    faux.ouvrir(hote, &jeton()).unwrap()
}

/// Un dossier à deux étages, avec un lien vers un dossier d'à côté.
fn un_arbre() -> (Faux, Hote) {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    for fichier in ["/srv/d/a", "/srv/d/s/b", "/srv/d/s/t/c", "/srv/garde/x"] {
        faux.fichier(&hote, fichier, "x");
    }
    faux.lien(&hote, "/srv/d/s/vers", "/srv/garde");
    (faux, hote)
}

fn tout_supprimer(session: &mut dyn Lointain, ou: &str) -> Result<Suppression, Panne> {
    let contenu = recenser(session, &chemin(ou), &jeton(), &mut |_| {})?;
    Ok(effacer(session, &contenu, &jeton(), &mut |_| {}))
}

fn montrer(restes: &[CheminDistant]) -> Vec<String> {
    restes.iter().map(CheminDistant::affiche).collect()
}

#[test]
fn du_fond_vers_le_haut_sans_suivre_de_lien() {
    let (faux, hote) = un_arbre();
    let mut s = session(&faux, &hote);
    let mut vus = 0;
    let contenu = recenser(&mut *s, &chemin("/srv/d"), &jeton(), &mut |n| vus = n).unwrap();
    assert_eq!((contenu.nombre(), vus), (7, 7));
    // Compter n'a rien changé.
    assert!(faux.voir(&hote, "/srv/d/s/t/c").is_some());
    let mut avances = Vec::new();
    let fait = effacer(&mut *s, &contenu, &jeton(), &mut |n| avances.push(n));
    let attendu = Suppression {
        effaces: 7,
        ..Suppression::default()
    };
    assert_eq!(fait, attendu);
    assert_eq!(avances, [1, 2, 3, 4, 5, 6, 7]);
    assert!(faux.voir(&hote, "/srv/d").is_none());
    assert_eq!(faux.contenu(&hote, "/srv/garde/x").unwrap(), b"x");
}

/// Arrêté ou refusé, il dit exactement ce qui reste.
#[test]
fn arrete_il_dit_ce_qui_reste() {
    let (faux, hote) = un_arbre();
    faux.proteger(&hote, "/srv/d/s");
    let mut s = session(&faux, &hote);
    let fait = tout_supprimer(&mut *s, "/srv/d").unwrap();
    assert_eq!((fait.effaces, fait.panne), (0, Some(Panne::DroitRefuse)));
    assert_eq!(fait.restes.len(), 7);

    let (faux, hote) = un_arbre();
    let mut s = session(&faux, &hote);
    let contenu = recenser(&mut *s, &chemin("/srv/d"), &jeton(), &mut |_| {}).unwrap();
    let courante = Arc::new(AtomicU64::new(0));
    let j = Jeton::new(courante.clone(), 0);
    let fait = effacer(&mut *s, &contenu, &j, &mut |n| {
        if n == 3 {
            courante.store(1, Ordering::Release);
        }
    });
    assert_eq!((fait.effaces, fait.panne), (3, Some(Panne::Arretee)));
    let restes = montrer(&fait.restes);
    assert_eq!(restes.last().unwrap(), "/srv/d");
    let la: Vec<_> = faux.tout(&hote);
    for reste in &restes {
        assert!(
            la.iter().any(|vu| vu.trim_end_matches('/') == reste),
            "{reste}"
        );
    }
    assert_eq!(restes.len(), 4);
}

/// Des chemins sans fin ne remplissent pas la mémoire : rien ne s'efface de ce qui n'a pas pu se compter.
#[test]
fn un_recensement_a_la_place_de_ses_chemins() {
    let (faux, hote) = un_arbre();
    let mut s = session(&faux, &hote);
    let mut avec = |place| {
        recenser_au_plus(&mut *s, &chemin("/srv/d"), &jeton(), &mut |_| {}, place)
            .map(|c| c.nombre())
    };
    assert_eq!(avec(1_000), Ok(7));
    assert_eq!(avec(20), Err(Panne::NonPrisEnCharge));
    assert!(faux.voir(&hote, "/srv/d/s/t/c").is_some());
}

/// Ce qui arrive entre le compte et l'effacement n'a jamais été montré : il reste, et son dossier aussi.
#[test]
fn un_nouveau_venu_reste() {
    let (faux, hote) = un_arbre();
    let mut s = session(&faux, &hote);
    let contenu = recenser(&mut *s, &chemin("/srv/d"), &jeton(), &mut |_| {}).unwrap();
    faux.fichier(&hote, "/srv/d/s/neuf", "neuf");
    faux.oter(&hote, "/srv/d/a");
    let fait = effacer(&mut *s, &contenu, &jeton(), &mut |_| {});
    assert_eq!(fait.panne, Some(Panne::PasVide));
    assert_eq!(faux.contenu(&hote, "/srv/d/s/neuf").unwrap(), b"neuf");
    assert!(montrer(&fait.restes).contains(&"/srv/d/s".to_owned()));
}

/// Un dossier recensé, puis remplacé par un lien : ce qu'il montre n'est pas ce qu'on a compté.
#[test]
fn un_dossier_devenu_un_lien_ne_mene_nulle_part() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.fichier(&hote, "/srv/d/s/x", "à jeter");
    faux.fichier(&hote, "/srv/garde/x", "à garder");
    let mut s = session(&faux, &hote);
    let contenu = recenser(&mut *s, &chemin("/srv/d"), &jeton(), &mut |_| {}).unwrap();
    faux.oter(&hote, "/srv/d/s");
    faux.lien(&hote, "/srv/d/s", "/srv/garde");
    let fait = effacer(&mut *s, &contenu, &jeton(), &mut |_| {});
    assert_eq!((fait.effaces, fait.panne), (0, Some(Panne::AChange)));
    assert_eq!(
        faux.contenu(&hote, "/srv/garde/x").unwrap(),
        "à garder".as_bytes()
    );
}

/// Refusé avant toute suppression.
#[test]
fn ce_qui_ne_se_supprime_pas_ne_perd_rien() {
    let (faux, hote) = un_arbre();
    faux.lien(&hote, "/srv/vers-etc", "/etc");
    faux.lien(&hote, "/srv/vers-d", "/srv/d");
    faux.fichier(&hote, "/etc/hosts", "x");
    let mut s = session(&faux, &hote);
    let depart = s.depart(&jeton()).unwrap();
    let avant = faux.tout(&hote);
    for (ou, panne) in [
        ("/", Panne::PremierNiveau),
        ("/srv", Panne::PremierNiveau),
        (&depart.affiche(), Panne::PremierNiveau),
        ("/srv/vers-etc", Panne::PasUnDossier),
        ("/srv/vers-d", Panne::PasUnDossier),
        ("/srv/d/a", Panne::PasUnDossier),
        ("/srv/absent", Panne::Introuvable),
    ] {
        assert_eq!(tout_supprimer(&mut *s, ou).err(), Some(panne), "{ou}");
    }
    // Un seul sous-dossier illisible, et rien ne part.
    faux.interdire(&hote, "/srv/d/s/t");
    let refus = tout_supprimer(&mut *s, "/srv/d").err();
    assert_eq!(refus, Some(Panne::DroitRefuse));
    assert_eq!(faux.tout(&hote), avant);
    assert_eq!(faux.compte(Geste::SupprimerFichier), 0);
}

/// Un volume monté dedans, ou à la place du dossier : l'effacer viderait un autre disque.
#[test]
fn un_volume_monte_arrete_tout() {
    let (faux, hote) = un_arbre();
    faux.monter(&hote, "/srv/d/s/t");
    let avant = faux.tout(&hote);
    let mut s = session(&faux, &hote);
    for ou in ["/srv/d", "/srv/d/s", "/srv/d/s/t"] {
        let refus = tout_supprimer(&mut *s, ou).err();
        assert_eq!(refus, Some(Panne::VolumeMonte), "{ou}");
    }
    assert_eq!(faux.tout(&hote), avant);
}

/// Demandé par un lien du milieu, il s'efface à son vrai endroit, et ce qui reste se dit comme il a été demandé.
#[test]
fn par_un_lien_du_milieu() {
    let (faux, hote) = un_arbre();
    faux.lien(&hote, "/srv/ici", "/srv/d");
    faux.rater(&hote, Geste::SupprimerFichier, Panne::Autre);
    let mut s = session(&faux, &hote);
    let fait = tout_supprimer(&mut *s, "/srv/ici/s").unwrap();
    let restes = montrer(&fait.restes);
    assert!(
        restes.iter().all(|r| r.starts_with("/srv/ici/s")),
        "{restes:?}"
    );
    assert_eq!(tout_supprimer(&mut *s, "/srv/ici/s").unwrap().effaces, 5);
    assert!(faux.voir(&hote, "/srv/d/s").is_none());
    assert!(faux.voir(&hote, "/srv/d/a").is_some());
}

/// Coupé en route : le premier des restes est celui dont on ne sait rien.
#[test]
fn coupe_il_ne_suppose_rien() {
    let (faux, hote) = un_arbre();
    let mut s = session(&faux, &hote);
    let contenu = recenser(&mut *s, &chemin("/srv/d"), &jeton(), &mut |_| {}).unwrap();
    faux.rater(&hote, Geste::SupprimerFichier, Panne::Coupee);
    let fait = effacer(&mut *s, &contenu, &jeton(), &mut |_| {});
    assert_eq!((fait.effaces, fait.panne), (0, Some(Panne::Coupee)));
    assert_eq!(fait.restes.len(), 7);
}

/// Un téléphone efface les fichiers voisins ensemble : un refus laisse partir les autres du même lot, puis tout s'arrête.
#[test]
fn par_lots_un_refus_arrete_apres_le_sien() {
    let faux = Faux::default();
    let hote = faux.telephone("SERIE-1", "Essai");
    for rang in 0..40 {
        faux.fichier(&hote, format!("/sdcard/DCIM/d/{rang:02}"), "x");
    }
    faux.rater(&hote, Geste::SupprimerFichier, Panne::DroitRefuse);
    let mut s = session(&faux, &hote);
    let fait = tout_supprimer(&mut *s, "/sdcard/DCIM/d").unwrap();
    assert_eq!((fait.effaces, fait.panne), (15, Some(Panne::DroitRefuse)));
    assert_eq!((fait.restes.len(), fait.incertains), (26, 0));
    assert_eq!(fait.refus, [Panne::DroitRefuse]);
    let restes = montrer(&fait.restes);
    // Le refusé en tête, le dossier en dernier.
    assert_eq!(
        (&*restes[0], &*restes[25]),
        ("/sdcard/DCIM/d/00", "/sdcard/DCIM/d")
    );
    let fait = tout_supprimer(&mut *s, "/sdcard/DCIM/d").unwrap();
    assert_eq!((fait.effaces, fait.panne), (26, None));
}

/// Plusieurs en doute à la fois : ils viennent en tête, et se comptent.
#[test]
fn par_lots_les_doutes_viennent_en_tete() {
    let faux = Faux::default();
    let hote = faux.telephone("SERIE-1", "Essai");
    for rang in 0..5 {
        faux.fichier(&hote, format!("/sdcard/DCIM/d/{rang}"), "x");
    }
    faux.mener_la_suppression(&hote, |_, chemins| {
        assert_eq!(chemins.len(), 5);
        let sorts = [
            Efface::Parti,
            Efface::Refuse(Panne::Autre),
            Efface::Incertain,
        ];
        let sorts = [&sorts[..], &[Efface::PasTente, Efface::Incertain]].concat();
        (sorts, Err(Panne::Coupee))
    });
    let mut s = session(&faux, &hote);
    let fait = tout_supprimer(&mut *s, "/sdcard/DCIM/d").unwrap();
    assert_eq!((fait.effaces, fait.panne), (1, Some(Panne::Coupee)));
    assert_eq!((fait.incertains, fait.refus), (2, vec![Panne::Autre]));
    let attendus = ["d/2", "d/4", "d/1", "d/3", "d"].map(|la| format!("/sdcard/DCIM/{la}"));
    assert_eq!(montrer(&fait.restes), attendus);
}
