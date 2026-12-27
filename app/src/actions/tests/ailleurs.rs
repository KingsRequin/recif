//! Les lieux distants : ce que chaque action y répond, et ce que la garde du chantier arrête.

use recif_core::distant::{
    AEffacer, Alias, CheminDistant, DemandeDistante, Hote, LieuDistant, NomDistant, SiPris,
};

use super::*;
use crate::actions::Montre;
use crate::actions::ailleurs::{D_UN_LIEU_A_L_AUTRE, DE_LA_CORBEILLE, rien_ne_quitte_ce_pc};
use crate::actions::chantier::{Origine, retenues};
use crate::actions::fiche::Reponse;
use crate::actions::ne_repond_plus;

mod deux_noms;
mod reels;

fn lieu() -> LieuDistant {
    LieuDistant {
        hote: Hote::Serveur(Alias::new("alpha").unwrap()),
        chemin: CheminDistant::new("/srv/app").unwrap(),
    }
}

/// Les avis qui attendent d'être lus.
fn gardes(suites: &[Suite]) -> Vec<String> {
    let gardes = suites.iter().filter_map(|suite| match suite {
        Suite::Manque { manque, .. } => Some(manque.texte.clone()),
        _ => None,
    });
    gardes.collect()
}

/// Un élément choisi s'ouvre, et un dossier aussi dans un autre onglet, en face ou dans un terminal ; ce qui est choisi se
/// copie en face, se renomme et se supprime pour de bon ; et on y crée. Le reste dit pourquoi il ne s'y fait pas.
#[test]
fn chaque_action_a_sa_reponse_ailleurs() {
    for (choisis, dossiers_choisis) in [(0, 0), (1, 0), (1, 1), (3, 1)] {
        let c = Contexte {
            choisis,
            dossiers_choisis,
            peut_coller: true,
            annulable: Some("le renommage".into()),
            en_face: true,
            montre: Montre::Ailleurs,
            loin_du_dossier: true,
            archives: true,
            ..Contexte::default()
        };
        let programmes = [Action::ClaudeCode, Action::Codex, Action::Terminal];
        let un_dossier = (choisis, dossiers_choisis) == (1, 1);
        for action in TOUTES {
            let attendu = match action {
                Action::ClaudeCode | Action::Codex | Action::Terminal => true,
                Action::OuvrirNouvelOnglet | Action::OuvrirEnFace => un_dossier,
                Action::Ouvrir | Action::Renommer => choisis == 1,
                Action::CopierEnFace
                | Action::DeplacerEnFace
                | Action::Couper
                | Action::Copier
                | Action::Supprimer
                | Action::SupprimerDefinitivement => choisis > 0,
                Action::NouveauDossier
                | Action::NouveauFichier
                | Action::Annuler
                | Action::Coller
                | Action::CopierChemin => true,
                _ => {
                    let Reponse::Refusee(raison) = c.reponse(action) else {
                        panic!("{action:?} n'est pas refusée");
                    };
                    assert!(!raison.is_empty() && !raison.ends_with('.'), "{action:?}");
                    false
                }
            };
            assert_eq!(disponible(action, &c), attendu, "{action:?} {choisis}");
        }
        for action in [Action::Supprimer, Action::SupprimerDefinitivement] {
            assert_eq!(c.reponse(action), Reponse::PourDeBon);
            assert_eq!(ligne(action, &c).libelle, "Supprimer définitivement");
        }
        let menu = |cible| {
            let lignes = lignes_du_menu(cible, &c).into_iter().flatten();
            lignes
                .map(|l| {
                    assert!(l.active, "{:?}", l.action);
                    l.action
                })
                .collect::<Vec<_>>()
        };
        let mut attendues = Vec::new();
        if choisis == 1 {
            attendues.push(Action::Ouvrir);
        }
        if un_dossier {
            attendues.extend([Action::OuvrirNouvelOnglet, Action::OuvrirEnFace]);
        }
        if choisis > 0 {
            attendues.extend([
                Action::CopierEnFace,
                Action::DeplacerEnFace,
                Action::Couper,
                Action::Copier,
            ]);
        }
        if choisis == 1 {
            attendues.push(Action::Renommer);
        }
        if choisis > 0 {
            attendues.push(Action::Supprimer);
        }
        if un_dossier {
            attendues.extend(programmes);
        }
        attendues.push(Action::CopierChemin);
        assert_eq!(menu(CibleMenu::Lignes), attendues);
        let mut fond = vec![
            Action::Coller,
            Action::Annuler,
            Action::NouveauDossier,
            Action::NouveauFichier,
        ];
        fond.extend(programmes);
        fond.push(Action::CopierChemin);
        assert_eq!(menu(CibleMenu::Fond), fond);
    }
}

/// Un partage muet face à un lieu distant : rien n'y arrive, rien n'en part pour de bon ; en copier la liste gardée reste permis.
#[test]
fn un_partage_muet_face_a_un_lieu_distant() {
    let vers_lui = Contexte {
        choisis: 1,
        montre: Montre::Ailleurs,
        muette_en_face: true,
        ..Contexte::default()
    };
    for action in [Action::CopierEnFace, Action::DeplacerEnFace] {
        let ligne = ligne(action, &vers_lui);
        assert_eq!((ligne.active, ligne.pourquoi), (false, ne_repond_plus()));
    }
    let de_lui = Contexte {
        choisis: 1,
        en_face: true,
        muette: true,
        montre_en_face: Montre::Ailleurs,
        ..Contexte::default()
    };
    assert!(disponible(Action::CopierEnFace, &de_lui));
    let deplacer = ligne(Action::DeplacerEnFace, &de_lui);
    assert_eq!(
        (deplacer.active, deplacer.pourquoi),
        (false, ne_repond_plus())
    );
}

/// Vers un lieu distant : une copie de ce PC, jamais un déplacement ; un déplacement chez le même hôte, jamais une copie.
#[test]
fn ce_qui_va_dans_un_lieu_distant() {
    let vers = |montre, meme_hote| Contexte {
        choisis: 1,
        en_face: true,
        montre,
        montre_en_face: Montre::Ailleurs,
        meme_hote,
        ..Contexte::default()
    };
    for (c, copie, deplacement) in [
        (vers(Montre::Dossier, false), "", rien_ne_quitte_ce_pc()),
        (
            vers(Montre::Corbeille, false),
            DE_LA_CORBEILLE,
            DE_LA_CORBEILLE,
        ),
        (vers(Montre::Ailleurs, true), D_UN_LIEU_A_L_AUTRE, ""),
        (
            vers(Montre::Ailleurs, false),
            D_UN_LIEU_A_L_AUTRE,
            D_UN_LIEU_A_L_AUTRE,
        ),
    ] {
        if c.montre == Montre::Corbeille {
            assert!(!disponible(Action::DeplacerEnFace, &c));
            continue;
        }
        let pourquoi = [Action::CopierEnFace, Action::DeplacerEnFace].map(|action| {
            let ligne = ligne(action, &c);
            assert_eq!(ligne.active, ligne.pourquoi.is_empty(), "{action:?}");
            ligne.pourquoi
        });
        assert_eq!(pourquoi, [copie, deplacement]);
    }
}

/// Une demande distante permise se mène chez les faux lieux : le fichier y arrive, ce PC garde le sien, rien ne s'annule.
#[test]
fn un_envoi_se_mene_et_ne_s_annule_pas() {
    let mut d = sur_disque();
    let source = d.fichier("x", "x");
    let lieux = &d.banc.fictif.lieux;
    let hote = lieux.serveur("alpha");
    lieux.dossier(&hote, "/srv/app");
    let envoyer = Demande::Distante(DemandeDistante::Envoyer {
        sources: vec![source.clone()],
        vers: lieu(),
        si_pris: SiPris::default(),
        cites: Vec::new(),
        attendus: Vec::new(),
        recreer: false,
        nuage_accepte: false,
    });
    let mut suites = (d.chantier()).agir_sur_des_resultats(FENETRE, envoyer.clone());
    suites.extend(d.banc.au_repos());
    let app = recif_core::citation::citer("app");
    assert_eq!(avis(&suites), [format!("1 élément copié dans {app}.")]);
    assert!(source.exists());
    assert_eq!(
        d.banc.fictif.lieux.contenu(&hote, "/srv/app/x").unwrap(),
        b"x"
    );
    assert_eq!(d.chantier().annulable(), None);

    // Sans dossier d'essai, rien ne touche à ce PC.
    let mut b = simule();
    let mut suites = b.chantier.agir_sur_des_resultats(FENETRE, envoyer);
    suites.extend(b.au_repos());
    let gardes = gardes(&suites);
    assert!(gardes[0].contains("sans dossier à lui"), "{gardes:?}");
}

/// Une suppression ou une coupe de ce PC, partie quand même d'un lieu distant, s'arrête au chantier.
#[test]
fn rien_de_ce_pc_ne_change_depuis_un_lieu_distant() {
    let mut b = simule();
    let ailleurs = Origine::de(FENETRE, Montre::Ailleurs);
    let mut suites = b
        .chantier
        .supprimer(ailleurs, vec![r"C:\a\x".into()], false);
    suites.extend(b.chantier.couper(ailleurs, vec![r"C:\a\x".into()]));
    suites.extend(b.au_repos());
    assert_eq!(avis(&suites).len(), 2, "{:?}", avis(&suites));
    assert!(b.fictif.demandes.borrow().is_empty());
    assert!(b.fictif.presse_papiers.borrow().is_none());
    assert_eq!(retenues(), 2);
}

/// Ce qui ne prend rien sur ce PC part sans relecture : chaque demande arrive aux faux lieux, où l'hôte n'est pas.
#[test]
fn une_demande_sans_element_de_ce_pc_part_aussi() {
    let nom = |nom: &str| NomDistant::new(nom).unwrap();
    let (de, noms) = (lieu(), vec![nom("x")]);
    let demandes = [
        DemandeDistante::Creer {
            dans: de.clone(),
            nom: nom("x"),
            dossier: true,
        },
        DemandeDistante::Renommer {
            dans: de.clone(),
            nom: nom("x"),
            nouveau: nom("y"),
        },
        DemandeDistante::Deplacer {
            de: de.clone(),
            noms: noms.clone(),
            vers: CheminDistant::new("/srv").unwrap(),
        },
        DemandeDistante::Supprimer {
            de,
            noms,
            quoi: AEffacer::default(),
        },
    ];
    for demande in demandes {
        let mut d = sur_disque();
        let dite = format!("{demande:?}");
        let ailleurs = Origine::de(FENETRE, Montre::Ailleurs);
        let mut suites =
            (d.chantier()).agir_sur_des_resultats(ailleurs, Demande::Distante(demande));
        suites.extend(d.banc.au_repos());
        let dits = gardes(&suites);
        assert!(
            dits.len() == 1 && !dits[0].contains("pas encore"),
            "{dite} : {dits:?}"
        );
    }
    // Rien à envoyer : rien ne part.
    let mut b = simule();
    let vide = Demande::Distante(DemandeDistante::Envoyer {
        sources: Vec::new(),
        vers: lieu(),
        si_pris: SiPris::default(),
        cites: Vec::new(),
        attendus: Vec::new(),
        recreer: false,
        nuage_accepte: false,
    });
    assert!(b.chantier.agir_sur_des_resultats(FENETRE, vide).is_empty());
}
