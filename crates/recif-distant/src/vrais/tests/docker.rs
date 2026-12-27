//! Le Docker d'un vrai serveur, à la main et en lecture seule : aucune action n'y part jamais. Des nombres et des durées, aucun
//! nom.

use std::time::Instant;

#[cfg(feature = "garde-essais")]
use recif_core::distant::docker::GesteDocker;
use recif_core::distant::docker::{DossierDuProjet, EtatDuConteneur};

use super::*;

/// `RECIF_ESSAI_SERVEUR` : un alias de `~/.ssh/config`.
#[test]
#[ignore = "joint un vrai serveur : à lancer à la main, avec RECIF_ESSAI_SERVEUR"]
fn un_vrai_docker_se_lit() {
    let nom = std::env::var("RECIF_ESSAI_SERVEUR").expect("RECIF_ESSAI_SERVEUR");
    // Refuse le serveur où aucun essai ne va.
    HoteDEssai::serveur(&nom, tempfile::tempdir().unwrap().path()).unwrap();
    let alias = Alias::new(&nom).expect("un alias");
    let jeton = Jeton::new(Arc::default(), 0);
    for _ in 0..3 {
        let debut = Instant::now();
        let parc = Vrais.docker().parc(&alias, &jeton);
        println!("{parc:?} en {:?}", debut.elapsed());
        assert!(parc.is_ok());
    }
    let parc = Vrais.docker().parc(&alias, &jeton).unwrap();
    let compte = |f: &dyn Fn(&recif_core::distant::docker::Conteneur) -> bool| {
        parc.conteneurs().filter(|c| f(c)).count()
    };
    println!(
        "en marche {}, arrêtés {}, état inconnu {}, avec une santé {}, sans durée {}",
        compte(&|c| c.etat == EtatDuConteneur::EnMarche),
        compte(&|c| c.etat == EtatDuConteneur::Arrete),
        compte(&|c| c.etat == EtatDuConteneur::Inconnu),
        compte(&|c| c.sante.is_some()),
        compte(&|c| c.depuis.is_none()),
    );
    let connus = parc.projets.iter();
    let connus = connus.filter(|p| matches!(p.dossier, DossierDuProjet::Connu(_)));
    let entiers = parc
        .projets
        .iter()
        .filter(|p| p.vises().count() == p.conteneurs.len());
    println!(
        "dossiers connus {}, projets sans conteneur à part {}, sans projet {}",
        connus.count(),
        entiers.count(),
        parc.seuls.len()
    );
}

/// Dans la suite entière, où l'appli allume ce garde-fou : un vrai `ssh.exe` ne part pas.
#[cfg(feature = "garde-essais")]
#[test]
fn un_essai_ne_joint_aucun_vrai_docker() {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    let (alias, jeton) = (
        Alias::new("exemple").unwrap(),
        Jeton::new(Arc::default(), 0),
    );
    let faux = crate::Faux::default();
    let hote = faux.serveur("exemple");
    let id = faux.conteneur(&hote, "", "web", "running", "Up 3 days");
    let montre = faux.docker().parc(&alias, &jeton).unwrap();
    let action = montre.viser(GesteDocker::Arreter, &id).unwrap();
    let lire = || {
        let _ = Vrais.docker().parc(&alias, &jeton);
    };
    let agir = || {
        let _ = Vrais.docker().agir(&alias, &action, &jeton);
    };
    assert!(catch_unwind(AssertUnwindSafe(lire)).is_err());
    assert!(catch_unwind(AssertUnwindSafe(agir)).is_err());
}
