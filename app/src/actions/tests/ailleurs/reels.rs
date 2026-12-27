//! C1, mené par le chantier : une copie arrêtée retient la suppression confirmée derrière elle, chez un vrai serveur comme chez un
//! faux (voir [`crate::ailleurs::essai_reel`]).

use super::*;
use crate::ailleurs::essai_reel::{DossierDEssai, jeton};
use crate::ailleurs::recensement::{Partie, recenser_les};

/// F7 vers ce PC, retenue ; Suppr, confirmée ; puis « Arrêter ».
fn arreter_une_copie_suivie_d_une_suppression(la_bas: &DossierDEssai) {
    la_bas.fichier("a.txt", "abc");
    let mut d = sur_disque();
    d.banc.fictif.operer_chez(Arc::clone(&la_bas.lieux));
    d.banc.fictif.retenir.set(true);
    let (de, noms) = (la_bas.lieu(""), vec![NomDistant::new("a.txt").unwrap()]);
    let copier = DemandeDistante::Rapporter {
        de: de.clone(),
        noms: noms.clone(),
        dossier: d.racine.clone(),
        si_pris: SiPris::default(),
        cites: Vec::new(),
        liste_incomplete: false,
        pour_deplacer: false,
    };
    let parties = recenser_les(&mut *la_bas.session(), &de.chemin, &noms, &jeton()).unwrap();
    let effacer = DemandeDistante::Supprimer {
        de,
        noms,
        quoi: AEffacer::Recenses(parties.iter().flat_map(Partie::elements).collect()),
    };
    let origine = Origine::de(FENETRE, Montre::Ailleurs);
    for demande in [copier, effacer] {
        let _ = (d.chantier()).agir_sur_des_resultats(origine, Demande::Distante(demande));
    }
    assert_eq!(
        d.banc.fictif.tenues.borrow().len(),
        1,
        "la copie seule est partie"
    );
    let copie = d.chantier().en_cours(FENETRE).unwrap().id;
    d.chantier().arreter(copie);
    d.banc.fictif.retenir.set(false);
    d.banc.fictif.finir();
    let suites = d.banc.au_repos();
    assert_eq!(la_bas.contenu("a.txt"), "abc");
    let dits = [avis(&suites), gardes(&suites)].concat();
    assert!(
        dits.iter()
            .any(|avis| avis.contains("Suppression abandonnée")),
        "{dits:?}"
    );
}

#[test]
fn une_copie_arretee_retient_la_suppression_chez_un_faux_serveur() {
    arreter_une_copie_suivie_d_une_suppression(&DossierDEssai::faux_serveur().0);
}

/// `RECIF_ESSAI_ECRIRE_SERVEUR` : voir [`DossierDEssai::vrai_serveur`].
#[test]
#[ignore = "ÉCRIT chez un vrai hôte : à lancer à la main, avec l'accord de l'utilisateur"]
fn une_copie_arretee_retient_la_suppression_chez_un_vrai_serveur() {
    if let Some(essai) = DossierDEssai::vrai_serveur() {
        arreter_une_copie_suivie_d_une_suppression(&essai);
    }
}
