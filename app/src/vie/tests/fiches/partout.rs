//! « Partout », ouvert depuis une page : la liste montre alors de vrais éléments, même ceux dont la page a
//! une fiche. Un geste y agit sur eux, comme dans leur dossier ; de retour sur la page, sur la seule fiche.

use recif_core::depot::EffetsDepot;
use recif_sys::donnees::Fichiers;

use super::*;
use crate::liaison::essais::rang_de;

/// Un résultat qui est aussi une fiche de la page, et un qui n'en est pas.
const RESULTATS: [&str; 2] = [FICHES[2], SEUL];

impl Essai {
    fn choisir_l_element(&self, nom: &str) -> i32 {
        let chemin = self.banc.chemin(nom);
        let rang =
            rang_de(self.numero, &chemin).unwrap_or_else(|| panic!("{nom} ne se montre pas"));
        self.choisir(&[rang]);
        assert_eq!(chemins_choisis(self.numero), [chemin]);
        rang
    }

    fn partout_sur(&self, nom: &str) -> i32 {
        self.remettre();
        self.partout();
        assert_eq!(liste_montree(self.numero, None), Liste::PartoutDUnePage);
        self.choisir_l_element(nom)
    }

    /// De retour sur la page, où ce fichier est choisi.
    fn revenir_a_la_page(&self) {
        self.geste(|p| p.invoke_fermer_recherche(UN));
        assert!(self.sur_la_page());
        self.choisir_l_element(FICHES[2]);
        self.oublier();
    }
}

#[test]
fn f2_dans_partout_renomme_le_vrai_element() {
    let e = Essai::neuf();
    for nom in RESULTATS {
        e.partout_sur(nom);
        e.touche(Key::F2);
        // Les règles de Windows sont de retour.
        e.geste(|p| p.invoke_valider_nom(UN, "a/b".into()));
        assert_ne!(e.ui.get_rang_edite(), -1, "{nom} : le champ reste ouvert");
        e.geste(|p| p.invoke_valider_nom(UN, "neuf.txt".into()));
        let renommer = Demande::Renommer {
            chemin: e.banc.chemin(nom),
            nom: "neuf.txt".into(),
        };
        assert_eq!(e.demandes(), [renommer], "{nom}");
        assert_eq!(e.nom(FICHIER), None, "la fiche n'a pas pris de nom");
    }
    e.partout_sur(FICHES[2]);
    e.revenir_a_la_page();
    e.touche(Key::F2);
    e.geste(|p| p.invoke_valider_nom(UN, "a/b".into()));
    assert_eq!(e.nom(FICHIER).as_deref(), Some("a/b"));
    assert!(e.demandes().is_empty());
}

/// Une fiche introuvable garde son chemin, mais ce nom est libre sur le disque.
#[test]
fn le_nom_d_une_fiche_introuvable_n_est_pas_pris() {
    let e = Essai::neuf();
    e.partout_sur(SEUL);
    e.touche(Key::F2);
    e.geste(|p| p.invoke_valider_nom(UN, "parti".into()));
    let renommer = Demande::Renommer {
        chemin: e.banc.chemin(SEUL),
        nom: "parti".into(),
    };
    assert_eq!(e.demandes(), [renommer]);
}

#[test]
fn suppr_dans_partout_supprime_le_vrai_element() {
    let e = Essai::neuf();
    let suppr = char::from(Key::Delete).to_string();
    for nom in RESULTATS {
        let cibles = vec![e.banc.chemin(nom)];
        e.partout_sur(nom);
        e.touche(Key::Delete);
        let corbeille = Demande::Corbeille {
            cibles: cibles.clone(),
        };
        assert_eq!(e.demandes(), [corbeille], "{nom}");
        e.partout_sur(nom);
        e.texte(&suppr, false, true);
        assert!(e.boite_ouverte(), "{nom}");
        assert!(e.demandes().is_empty());
        e.confirmer();
        assert_eq!(e.demandes(), [Demande::Supprimer { cibles }], "{nom}");
        assert_eq!(e.fiches(), FICHES, "la page n'a rien perdu");
    }
    for maj in [false, true] {
        e.partout_sur(FICHES[2]);
        e.revenir_a_la_page();
        e.texte(&suppr, false, maj);
        assert_eq!(e.fiches(), [FICHES[0], FICHES[1], FICHES[3]]);
        assert!(!e.boite_ouverte());
        assert!(e.demandes().is_empty());
    }
}

#[test]
fn ctrl_x_dans_partout_coupe_le_vrai_element() {
    let e = Essai::neuf();
    for nom in RESULTATS {
        e.partout_sur(nom);
        e.texte("x", true, false);
        let coupes = Fichiers {
            chemins: vec![e.banc.chemin(nom)],
            coupes: true,
            d_ailleurs: false,
        };
        assert_eq!(*e.fictif.presse_papiers.borrow(), Some(coupes), "{nom}");
    }
    e.partout_sur(FICHES[2]);
    e.revenir_a_la_page();
    e.texte("x", true, false);
    assert_eq!(*e.fictif.presse_papiers.borrow(), None);
}

/// Un résultat choisi n'existe plus : la relecture le retire de la liste, dont les rangs changent. L'image reste
/// celle de l'élément tenu ; s'il est lui-même parti, celle de ce qui glisse.
#[test]
fn l_image_du_glisser_ne_prend_pas_celle_du_voisin() {
    let e = Essai::neuf();
    let image = |choisis: &[&str], parti: Option<&str>, tenu: &str| {
        e.remettre();
        e.fictif.glisses.take();
        e.partout();
        let rang = |nom: &str| rang_de(e.numero, &e.banc.chemin(nom)).unwrap();
        let rangs: Vec<i32> = choisis.iter().map(|nom| rang(nom)).collect();
        let tenu = rang(tenu);
        e.choisir(&rangs);
        if let Some(parti) = parti {
            fs::remove_dir(e.banc.chemin(parti)).unwrap();
        }
        e.geste(|p| p.invoke_glisser_ligne(UN, tenu, false));
        if let Some(parti) = parti {
            fs::create_dir(e.banc.chemin(parti)).unwrap();
        }
        let mut glisses = e.fictif.glisses.take();
        let glisse = glisses.pop().expect("il part");
        assert_eq!(glisse.chemins, [e.banc.chemin(SEUL)]);
        glisse.image.expect("jamais l'image vide de Windows")
    };
    let attendue = image(&[SEUL], None, SEUL);
    let deux = [FICHES[1], SEUL];
    for tenu in deux {
        let vue = image(&deux, Some(FICHES[1]), tenu);
        assert!(vue == attendue, "{tenu} tenu");
    }
}

#[test]
fn glisser_depuis_partout_deplace_le_vrai_element() {
    let e = Essai::neuf();
    let en_face = || vide_de(e.numero, Cote::Second);
    for nom in RESULTATS {
        let rang = e.partout_sur(nom);
        e.glisser(rang, en_face(), Touches::default());
        assert_eq!(e.fictif.glisses.borrow()[0].permis, EffetsDepot::TOUS);
        let deplacer = Demande::Deplacer {
            sources: vec![e.banc.chemin(nom)],
            dossier: e.reel("c"),
        };
        assert_eq!(e.demandes(), [deplacer], "{nom}");
    }
    e.partout_sur(FICHES[2]);
    e.revenir_a_la_page();
    e.glisser(FICHIER, en_face(), Touches::default());
    let permis = e.fictif.glisses.borrow()[0].permis;
    assert_eq!(permis, EffetsDepot::SANS_DEPLACER);
    let copier = Demande::Copier {
        sources: vec![e.banc.chemin(FICHES[2])],
        dossier: e.reel("c"),
    };
    assert_eq!(e.demandes(), [copier]);
}
