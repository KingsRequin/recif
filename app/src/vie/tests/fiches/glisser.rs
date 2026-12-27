//! Le glisser depuis une page, et vers elle.

use recif_core::depot::EffetsDepot;
use recif_ui::ActionUi;

use super::*;
use crate::liaison::depot::essayer_un_glisse;

const RIEN: Touches = Touches {
    ctrl: false,
    maj: false,
    alt: false,
    droit: false,
};
const MAJ: Touches = Touches { maj: true, ..RIEN };
const CTRL: Touches = Touches { ctrl: true, ..RIEN };
const DROIT: Touches = Touches {
    droit: true,
    ..RIEN
};

impl Essai {
    fn copie(&self, fiche: usize, dossier: &str) -> Demande {
        Demande::Copier {
            sources: vec![self.banc.chemin(FICHES[fiche])],
            dossier: self.reel(dossier),
        }
    }

    fn fiche(&self, rang: usize) -> (f32, f32) {
        centre_de(self.numero, Cote::Premier, rang)
    }

    fn en_face(&self) -> (f32, f32) {
        vide_de(self.numero, Cote::Second)
    }
}

/// Windows ne laisse à la cible aucun autre effet que ceux-là : l'Explorateur non plus ne peut pas déplacer.
#[test]
fn ce_qui_part_d_une_page_ne_permet_pas_le_deplacement() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER, FICHIER, PARTI]);
    e.geste(|p| p.invoke_glisser_ligne(UN, DOSSIER, false));
    let glisses = e.fictif.glisses.take();
    assert_eq!(glisses.len(), 1);
    assert_eq!(glisses[0].permis, EffetsDepot::SANS_DEPLACER);
    // Celle qui n'est pas là n'a rien à donner.
    let la = [FICHES[0], FICHES[2]].map(|n| e.banc.chemin(n));
    assert_eq!(glisses[0].chemins, la);
}

#[test]
fn une_fiche_qui_n_est_pas_la_ne_part_pas_et_le_dit() {
    let e = Essai::neuf();
    e.geste(|p| p.invoke_glisser_ligne(UN, PARTI, false));
    assert!(e.fictif.glisses.borrow().is_empty());
    let phrase = "« parti » est introuvable : sa fiche reste sur la page.";
    assert_eq!(e.avis(), phrase);
    assert_eq!(e.fiches(), FICHES);
}

#[test]
fn vers_un_dossier_une_fiche_se_copie_et_maj_se_refuse() {
    let e = Essai::neuf();
    e.glisser(DOSSIER, e.en_face(), RIEN);
    assert_eq!(e.demandes(), [e.copie(0, "c")]);
    e.oublier();
    e.glisser(DOSSIER, e.en_face(), CTRL);
    assert_eq!(e.demandes(), [e.copie(0, "c")]);
    e.oublier();
    e.glisser(DOSSIER, e.en_face(), MAJ);
    assert!(e.demandes().is_empty(), "{:?}", e.demandes());
    assert_eq!(e.fiches(), FICHES);
}

#[test]
fn le_menu_du_bouton_droit_ne_propose_pas_de_deplacer() {
    let e = Essai::neuf();
    e.glisser(DOSSIER, e.en_face(), DROIT);
    let lignes = e.ui.get_menu_actions();
    let actions: Vec<ActionUi> = slint::Model::iter(&lignes)
        .filter(|l| !l.separateur)
        .map(|l| l.action)
        .collect();
    assert_eq!(actions, [ActionUi::CopierIci, ActionUi::AbandonnerDepot]);
    // Même choisi, il ne déplace rien.
    e.ui.invoke_choisir_action(ActionUi::DeplacerIci);
    e.tourner();
    assert!(!e.demandes().iter().any(est_destructrice));
}

#[test]
fn sur_une_autre_fiche_ou_dans_le_vide_l_ordre_change() {
    let e = Essai::neuf();
    let [a, b, c, d] = FICHES;
    let vide = vide_de(e.numero, Cote::Premier);
    let cas = [
        (0, e.fiche(1), [b, a, c, d], "vers la suivante"),
        (0, e.fiche(2), [b, c, a, d], "vers l'avant-dernière"),
        (2, e.fiche(0), [c, a, b, d], "vers la première"),
        (
            0,
            e.fiche(3),
            [b, c, d, a],
            "vers une fiche qui n'est pas là",
        ),
        (1, vide, [a, c, d, b], "dans le vide : à la fin"),
        (2, e.fiche(2), FICHES, "sur elle-même"),
    ];
    for (rang, vers, attendu, quoi) in cas {
        for touches in [RIEN, CTRL, DROIT] {
            e.glisser(rang, vers, touches);
            assert_eq!(e.fiches(), attendu, "{quoi}, {touches:?}");
            assert!(e.demandes().is_empty(), "{quoi} : {:?}", e.demandes());
            e.texte("z", true, false);
            e.remettre();
        }
    }
}

/// Le choix entier se range, ensemble, une seule annulation pour lui.
#[test]
fn plusieurs_fiches_se_rangent_ensemble() {
    let e = Essai::neuf();
    let [a, b, c, d] = FICHES;
    e.choisir(&[DOSSIER, FICHIER, PARTI]);
    e.glisser(DOSSIER, e.fiche(1), RIEN);
    assert_eq!(e.fiches(), [b, a, c, d]);
    e.texte("z", true, false);
    assert_eq!(e.fiches(), FICHES);
}

/// Filtrée, la page range devant la fiche visée, à son vrai rang.
#[test]
fn l_ordre_change_dans_la_page_pas_dans_la_liste_filtree() {
    let e = Essai::neuf();
    let [a, b, c, d] = FICHES;
    // Restent « projet » et « note.txt ».
    e.geste(|p| p.invoke_chercher(UN, false));
    e.geste(|p| p.invoke_filtrer(UN, "o".into()));
    e.glisser(0, e.fiche(1), RIEN);
    assert_eq!(e.fiches(), [b, c, a, d]);
}

/// Un fichier venu d'ailleurs, lâché sur une fiche de dossier, s'y écrit, comme sur tout dossier ; sur le
/// reste de la page, rien ne s'écrit (`depots.rs` dit ce qui s'y ajoute).
#[test]
fn ce_qui_vient_d_ailleurs_entre_dans_une_fiche_de_dossier() {
    let e = Essai::neuf();
    let lacher = |(x, y): (f32, f32)| {
        essayer_un_glisse(e.numero, x, y, Some(false));
        e.tourner();
    };
    lacher(e.fiche(PARTI as usize));
    lacher(e.fiche(FICHIER as usize));
    lacher(vide_de(e.numero, Cote::Premier));
    assert!(e.demandes().is_empty());
    lacher(e.fiche(0));
    let [Demande::Copier { dossier, .. }] = &e.demandes()[..] else {
        panic!("{:?}", e.demandes());
    };
    assert_eq!(*dossier, e.banc.chemin(FICHES[0]));
    assert_eq!(e.fiches(), FICHES);
}

/// La même page dans les deux panneaux : lâcher d'un côté à l'autre range, sans rien écrire dans la fiche.
#[test]
fn d_un_panneau_a_l_autre_la_meme_page_se_range() {
    let e = Essai::neuf();
    let [a, b, c, d] = FICHES;
    e.geste(|p| p.invoke_activer_onglet(CoteUi::Second, 1));
    e.geste(|p| p.invoke_prendre(UN));
    let vers = centre_de(e.numero, Cote::Second, 1);
    e.glisser(0, vers, RIEN);
    assert_eq!(e.fiches(), [b, a, c, d]);
    assert!(e.demandes().is_empty());
}
