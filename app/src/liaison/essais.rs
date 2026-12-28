//! Ce que les essais lisent d'une fenêtre.

use super::avis::GesteDit;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use recif_core::chrome::RectLogique;
use recif_core::disposition::Cote;
use recif_core::historique::Lieu;
use recif_ui::LigneUi;

pub(crate) use super::actions::vers_ui;
pub(crate) use super::attentes::rang_du_chemin as rang_de;
use super::boites::outil::essai::{self, Notes};
pub(crate) use super::boites::telephone::retour_du_telephone;
use super::{FENETRES, Liaison, agir};
use crate::actions::chantier::avec_chantier;

/// Dit `texte` quand plus aucune fenêtre n'est montrée.
pub(crate) fn dire_sans_fenetre(texte: String) {
    super::avis::dire_a(1, texte);
}

pub(super) fn lire<R>(numero: u64, f: impl FnOnce(&Liaison) -> R) -> R {
    let partage = FENETRES.with(|r| r.borrow().trouver(numero)).unwrap();
    let liaison = partage.borrow();
    f(&liaison)
}

pub(super) fn changer<R>(numero: u64, f: impl FnOnce(&mut Liaison) -> R) -> R {
    let partage = FENETRES.with(|r| r.borrow().trouver(numero)).unwrap();
    let mut liaison = partage.borrow_mut();
    f(&mut liaison)
}

/// La liste de ce côté se relit d'elle-même, comme à la demande de sa surveillance.
pub(crate) fn relire(numero: u64, cote: Cote) {
    changer(numero, |l| {
        l.nav.rangee_mut(cote).unwrap().panneau_mut().relire();
    });
}

/// L'avis `texte`, dont « Annuler » défait la dernière opération.
pub(crate) fn dire_la_derniere_operation(numero: u64, texte: &str) {
    let rang = avec_chantier(|c| c.dernier_rang()).flatten();
    let rang = rang.expect("une opération à défaire");
    changer(numero, |l| {
        l.dire(texte.to_owned());
        l.offrir_un_bouton(GesteDit::Operation(rang));
    });
}

/// Le chantier retire la question de cette opération.
pub(crate) fn retirer_la_question(numero: u64, operation: u64) {
    super::outils::archives::retirer(numero, operation);
}

/// Ouvre la boîte témoin d'un outil ; faux si une autre est ouverte.
pub(crate) fn ouvrir_une_boite_d_outil(numero: u64, notes: &Notes) -> bool {
    changer(numero, |l| essai::ouvrir(l, notes))
}

/// Voir [`essai::remplacer`].
pub(crate) fn remplacer_la_boite(numero: u64) {
    changer(numero, essai::remplacer);
}

/// Voir [`essai::repondre`].
pub(crate) fn repondre_a_la_boite(numero: u64, reste: bool) -> (bool, bool) {
    changer(numero, |l| essai::repondre(l, reste))
}

/// Fait `geste` sans que le menu ouvert se ferme, ni sache que l'onglet a changé d'endroit.
pub(crate) fn garder_le_menu(numero: u64, geste: impl FnOnce()) {
    let partage = FENETRES.with(|r| r.borrow().trouver(numero)).unwrap();
    let menu = partage.borrow_mut().menu_actions.take();
    geste();
    partage
        .borrow_mut()
        .remettre_le_menu(menu.expect("un menu"));
}

/// Ce que montre une liste, vu d'une page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Liste {
    /// Les fiches d'une page.
    Page,
    /// « Partout », ouvert depuis une page.
    PartoutDUnePage,
    Ailleurs,
}

/// La liste montrée de ce côté ; sans côté, celle du panneau actif.
pub(crate) fn liste_montree(numero: u64, cote: Option<Cote>) -> Liste {
    lire(numero, |l| {
        let panneau = match cote {
            Some(cote) => l.nav.rangee(cote).unwrap().panneau(),
            None => l.nav.panneau(),
        };
        match panneau.page_de_l_onglet() {
            Some(_) if panneau.en_partout() => Liste::PartoutDUnePage,
            Some(_) => Liste::Page,
            None => Liste::Ailleurs,
        }
    })
}

/// Le panneau actif montre « Partout ».
pub(crate) fn en_partout(numero: u64) -> bool {
    lire(numero, |l| l.nav.panneau().en_partout())
}

/// L'onglet montré va à ce lieu.
pub(crate) fn aller(numero: u64, lieu: Lieu) {
    changer(numero, |l| l.faire(|nav| nav.aller_a(lieu)));
}

/// Le nom de chaque élément choisi, même sans chemin.
pub(crate) fn noms_choisis(numero: u64) -> Vec<OsString> {
    lire(numero, |l| {
        let contenu = l.nav.panneau().contenu();
        let choisies = contenu.selection.choisies(contenu.entrees());
        choisies.map(|e| e.nom.clone()).collect()
    })
}

pub(crate) fn chemins_choisis(numero: u64) -> Vec<PathBuf> {
    lire(numero, Liaison::chemins_choisis)
}

/// Ce dont dépendent les actions du panneau actif.
pub(crate) fn contexte(numero: u64) -> crate::actions::Contexte {
    lire(numero, Liaison::contexte)
}

/// Les lignes du panneau de ce côté.
pub(crate) fn lignes_de(numero: u64, cote: Cote) -> Vec<LigneUi> {
    lire(numero, |l| l.vue(cote).unwrap().liste.lignes())
}

/// La version des entrées de la liste active, et où elle est défilée.
pub(crate) fn lecture_et_defilement(numero: u64) -> (u64, f32) {
    lire(numero, |l| {
        let liste = &l.vue(l.nav.actif()).unwrap().liste;
        (l.nav.panneau().contenu().version(), liste.haut())
    })
}

/// Les couleurs d'un panneau se cherchent.
pub(crate) fn cherche_des_etiquettes(numero: u64) -> bool {
    lire(numero, super::outils::etiquettes::cherche)
}

/// Une recherche des couleurs du premier panneau y est partie : la suivante attend.
pub(crate) fn a_cherche_des_etiquettes(numero: u64) -> bool {
    lire(numero, super::outils::etiquettes::a_cherche)
}

/// La liste active se met à plat, ou ne l'est plus.
pub(crate) fn basculer_la_vue_a_plat(numero: u64) {
    agir(numero, Liaison::basculer_la_vue_a_plat);
}

/// Le dossier que montre le panneau actif.
pub(crate) fn dossier_montre(numero: u64) -> Option<PathBuf> {
    lire(numero, |l| l.nav.panneau().dossier().map(Path::to_path_buf))
}

/// Les noms que montrent les fiches du panneau actif, dans l'ordre.
pub(crate) fn noms_des_fiches(numero: u64) -> Vec<String> {
    lire(numero, |l| {
        let contenu = l.nav.panneau().contenu();
        let fiches = contenu.entrees().iter();
        let noms = fiches.map(|e| contenu.fiche(&e.nom).unwrap().nom.clone());
        noms.collect()
    })
}

/// Une minuterie attend la fin du séjour dans le dossier montré.
pub(crate) fn sejour_en_cours(numero: u64) -> bool {
    lire(numero, |l| l.sejour.attend())
}

/// Combien d'images garde la liste du premier panneau.
pub(crate) fn images_gardees(numero: u64) -> usize {
    lire(numero, |l| {
        l.vues[0].as_ref().unwrap().liste.images_gardees()
    })
}

/// La liste du premier panneau attend encore une image, vue ou de la marge.
pub(crate) fn retenir_une_image(numero: u64, marge: bool) {
    agir(numero, move |l| {
        let vue = l.vues[0].as_mut().unwrap();
        vue.liste.retenir_une_image(marge);
    });
}

/// Donne ce nom à la fiche de `chemin`, comme son champ validé.
pub(crate) fn nommer(numero: u64, chemin: &Path, nom: &str) {
    let (chemin, nom) = (chemin.to_path_buf(), nom.to_owned());
    agir(numero, move |l| {
        let page = l.nav.panneau().page_de_la_liste().cloned().unwrap();
        l.nommer_la_fiche(&page, &chemin, &nom);
    });
}

/// Le chantier rend le nom d'un renommage que le disque a refusé.
pub(crate) fn reprendre_un_nom(numero: u64, chemin: &Path, nom: &Path) {
    let (chemin, nom) = (chemin.to_path_buf(), nom.to_path_buf());
    agir(numero, move |l| {
        l.reprendre_un_nom(&chemin, nom.as_os_str())
    });
}

/// La place de l'élément `rang` de cette liste, en pixels logiques de la fenêtre.
pub(crate) fn place_de(numero: u64, cote: Cote, rang: usize) -> RectLogique {
    lire(numero, |l| {
        let carte = l.carte_des_cibles(&l.ui.upgrade().unwrap());
        let panneau = carte.panneaux[cote.rang()].as_ref().unwrap();
        let (liste, place) = (panneau.liste.unwrap(), panneau.grille.place(rang));
        RectLogique {
            x: liste.x + panneau.retrait + place.x,
            y: liste.y - panneau.defilement + place.y,
            ..place
        }
    })
}

/// Le milieu de l'élément `rang` de cette liste, en pixels logiques de la fenêtre.
pub(crate) fn centre_de(numero: u64, cote: Cote, rang: usize) -> (f32, f32) {
    milieu(place_de(numero, cote, rang))
}

fn milieu(r: RectLogique) -> (f32, f32) {
    (r.x + r.largeur / 2.0, r.y + r.hauteur / 2.0)
}

/// Le milieu de la page de ce rang dans la barre latérale.
pub(crate) fn page_de_la_barre(numero: u64, rang: usize) -> (f32, f32) {
    lire(numero, |l| {
        milieu(l.carte_des_cibles(&l.ui.upgrade().unwrap()).pages[rang])
    })
}

/// Le milieu du lieu de ce rang dans la barre latérale.
pub(crate) fn lieu_de_la_barre(numero: u64, rang: usize) -> (f32, f32) {
    lire(numero, |l| {
        milieu(l.carte_des_cibles(&l.ui.upgrade().unwrap()).lieux[rang])
    })
}

/// Le milieu de cet onglet.
pub(crate) fn onglet_de(numero: u64, cote: Cote, rang: usize) -> (f32, f32) {
    lire(numero, |l| {
        let carte = l.carte_des_cibles(&l.ui.upgrade().unwrap());
        milieu(carte.panneaux[cote.rang()].as_ref().unwrap().onglets[rang])
    })
}

/// Un point du vide sous les éléments de cette liste.
pub(crate) fn vide_de(numero: u64, cote: Cote) -> (f32, f32) {
    lire(numero, |l| {
        let carte = l.carte_des_cibles(&l.ui.upgrade().unwrap());
        let liste = carte.panneaux[cote.rang()].as_ref().unwrap().liste.unwrap();
        (
            liste.x + liste.largeur / 2.0,
            liste.y + liste.hauteur - 40.0,
        )
    })
}

/// Les noms choisis, ou qui le seront dès qu'ils se liront, dans l'onglet montré.
pub(crate) fn attendus_de(numero: u64) -> Vec<std::ffi::OsString> {
    lire(numero, |l| l.nav.panneau().attendus())
}

/// La fenêtre `numero` va à `lieu`, dans le même onglet.
pub(crate) fn aller_pour_un_essai(numero: u64, lieu: recif_core::historique::Lieu) {
    agir(numero, |l| l.nav.panneau_mut().aller_a(lieu));
}

/// L'affichage de l'onglet montré de ce côté.
pub(crate) fn affichage_montre(numero: u64, cote: Cote) -> recif_core::vues::Affichage {
    lire(numero, |l| {
        l.nav.rangee(cote).unwrap().panneau().affichage()
    })
}

/// Les noms que montre le panneau actif, dans l'ordre.
pub(crate) fn noms_montres(numero: u64) -> Vec<OsString> {
    lire(numero, |l| {
        let contenu = l.nav.panneau().contenu();
        contenu.entrees().iter().map(|e| e.nom.clone()).collect()
    })
}

/// Pourquoi l'actif n'a pas pu lire son dossier.
pub(crate) fn erreur_montree(numero: u64) -> Option<recif_sys::liste::ErreurListe> {
    lire(numero, |liaison| liaison.nav.panneau().erreur)
}

pub(crate) fn peut_reculer(numero: u64) -> bool {
    lire(numero, |l| l.nav.panneau().historique.peut_reculer())
}

/// L'utilisateur choisit cette vue pour le dossier du panneau actif.
pub(crate) fn choisir_la_vue(numero: u64, genre: recif_core::vues::GenreVue) {
    super::vues::regler_l_affichage(numero, super::vues::Reglage::Vue(genre));
}

/// La liste des disques se relit, comme quand Windows dit qu'un disque est branché ou débranché.
pub(crate) fn relire_les_disques(numero: u64) {
    changer(numero, |l| l.barre.relire_disques());
}
