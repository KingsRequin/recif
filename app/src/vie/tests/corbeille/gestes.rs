//! Chaque geste sur ce qui est à la corbeille, sauf la vider.

use recif_core::depot::EffetsDepot;
use recif_core::disposition::Cote;
use recif_core::entree::Entree;
use recif_sys::operations::Demande;
use recif_ui::{ActionUi, GenreMenuUi, SectionLieux};

use super::*;
use crate::actions::TOUTES;
use crate::etiquettes;
use crate::exterieur::Programme;
use crate::liaison::depot::Lache;
use crate::liaison::essais::{
    centre_de, en_partout, garder_le_menu, lieu_de_la_barre, lignes_de, vide_de,
};

const RIEN: Touches = Touches {
    ctrl: false,
    maj: false,
    alt: false,
    droit: false,
};

/// Trois éléments : `[x\un.txt, x\un.txt (un autre), y\deux.txt]`, le dernier sur l'autre disque.
fn trois() -> (Essai, [PathBuf; 3]) {
    let mut jetes = None;
    let e = Essai::avec(|e| {
        jetes = Some([
            e.jeter(0, r"x\un.txt", "premier"),
            e.jeter(0, r"x\un.txt", "second"),
            e.jeter(1, r"y\deux.txt", "deux"),
        ]);
    });
    (e, jetes.unwrap())
}

/// Une ligne du tableau des gestes par bloc.
#[test]
fn chaque_geste_de_la_corbeille() {
    // Restaurer, du bouton ou du menu : le dossier d'origine se recrée, l'autre du même nom reste.
    let (e, [premier, second, deux]) = trois();
    e.choisir(&[&premier]);
    e.action(Action::Restaurer);
    assert_eq!(e.lire(r"x\un.txt").as_deref(), Some("premier"));
    assert!(est_parti(&premier) && est_la(&second) && est_la(&deux));
    e.attendre(|e| !e.montre(&premier));

    // Couper puis coller dans un dossier : sous son nom d'origine, la fiche s'efface.
    e.choisir(&[&second]);
    e.texte("x", true, false);
    e.geste(|p| p.invoke_prendre(CoteUi::Second));
    e.texte("v", true, false);
    assert_eq!(e.lire(r"c\un.txt").as_deref(), Some("second"));
    assert!(est_parti(&second) && est_la(&deux));

    // Copier puis coller : une copie sous le nom d'origine, et la corbeille ne change pas.
    e.geste(|p| p.invoke_prendre(UN));
    e.attendre(|e| !e.montre(&second));
    e.choisir(&[&deux]);
    e.texte("c", true, false);
    e.geste(|p| p.invoke_prendre(CoteUi::Second));
    e.texte("v", true, false);
    assert_eq!(e.lire(r"c\deux.txt").as_deref(), Some("deux"));
    assert!(est_la(&deux));
}

/// Vers le dossier d'en face, sans touche : un déplacement, qui restaure ailleurs.
#[test]
fn glisser_vers_un_dossier_restaure_ailleurs() {
    let (e, [premier, second, _]) = trois();
    let (x, y) = vide_de(e.numero, Cote::Second);
    e.fictif.lache.set(Some(Lache {
        x,
        y,
        touches: RIEN,
    }));
    let rang = e.rang(&second);
    e.geste(|p| p.invoke_glisser_ligne(UN, rang, false));
    assert_eq!(e.lire(r"c\un.txt").as_deref(), Some("second"));
    assert!(est_parti(&second) && est_la(&premier));
}

/// Ctrl+Z remet à la corbeille ce qui vient d'en être restauré. L'opération ne part pas pour de vrai : la
/// corbeille serait celle de Windows.
#[test]
fn ctrl_z_remet_a_la_corbeille_ce_qui_est_restaure() {
    let (e, [premier, ..]) = trois();
    e.choisir(&[&premier]);
    e.action(Action::Restaurer);
    e.fictif.operations.replace(Operations::Simulees);
    e.texte("z", true, false);
    let demandes = e.fictif.demandes.borrow();
    let [Demande::Inverse(inverse)] = &demandes[..] else {
        panic!("{demandes:?}");
    };
    let vise = format!("{inverse:?}");
    assert!(
        vise.starts_with("Corbeille") && vise.contains("un.txt"),
        "{vise}"
    );
}

/// Suppr et Maj+Suppr : la question d'abord, « Annuler » d'office, puis le contenu et sa fiche, pour de bon.
#[test]
fn supprimer_demande_toujours_puis_efface_la_fiche() {
    let (e, [premier, second, deux]) = trois();
    for maj in [false, true] {
        e.choisir(&[&second]);
        e.texte(&char::from(Key::Delete).to_string(), false, maj);
        assert!(e.boite().get_ouverte());
        // Entrée n'efface rien.
        e.banc.laisser_lire(&e.ui);
        e.presser(Key::Return);
        assert!(!e.boite().get_ouverte());
        assert!(est_la(&second));
    }
    // L'élément y est déjà : la question ne parle pas d'y passer.
    let message = |e: &Essai| e.boite().get_message().to_string();
    assert_eq!(
        message(&e),
        "Il sera effacé pour de bon : Ctrl+Z ne pourra pas le rendre."
    );
    e.choisir(&[&second, &deux]);
    e.texte(&char::from(Key::Delete).to_string(), false, false);
    assert_eq!(
        message(&e),
        "Ils seront effacés pour de bon : Ctrl+Z ne pourra pas les rendre."
    );
    e.confirmer();
    assert!(est_parti(&second) && est_parti(&deux) && est_la(&premier));
    // Rien à défaire.
    e.texte("z", true, false);
    assert!(est_parti(&second) && est_parti(&deux) && est_la(&premier));
}

/// La liste bouge pendant que la question est posée : le geste garde ses éléments, jamais un voisin.
#[test]
fn le_geste_vise_l_element_choisi_meme_si_la_liste_bouge() {
    let (e, [premier, second, deux]) = trois();
    e.choisir(&[&second]);
    let avant = e.rang(&second);
    e.texte(&char::from(Key::Delete).to_string(), false, false);
    // Plus récent, il prend la première place.
    let neuf = e.jeter(0, r"x\neuf.txt", "neuf");
    e.attendre(|e| e.montre(&neuf));
    assert_eq!(e.rang(&second), avant + 1);
    assert!(e.boite().get_ouverte(), "le même choix : la question tient");
    e.confirmer();
    assert!(est_parti(&second));
    assert!(est_la(&premier) && est_la(&deux) && est_la(&neuf));

    // Restaurer, de même.
    e.attendre(|e| !e.montre(&second));
    e.choisir(&[&premier]);
    let dernier = e.jeter(0, r"x\dernier.txt", "dernier");
    e.attendre(|e| e.montre(&dernier));
    e.action(Action::Restaurer);
    assert_eq!(e.lire(r"x\un.txt").as_deref(), Some("premier"));
    assert!(est_la(&deux) && est_la(&neuf) && est_la(&dernier));
}

/// Double-clic et Entrée montrent, sans rien lancer.
#[test]
fn ouvrir_montre_l_apercu_sans_rien_lancer() {
    let (e, [premier, second, _]) = trois();
    let rang = e.rang(&second);
    e.geste(|p| p.invoke_ouvrir_ligne(UN, rang));
    assert!(e.en_grand());
    assert_eq!(chemins_choisis(e.numero), [second]);
    e.presser(Key::Escape);
    assert!(!e.en_grand());
    e.choisir(&[&premier]);
    e.texte(&char::from(Key::Return).to_string(), false, false);
    assert!(e.en_grand());
    assert!(e.fictif.lances.borrow().is_empty());
}

/// Ctrl+C en grand y copie comme dans la liste ; rien n'est restauré ni supprimé.
#[test]
fn ctrl_c_en_grand_copie_comme_dans_la_liste() {
    let (e, [premier, second, deux]) = trois();
    let avant = e.bac();
    e.choisir(&[&second]);
    e.texte("c", true, false);
    let de_la_liste = e.fictif.presse_papiers.take().expect("la liste copie");
    assert_eq!(de_la_liste.chemins, std::slice::from_ref(&second));
    e.presser(Key::Space);
    assert!(e.en_grand());
    let window = e.ui.window();
    let text = slint::SharedString::from(Key::Control);
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    let c = slint::SharedString::from("c");
    window.dispatch_event(WindowEvent::KeyPressed { text: c.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text: c });
    window.dispatch_event(WindowEvent::KeyReleased { text });
    e.tourner();
    let en_grand = e.fictif.presse_papiers.take();
    assert_eq!(format!("{en_grand:?}"), format!("{:?}", Some(de_la_liste)));
    assert!(e.en_grand() && !e.boite().get_ouverte());
    assert!(e.fictif.demandes.borrow().is_empty());
    assert!(est_la(&premier) && est_la(&second) && est_la(&deux));
    assert_eq!(e.bac(), avant);
}

/// Espace montre l'aperçu, et les Propriétés sont celles du contenu.
#[test]
fn espace_et_proprietes_visent_le_contenu() {
    let (e, [premier, second, _]) = trois();
    e.choisir(&[&second]);
    e.texte(" ", false, false);
    assert!(e.en_grand());
    assert_eq!(chemins_choisis(e.numero), [second]);
    e.presser(Key::Escape);
    e.choisir(&[&premier]);
    e.action(Action::Proprietes);
    assert_eq!(
        e.fictif.lances.take(),
        [Programme::Proprietes(vec![premier])]
    );
}

/// « Avancer » vers la corbeille la relit, et y reprend le choix qu'on y avait laissé.
#[test]
fn avancer_vers_la_corbeille_y_reprend_le_choix() {
    let (e, [premier, second, _]) = trois();
    e.taper_l_adresse(e.chemin("c").to_str().unwrap());
    e.attendre(|e| !e.montre(&premier));
    e.taper_l_adresse("corbeille");
    e.attendre(|e| e.montre(&second));
    e.choisir(&[&second]);
    e.geste(|p| p.invoke_precedent(UN));
    e.attendre(|e| !e.montre(&second));
    assert_eq!(chemins_choisis(e.numero), Vec::<PathBuf>::new());
    e.geste(|p| p.invoke_suivant(UN));
    e.attendre(|e| e.montre(&premier) && e.montre(&second));
    assert_eq!(chemins_choisis(e.numero), [second]);
}

/// Un dossier, retour à la corbeille, le dossier de nouveau, puis la corbeille par l'adresse.
#[test]
fn l_adresse_et_le_retour_menent_a_la_corbeille() {
    let (e, [premier, ..]) = trois();
    e.taper_l_adresse(e.chemin("c").to_str().unwrap());
    e.attendre(|e| !e.montre(&premier));
    e.geste(|p| p.invoke_precedent(UN));
    e.attendre(|e| e.montre(&premier));
    e.geste(|p| p.invoke_suivant(UN));
    e.attendre(|e| !e.montre(&premier));
    e.taper_l_adresse("corbeille");
    e.attendre(|e| e.montre(&premier));
    let adresse = || e.ui.global::<Panneaux>().get_adresse_1();
    assert_eq!(adresse().invite, "Rechercher dans la corbeille");
    assert_eq!(adresse().nom_dossier, "Corbeille");
}

/// Aucune action ne change la corbeille d'elle-même, hors celles qui la restaurent ; ni ne lance rien, hors
/// les Propriétés.
#[test]
fn ce_qui_ne_se_fait_pas_dans_la_corbeille_se_dit() {
    let (e, [premier, ..]) = trois();
    let avant = e.bac();
    for action in TOUTES {
        if matches!(action, Action::Restaurer | Action::DeplacerEnFace) {
            continue;
        }
        e.choisir(&[&premier]);
        // Défaire la copie d'en face la jetterait dans la corbeille de Windows.
        let simulees = action == Action::Annuler;
        if simulees {
            e.fictif.operations.replace(Operations::Simulees);
        }
        e.action(action);
        if simulees {
            e.reprendre_les_vraies_operations();
        }
        // Le compte se fait d'abord, sur un ouvrier : sa boîte s'ouvrirait pendant un autre geste.
        if action == Action::ViderLaCorbeille {
            e.attendre(|e| e.boite().get_ouverte());
        }
        if e.boite().get_ouverte() {
            e.boite().invoke_renoncer();
        }
        e.presser(Key::Escape);
        assert_eq!(e.bac(), avant, "{action:?}");
        let lances = e.fictif.lances.take();
        assert_eq!(
            lances.len(),
            usize::from(action == Action::Proprietes),
            "{action:?} : {lances:?}"
        );
    }
    for (action, debut) in [
        (Action::Renommer, "À la corbeille"),
        (Action::NouveauDossier, "Rien ne se dépose"),
        (Action::NouveauFichier, "Rien ne se dépose"),
        (Action::Coller, "Rien ne se dépose"),
        (Action::ClaudeCode, "Pas dans la corbeille"),
        (Action::Codex, "Pas dans la corbeille"),
        (Action::Terminal, "Pas dans la corbeille"),
        (Action::AjouterAUnePage, "Pas dans la corbeille"),
        (Action::PlusDOptions, "Pas de menu de Windows"),
    ] {
        e.choisir(&[&premier]);
        e.action(action);
        assert!(e.avis().starts_with(debut), "{action:?} : {}", e.avis());
    }
}

/// Un vrai fichier lâché sur la liste, sur un élément jeté ou sur la barre reste où il est.
#[test]
fn rien_ne_se_depose_dans_la_corbeille() {
    // Le dossier jeté est au premier rang.
    let mut dossier = None;
    let e = Essai::avec(|e| {
        e.jeter(0, r"x\un.txt", "un");
        dossier = Some(e.jeter_un_dossier(r"x\parti"));
    });
    let dossier = dossier.unwrap();
    assert_eq!(e.rang(&dossier), 0);
    fs::write(e.chemin(r"c\seul.txt"), "seul").unwrap();
    let depart = recif_sys::glisser::Depart {
        chemins: vec![e.chemin(r"c\seul.txt")],
        noms: Vec::new(),
        image: None,
        droit: false,
        permis: EffetsDepot::TOUS,
    };
    let avant = e.bac();
    for (x, y) in [
        vide_de(e.numero, Cote::Premier),
        centre_de(e.numero, Cote::Premier, 0),
        lieu_de_la_barre(e.numero, 1),
    ] {
        let lache = Lache {
            x,
            y,
            touches: RIEN,
        };
        let effet = crate::liaison::depot::lacher(e.numero, &depart, lache);
        e.tourner();
        assert_eq!(effet, EffetsDepot::AUCUN);
        assert_eq!(e.bac(), avant);
        assert_eq!(fs::read_dir(&dossier).unwrap().count(), 0);
        assert_eq!(e.lire(r"c\seul.txt").as_deref(), Some("seul"));
    }
}

/// Vers un autre programme, un élément jeté part sous le nom qu'il avait, numéroté s'il a un homonyme ;
/// ailleurs, rien ne se renomme.
#[test]
fn ce_qui_sort_vers_un_autre_programme_garde_son_nom() {
    let (e, [premier, second, deux]) = trois();
    e.choisir(&[&deux, &premier]);
    let noms = ["deux.txt", "un.txt"].map(std::ffi::OsString::from);
    for touche in ["c", "x"] {
        e.texte(touche, true, false);
        assert_eq!(*e.fictif.noms_poses.borrow(), noms, "{touche}");
    }
    // Récif sait sous quel nom ils arriveront chez lui.
    let arrivee = crate::noms_jetes::nom_d_arrivee(&premier);
    assert_eq!(arrivee.as_ref(), Some(&noms[1]));
    let rang = e.rang(&premier);
    e.geste(|p| p.invoke_glisser_ligne(UN, rang, false));
    assert_eq!(e.fictif.glisses.borrow()[0].noms, noms);
    let image = e.fictif.glisses.borrow()[0].image.clone();
    assert!(image.is_some(), "son icône suit la souris");
    e.choisir(&[&premier, &second]);
    e.texte("c", true, false);
    let noms = ["un.txt", "un (2).txt"].map(std::ffi::OsString::from);
    assert_eq!(*e.fictif.noms_poses.borrow(), noms);

    fs::write(e.chemin(r"c\seul.txt"), "seul").unwrap();
    e.geste(|p| p.invoke_prendre(CoteUi::Second));
    e.texte(&char::from(Key::F5).to_string(), false, false);
    e.texte("a", true, false);
    e.texte("c", true, false);
    assert!(e.fictif.noms_poses.borrow().is_empty());
    let poses = e.fictif.presse_papiers.borrow().clone().unwrap().chemins;
    assert_eq!(poses, [e.chemin(r"c\seul.txt")]);
}

/// Par F7 aussi, Récif sait sous quel nom un élément jeté arrive en face.
#[test]
fn en_face_aussi_le_nom_d_arrivee_est_connu() {
    let (e, [premier, ..]) = trois();
    e.choisir(&[&premier]);
    e.action(Action::CopierEnFace);
    let arrivee = crate::noms_jetes::nom_d_arrivee(&premier);
    assert_eq!(arrivee, Some("un.txt".into()));
}

/// Une fiche peut porter n'importe quoi : un nom que Windows refuserait ne sort pas, celui du contenu le remplace.
#[test]
fn un_nom_d_origine_impossible_ne_sort_pas() {
    let mut jete = None;
    let e = Essai::avec(|e| jete = Some(e.jeter(0, r"x\a:b.txt", "un")));
    let jete = jete.unwrap();
    e.choisir(&[&jete]);
    e.texte("c", true, false);
    assert_eq!(*e.fictif.noms_poses.borrow(), [jete.file_name().unwrap()]);
}

/// L'Explorateur emporte le contenu, tout de suite ou plus tard : sa fiche ne lui survit pas.
#[test]
fn la_fiche_de_ce_qu_un_autre_programme_emporte_s_efface() {
    let (e, [premier, second, deux]) = trois();
    let rang = e.rang(&premier);
    e.geste(|p| p.invoke_glisser_ligne(UN, rang, false));
    e.choisir(&[&deux]);
    e.texte("x", true, false);
    for parti in [&premier, &deux] {
        assert!(est_la(parti), "rien ne l'a encore pris");
        fs::rename(parti, e.chemin(r"c\emporte.txt")).unwrap();
        e.attendre(|e| !e.montre(parti));
        assert!(est_parti(parti));
        fs::remove_file(e.chemin(r"c\emporte.txt")).unwrap();
    }
    // Une fiche dont Récif n'a pas donné le contenu n'est pas à lui.
    fs::remove_file(&second).unwrap();
    e.attendre(|e| !e.montre(&second));
    assert!(fiche_de(&second).unwrap().exists());
}

/// Trier et filtrer montrent autrement ; « Partout » reste éteint, et le dit.
#[test]
fn trier_filtrer_et_partout() {
    let (e, [premier, second, deux]) = trois();
    // Le dernier jeté d'abord.
    assert_eq!([&deux, &second, &premier].map(|j| e.rang(j)), [0, 1, 2]);
    // « Supprimé le » : le plus ancien d'abord.
    e.geste(|p| p.invoke_trier(UN, 5));
    assert_eq!([&premier, &second, &deux].map(|j| e.rang(j)), [0, 1, 2]);
    e.geste(|p| p.invoke_filtrer(UN, "deux".into()));
    assert!(e.montre(&deux) && !e.montre(&premier));
    e.geste(|p| p.invoke_chercher(UN, true));
    assert!(e.avis().starts_with("« Partout »"), "{}", e.avis());
    assert!(e.montre(&deux));
}

/// Un menu ouvert à la corbeille, puis le retour vers « Partout », où un vrai fichier est choisi : le menu se
/// ferme ; resté ouvert à tort, il ne touche ni au fichier ni à ce qui est jeté.
#[test]
fn le_menu_de_la_corbeille_ne_vaut_que_la() {
    let actions = [
        Action::Supprimer,
        Action::SupprimerDefinitivement,
        Action::Couper,
    ];
    let (e, [premier, ..]) = trois();
    let vrai = e.chemin(r"a\vrai.txt");
    fs::write(&vrai, "vrai").unwrap();
    let trouve = Entree {
        nom: vrai.clone().into(),
        ..Entree::default()
    };
    e.fictif.indexes.replace(vec![trouve]);
    for reste in [None].into_iter().chain(actions.map(Some)) {
        e.taper_l_adresse(e.chemin("a").to_str().unwrap());
        e.geste(|p| p.invoke_filtrer(UN, "vrai".into()));
        e.geste(|p| p.invoke_changer_portee(UN, true));
        e.choisir(&[&vrai]);
        e.ui.global::<SectionLieux>().invoke_ouvrir(1, false);
        e.tourner();
        let rang = e.rang(&premier);
        e.geste(|p| p.invoke_menu_ligne(UN, rang, 300.0, 200.0, false));
        assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Actions);
        let revenir = || {
            e.geste(|p| p.invoke_precedent(UN));
            assert!(en_partout(e.numero));
            assert_eq!(chemins_choisis(e.numero), std::slice::from_ref(&vrai));
        };
        if let Some(action) = reste {
            garder_le_menu(e.numero, revenir);
            assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Actions, "resté ouvert");
            e.action(action);
            assert!(!e.ui.global::<Boites>().get_ouverte(), "{action:?}");
            assert!(e.fictif.presse_papiers.borrow().is_none(), "{action:?}");
        } else {
            revenir();
        }
        assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Aucun);
        assert_eq!(fs::read_to_string(&vrai).unwrap(), "vrai", "{reste:?}");
        assert!(est_la(&premier), "{reste:?}");
    }
}

/// Le menu ne montre que ce qui se fait.
#[test]
fn le_menu_de_la_corbeille() {
    let (e, [premier, ..]) = trois();
    let rang = e.rang(&premier);
    e.geste(|p| p.invoke_menu_ligne(UN, rang, 300.0, 200.0, false));
    let lignes: Vec<ActionUi> = slint::Model::iter(&e.ui.get_menu_actions())
        .map(|ligne| ligne.action)
        .collect();
    assert!(lignes.contains(&ActionUi::Restaurer), "{lignes:?}");
    for absente in [
        ActionUi::ClaudeCode,
        ActionUi::Codex,
        ActionUi::Terminal,
        ActionUi::Renommer,
    ] {
        assert!(!lignes.contains(&absente), "{absente:?}");
    }
}

/// Ce qui est jeté n'a pas de bande : son étiquette attend qu'il revienne. Le dossier d'en face garde les siennes.
#[test]
fn la_corbeille_n_a_pas_de_bande() {
    let mut jete = None;
    let e = Essai::avec(|e| {
        jete = Some(e.jeter(0, r"x\un.txt", "un"));
        fs::write(e.chemin(r"c\garde.txt"), "garde").unwrap();
    });
    let (premier, garde) = (jete.unwrap(), e.chemin(r"c\garde.txt"));
    e.taper_l_adresse(e.chemin("a").to_str().unwrap());
    let cibles = [&premier, &garde].map(|c| recif_sys::etiquettes::cible_de(c).unwrap());
    let vert = recif_core::etiquettes::Couleur::Vert;
    etiquettes::poser(&cibles, Some(vert)).unwrap();
    e.taper_l_adresse("corbeille");
    e.tourner();
    let etiquetees = |cote| {
        let lignes = lignes_de(e.numero, cote);
        lignes.iter().filter(|l| l.etiquette != 0).count()
    };
    assert!(e.montre(&premier));
    let bandes = Cote::TOUS.map(etiquetees);
    etiquettes::lacher();
    assert_eq!(bandes, [0, 1]);
}
