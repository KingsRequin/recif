//! Les essais du modèle : ses cellules, et ce que sa mémoire garde.

use recif_core::distant::{Alias, Hote, Multimedia};
use recif_core::entree::{DateLocale, Entree, Ouverture};
use std::ffi::OsStr;

use recif_core::famille::pictos_des_familles;
use recif_core::grille::Forme;
use recif_core::groupes::Jour;
use recif_core::magasins::releve::JeuReleve;
use recif_core::magasins::{Jeu, Lancement, Magasin, NumeroSteam, Presence};
use recif_core::pages::{JeuMontre, Picto, ReglagesDeJeu};
use recif_core::projet::{Projet, Sorte, Tete};
use recif_core::selection::Modificateurs;
use recif_core::vues::{GenreVue, Vue};

use super::*;
use crate::barre_laterale::ailleurs::{PICTO_DE_DOCKER, signe_de_l_hote};
use crate::barre_laterale::lieux;
use crate::caches;
use crate::contenu::{Fiche, Fiches};
use crate::liste::memoire::SURCOUT;

#[test]
fn vider_oublie_images_comptes_et_types_et_garde_le_dossier() {
    let mut pictos = HashMap::new();
    pictos.insert("folder", slint::Image::default());
    let mut d = Donnees::new(pictos, HashMap::new());
    d.poser_dossier(Some(Path::new(r"D:\Photos")), None);
    d.source.borrow_mut().remplacer(vec![Entree {
        nom: "a.png".into(),
        ..Entree::default()
    }]);
    d.source
        .borrow_mut()
        .choisir(|s, entrees| s.cliquer(entrees, 0, Modificateurs::default()));
    d.images.ranger(1, None, 10, |_| true);
    d.comptes.ranger(2, Some(3), 10, |_| true);
    d.types.insert("png".into(), Some("Image PNG".into()));

    d.vider();
    assert_eq!(d.images.poids(), 0);
    assert!(d.images.get(1).is_none());
    assert!(d.comptes.get(2).is_none());
    assert!(d.types.is_empty());
    // L'onglet garde son dossier, ses entrées et sa sélection ; les pictogrammes restent.
    assert_eq!(d.dossier(), Some(Path::new(r"D:\Photos")));
    assert_eq!(d.source.borrow().entrees().len(), 1);
    assert!(d.source.borrow().selection.est_choisi(OsStr::new("a.png")));
    assert!(d.pictos.contains_key("folder"));
    // La mémoire resert après la vidange.
    d.images.ranger(1, None, 10, |_| true);
    assert!(d.images.get(1).is_some());
}

/// Le dossier d'un élément suit son nom ; celui d'un résultat de « Partout » se coupe avant son dernier
/// dossier, qui reste entier quand la place manque.
#[test]
fn le_dossier_d_un_element_suit_son_nom() {
    let d = Donnees::new(HashMap::new(), HashMap::new());
    let noms = [
        "a.txt",
        r"Été\2026\a.txt",
        r"C:\Images\Été\a.txt",
        r"D:\a.txt",
    ];
    let entrees = noms.map(|nom| Entree {
        nom: nom.into(),
        ..Entree::default()
    });
    d.source.borrow_mut().remplacer(entrees.to_vec());
    let dossiers: Vec<(String, String)> = (0..4)
        .map(|i| d.ligne(i).unwrap())
        .map(|l| (l.sous_dossier.into(), l.dernier_dossier.into()))
        .collect();
    let attendus = [
        ("", ""),
        (r"Été\2026", ""),
        (r"C:\Images", r"\Été"),
        ("", r"D:\"),
    ];
    assert_eq!(
        dossiers,
        attendus.map(|(a, b)| (a.to_owned(), b.to_owned()))
    );
}

/// La fiche d'un projet dit sa sorte et sa branche ; un assistant ne s'y ouvre que s'il est là.
#[test]
fn la_cellule_d_une_page_porte_sa_fiche() {
    let mut d = Donnees::new(HashMap::new(), HashMap::new());
    let vu = Projet {
        sorte: Some(Sorte::Godot),
        tete: Some(Tete::Branche("carte".into())),
    };
    let elements = [
        (r"C:\a\Récolte", Some(vu.clone()), EtatDeFiche::Presente),
        (r"C:\a\Parti", Some(vu), EtatDeFiche::Introuvable),
        (r"C:\a\Images", None, EtatDeFiche::Presente),
        (
            r"\\nas\partage\Muet",
            Some(Projet::default()),
            EtatDeFiche::EnAttente,
        ),
        (r"C:\Refusé", Some(Projet::default()), EtatDeFiche::Refusee),
    ];
    let mut fiches = Fiches::new();
    let mut entrees = Vec::new();
    for (chemin, projet, etat) in elements {
        entrees.push(Entree {
            nom: chemin.into(),
            est_dossier: true,
            ..Entree::default()
        });
        let nom = "Nom donné".to_owned();
        let fiche = Fiche {
            nom,
            etat,
            projet,
            jeu: None,
        };
        fiches.insert(chemin.into(), fiche);
    }
    {
        let mut source = d.source.borrow_mut();
        source.remplacer(entrees);
        source.poser_les_fiches(Some(Rc::new(fiches)));
    }
    d.grille = Rc::new(Grille::nouvelle(Forme::fiches(944.0), 5, &[]));
    d.reserve.suivre(0..5);
    let vues = [0, 1, 2, 3, 4].map(|i| d.cellule(i).unwrap().fiche);
    let fiche = |projet, dossier: &str, sorte: &str, branche: &str, assistants| FicheUi {
        projet,
        dossier: dossier.into(),
        sorte: sorte.into(),
        branche: branche.into(),
        assistants,
    };
    let attendues = [
        fiche(true, r"C:\a", "Godot", "carte", EtatDesAssistants::Allume),
        // Parti, rien n'est à attendre ; « Introuvable » prend la place de la branche.
        fiche(true, r"C:\a", "Godot", "", EtatDesAssistants::Aucun),
        fiche(false, r"C:\a", "", "", EtatDesAssistants::Aucun),
        fiche(true, r"\\nas\partage", "", "", EtatDesAssistants::Eteint),
        fiche(true, r"C:\", "", "", EtatDesAssistants::Aucun),
    ];
    assert_eq!(vues, attendues);

    // Une branche abrégée se lit en entier au survol.
    let bulles = [0, 1, 3].map(|i| d.infobulle(i).unwrap());
    let attendues = [
        "Récolte\nC:\\a\nBranche : carte",
        "Parti\nC:\\a",
        "Muet\n\\\\nas\\partage",
    ];
    assert_eq!(bulles, attendues);
}

/// Une ligne des Récents, ouverte à cette date ; son disque s'est tu, ou l'a dite vide.
fn recent_ouvert(ouvert: DateLocale, lu: bool) -> Donnees {
    let d = Donnees::new(HashMap::new(), HashMap::new());
    let nom = r"Q:\Notes\idées.txt";
    let entree = Entree {
        nom: nom.into(),
        recent: Some(Box::new(Ouverture {
            depuis: 0,
            ouvert,
            lu,
        })),
        ..Entree::default()
    };
    let etat = match lu {
        true => EtatDeFiche::Presente,
        false => EtatDeFiche::TelQuel,
    };
    let fiche = Fiche {
        nom: "idées.txt".into(),
        etat,
        projet: None,
        jeu: None,
    };
    {
        let mut source = d.source.borrow_mut();
        source.remplacer(vec![entree]);
        source.poser_les_fiches(Some(Rc::new(Fiches::from([(nom.into(), fiche)]))));
    }
    d
}

#[test]
fn un_recent_non_verifie_le_dit_et_n_a_pas_de_taille() {
    let muet = recent_ouvert(DateLocale::default(), false);
    assert_eq!(muet.ligne(0).unwrap().taille, "");
    let bulle = muet.infobulle(0).unwrap();
    assert!(bulle.ends_with("\nNon vérifié"), "{bulle}");
    let lu = recent_ouvert(DateLocale::default(), true);
    assert_eq!(lu.ligne(0).unwrap().taille, "0 o");
    assert!(!lu.infobulle(0).unwrap().contains("vérifié"));
}

/// Son groupe dit déjà « Aujourd'hui » ou « Hier » : la colonne dit l'heure ; plus loin, la date. L'infobulle dit
/// tout. Une date à venir, d'une horloge remise depuis, se montre en entier.
#[test]
fn un_recent_dit_l_heure_puis_la_date() {
    crate::jour::fixer(Jour {
        annee: 2026,
        mois: 3,
        jour: 1,
    });
    for (mois, jour, colonne) in [
        (3, 1, "09:42"),
        (2, 28, "09:42"),
        (2, 27, "27/02/2026"),
        (3, 2, "02/03/2026"),
    ] {
        let ouvert = DateLocale {
            annee: 2026,
            mois,
            jour,
            heure: 9,
            minute: 42,
        };
        let d = recent_ouvert(ouvert, true);
        assert_eq!(d.ligne(0).unwrap().modifie, colonne);
        assert_eq!(
            d.infobulle(0).unwrap(),
            format!("idées.txt\nQ:\\Notes\nOuvert le {jour:02}/{mois:02}/2026 à 09:42")
        );
    }
}

/// La carte d'un jeu dit d'où il vient, et ce qui l'empêche d'être comme les autres : une seule chose à la fois,
/// la plus grave d'abord.
#[test]
fn la_cellule_d_un_jeu_porte_sa_carte() {
    let mut d = Donnees::new(HashMap::new(), HashMap::new());
    let releve = |a_mettre_a_jour| JeuReleve {
        jeu: Jeu {
            source: Magasin::Steam,
            id: "10".into(),
            nom: "Phare".into(),
            dossier: r"D:\S\Phare".into(),
            lancement: Lancement::Steam(NumeroSteam::lire("10").unwrap()),
            programme: None,
            a_mettre_a_jour,
        },
        presence: Presence::Presente,
        jaquette: None,
    };
    let jeu = |masque, releve: Option<_>| JeuMontre {
        chemin: r"D:\S\0".into(),
        est_dossier: true,
        nom: "Phare".into(),
        reglages: ReglagesDeJeu {
            masque,
            sauvegardes: releve.is_none().then(|| r"D:\Parties".into()),
            ..ReglagesDeJeu::default()
        },
        releve,
    };
    let cas = [
        (EtatDeFiche::Presente, jeu(false, Some(releve(false)))),
        (EtatDeFiche::Presente, jeu(false, Some(releve(true)))),
        (EtatDeFiche::Presente, jeu(true, Some(releve(true)))),
        (EtatDeFiche::Introuvable, jeu(false, None)),
        (EtatDeFiche::EnAttente, jeu(false, Some(releve(true)))),
    ];
    let nombre = cas.len();
    let mut entrees = Vec::new();
    let mut fiches = Fiches::new();
    for (rang, (etat, jeu)) in cas.into_iter().enumerate() {
        let chemin = format!(r"D:\S\{rang}");
        entrees.push(Entree {
            nom: (&chemin).into(),
            est_dossier: true,
            ..Entree::default()
        });
        let fiche = Fiche {
            nom: jeu.nom.clone(),
            etat,
            projet: None,
            jeu: Some(Rc::new(jeu)),
        };
        fiches.insert(chemin.into(), fiche);
    }
    {
        let mut source = d.source.borrow_mut();
        source.remplacer(entrees);
        source.poser_les_fiches(Some(Rc::new(fiches)));
    }
    d.grille = Rc::new(Grille::nouvelle(Forme::jeux(944.0), nombre, &[]));
    d.reserve.suivre(0..nombre);
    let vues: Vec<JeuUi> = (0..nombre).map(|i| d.cellule(i).unwrap().jeu).collect();
    let carte = |magasin: &str, note: &str| JeuUi {
        magasin: magasin.into(),
        note: note.into(),
        present: true,
        a_lancer: true,
        ..JeuUi::default()
    };
    let attendues = [
        carte("Steam", ""),
        carte("Steam", "Mise à jour en attente"),
        JeuUi {
            masque: true,
            ..carte("Steam", "Masqué")
        },
        JeuUi {
            present: false,
            a_lancer: false,
            sauvegardes: true,
            ..carte("Ajouté à la main", "Introuvable")
        },
        JeuUi {
            present: false,
            muet: true,
            ..carte("Steam", "En attente")
        },
    ];
    assert_eq!(vues, attendues);
    assert_eq!(d.infobulle(0).unwrap(), "Phare\nD:\\S\\0");
}

/// Une cellule montre son élément à sa place ; sans élément, elle se cache.
#[test]
fn une_cellule_se_construit_a_sa_place() {
    let mut d = Donnees::new(HashMap::new(), HashMap::new());
    let entree = |nom: &str| Entree {
        nom: nom.into(),
        ..Entree::default()
    };
    let entrees = ["a.txt", "b.txt", "c.txt"].map(entree).to_vec();
    d.source.borrow_mut().remplacer(entrees);
    d.grille = Rc::new(Grille::nouvelle(Forme::details(784.0), 3, &[]));
    assert!(d.cellule(0).is_none(), "aucun emplacement encore");
    d.reserve.suivre(1..3);
    let c = d.cellule(1).unwrap();
    assert_eq!(
        (c.ligne.nom.as_str(), c.rang, c.montree),
        ("c.txt", 2, true)
    );
    assert_eq!((c.x, c.y, c.largeur, c.hauteur), (0.0, 60.0, 784.0, 30.0));
    assert!(!c.survolee);
    d.survol.passer(Some(2), true);
    let c = d.cellule(1).unwrap();
    assert!(c.survolee && c.fondu);
    d.reserve.suivre(1..2);
    let c = d.cellule(1).unwrap();
    assert_eq!((c.rang, c.montree, c.hauteur), (-1, false, 0.0));
    d.reserve.suivre(1..3);
    // Un rang que les entrées n'ont plus : cachée elle aussi.
    d.source.borrow_mut().remplacer(Vec::new());
    assert!(!d.cellule(0).unwrap().montree);
}

/// 48 Mio de miniatures : celles de la plage montrée restent, à la taille voulue ou à une autre.
#[test]
fn ce_qui_se_voit_ne_part_pas_de_la_memoire() {
    const MINIATURE: usize = 1 << 20;
    let mut d = Donnees::new(HashMap::new(), HashMap::new());
    let entree = |i: usize| Entree {
        nom: format!("{i:03}.jpg").into(),
        ..Entree::default()
    };
    d.source
        .borrow_mut()
        .remplacer((0..200).map(entree).collect());
    let format = |mini| {
        let vue = Vue {
            genre: GenreVue::Miniatures,
            mini,
        };
        Format::de(vue, 944.0, 1.0)
    };
    d.format = format(132);
    let image = || {
        Some(slint::Image::from_rgba8(slint::SharedPixelBuffer::new(
            1, 1,
        )))
    };
    let ranger = |d: &mut Donnees, rang: usize, vues: Range<usize>| {
        let gardees = if d.images.debordera(MINIATURE) {
            d.images_a_garder(vues)
        } else {
            HashSet::new()
        };
        let cle = {
            let source = d.source.clone();
            let source = source.borrow();
            let image = d.image_a_demander(&source, &source.entrees()[rang]);
            image.expect("pas encore là").cle
        };
        d.images
            .ranger(cle, image(), MINIATURE, |c| gardees.contains(&c));
    };
    let montrees = |d: &Donnees, rangs: Range<usize>| {
        let montree = |&rang: &usize| d.ligne(rang).unwrap().a_image;
        rangs.filter(montree).count()
    };
    for rang in 0..60 {
        ranger(&mut d, rang, 0..60);
    }
    assert_eq!(montrees(&d, 0..60), 60, "60 Mio, tous montrés");
    // Un cran plus grand : les anciennes restent, tant que les leurs n'arrivent pas.
    d.format = format(144);
    for rang in 0..10 {
        ranger(&mut d, rang, 0..60);
    }
    assert_eq!(montrees(&d, 0..60), 60);
    // Plus bas dans le dossier, les premières partent.
    for rang in 100..160 {
        ranger(&mut d, rang, 100..160);
    }
    assert_eq!((montrees(&d, 0..60), montrees(&d, 100..160)), (0, 60));
    assert!(d.images.poids() <= 60 * MINIATURE);
}

/// À la bascule des cachés, l'ancien compte d'un dossier se montre tant que le nouveau n'est pas là.
#[test]
fn l_ancien_compte_reste_en_attendant() {
    let mut d = Donnees::new(HashMap::new(), HashMap::new());
    d.source.borrow_mut().remplacer(vec![Entree {
        nom: "Photos".into(),
        est_dossier: true,
        ..Entree::default()
    }]);
    let cle = |d: &Donnees| cle_du_compte(d.empreinte, &d.source.borrow().entrees()[0]);
    let taille = |d: &Donnees| d.ligne(0).unwrap().taille.to_string();
    caches::montrer(false);
    assert_eq!(taille(&d), "", "jamais compté");
    let sans = cle(&d);
    d.comptes.ranger(sans, Some(3), SURCOUT, |_| true);
    assert_eq!(taille(&d), "3 éléments");

    caches::montrer(true);
    assert_eq!(taille(&d), "3 éléments");
    // Tant qu'il se montre, la mémoire le garde ; ensuite, c'est l'autre.
    assert_eq!(d.comptes_a_garder(0..1), HashSet::from([sans]));
    let avec = cle(&d);
    assert!(!d.comptes.contient(avec), "il reste à demander");
    d.comptes.ranger(avec, Some(5), SURCOUT, |_| true);
    assert_eq!(taille(&d), "5 éléments");
    assert_eq!(d.comptes_a_garder(0..1), HashSet::from([avec]));

    // Illisible depuis : l'ancien compte ne revient pas.
    d.comptes.ranger(avec, None, SURCOUT, |_| true);
    assert_eq!(taille(&d), "");
}

/// La taille d'un dossier remplace son compte dès qu'elle est connue, sans le faire refaire : perdue, il
/// revient.
#[test]
fn la_taille_d_un_dossier_remplace_son_compte() {
    let mut d = Donnees::new(HashMap::new(), HashMap::new());
    let mut photos = Entree {
        nom: "Photos".into(),
        est_dossier: true,
        ..Entree::default()
    };
    d.source.borrow_mut().remplacer(vec![photos.clone()]);
    let compte = cle_du_compte(d.empreinte, &photos);
    d.comptes.ranger(compte, Some(3), SURCOUT, |_| true);
    let taille = |d: &Donnees| d.ligne(0).unwrap().taille.to_string();
    photos.taille = 5 << 20;
    d.source.borrow_mut().remplacer(vec![photos.clone()]);
    assert_eq!(taille(&d), "5,0 Mo");
    assert_eq!(cle_du_compte(d.empreinte, &photos), compte);
    photos.taille = 0;
    d.source.borrow_mut().remplacer(vec![photos]);
    assert_eq!(taille(&d), "3 éléments");
}

/// Les noms que `Pictos.de` (app/ui/pictos.slint) reconnaît, dans l'ordre.
fn noms_connus_de_slint() -> Vec<&'static str> {
    let slint = include_str!("../../../ui/pictos.slint");
    slint
        .split(r#"nom == ""#)
        .skip(1)
        .filter_map(|reste| reste.split('"').next())
        .collect()
}

#[test]
fn chaque_picto_des_familles_est_connu_de_slint_et_inversement() {
    let slint = include_str!("../../../ui/pictos.slint");
    let connus = noms_connus_de_slint();
    for &nom in pictos_des_familles() {
        if nom == "file" {
            // Le pictogramme des inconnus : celui que `Pictos.de` rend par défaut.
            assert!(
                slint.contains(r#": @image-url("../icones/lucide/file.svg");"#),
                "file n'est plus le défaut de Pictos.de"
            );
            continue;
        }
        assert!(
            connus.contains(&nom),
            "{nom} manque dans Pictos.de (app/ui/pictos.slint)"
        );
        let image = format!(r#"nom == "{nom}" ? @image-url("../icones/lucide/{nom}.svg")"#);
        assert!(slint.contains(&image), "{nom} ne montre pas {nom}.svg");
    }
    for nom in Picto::TOUS.iter().map(|picto| picto.nom()) {
        let image = format!(r#"nom == "{nom}" ? @image-url("../icones/lucide/{nom}.svg")"#);
        assert!(slint.contains(&image), "{nom} manque pour une page");
    }
    let hote = |hote: Option<Hote>| signe_de_l_hote(hote.as_ref()).picto;
    let serveur = Hote::Serveur(Alias::new("alpha").unwrap());
    let multimedia = Hote::Multimedia(Multimedia::new("Box du salon").unwrap());
    let des_hotes = [hote(None), hote(Some(serveur)), hote(Some(multimedia))];
    let des_lieux: Vec<String> = (lieux::pictos().map(str::to_owned))
        .chain(des_hotes.map(String::from))
        .chain([PICTO_DE_DOCKER.to_owned()])
        .collect();
    for nom in &des_lieux {
        let connu = connus.contains(&nom.as_str());
        assert!(connu, "{nom} manque pour un lieu ou un hôte");
    }
    for nom in connus {
        assert!(
            pictos_des_familles().contains(&nom)
                || Picto::de(nom).is_some()
                || des_lieux.iter().any(|lieu| lieu == nom),
            "{nom} est dans Pictos.de mais aucune famille, aucune page, aucun lieu ni aucun hôte ne le rend"
        );
    }
}

/// La bande et son nom vont ensemble ; l'infobulle le dit aussi.
#[test]
fn un_element_etiquete_nomme_sa_couleur() {
    let mut d = Donnees::new(HashMap::new(), HashMap::new());
    let entrees = ["a.txt", "b.txt"].map(|nom| Entree {
        nom: nom.into(),
        ..Entree::default()
    });
    d.source.borrow_mut().remplacer(entrees.to_vec());
    d.etiquettes = [("b.txt".into(), recif_core::etiquettes::Couleur::Rose)].into();
    let etiquettes = [0, 1].map(|i| d.ligne(i).unwrap());
    let etiquettes = etiquettes.map(|l| (l.etiquette, l.nom_etiquette.to_string()));
    assert_eq!(etiquettes, [(0, String::new()), (8, "Rose".to_owned())]);
    let bulles = [0, 1].map(|i| d.infobulle(i).unwrap());
    assert_eq!(bulles, ["a.txt", "b.txt\nÉtiquette : Rose"]);
}

/// Deux dossiers distants ont chacun leurs clés : la miniature de l'un ne sert pas à l'autre.
#[test]
fn deux_lieux_distants_n_ont_pas_les_memes_cles() {
    let lieu = |chemin: &str| recif_core::distant::LieuDistant {
        hote: recif_distant::Faux::default().serveur("alpha"),
        chemin: recif_core::distant::CheminDistant::new(chemin).unwrap(),
    };
    let mut d = Donnees::new(HashMap::new(), HashMap::new());
    let mut empreinte = |lieu| {
        d.poser_dossier(None, lieu);
        d.empreinte
    };
    let (a, b) = (lieu("/srv/a"), lieu("/srv/b"));
    let (de_a, de_b) = (empreinte(Some(&a)), empreinte(Some(&b)));
    assert!(de_a != de_b && de_a != empreinte(None));
    assert_eq!(de_a, empreinte(Some(&a)));
}
