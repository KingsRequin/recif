//! Ce que fait chaque geste du clavier, des menus et du double-clic.

use recif_core::pages::{Couleur, Picto};
use recif_sys::donnees::Fichiers;
use recif_sys::menu_windows::Choix;

use super::*;

const AUTRE_ORDRE: [&str; 4] = [FICHES[0], FICHES[1], FICHES[3], FICHES[2]];

#[test]
fn suppr_retire_tout_le_choix_et_ctrl_z_le_rend_a_sa_place() {
    let e = Essai::neuf();
    for maj in [false, true] {
        e.choisir(&[DOSSIER, FICHIER, PARTI]);
        e.texte(&char::from(Key::Delete).to_string(), false, maj);
        assert_eq!(e.fiches(), [FICHES[1]], "maj : {maj}");
        assert_eq!(e.avis(), "3 éléments retirés de la page.");
        assert!(!e.boite_ouverte(), "rien ne s'efface");
        e.texte("z", true, false);
        assert_eq!(e.fiches(), FICHES);
        e.texte("z", true, false);
        assert_eq!(e.fiches(), FICHES, "une seule annulation pour tout");
    }
    assert!(e.demandes().is_empty());
}

#[test]
fn un_retrait_revient_dans_une_page_qui_a_change() {
    let e = Essai::neuf();
    e.choisir(&[FICHIER]);
    e.touche(Key::Delete);
    assert_eq!(e.fiches(), [FICHES[0], FICHES[1], FICHES[3]]);
    let partie = e.banc.chemin(FICHES[1]);
    pages::changer(|p| p.retirer(&IdPage::projets(), &[partie])).unwrap();
    e.tourner();
    e.texte("z", true, false);
    assert_eq!(e.fiches(), [FICHES[0], FICHES[2], FICHES[3]]);
}

#[test]
fn la_page_supprimee_entre_temps_ctrl_z_le_dit() {
    let e = Essai::neuf();
    // « Projets » ne se supprime pas.
    let racine = e.banc.chemin("");
    let creee = pages::changer(|p| {
        let page = p.creer("La mienne", Picto::Projets, Couleur::Systeme)?;
        p.ajouter(&page, [Element::nouveau(racine.join(FICHES[0]), true)]);
        Some(page)
    });
    let page = creee.unwrap().unwrap();
    let mut decrite = fenetre(&racine, &e.tenue);
    decrite.rangees[0].onglets[0] = OngletRetenu::Page { page: page.clone() };
    let decrite = Depart::Fenetre(FenetreDecrite::depuis(&decrite, None));
    liaison::suspendre(e.numero);
    e.tourner();
    liaison::recommencer(e.numero, decrite, false);
    e.tourner();
    e.choisir(&[DOSSIER]);
    e.touche(Key::Delete);
    assert_eq!(e.avis(), "1 élément retiré de la page.");
    pages::changer(|p| p.supprimer(&page)).unwrap();
    e.tourner();
    e.texte("z", true, false);
    assert_eq!(e.avis(), "Cette page n'existe plus : rien à y annuler.");
    e.texte("z", true, false);
    assert!(e.demandes().is_empty());
}

#[test]
fn f2_change_le_nom_affiche_et_lui_seul() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    e.touche(Key::F2);
    assert_eq!(e.ui.get_texte_edite(), "projet");
    // Ce que Windows refuserait à un vrai nom.
    e.geste(|p| p.invoke_valider_nom(UN, r#"Le <grand> projet : a/b ?"#.into()));
    assert_eq!(e.nom(DOSSIER).as_deref(), Some("Le <grand> projet : a/b ?"));
    assert_eq!(e.ui.get_rang_edite(), -1, "le champ est fermé");
    // Le champ rouvert montre ce nom.
    e.touche(Key::F2);
    assert_eq!(e.ui.get_texte_edite(), "Le <grand> projet : a/b ?");
    // Vidé, le vrai nom revient.
    e.geste(|p| p.invoke_valider_nom(UN, "".into()));
    assert_eq!(e.nom(DOSSIER), None);
    e.texte("z", true, false);
    assert!(e.nom(DOSSIER).is_some());
    e.texte("z", true, false);
    assert_eq!(e.nom(DOSSIER), None);
    assert_eq!(e.fiches(), FICHES);
    assert!(e.demandes().is_empty(), "{:?}", e.demandes());
}

/// Deux fiches du même nom : rien n'est « déjà pris » sur une page.
#[test]
fn une_fiche_prend_le_nom_d_une_autre() {
    let e = Essai::neuf();
    e.choisir(&[PARTI]);
    e.action(Action::Renommer);
    e.geste(|p| p.invoke_valider_nom(UN, "projet".into()));
    assert_eq!(e.nom(PARTI).as_deref(), Some("projet"));
}

/// Le nom se valide au clic dans un autre panneau : il va à la fiche où le champ s'est ouvert.
#[test]
fn le_nom_valide_en_partant_reste_celui_de_sa_page() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    e.touche(Key::F2);
    e.ui.set_texte_edite("Nouveau".into());
    e.geste(|p| p.invoke_prendre(CoteUi::Second));
    assert_eq!(e.nom(DOSSIER).as_deref(), Some("Nouveau"));
    assert!(e.demandes().is_empty());
}

#[test]
fn couper_deplacer_et_coller_se_refusent_avec_une_phrase() {
    let e = Essai::neuf();
    let ailleurs = Fichiers {
        chemins: vec![e.banc.chemin(r"e\x")],
        coupes: true,
        d_ailleurs: false,
    };
    e.choisir(&[DOSSIER]);
    let vrais = "Une page ne change rien aux vrais dossiers.";
    let arrivee = "Pas de dossier d'arrivée sur une page.";
    let f8 = char::from(Key::F8).to_string();
    let refus = [
        ("x", true, false, vrais),
        (f8.as_str(), false, false, vrais),
        ("v", true, false, arrivee),
        ("n", true, true, arrivee),
    ];
    for (texte, ctrl, maj, phrase) in refus {
        e.fictif.presse_papiers.replace(Some(ailleurs.clone()));
        e.action(Action::CopierChemin);
        e.fictif.presse_papiers.replace(Some(ailleurs.clone()));
        e.texte(texte, ctrl, maj);
        assert_eq!(e.avis(), phrase, "{texte}");
        assert_eq!(*e.fictif.presse_papiers.borrow(), Some(ailleurs.clone()));
    }
    assert_eq!(e.fiches(), FICHES);
    assert!(e.demandes().is_empty());
}

#[test]
fn ctrl_c_copie_et_f7_copie_en_face() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    e.texte("c", true, false);
    let pose = e.fictif.presse_papiers.borrow().clone().unwrap();
    assert_eq!(pose.chemins, [e.banc.chemin(FICHES[0])]);
    assert!(!pose.coupes);
    e.touche(Key::F7);
    let copie = Demande::Copier {
        sources: vec![e.banc.chemin(FICHES[0])],
        dossier: e.reel("c"),
    };
    assert_eq!(e.demandes(), [copie]);
}

#[test]
fn entree_ouvre_le_dossier_dans_l_onglet_et_le_fichier_par_son_programme() {
    let e = Essai::neuf();
    e.geste(|p| p.invoke_ouvrir_ligne(UN, FICHIER));
    let lances = e.fictif.lances.take();
    let note = e.banc.chemin(FICHES[2]);
    assert_eq!(lances, [exterieur::Programme::Ouvrir(note)]);
    assert!(e.sur_la_page());
    e.choisir(&[DOSSIER]);
    e.touche(Key::Return);
    assert!(!e.sur_la_page());
}

/// Un dossier qui n'est plus là, ou dont le disque se tait : une phrase, et l'onglet reste sur la page.
#[test]
fn rien_ne_part_vers_une_fiche_qui_n_est_pas_la() {
    let e = Essai::neuf();
    e.choisir(&[PARTI]);
    let phrase = "« parti » est introuvable : sa fiche reste sur la page.";
    let double_clic = || e.geste(|p| p.invoke_ouvrir_ligne(UN, PARTI));
    let gestes: [(&str, &dyn Fn()); 7] = [
        ("double-clic", &double_clic),
        ("Entrée", &|| e.touche(Key::Return)),
        ("Ouvrir", &|| e.action(Action::Ouvrir)),
        ("nouvel onglet", &|| e.action(Action::OuvrirNouvelOnglet)),
        ("en face", &|| e.action(Action::OuvrirEnFace)),
        ("Claude Code", &|| e.action(Action::ClaudeCode)),
        ("Codex", &|| e.action(Action::Codex)),
    ];
    for (nom, geste) in gestes {
        // L'avis d'avant part.
        e.choisir(&[DOSSIER]);
        e.choisir(&[PARTI]);
        geste();
        assert_eq!(e.avis(), phrase, "{nom}");
        assert!(e.sur_la_page(), "{nom}");
        assert!(e.fictif.lances.borrow().is_empty(), "{nom}");
    }
    e.fictif.retenir_les_relectures.set(true);
    e.remettre();
    e.geste(|p| p.invoke_ouvrir_ligne(UN, DOSSIER));
    let attend = "Le disque de « projet » n'a pas encore répondu : réessayez dans un instant.";
    assert_eq!(e.avis(), attend);
    assert!(e.sur_la_page());
}

/// Les verbes de Windows que Récif reprend, sur une fiche.
#[test]
fn le_menu_de_windows_n_atteint_pas_le_vrai_dossier() {
    let e = Essai::neuf();
    let choisir = |rang, verbe: &str, maj| {
        let verbe = verbe.to_owned();
        (e.fictif.choix_du_menu).replace(Some(Choix::Verbe { verbe, maj }));
        e.geste(|p| p.invoke_menu_ligne(UN, rang, 10.0, 10.0, true));
    };
    for verbe in ["delete", "windows.delete", "windows.recycle"] {
        choisir(DOSSIER, verbe, false);
        assert_eq!(e.fiches(), FICHES[1..], "{verbe}");
        e.remettre();
    }
    choisir(DOSSIER, "delete", true);
    assert_eq!(e.fiches(), FICHES[1..]);
    assert!(!e.boite_ouverte());
    e.remettre();
    for verbe in ["cut", "windows.cut", "moveto", "windows.moveto", "format"] {
        choisir(AUTRE, verbe, false);
        let phrase = "Une page ne change rien aux vrais dossiers.";
        assert_eq!(e.avis(), phrase, "{verbe}");
        assert!(e.fictif.presse_papiers.borrow().is_none(), "{verbe}");
        e.remettre();
    }
    for verbe in ["rename", "windows.rename"] {
        choisir(DOSSIER, verbe, false);
        e.geste(|p| p.invoke_valider_nom(UN, "Vu".into()));
        assert_eq!(e.nom(DOSSIER).as_deref(), Some("Vu"), "{verbe}");
        e.remettre();
    }
    assert!(e.demandes().is_empty());
}

/// Des éléments coupés ailleurs se collent dans une fiche de dossier comme dans tout dossier.
#[test]
fn coller_dans_une_fiche_de_dossier_y_deplace_ce_qui_a_ete_coupe_ailleurs() {
    let e = Essai::neuf();
    let coupe = e.banc.chemin(r"e\x");
    e.fictif.presse_papiers.replace(Some(Fichiers {
        chemins: vec![coupe.clone()],
        coupes: true,
        d_ailleurs: false,
    }));
    (e.fictif.choix_du_menu).replace(Some(Choix::Verbe {
        verbe: "paste".into(),
        maj: false,
    }));
    e.geste(|p| p.invoke_menu_ligne(UN, DOSSIER, 10.0, 10.0, true));
    let attendue = Demande::Deplacer {
        sources: vec![coupe],
        dossier: e.banc.chemin(FICHES[0]),
    };
    assert_eq!(e.demandes(), [attendue]);
}

/// Le geste part d'une page, l'utilisateur est ailleurs quand il s'accomplit ; et l'inverse.
#[test]
fn le_geste_reste_celui_du_panneau_vise() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    let ui = &e.ui;
    ui.invoke_choisir_action(vers_ui(Action::Supprimer));
    ui.global::<Panneaux>().invoke_prendre(CoteUi::Second);
    e.tourner();
    assert_eq!(e.fiches(), FICHES[1..]);
    // Le dossier en face est vide : Suppr n'y a rien à faire, et ne va pas à la page d'à côté.
    e.touche(Key::Delete);
    assert_eq!(e.fiches(), FICHES[1..]);
    assert!(e.demandes().is_empty());
}

/// Leur fichier tenu par un autre programme, un geste dit que rien n'a changé.
#[test]
fn tant_que_les_pages_ne_se_lisent_pas_un_geste_le_dit() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    pages::tenues_par_un_autre();
    // Refusé, chaque geste le dit : le second sans un mot semblerait perdu.
    for _ in 0..2 {
        e.touche(Key::Delete);
        assert_eq!(e.avis(), pages::PAS_ENCORE_LUES);
        // L'avis part.
        e.geste(|p| p.invoke_prendre(CoteUi::Second));
        e.geste(|p| p.invoke_prendre(UN));
        assert_eq!(e.avis(), "");
    }
}

/// Le même refus pour Ctrl+Z, que le journal garde : il se dit à chaque fois, et le geste se défait ensuite.
#[test]
fn ctrl_z_refuse_par_les_pages_le_dit_a_chaque_fois() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    e.touche(Key::Delete);
    let lues = pages::avec(Clone::clone).unwrap();
    pages::tenues_par_un_autre();
    for _ in 0..2 {
        e.texte("z", true, false);
        assert_eq!(e.avis(), pages::PAS_ENCORE_LUES);
        e.geste(|p| p.invoke_prendre(CoteUi::Second));
        e.geste(|p| p.invoke_prendre(UN));
        assert_eq!(e.avis(), "");
    }
    pages::lues(lues);
    e.texte("z", true, false);
    assert_eq!(e.fiches(), FICHES);
}

/// Ctrl+Z sur un geste dont il ne reste rien à défaire : il le dit, au lieu de sembler sourd.
#[test]
fn ctrl_z_sans_rien_a_defaire_le_dit() {
    let e = Essai::neuf();
    let projet = e.banc.chemin(FICHES[0]);
    let nommer = || liaison::essais::nommer(e.numero, &projet, "Autre");
    let retirer = || {
        pages::changer(|p| p.retirer(&IdPage::projets(), std::slice::from_ref(&projet))).unwrap()
    };
    // Une phrase vraie dans les deux cas : la fiche est partie, ou elle a suivi son élément.
    let partie = "Son nom d'avant ne peut pas revenir : la fiche a quitté la page, \
                  ou son élément a changé de place.";
    nommer();
    e.tourner();
    retirer().unwrap();
    e.tourner();
    e.texte("z", true, false);
    assert_eq!(e.avis(), partie);
    // L'élément a changé de chemin : sa fiche l'a suivi, sous un autre.
    e.remettre();
    nommer();
    e.tourner();
    e.banc.deplacer(&[(FICHES[0], r"a\renomme")]);
    e.tourner();
    e.texte("z", true, false);
    assert_eq!(e.avis(), partie);
    // Une fiche retirée, puis remise par un autre chemin.
    e.remettre();
    e.choisir(&[DOSSIER]);
    e.touche(Key::Delete);
    pages::changer(|p| p.ajouter(&IdPage::projets(), [Element::nouveau(&projet, true)])).unwrap();
    e.tourner();
    e.texte("z", true, false);
    let deja = "Rien à annuler : la page est déjà comme avant ce geste.";
    assert_eq!(e.avis(), deja);
}

/// L'ordre du journal est celui des gestes, pages et opérations mêlées.
#[test]
fn ctrl_z_remonte_les_gestes_de_page_parmi_les_operations() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    e.touche(Key::F7);
    e.glisser(
        FICHIER,
        centre_de(e.numero, Cote::Premier, 3),
        Touches::default(),
    );
    assert_eq!(e.fiches(), AUTRE_ORDRE);
    e.choisir(&[DOSSIER]);
    e.touche(Key::Delete);
    e.oublier();
    e.texte("z", true, false);
    assert_eq!(e.fiches(), AUTRE_ORDRE);
    e.texte("z", true, false);
    assert_eq!(e.fiches(), FICHES);
    assert!(e.demandes().is_empty());
    e.texte("z", true, false);
    assert!(matches!(e.demandes()[..], [Demande::Inverse(_)]));
}
