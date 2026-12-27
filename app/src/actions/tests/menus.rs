//! Les actions disponibles, leurs cibles, et les lignes de la barre et des menus.

use recif_core::assistants::Assistants;

use super::*;
use crate::actions::Montre;
use crate::actions::favoris::SurLesFavoris;

#[test]
fn actions_disponibles() {
    use Action as A;
    let tout = TOUTES;
    let disponibles = |c: &Contexte| -> BTreeSet<String> {
        tout.iter()
            .filter(|a| disponible(**a, c))
            .map(|a| format!("{a:?}"))
            .collect()
    };
    let noms =
        |liste: &[A]| -> BTreeSet<String> { liste.iter().map(|a| format!("{a:?}")).collect() };

    // Rien de choisi : ni couper, ni copier, ni renommer, ni supprimer ; coller selon le
    // presse-papiers.
    let rien = Contexte::default();
    let sans_choix = [
        A::NouveauDossier,
        A::NouveauFichier,
        A::CopierChemin,
        A::ClaudeCode,
        A::Codex,
        A::Terminal,
        A::VsCode,
        A::PlusDOptions,
        A::Proprietes,
        A::TrouverLesDoublons,
    ];
    assert_eq!(disponibles(&rien), noms(&sans_choix));
    let collable = Contexte {
        peut_coller: true,
        ..Contexte::default()
    };
    assert!(disponible(A::Coller, &collable));
    assert!(!disponible(A::Coller, &rien));

    // Un fichier seul : renommer et ouvrir avec, pas de nouvel onglet.
    let fichier = Contexte {
        choisis: 1,
        ..Contexte::default()
    };
    for a in [
        A::Renommer,
        A::OuvrirAvec,
        A::Ouvrir,
        A::Couper,
        A::Copier,
        A::Supprimer,
    ] {
        assert!(disponible(a, &fichier), "{a:?}");
    }
    assert!(!disponible(A::OuvrirNouvelOnglet, &fichier));

    // Un dossier seul : ouvrir, et dans un nouvel onglet ; pas « Ouvrir avec ».
    let dossier = Contexte {
        choisis: 1,
        dossiers_choisis: 1,
        ..Contexte::default()
    };
    assert!(disponible(A::Ouvrir, &dossier));
    assert!(disponible(A::OuvrirNouvelOnglet, &dossier));
    assert!(!disponible(A::OuvrirAvec, &dossier));

    // Deux éléments dont un dossier : comme plusieurs fichiers ; les assistants, le terminal et
    // VS Code visent le dossier courant (dessin A).
    let deux = Contexte {
        choisis: 2,
        dossiers_choisis: 1,
        ..Contexte::default()
    };
    for a in [A::Renommer, A::OuvrirAvec, A::Ouvrir, A::OuvrirNouvelOnglet] {
        assert!(!disponible(a, &deux), "{a:?}");
    }
    for a in [
        A::Couper,
        A::Copier,
        A::Supprimer,
        A::SupprimerDefinitivement,
        A::ClaudeCode,
        A::Codex,
        A::Terminal,
        A::VsCode,
        A::Proprietes,
    ] {
        assert!(disponible(a, &deux), "{a:?}");
    }

    // Annuler : seulement s'il y a quelque chose, et rien en cours.
    let annulable = Contexte {
        annulable: Some("la copie de 1 élément".into()),
        ..Contexte::default()
    };
    assert!(disponible(A::Annuler, &annulable));
    assert!(!disponible(A::Annuler, &rien));
    let en_cours = Contexte {
        en_cours: true,
        ..annulable
    };
    assert!(!disponible(A::Annuler, &en_cours));
}

#[test]
fn cibles_des_lancements() {
    use Action as A;
    let ici = Path::new(r"D:\Chantiers");
    let dossier = (PathBuf::from(r"D:\Chantiers\Récif"), true);
    let fichier = (PathBuf::from(r"D:\Chantiers\notes.txt"), false);
    let autre = (PathBuf::from(r"D:\Chantiers\plan.md"), false);
    let pour = |a, choisis: &[(PathBuf, bool)]| programme_pour(a, choisis, Some(ici));

    // Les assistants et le terminal : le dossier choisi seul, sinon le dossier courant.
    assert_eq!(
        pour(A::ClaudeCode, std::slice::from_ref(&dossier)),
        Some(Programme::ClaudeCode(dossier.0.clone()))
    );
    assert_eq!(
        pour(A::ClaudeCode, std::slice::from_ref(&fichier)),
        Some(Programme::ClaudeCode(ici.into()))
    );
    for (choisi, attendu) in [(&dossier, dossier.0.as_path()), (&fichier, ici)] {
        assert_eq!(
            pour(A::Codex, std::slice::from_ref(choisi)),
            Some(Programme::Codex(attendu.into()))
        );
    }
    assert_eq!(
        pour(A::Terminal, &[dossier.clone(), fichier.clone()]),
        Some(Programme::Terminal(ici.into()))
    );
    assert_eq!(
        pour(A::Terminal, &[]),
        Some(Programme::Terminal(ici.into()))
    );
    // VS Code : l'élément choisi seul, fichier ou dossier, sinon le dossier courant.
    assert_eq!(
        pour(A::VsCode, std::slice::from_ref(&fichier)),
        Some(Programme::VsCode(fichier.0.clone()))
    );
    assert_eq!(
        pour(A::VsCode, &[fichier.clone(), autre.clone()]),
        Some(Programme::VsCode(ici.into()))
    );
    // Propriétés : les éléments choisis, sinon le dossier courant.
    assert_eq!(
        pour(A::Proprietes, &[]),
        Some(Programme::Proprietes(vec![ici.into()]))
    );
    assert_eq!(
        pour(A::Proprietes, &[fichier.clone(), dossier.clone()]),
        Some(Programme::Proprietes(vec![
            fichier.0.clone(),
            dossier.0.clone()
        ]))
    );
    // Ouvrir avec : un seul fichier, sinon rien.
    assert_eq!(
        pour(A::OuvrirAvec, std::slice::from_ref(&fichier)),
        Some(Programme::OuvrirAvec(fichier.0.clone()))
    );
    // La soundboard : un fichier seul, jamais le dossier courant.
    let vers_elle = |choisis| pour(A::AjouterALaSoundboard, choisis);
    let seul = vers_elle(std::slice::from_ref(&fichier));
    assert_eq!(seul, Some(Programme::Soundboard(fichier.0.clone())));
    for autres in [
        &[fichier.clone(), autre.clone()][..],
        std::slice::from_ref(&dossier),
        &[],
    ] {
        assert_eq!(vers_elle(autres), None);
    }
    assert_eq!(pour(A::OuvrirAvec, &[fichier, autre]), None);
    assert_eq!(pour(A::OuvrirAvec, &[dossier]), None);
    assert_eq!(pour(A::OuvrirAvec, &[]), None);
    // Les autres actions ne lancent rien.
    assert_eq!(pour(A::Copier, &[]), None);
}

#[test]
fn un_lanceur_sans_cible_est_eteint_et_non_absent() {
    // Une ligne d'un lanceur est active si et seulement s'il a une cible (R175) : sans elle,
    // elle reste dans son menu, éteinte, comme « Annuler » sans rien à annuler.
    let ici = Path::new(r"D:\Chantiers");
    let d = |nom: &str| (ici.join(nom), true);
    let f = |nom: &str| (ici.join(nom), false);
    let cas: [Vec<(PathBuf, bool)>; 6] = [
        vec![],
        vec![f("a.txt")],
        vec![d("A")],
        vec![f("a.txt"), f("b.txt")],
        vec![d("A"), f("a.txt")],
        vec![d("A"), d("B")],
    ];
    for choisis in cas {
        let c = Contexte {
            choisis: choisis.len(),
            dossiers_choisis: choisis.iter().filter(|(_, dossier)| *dossier).count(),
            ..Contexte::default()
        };
        for a in [
            Action::ClaudeCode,
            Action::Codex,
            Action::Terminal,
            Action::VsCode,
            Action::Proprietes,
            Action::OuvrirAvec,
        ] {
            let cible = programme_pour(a, &choisis, Some(ici)).is_some();
            assert_eq!(disponible(a, &c), cible, "{a:?} sur {choisis:?}");
            assert_eq!(ligne(a, &c).active, cible, "{a:?} sur {choisis:?}");
        }
    }
}

/// Les lignes d'un menu, en texte : « — » pour un séparateur, puis le libellé, le raccourci
/// entre crochets, « (éteinte) » et « (danger) » selon l'état.
fn texte_du_menu(lignes: &[Option<LigneMenu>]) -> Vec<String> {
    lignes
        .iter()
        .map(|ligne| match ligne {
            None => "—".to_owned(),
            Some(l) => {
                let mut texte = l.libelle.clone();
                if !l.raccourci.texte().is_empty() {
                    texte.push_str(&format!(" [{}]", l.raccourci.texte()));
                }
                if !l.active {
                    texte.push_str(" (éteinte)");
                }
                if l.danger {
                    texte.push_str(" (danger)");
                }
                texte
            }
        })
        .collect()
}

#[test]
fn barre_de_la_maquette() {
    // Les boutons de la barre du bas, avec les textes de `ligne` (libellé, raccourci de
    // l'infobulle) : un fichier choisi, presse-papiers vide.
    let un_fichier = Contexte {
        choisis: 1,
        ..Contexte::default()
    };
    assert_eq!(
        texte_du_menu(&lignes_de_la_barre(&un_fichier)),
        [
            "Nouveau dossier [Ctrl+Maj+N]",
            "—",
            "Couper [Ctrl+X]",
            "Copier [Ctrl+C]",
            "Coller [Ctrl+V] (éteinte)",
            "Renommer [F2]",
            "Supprimer [Suppr] (danger)",
        ]
    );
    // Deux fichiers : F2 les renomme ensemble.
    let deux = Contexte {
        choisis: 2,
        ..Contexte::default()
    };
    assert_eq!(
        texte_du_menu(&lignes_de_la_barre(&deux))[5],
        "Renommer plusieurs éléments [F2]"
    );
}

#[test]
fn menu_plus() {
    // Rien à annuler, rien de choisi, un seul panneau : ces lignes sont là, éteintes. Propriétés vise le dossier courant.
    let rien = Contexte::default();
    assert_eq!(
        texte_du_menu(&lignes_du_plus(&rien)),
        [
            "Annuler [Ctrl+Z] (éteinte)",
            "—",
            "Nouveau fichier texte",
            "Renommer plusieurs éléments (éteinte)",
            "Compresser (éteinte)",
            "Extraire ici (éteinte)",
            "—",
            "Copier le chemin [Ctrl+Maj+C]",
            "Étiquette de couleur (éteinte)",
            "Trouver les doublons",
            "Comparer tout (éteinte)",
            "Comparer tout et tout lire (éteinte)",
            "—",
            "Propriétés [Alt+Entrée]",
        ]
    );
    let actions: Vec<Option<Action>> = lignes_du_plus(&rien)
        .iter()
        .map(|l| l.as_ref().map(|l| l.action))
        .collect();
    assert_eq!(
        actions,
        [
            Some(Action::Annuler),
            None,
            Some(Action::NouveauFichier),
            Some(Action::RenommerEnLot),
            Some(Action::Compresser),
            Some(Action::ExtraireIci),
            None,
            Some(Action::CopierChemin),
            Some(Action::Etiqueter),
            Some(Action::TrouverLesDoublons),
            Some(Action::ComparerEnProfondeur),
            Some(Action::ToutLire),
            None,
            Some(Action::Proprietes),
        ]
    );

    // Quelque chose à annuler : le libellé le dit.
    let annulable = Contexte {
        annulable: Some("la copie de 3 éléments".into()),
        ..Contexte::default()
    };
    let lignes = lignes_du_plus(&annulable);
    let annuler = lignes[0].as_ref().unwrap();
    assert_eq!(annuler.libelle, "Annuler la copie de 3 éléments");
    assert_eq!(annuler.raccourci.texte(), "Ctrl+Z");
    assert!(annuler.active);
    // Pendant une opération, Ctrl+Z attend sa fin : la ligne s'éteint, son libellé reste.
    let en_cours = Contexte {
        en_cours: true,
        ..annulable
    };
    let lignes = lignes_du_plus(&en_cours);
    let annuler = lignes[0].as_ref().unwrap();
    assert_eq!(annuler.libelle, "Annuler la copie de 3 éléments");
    assert!(!annuler.active);
}

#[test]
fn lignes_du_dessin_a() {
    let fichier = Contexte {
        choisis: 1,
        peut_coller: true,
        ..Contexte::default()
    };
    let lignes: Vec<Option<LigneMenu>> = [
        Action::Ouvrir,
        Action::Couper,
        Action::Copier,
        Action::Coller,
        Action::Renommer,
        Action::Supprimer,
        Action::SupprimerDefinitivement,
        Action::NouveauDossier,
        Action::ClaudeCode,
        Action::Codex,
        Action::Terminal,
        Action::VsCode,
        Action::PlusDOptions,
        Action::OuvrirAvec,
        Action::OuvrirNouvelOnglet,
    ]
    .into_iter()
    .map(|a| Some(ligne(a, &fichier)))
    .collect();
    assert_eq!(
        texte_du_menu(&lignes),
        [
            "Ouvrir [Entrée]",
            "Couper [Ctrl+X]",
            "Copier [Ctrl+C]",
            "Coller [Ctrl+V]",
            "Renommer [F2]",
            "Supprimer [Suppr] (danger)",
            "Supprimer définitivement [Maj+Suppr] (danger)",
            "Nouveau dossier [Ctrl+Maj+N]",
            "Ouvrir dans Claude Code [F12]",
            "Ouvrir dans Codex [Maj+F12]",
            "Ouvrir un terminal ici",
            "Ouvrir dans VS Code",
            "Plus d'options",
            "Ouvrir avec…",
            // Un fichier seul : pas de nouvel onglet.
            "Ouvrir dans un nouvel onglet (éteinte)",
        ]
    );
    // Rien de choisi : ni couper, ni copier, ni supprimer ; rien au presse-papiers, pas de
    // collage.
    let rien = Contexte::default();
    for a in [
        Action::Couper,
        Action::Copier,
        Action::Supprimer,
        Action::Coller,
    ] {
        assert!(!ligne(a, &rien).active, "{a:?}");
        assert!(!disponible(a, &rien), "{a:?}");
    }
    assert!(
        disponible(Action::CopierChemin, &rien),
        "le dossier courant"
    );
}

#[test]
fn lignes_d_un_fichier_d_un_dossier_et_du_fond() {
    // Le clic droit, d'après le dessin A : « Ouvrir avec… » n'est là que pour un fichier seul,
    // « Ouvrir » et le nouvel onglet que pour un élément seul ; une ligne présente sans effet
    // possible est éteinte (R182).
    const LANCEURS_ET_FIN: [&str; 9] = [
        "—",
        "Ouvrir dans Claude Code [F12]",
        "Ouvrir dans Codex [Maj+F12]",
        "Ouvrir un terminal ici",
        "Ouvrir dans VS Code",
        "Copier le chemin [Ctrl+Maj+C]",
        "—",
        "Plus d'options",
        "Propriétés [Alt+Entrée]",
    ];
    let menu = |cible, choisis, dossiers_choisis| {
        let c = Contexte {
            choisis,
            dossiers_choisis,
            ..Contexte::default()
        };
        texte_du_menu(&lignes_du_menu(cible, &c))
    };
    let lanceurs_et_fin = |debut: &[&str]| -> Vec<String> {
        let lignes = debut.iter().chain(&LANCEURS_ET_FIN);
        lignes.map(|s| (*s).to_owned()).collect()
    };
    let avec_la_fin = |debut: &[&str]| {
        // Les doublons se cherchent dans un dossier.
        let doublons = debut.contains(&"Ouvrir dans un nouvel onglet");
        let mut lignes = lanceurs_et_fin(debut);
        let avant = lignes.len() - 3;
        let ajoutees = [
            "Ajouter à une page",
            "Étiquette de couleur",
            "—",
            "Compresser",
        ];
        let doublons = doublons.then_some("Trouver les doublons");
        let ajoutees = ajoutees.into_iter().chain(doublons);
        lignes.splice(avant..avant, ajoutees.map(str::to_owned));
        lignes
    };
    let couper_a_supprimer = |renommer: &'static str| {
        [
            "Couper [Ctrl+X]",
            "Copier [Ctrl+C]",
            renommer,
            "Supprimer [Suppr] (danger)",
        ]
    };

    let un_fichier = [
        &["Ouvrir [Entrée]", "Ouvrir avec…", "—"][..],
        &couper_a_supprimer("Renommer [F2]"),
    ]
    .concat();
    assert_eq!(menu(CibleMenu::Lignes, 1, 0), avec_la_fin(&un_fichier));

    let un_dossier = [
        &[
            "Ouvrir [Entrée]",
            "Ouvrir dans un nouvel onglet",
            "Ouvrir dans l'autre panneau",
            "—",
        ][..],
        &couper_a_supprimer("Renommer [F2]"),
    ]
    .concat();
    assert_eq!(menu(CibleMenu::Lignes, 1, 1), avec_la_fin(&un_dossier));

    // Deux fichiers : ni « Ouvrir », ni « Ouvrir avec… » ; ils se renomment ensemble.
    let deux = avec_la_fin(&couper_a_supprimer("Renommer plusieurs éléments [F2]"));
    assert_eq!(menu(CibleMenu::Lignes, 2, 0), deux);
    // Un fichier et un dossier, ou deux dossiers : comme deux fichiers.
    assert_eq!(menu(CibleMenu::Lignes, 2, 1), deux);
    assert_eq!(menu(CibleMenu::Lignes, 2, 2), deux);

    // Le fond : Coller éteint sans fichiers au presse-papiers, Annuler sans rien à annuler.
    let fond = [
        "Coller [Ctrl+V] (éteinte)",
        "Annuler [Ctrl+Z] (éteinte)",
        "—",
        "Nouveau dossier [Ctrl+Maj+N]",
        "Nouveau fichier texte",
    ];
    let mut lignes_du_fond = lanceurs_et_fin(&fond);
    lignes_du_fond.insert(11, "Trouver les doublons".to_owned());
    assert_eq!(menu(CibleMenu::Fond, 0, 0), lignes_du_fond);
    let pret = Contexte {
        peut_coller: true,
        annulable: Some("la copie de 3 éléments".into()),
        ..Contexte::default()
    };
    let lignes = texte_du_menu(&lignes_du_menu(CibleMenu::Fond, &pret));
    assert_eq!(
        lignes[..2],
        ["Coller [Ctrl+V]", "Annuler la copie de 3 éléments [Ctrl+Z]"]
    );

    // Un résultat hors du dossier montré, fichier ou dossier : son emplacement d'abord.
    for (dossiers_choisis, debut) in [(0, &un_fichier), (1, &un_dossier)] {
        let c = Contexte {
            choisis: 1,
            dossiers_choisis,
            loin_du_dossier: true,
            ..Contexte::default()
        };
        let debut = [&["Ouvrir l'emplacement [Ctrl+Entrée]"][..], debut].concat();
        let menu = texte_du_menu(&lignes_du_menu(CibleMenu::Lignes, &c));
        assert_eq!(menu, avec_la_fin(&debut));
    }

    // « Ouvrir » sur un dossier seul prend le picto du dossier ouvert ; sur un fichier, non.
    let picto_dossier = |dossiers_choisis| {
        let c = Contexte {
            choisis: 1,
            dossiers_choisis,
            ..Contexte::default()
        };
        lignes_du_menu(CibleMenu::Lignes, &c)[0]
            .as_ref()
            .map(|l| (l.action, l.vise_un_dossier))
    };
    assert_eq!(picto_dossier(1), Some((Action::Ouvrir, true)));
    assert_eq!(picto_dossier(0), Some((Action::Ouvrir, false)));
}

#[test]
fn les_verbes_repris_de_windows() {
    // Les verbes du menu de Windows que Récif fait lui-même (R59) ; les autres restent à
    // Windows. Maj tenue, « delete » supprime pour de bon, après la boîte de confirmation.
    let cas = [
        ("rename", false, Some(Action::Renommer)),
        ("delete", false, Some(Action::Supprimer)),
        ("delete", true, Some(Action::SupprimerDefinitivement)),
        ("cut", false, Some(Action::Couper)),
        ("copy", true, Some(Action::Copier)),
        ("paste", false, Some(Action::Coller)),
        ("Delete", false, Some(Action::Supprimer)),
        // Repris depuis une page seulement (`menu_windows::repris`).
        ("windows.rename", false, Some(Action::Renommer)),
        ("windows.delete", false, Some(Action::Supprimer)),
        ("windows.recycle", true, Some(Action::Supprimer)),
        (
            "windows.permanentdelete",
            false,
            Some(Action::SupprimerDefinitivement),
        ),
        ("windows.cut", false, Some(Action::Couper)),
        ("moveto", false, Some(Action::DeplacerEnFace)),
        ("windows.moveto", false, Some(Action::DeplacerEnFace)),
        ("properties", false, None),
        ("open", false, None),
        ("", false, None),
    ];
    for (verbe, maj, attendue) in cas {
        assert_eq!(
            action_du_verbe(verbe, maj),
            attendue,
            "{verbe} (Maj : {maj})"
        );
    }
}

#[test]
fn un_verbe_de_windows_impossible_ici_dit_pourquoi() {
    // Windows a montré le verbe, Récif l'a repris mais ne peut pas le faire ici : il le dit
    // (R192). Possible, rien à dire.
    let rien = Contexte::default();
    assert_eq!(
        verbe_impossible(Action::Coller, &rien).as_deref(),
        Some("Rien à coller : le presse-papiers ne porte pas de fichiers.")
    );
    let a_coller = Contexte {
        peut_coller: true,
        ..Contexte::default()
    };
    assert_eq!(verbe_impossible(Action::Coller, &a_coller), None);
    assert_eq!(
        verbe_impossible(Action::Copier, &rien).as_deref(),
        Some("« Copier » : rien n'est choisi.")
    );
    let un = Contexte {
        choisis: 1,
        ..Contexte::default()
    };
    for action in [
        Action::Renommer,
        Action::Supprimer,
        Action::SupprimerDefinitivement,
        Action::Couper,
        Action::Copier,
    ] {
        assert_eq!(verbe_impossible(action, &un), None, "{action:?}");
    }
    let deux = Contexte {
        choisis: 2,
        ..Contexte::default()
    };
    assert_eq!(
        verbe_impossible(Action::Renommer, &deux).as_deref(),
        Some("« Renommer » n'est pas possible ici.")
    );
}

#[test]
fn les_fleches_sautent_separateurs_et_lignes_eteintes() {
    // Nouveau fichier texte, Copier le chemin, Trouver les doublons et Propriétés : quatre lignes
    // actives, la 2, la 7, la 9 et la 13 (voir `menu_plus`).
    let lignes = actives(&lignes_du_plus(&Contexte::default()));
    assert_eq!(
        ligne_suivante(&lignes, -1, 1),
        Some(2),
        "↓ sans curseur, ou Début"
    );
    assert_eq!(
        ligne_suivante(&lignes, lignes.len() as isize, -1),
        Some(13),
        "↑ sans curseur, ou Fin"
    );
    assert_eq!(
        ligne_suivante(&lignes, 2, 1),
        Some(7),
        "le séparateur et les lignes éteintes sautés"
    );
    assert_eq!(ligne_suivante(&lignes, 13, 1), None, "rien après");
    assert_eq!(ligne_suivante(&lignes, 2, -1), None, "rien avant");
    let annulable = Contexte {
        annulable: Some("la copie de 1 élément".into()),
        ..Contexte::default()
    };
    let lignes = actives(&lignes_du_plus(&annulable));
    assert_eq!(ligne_suivante(&lignes, -1, 1), Some(0));
    assert_eq!(ligne_suivante(&lignes, 0, 1), Some(2));
    assert_eq!(ligne_suivante(&lignes, 2, -1), Some(0));
    assert_eq!(
        ligne_suivante(&lignes, 99, -1),
        Some(13),
        "départ hors du menu"
    );
    assert_eq!(ligne_suivante(&[], -1, 1), None);
    // Sans sens, aucune ligne : même partie d'une ligne éteinte, elle ne boucle pas sans fin
    // (calculée sur un fil à part, pour que l'essai échoue au lieu de bloquer).
    let (envoi, reception) = mpsc::channel();
    std::thread::spawn(move || {
        let eteinte = actives(&lignes_du_plus(&Contexte::default()));
        let _ = envoi.send([0, 7].map(|depart| ligne_suivante(&eteinte, depart, 0)));
    });
    assert_eq!(
        reception.recv_timeout(Duration::from_secs(5)),
        Ok([None, None]),
        "sans sens : aucune ligne, sans boucle sans fin"
    );
}

/// Les lignes qui se choisissent au clavier : ni séparateur ni éteinte.
fn actives(lignes: &[Option<LigneMenu>]) -> Vec<bool> {
    lignes
        .iter()
        .map(|l| l.as_ref().is_some_and(|l| l.active))
        .collect()
}

/// « Partout » n'est aucun dossier : rien n'y arrive, et un lanceur ne vise que ce qui est choisi.
#[test]
fn partout_n_a_pas_de_dossier_d_arrivee() {
    use Action as A;
    const SANS_ARRIVEE: &str = "Pas de dossier d'arrivée dans « Partout »";
    const UN_DOSSIER: &str = "Choisis d'abord un dossier";
    const UN_SEUL: &str = "Choisis d'abord un seul élément";
    const UN_ELEMENT: &str = "Choisis d'abord un élément";
    let partout = |choisis, dossiers_choisis| Contexte {
        choisis,
        dossiers_choisis,
        peut_coller: true,
        montre: Montre::Partout,
        ..Contexte::default()
    };
    let (rien, fichier, dossier, deux) =
        (partout(0, 0), partout(1, 0), partout(1, 1), partout(2, 1));
    let raisons = |action| {
        [&rien, &fichier, &dossier, &deux].map(|c| {
            let ligne = ligne(action, c);
            assert_eq!(ligne.active, ligne.pourquoi.is_empty(), "{action:?} {c:?}");
            ligne.pourquoi
        })
    };
    for action in [A::Coller, A::NouveauDossier, A::NouveauFichier] {
        assert_eq!(raisons(action), [SANS_ARRIVEE; 4], "{action:?}");
    }
    for action in [A::Terminal, A::ClaudeCode, A::Codex] {
        assert_eq!(
            raisons(action),
            [UN_DOSSIER, UN_DOSSIER, "", UN_DOSSIER],
            "{action:?}"
        );
    }
    assert_eq!(raisons(A::VsCode), [UN_SEUL, "", "", UN_SEUL]);
    for action in [A::CopierChemin, A::Proprietes, A::PlusDOptions] {
        assert_eq!(raisons(action), [UN_ELEMENT, "", "", ""], "{action:?}");
    }
    // Ce qui agit sur les éléments choisis ne change pas.
    for action in [
        A::Couper,
        A::Copier,
        A::Supprimer,
        A::SupprimerDefinitivement,
    ] {
        assert!(!disponible(action, &rien), "{action:?}");
        assert!(disponible(action, &deux), "{action:?}");
    }
    assert!(disponible(A::Renommer, &fichier));
    // La raison d'un collage est « Partout », pas le presse-papiers.
    let vide = Contexte {
        peut_coller: false,
        ..partout(0, 0)
    };
    assert_eq!(ligne(A::Coller, &vide).pourquoi, SANS_ARRIVEE);
    let dit = verbe_impossible(A::Coller, &rien);
    assert_eq!(
        dit.as_deref(),
        Some("Pas de dossier d'arrivée dans « Partout ».")
    );
}

#[test]
fn rien_ne_s_envoie_a_partout() {
    for action in [Action::CopierEnFace, Action::DeplacerEnFace] {
        let c = Contexte {
            choisis: 1,
            montre_en_face: Montre::Partout,
            ..Contexte::default()
        };
        let ligne = ligne(action, &c);
        assert!(!ligne.active);
        assert_eq!(ligne.pourquoi, "Pas de dossier d'arrivée dans « Partout »");
        // Depuis « Partout », si.
        let c = Contexte {
            choisis: 1,
            en_face: true,
            montre: Montre::Partout,
            ..Contexte::default()
        };
        assert!(disponible(action, &c));
    }
}

/// Une page ne touche pas aux vrais dossiers (R1201) : rien n'y arrive, rien de ce qu'elle réunit ne part du
/// sien, et supprimer ou renommer ne vise que la fiche.
#[test]
fn une_page_ne_change_rien_aux_vrais_dossiers() {
    use Action as A;
    let page = |choisis, dossiers_choisis| Contexte {
        choisis,
        dossiers_choisis,
        peut_coller: true,
        en_face: true,
        montre: Montre::Page,
        ..Contexte::default()
    };
    let (rien, fichier, dossier) = (page(0, 0), page(1, 0), page(1, 1));
    let plusieurs = page(3, 1);
    for action in [A::Supprimer, A::SupprimerDefinitivement] {
        for c in [&fichier, &dossier, &plusieurs] {
            let ligne = ligne(action, c);
            assert!(ligne.active, "{action:?}");
            assert_eq!(ligne.libelle, "Retirer de la page");
            assert!(!ligne.danger, "rien ne se perd");
            assert!(ligne.retire, "pas de corbeille");
        }
        let ailleurs = Contexte {
            montre: Montre::default(),
            ..fichier.clone()
        };
        let ligne = ligne(action, &ailleurs);
        assert!(ligne.danger && !ligne.retire);
        assert!(!disponible(action, &rien));
    }
    assert!(disponible(A::Renommer, &fichier) && disponible(A::Renommer, &dossier));
    assert!(!disponible(A::Renommer, &rien) && !disponible(A::Renommer, &plusieurs));
    for action in [A::Couper, A::DeplacerEnFace] {
        for c in [&rien, &fichier, &dossier] {
            let ligne = ligne(action, c);
            assert!(!ligne.active, "{action:?}");
            let pourquoi = "Une page ne change rien aux vrais dossiers";
            assert_eq!(ligne.pourquoi, pourquoi, "{action:?}");
        }
    }
    for action in [A::Coller, A::NouveauDossier, A::NouveauFichier] {
        let ligne = ligne(action, &dossier);
        assert!(!ligne.active, "{action:?}");
        assert_eq!(ligne.pourquoi, "Pas de dossier d'arrivée sur une page");
    }
    for action in [A::Copier, A::CopierEnFace, A::CopierChemin, A::Proprietes] {
        assert!(disponible(action, &fichier), "{action:?}");
        assert!(!disponible(action, &rien), "{action:?}");
    }
    assert!(disponible(A::ClaudeCode, &dossier) && !disponible(A::ClaudeCode, &rien));
    // Et rien ne s'y envoie d'en face.
    let vers_elle = Contexte {
        choisis: 1,
        montre_en_face: Montre::Page,
        ..Contexte::default()
    };
    let ligne = ligne(A::CopierEnFace, &vers_elle);
    assert!(!ligne.active);
    assert_eq!(ligne.pourquoi, "Pas de dossier d'arrivée sur une page");
}

/// Les quatre combinaisons, dans chaque menu où ils se proposent : le premier montré a F12, l'autre Maj+F12, et celui qui ne
/// se montre pas ne se fait pas non plus.
#[test]
fn chaque_menu_montre_les_assistants_voulus() {
    use Action as A;
    let menus = [
        (Montre::Dossier, CibleMenu::Lignes),
        (Montre::Dossier, CibleMenu::Fond),
        (Montre::Partout, CibleMenu::Lignes),
        (Montre::Page, CibleMenu::Lignes),
        (Montre::Recents, CibleMenu::Lignes),
        (Montre::Ailleurs, CibleMenu::Lignes),
        (Montre::Ailleurs, CibleMenu::Fond),
    ];
    for (claude_code, codex, attendus) in [
        (
            true,
            true,
            &[
                "Ouvrir dans Claude Code [F12]",
                "Ouvrir dans Codex [Maj+F12]",
            ][..],
        ),
        (true, false, &["Ouvrir dans Claude Code [F12]"]),
        (false, true, &["Ouvrir dans Codex [F12]"]),
        (false, false, &[]),
    ] {
        for (montre, cible) in menus {
            let choisis = usize::from(cible == CibleMenu::Lignes);
            let c = Contexte {
                choisis,
                dossiers_choisis: choisis,
                montre,
                assistants: Assistants { claude_code, codex },
                ..Contexte::default()
            };
            let mut lignes = texte_du_menu(&lignes_du_menu(cible, &c));
            assert!(
                !lignes
                    .windows(2)
                    .any(|deux| deux[0] == "—" && deux[1] == "—")
            );
            lignes.retain(|ligne| ligne.contains("Claude") || ligne.contains("Codex"));
            assert_eq!(lignes, attendus, "{montre:?} {cible:?}");
            assert_eq!(disponible(A::ClaudeCode, &c), claude_code);
            assert_eq!(disponible(A::Codex, &c), codex);
        }
        // Où aucun ne s'ouvre, ceux qui se montrent disent pourquoi ; les autres, rien.
        let ailleurs = Contexte {
            montre: Montre::Ailleurs,
            assistants: Assistants { claude_code, codex },
            refus_du_terminal: "Pas ici",
            ..Contexte::default()
        };
        for (action, montre) in [(A::ClaudeCode, claude_code), (A::Codex, codex)] {
            let ligne = ligne(action, &ailleurs);
            assert!(!ligne.active);
            assert_eq!(ligne.pourquoi, if montre { "Pas ici" } else { "" });
        }
    }
}

/// Une seule des deux se montre, à côté d'« Ajouter à une page » ; jamais au fond.
#[test]
fn un_dossier_s_epingle_ou_se_retire() {
    use Action as A;
    for montre in [Montre::Dossier, Montre::Page, Montre::Recents] {
        for (favoris, voulue, autre) in [
            (
                SurLesFavoris::PasEpingle,
                A::EpinglerAuxFavoris,
                A::RetirerDesFavoris,
            ),
            (
                SurLesFavoris::Epingle,
                A::RetirerDesFavoris,
                A::EpinglerAuxFavoris,
            ),
        ] {
            let c = Contexte {
                choisis: 1,
                dossiers_choisis: 1,
                montre,
                favoris,
                ..Contexte::default()
            };
            let actions = |cible| -> Vec<Action> {
                let lignes = lignes_du_menu(cible, &c);
                lignes.iter().flatten().map(|l| l.action).collect()
            };
            let lignes = actions(CibleMenu::Lignes);
            let rang = lignes.iter().position(|a| *a == voulue).unwrap();
            assert_eq!(lignes[rang - 1], A::AjouterAUnePage);
            assert!(!lignes.contains(&autre));
            assert!(disponible(voulue, &c) && !disponible(autre, &c));
            assert!(!actions(CibleMenu::Fond).contains(&voulue));
        }
    }
}

/// Sans rien qui les appelle dans le contexte, ni menu ni touche ne les propose.
#[test]
fn les_favoris_et_la_soundboard_ne_se_proposent_pas_d_eux_memes() {
    let neuves = [
        Action::EpinglerAuxFavoris,
        Action::RetirerDesFavoris,
        Action::AjouterALaSoundboard,
    ];
    for montre in [
        Montre::Dossier,
        Montre::Partout,
        Montre::Page,
        Montre::Corbeille,
        Montre::Recents,
        Montre::Ailleurs,
        Montre::Docker,
    ] {
        for (choisis, dossiers_choisis) in [(0, 0), (1, 0), (1, 1), (2, 1)] {
            let c = Contexte {
                choisis,
                dossiers_choisis,
                montre,
                ..Contexte::default()
            };
            let menus = [CibleMenu::Lignes, CibleMenu::Fond].map(|m| lignes_du_menu(m, &c));
            let mut lignes = menus.iter().flatten().flatten();
            assert!(!lignes.any(|l| neuves.contains(&l.action)), "{c:?}");
            assert!(!neuves.iter().any(|a| disponible(*a, &c)), "{c:?}");
        }
    }
}
