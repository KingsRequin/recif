//! Le dépôt d'un glissé (le vrai hôte de la cible OLE, sans OLE) : un fichier d'un autre disque,
//! déposé sous les deux lignes, dans le dossier montré ; les opérations sont simulées.

use super::*;

/// Sous les lignes de `Photos/` et `notes.txt` : le dossier montré reçoit le dépôt.
const SOUS_LES_LIGNES: &str = "[300.0, 200.0]";

#[test]
fn un_depot_se_fait_et_se_dit_dans_la_barre_d_etat() {
    let essai = Essai::nouveau();
    let rien = essai.apres("depot-rien", r#"{ attendre = 300 }"#);
    let depose = essai.apres(
        "depot-fait",
        &format!(r#"{{ depot = {SOUS_LES_LIGNES} }}, {{ attendre = 300 }}"#),
    );
    assert!(
        depose.barre_d_etat() != rien.barre_d_etat(),
        "le dépôt ne s'est pas fait : les essais suivants ne prouveraient rien"
    );
}

#[test]
fn un_nom_refuse_retient_le_depot_meme_fenetre_inactive() {
    // Le glissé vient d'une autre appli : la fenêtre est inactive, le focus n'est plus au champ
    // (`focus-ailleurs` vrai). Le dépôt valide le nom saisi ; refusé, rien n'est déposé, la
    // bulle reste, et au retour dans la fenêtre le champ a toujours le clavier (R215).
    let essai = Essai::nouveau();
    const SAISI: &str = r#"{ choisir = "Photos" }, { touche = "F2" }, { saisie = "NOTES.TXT" }"#;
    let entree = essai.apres(
        "depot-refus-entree",
        &format!(r#"{SAISI}, {{ touche = "Entree" }}, {{ saisie = "2" }}"#),
    );
    let depot = essai.apres(
        "depot-refus",
        &format!(
            r#"{SAISI}, {{ active = false }}, {{ depot = {SOUS_LES_LIGNES} }},
               {{ attendre = 300 }}, {{ active = true }}, {{ saisie = "2" }}"#
        ),
    );
    assert!(
        depot.barre_d_etat() == entree.barre_d_etat(),
        "le dépôt a eu lieu malgré le nom refusé"
    );
    assert!(
        depot.sous_l_adresse() == entree.sous_l_adresse(),
        "le nom refusé a été abandonné, ou le champ n'a pas repris le clavier"
    );

    // Un nom libre, lui, est validé par le même dépôt, qui se fait ensuite.
    const LIBRE: &str = r#"{ choisir = "Photos" }, { touche = "F2" }, { saisie = "Albums" },
                           { active = false }"#;
    let sans_depot = essai.apres(
        "depot-libre-sans",
        &format!(r#"{LIBRE}, {{ attendre = 300 }}"#),
    );
    let libre = essai.apres(
        "depot-libre",
        &format!(r#"{LIBRE}, {{ depot = {SOUS_LES_LIGNES} }}, {{ attendre = 300 }}"#),
    );
    assert!(
        libre.sous_l_adresse() != sans_depot.sous_l_adresse(),
        "le dépôt n'a ni validé le nom libre ni déposé"
    );
}

#[test]
fn un_depot_sous_la_boite_n_a_pas_lieu() {
    let essai = Essai::nouveau();
    const BOITE: &str = r#"{ choisir = "notes.txt" }, { touche = "Suppr", maj = true }"#;
    let ouverte = essai.apres("depot-boite", &format!(r#"{BOITE}, {{ attendre = 300 }}"#));
    let depot = essai.apres(
        "depot-boite-depot",
        &format!(r#"{BOITE}, {{ depot = {SOUS_LES_LIGNES} }}, {{ attendre = 300 }}"#),
    );
    assert!(
        depot.sous_l_adresse() == ouverte.sous_l_adresse(),
        "le dépôt a eu lieu sous la boîte"
    );
}

#[test]
fn le_menu_du_bouton_droit_depose_ou_ne_fait_rien() {
    // Déposé au bouton droit, rien n'est fait avant le choix (R217) ; « Copier ici » copie,
    // Échap ferme le menu sans rien faire.
    let essai = Essai::nouveau();
    const DROIT: &str = r#"{ depot_droit = [300.0, 200.0] }, { attendre = 300 }"#;
    let rien = essai.apres("depot-droit-rien", r#"{ attendre = 300 }"#);
    let ouvert = essai.apres("depot-droit", DROIT);
    let echap = essai.apres(
        "depot-droit-echap",
        &format!(r#"{DROIT}, {{ touche = "Echap" }}, {{ attendre = 300 }}"#),
    );
    // « Copier ici », la deuxième ligne du menu ouvert au point du dépôt.
    let copie = essai.apres(
        "depot-droit-copie",
        &format!(r#"{DROIT}, {{ clic = [360.0, 252.0] }}, {{ attendre = 300 }}"#),
    );
    let fait = essai.apres(
        "depot-droit-fait",
        &format!(r#"{{ depot = {SOUS_LES_LIGNES} }}, {{ attendre = 300 }}"#),
    );
    assert!(
        ouvert.sous_l_adresse() != rien.sous_l_adresse(),
        "pas de menu"
    );
    assert!(
        ouvert.barre_d_etat() == rien.barre_d_etat(),
        "le dépôt s'est fait avant le choix"
    );
    assert!(
        echap.sous_l_adresse() == rien.sous_l_adresse(),
        "Échap n'a pas fermé le menu sans rien faire"
    );
    assert!(
        copie.sous_l_adresse() == fait.sous_l_adresse(),
        "« Copier ici » n'a pas copié comme le bouton gauche"
    );
}

#[test]
fn le_menu_du_depot_se_ferme_seul_apres_une_minute_fenetre_inactive() {
    // R220 : la garde du menu ne tourne que fenêtre inactive, et une minute sans réponse le
    // ferme sans rien faire. Le délai passe par l'horloge du rendu : aucune attente réelle.
    let essai = Essai::nouveau();
    const DROIT: &str = r#"{ depot_droit = [300.0, 200.0] }, { attendre = 300 }"#;
    const PART: &str = r#"{ active = false }, { attendre = 300 }"#;
    let ouvert = essai.apres("garde-ouvert", &format!("{DROIT}, {PART}"));
    let sans_menu = essai.apres(
        "garde-sans-menu",
        &format!("{PART}, {{ attendre = 61000 }}"),
    );
    let presque = essai.apres(
        "garde-presque",
        &format!("{DROIT}, {PART}, {{ attendre = 58000 }}"),
    );
    let minute = essai.apres(
        "garde-minute",
        &format!("{DROIT}, {PART}, {{ attendre = 61000 }}"),
    );
    let active = essai.apres(
        "garde-active",
        &format!("{DROIT}, {{ attendre = 61000 }}, {PART}"),
    );
    // Revenue, la fenêtre arrête sa garde (30 s active dépassent la minute commencée) ;
    // repartie, elle recommence sa minute : 40 s + 40 s inactive ne la ferment pas.
    let reprise = essai.apres(
        "garde-reprise",
        &format!(
            r#"{DROIT}, {PART}, {{ attendre = 40000 }}, {{ active = true }},
               {{ attendre = 30000 }}, {PART}, {{ attendre = 40000 }}"#
        ),
    );
    assert!(
        ouvert.sous_l_adresse() != sans_menu.sous_l_adresse(),
        "pas de menu"
    );
    assert!(
        presque.sous_l_adresse() == ouvert.sous_l_adresse(),
        "le menu s'est fermé avant la minute"
    );
    assert!(
        minute.sous_l_adresse() == sans_menu.sous_l_adresse(),
        "après une minute sans réponse, le menu n'est pas fermé, ou il a déposé"
    );
    assert!(
        active.sous_l_adresse() == ouvert.sous_l_adresse(),
        "fenêtre active, la garde a fermé le menu"
    );
    assert!(
        reprise.sous_l_adresse() == ouvert.sous_l_adresse(),
        "au retour de la fenêtre, la garde ne s'est pas arrêtée"
    );
}
