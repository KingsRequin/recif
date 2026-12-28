use std::path::PathBuf;

use recif_core::distant::AEffacer;

use super::*;

/// Renommer en lot change le nom de vrais éléments ; une archive, qui se fait ou s'extrait à côté, n'en change
/// aucun. À la corbeille, aucun des trois n'a de sens.
#[test]
fn les_nouvelles_demandes_changent_le_vrai() {
    let p = |nom: &str| PathBuf::from(r"C:\Essai").join(nom);
    let lot = Demande::RenommerEnLot {
        paires: vec![(p("a"), p("b"))],
    };
    let compresser = Demande::Compresser {
        sources: vec![p("a")],
        archive: p("a.zip"),
    };
    let extraire = Demande::Extraire {
        archive: p("a.zip"),
        dossier: p("a"),
    };
    let depuis = |montre| [&lot, &compresser, &extraire].map(|demande| retenir(montre, demande));
    assert_eq!(depuis(Montre::Page), [Some(REFUS), None, None]);
    assert_eq!(
        depuis(Montre::Recents),
        [Some(REFUS_DES_RECENTS), None, None]
    );
    assert_eq!(depuis(Montre::Corbeille), [Some(REFUS_DE_LA_CORBEILLE); 3]);
    for montre in [Montre::Dossier, Montre::Partout] {
        assert_eq!(depuis(montre), [None; 3], "{montre:?}");
    }
}

#[test]
fn la_garde_arrete_une_ecriture_sur_un_serveur_multimedia() {
    use recif_core::distant::{CheminDistant, Hote, LieuDistant, Multimedia, NomDistant};
    let demande = Demande::Distante(DemandeDistante::Creer {
        dans: LieuDistant {
            hote: Hote::Multimedia(Multimedia::new("Maison").unwrap()),
            chemin: CheminDistant::racine(),
        },
        nom: NomDistant::new("notes.md").unwrap(),
        dossier: false,
    });
    assert_eq!(
        retenir(Montre::Ailleurs, &demande),
        Some(crate::actions::ailleurs::LECTURE_SEULE)
    );
}

/// Rien de ce que demande un lieu distant ne touche les disques de ce PC ; et d'aucune autre liste rien ne part chez un hôte
/// que pour y copier, ou en rapporter dans un dossier.
#[test]
fn un_lieu_distant_et_ce_pc_ne_se_changent_pas() {
    use recif_core::annulation::Inverse;
    use recif_core::distant::{
        Alias, CheminDistant, DemandeDistante as D, Hote, LieuDistant, NomDistant, SiPris,
    };
    let p = |nom: &str| PathBuf::from(r"C:\Essai").join(nom);
    let de = LieuDistant {
        hote: Hote::Serveur(Alias::new("alpha").unwrap()),
        chemin: CheminDistant::new("/srv").unwrap(),
    };
    let noms = || vec![NomDistant::new("a").unwrap()];
    let un = || NomDistant::new("a").unwrap();
    let du_disque = [
        Demande::Copier {
            sources: vec![p("a")],
            dossier: p("d"),
        },
        Demande::Deplacer {
            sources: vec![p("a")],
            dossier: p("d"),
        },
        Demande::Corbeille {
            cibles: vec![p("a")],
        },
        Demande::Supprimer {
            cibles: vec![p("a")],
        },
        Demande::Renommer {
            chemin: p("a"),
            nom: "b".into(),
        },
        Demande::RenommerEnLot {
            paires: vec![(p("a"), p("b"))],
        },
        Demande::Creer {
            dossier: p("d"),
            nom: "n".into(),
            genre: recif_sys::operations::Genre::Dossier,
        },
        Demande::Compresser {
            sources: vec![p("a")],
            archive: p("a.zip"),
        },
        Demande::Extraire {
            archive: p("a.zip"),
            dossier: p("d"),
        },
        Demande::Inverse(Inverse::Corbeille(vec![p("a")])),
    ];
    for demande in &du_disque {
        let refus = retenir(Montre::Ailleurs, demande);
        assert_eq!(refus, Some(REFUS_D_AILLEURS), "{demande:?}");
    }
    let copies = [
        D::Rapporter {
            de: de.clone(),
            noms: noms(),
            dossier: p("d"),
            si_pris: SiPris::default(),
            cites: Vec::new(),
            liste_incomplete: false,
            pour_deplacer: false,
        },
        D::Envoyer {
            sources: vec![p("a")],
            vers: de.clone(),
            si_pris: SiPris::default(),
            cites: Vec::new(),
            attendus: Vec::new(),
            recreer: false,
            nuage_accepte: false,
        },
    ];
    let changements = [
        D::Creer {
            dans: de.clone(),
            nom: un(),
            dossier: true,
        },
        D::Renommer {
            dans: de.clone(),
            nom: un(),
            nouveau: un(),
        },
        D::Deplacer {
            de: de.clone(),
            noms: noms(),
            vers: CheminDistant::racine(),
        },
        D::Supprimer {
            de: de.clone(),
            noms: noms(),
            quoi: AEffacer::default(),
        },
    ];
    let annuler = Demande::Inverse(Inverse::RenommageDistant {
        paires: vec![(de.clone(), de)],
    });
    for montre in [
        Montre::Dossier,
        Montre::Partout,
        Montre::Page,
        Montre::Corbeille,
        Montre::Recents,
    ] {
        let [rapporter, envoyer] = copies.clone().map(Demande::Distante);
        assert_eq!(retenir(montre, &envoyer), None, "{montre:?}");
        // Un Ctrl+V vise un dossier ; aucune autre liste n'en reçoit.
        let refus = (montre != Montre::Dossier).then_some(REFUS_VERS_AILLEURS);
        assert_eq!(retenir(montre, &rapporter), refus, "{montre:?}");
        for changement in &changements {
            let demande = Demande::Distante(changement.clone());
            let refus = retenir(montre, &demande);
            assert_eq!(
                refus,
                Some(REFUS_VERS_AILLEURS),
                "{montre:?} {changement:?}"
            );
        }
        // Ctrl+Z, d'où qu'il se fasse.
        assert_eq!(retenir(montre, &annuler), None, "{montre:?}");
    }
    for demande in copies.into_iter().chain(changements) {
        let demande = Demande::Distante(demande);
        assert_eq!(retenir(Montre::Ailleurs, &demande), None, "{demande:?}");
    }
    let origine = Origine::de(1, Montre::Ailleurs);
    assert_eq!(retenir_la_coupe(origine), Some(REFUS_D_AILLEURS));
}
