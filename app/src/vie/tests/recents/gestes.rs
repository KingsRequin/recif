//! Chaque geste sur les Récents : les vrais éléments ne changent jamais. Le disque est relu après chacun.

use recif_core::depot::{EffetsDepot, Touches};
use recif_core::disposition::Cote;
use recif_sys::glisser::Depart;
use recif_sys::menu_windows::Choix;
use recif_ui::ActionUi;
use slint::platform::Key;

use super::*;
use crate::actions::TOUTES;
use crate::actions::chantier::retenues;
use crate::liaison::depot::{Lache, lacher};
use crate::liaison::essais::{centre_de, lieu_de_la_barre, onglet_de, vide_de};
use crate::liaison::outils::essais::AJOUTENT;

const RIEN: Touches = Touches {
    ctrl: false,
    maj: false,
    alt: false,
    droit: false,
};
const MAJ: Touches = Touches { maj: true, ..RIEN };

/// Le contenu de chaque fichier sous `dossier`, et les dossiers, hors l'historique lui-même.
pub(super) fn photo(dossier: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    let mut vus = Vec::new();
    for element in fs::read_dir(dossier).unwrap() {
        let chemin = element.unwrap().path();
        if chemin.is_dir() {
            vus.extend(photo(&chemin));
            vus.push((chemin, None));
        } else if !chemin
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .contains("json")
        {
            let contenu = fs::read(&chemin).unwrap();
            vus.push((chemin, Some(contenu)));
        }
    }
    vus.sort();
    vus
}

/// L'onglet est sur les Récents : `[a\un.txt, b\deux.txt, d]`, `d` un dossier qui contient `dedans.txt`.
pub(super) struct Trois {
    e: Essai,
    pub(super) un: PathBuf,
    pub(super) deux: PathBuf,
    pub(super) dossier: PathBuf,
}

impl std::ops::Deref for Trois {
    type Target = Essai;

    fn deref(&self) -> &Essai {
        &self.e
    }
}

pub(super) fn noter(chemin: &Path) {
    recents::noter(recents::maintenant(), chemin, chemin.is_dir());
}

impl Trois {
    pub(super) fn nouveaux() -> Self {
        let e = Essai::avec(|racine| {
            for (n, nom) in [r"d\dedans.txt", r"b\deux.txt", r"a\un.txt"]
                .iter()
                .enumerate()
            {
                let chemin = racine.join(nom);
                fs::write(&chemin, nom).unwrap();
                recents::fixer_l_heure(MIDI + n as i64);
                noter(match n {
                    0 => chemin.parent().unwrap(),
                    _ => &chemin,
                });
            }
        });
        let essai = Self {
            un: e.chemin(r"a\un.txt"),
            deux: e.chemin(r"b\deux.txt"),
            dossier: e.chemin("d"),
            e,
        };
        essai.aux_recents();
        essai
    }

    pub(super) fn tous(&self) -> Vec<PathBuf> {
        vec![self.un.clone(), self.deux.clone(), self.dossier.clone()]
    }

    pub(super) fn aux_recents(&self) {
        self.aller(Path::new("récents"));
    }

    pub(super) fn texte(&self, texte: &str, ctrl: bool, maj: bool) {
        (self.ui).invoke_touche_liste(texte.into(), ctrl, maj, false, false, false);
        self.tourner();
    }

    pub(super) fn suppr(&self, maj: bool) {
        self.texte(&char::from(Key::Delete).to_string(), false, maj);
    }

    /// En face, le dossier `c`, vide ; le panneau des Récents reste l'actif.
    pub(super) fn dossier_en_face(&self) {
        let c = self.chemin("c");
        noter(&c);
        self.tourner();
        self.choisir(&[&c]);
        self.action(Action::OuvrirEnFace);
        self.geste(|p| p.invoke_prendre(UN));
    }

    pub(super) fn glisser(&self, chemin: &Path, vers: (f32, f32), touches: Touches) {
        let (x, y) = vers;
        self.fictif.lache.set(Some(Lache { x, y, touches }));
        let rang = self.rang(chemin);
        self.geste(|p| p.invoke_glisser_ligne(UN, rang, false));
        self.passer(1);
    }
}

/// Une ligne du tableau des gestes par bloc.
#[test]
fn aucun_geste_des_recents_ne_touche_au_disque() {
    let e = Trois::nouveaux();
    let avant = photo(&e.racine);
    let intact = |quoi: &str| {
        assert_eq!(photo(&e.racine), avant, "{quoi}");
        assert!(!e.boite().get_ouverte(), "{quoi}");
        assert_eq!(retenues(), 0, "la garde a servi : {quoi}");
    };

    // Suppr, le bouton : la ligne part, l'élément reste.
    let retraits: [(&str, &dyn Fn()); 2] = [
        ("Suppr", &|| e.suppr(false)),
        ("bouton", &|| e.action(Action::Supprimer)),
    ];
    for (quoi, retirer) in retraits {
        e.choisir(&[&e.un, &e.dossier]);
        retirer();
        intact(quoi);
        assert_eq!(retenus(), std::slice::from_ref(&e.deux), "{quoi}");
        assert_eq!(
            e.avis(),
            "2 éléments retirés des Récents. Rien n'est supprimé."
        );
        // Ctrl+Z rend les lignes, à leur place.
        e.texte("z", true, false);
        intact(quoi);
        assert_eq!(retenus(), e.tous(), "{quoi}");
    }

    // Maj+Suppr, renommer, couper, par le clavier ou le bouton : refusés, et dits.
    let refus: [(&str, &dyn Fn()); 6] = [
        ("Maj+Suppr", &|| e.suppr(true)),
        ("Supprimer définitivement", &|| {
            e.action(Action::SupprimerDefinitivement);
        }),
        ("F2", &|| {
            e.texte(&char::from(Key::F2).to_string(), false, false);
        }),
        ("Renommer", &|| e.action(Action::Renommer)),
        ("Ctrl+X", &|| e.texte("x", true, false)),
        ("Couper", &|| e.action(Action::Couper)),
    ];
    for (quoi, geste) in refus {
        e.choisir(&[&e.un]);
        geste();
        intact(quoi);
        assert_eq!(retenus(), e.tous(), "{quoi}");
        assert!(e.avis().contains("Récents"), "{quoi} : {}", e.avis());
        assert!(e.fictif.presse_papiers.borrow().is_none(), "{quoi}");
    }

    // Créer, coller : rien n'arrive dans cette liste.
    e.choisir(&[&e.un]);
    e.texte("c", true, false);
    let arrivees: [(&str, &dyn Fn()); 3] = [
        ("Ctrl+V", &|| e.texte("v", true, false)),
        ("Nouveau dossier", &|| e.action(Action::NouveauDossier)),
        ("Nouveau fichier", &|| e.action(Action::NouveauFichier)),
    ];
    for (quoi, geste) in arrivees {
        geste();
        intact(quoi);
        assert!(
            e.avis().starts_with("Rien n'arrive"),
            "{quoi} : {}",
            e.avis()
        );
    }
}

/// Le menu de Windows agirait sur les vrais fichiers : ni « Plus d'options », ni Maj+clic droit ne l'ouvrent, sur
/// une ligne ou sur le fond, et « Coller » n'arrive dans aucun dossier.
#[test]
fn le_menu_de_windows_ne_s_ouvre_pas_dans_les_recents() {
    let e = Trois::nouveaux();
    e.choisir(&[&e.un]);
    e.texte("c", true, false);
    assert!(e.fictif.presse_papiers.borrow().is_some(), "de quoi coller");
    let avant = photo(&e.racine);
    let demander = |quoi: &str, chemin: &Path| match quoi {
        "Plus d'options" => e.action(Action::PlusDOptions),
        "Maj+clic droit" => {
            let rang = e.rang(chemin);
            e.geste(|p| p.invoke_menu_ligne(UN, rang, 300.0, 200.0, true));
        }
        _ => e.geste(|p| p.invoke_menu_fond(UN, 300.0, 600.0, true)),
    };
    for quoi in [
        "Plus d'options",
        "Maj+clic droit",
        "Maj+clic droit sur le fond",
    ] {
        for chemin in [&e.un, &e.dossier] {
            for verbe in ["paste", "delete", "rotate90"] {
                let (verbe, maj) = (verbe.to_owned(), false);
                (e.fictif.choix_du_menu).replace(Some(Choix::Verbe { verbe, maj }));
                e.choisir(&[chemin]);
                demander(quoi, chemin);
                e.passer(1);
                assert_eq!(photo(&e.racine), avant, "{quoi}");
                assert!(e.fictif.verbes_de_windows.borrow().is_empty(), "{quoi}");
                assert!(e.fictif.choix_du_menu.take().is_some(), "ouvert : {quoi}");
                assert!(
                    e.avis().contains("« Ouvrir l'emplacement »"),
                    "{quoi} : {}",
                    e.avis()
                );
            }
        }
    }
    assert_eq!(retenus(), e.tous());
}

/// Aucune action de l'appli, une par une, ne change quoi que ce soit, hors « Copier en face », qui n'ajoute
/// qu'une copie ([`ce_qui_part_des_recents_est_une_copie`]), et les archives, qui se font à côté.
#[test]
fn aucune_action_des_recents_ne_touche_au_disque() {
    let e = Trois::nouveaux();
    let avant = photo(&e.racine);
    for action in TOUTES {
        if action == Action::CopierEnFace || AJOUTENT.contains(&action) {
            continue;
        }
        for choisi in [&e.un, &e.dossier] {
            e.tous().iter().rev().for_each(|chemin| noter(chemin));
            e.geste(|p| p.invoke_prendre(UN));
            e.aux_recents();
            e.choisir(&[choisi]);
            e.action(action);
            e.passer(1);
            if e.boite().get_ouverte() {
                e.boite().invoke_renoncer();
                e.tourner();
            }
            assert_eq!(photo(&e.racine), avant, "{action:?}");
            assert_eq!(retenues(), 0, "la garde a servi : {action:?}");
            assert!(e.fictif.verbes_de_windows.borrow().is_empty(), "{action:?}");
        }
    }
}

/// Glisser vers un dossier copie, même avec Maj, qui déplace ailleurs ; Couper puis coller ne fait rien.
#[test]
fn ce_qui_part_des_recents_est_une_copie() {
    let e = Trois::nouveaux();
    e.dossier_en_face();
    let en_face = vide_de(e.numero, Cote::Second);
    e.glisser(&e.un, en_face, RIEN);
    assert_eq!(
        fs::read(e.chemin(r"c\un.txt")).unwrap(),
        fs::read(&e.un).unwrap()
    );
    let avant = photo(&e.racine);

    // Windows ne propose pas de déplacer : ce geste-là n'a aucun effet.
    e.glisser(&e.deux, en_face, MAJ);
    let permis: Vec<_> = (e.fictif.glisses.borrow().iter().map(|d| d.permis)).collect();
    assert_eq!(permis, [EffetsDepot::SANS_DEPLACER; 2]);
    assert_eq!(photo(&e.racine), avant, "ni déplacé, ni copié");

    // Couper puis coller en face : rien n'a été coupé.
    e.choisir(&[&e.deux]);
    e.texte("x", true, false);
    e.geste(|p| p.invoke_prendre(CoteUi::Second));
    e.texte("v", true, false);
    assert_eq!(photo(&e.racine), avant);
    e.geste(|p| p.invoke_prendre(UN));

    // Déplacer en face est refusé ; copier puis coller, non.
    e.choisir(&[&e.deux]);
    e.action(Action::DeplacerEnFace);
    assert_eq!(photo(&e.racine), avant);
    e.texte("c", true, false);
    e.geste(|p| p.invoke_prendre(CoteUi::Second));
    e.texte("v", true, false);
    assert!(e.deux.exists() && e.chemin(r"c\deux.txt").exists());
}

/// Depuis les Récents vers la corbeille ; et un vrai fichier vers les Récents, leur onglet ou leur entrée.
#[test]
fn rien_ne_se_depose_ni_sur_la_corbeille_ni_dans_les_recents() {
    let e = Trois::nouveaux();
    e.dossier_en_face();
    e.geste(|p| p.invoke_prendre(CoteUi::Second));
    e.geste(|p| p.invoke_saisir(CoteUi::Second));
    e.geste(|p| p.invoke_valider_saisie(CoteUi::Second, "corbeille".into()));
    e.geste(|p| p.invoke_prendre(UN));
    let avant = photo(&e.racine);
    let lignes = retenus();
    // La barre peut encore bouger, ses disques à peine lus : chaque point se prend au moment de lâcher.
    let sur_la_corbeille: [&dyn Fn() -> (f32, f32); 2] =
        [&|| lieu_de_la_barre(e.numero, 1), &|| {
            vide_de(e.numero, Cote::Second)
        }];
    for ou in sur_la_corbeille {
        for touches in [RIEN, MAJ] {
            e.passer(1);
            e.glisser(&e.un, ou(), touches);
            assert_eq!(photo(&e.racine), avant);
        }
    }

    let depart = Depart {
        chemins: vec![e.chemin(r"d\dedans.txt")],
        noms: Vec::new(),
        droit: false,
        permis: EffetsDepot::TOUS,
        image: None,
    };
    let rang = e.rang(&e.chemin("c")) as usize;
    let sur_les_recents: [&dyn Fn() -> (f32, f32); 4] = [
        &|| lieu_de_la_barre(e.numero, 0),
        &|| vide_de(e.numero, Cote::Premier),
        &|| onglet_de(e.numero, Cote::Premier, 0),
        &|| centre_de(e.numero, Cote::Premier, rang),
    ];
    for ou in sur_les_recents {
        e.passer(1);
        let ((x, y), touches) = (ou(), RIEN);
        let effet = lacher(e.numero, &depart, Lache { x, y, touches });
        e.tourner();
        assert_eq!(effet, EffetsDepot::AUCUN);
        assert_eq!(photo(&e.racine), avant);
        assert_eq!(retenus(), lignes);
    }
}

/// Ouvrir, l'emplacement, Claude Code et les autres visent le vrai élément.
#[test]
fn ce_qui_se_fait_vise_le_vrai_element() {
    use crate::exterieur::Programme;
    let e = Trois::nouveaux();
    e.ouvrir(&e.un);
    assert_eq!(e.fictif.lances.take(), [Programme::Ouvrir(e.un.clone())]);
    for (action, attendu) in [
        (
            Action::Proprietes,
            Programme::Proprietes(vec![e.deux.clone()]),
        ),
        (Action::VsCode, Programme::VsCode(e.deux.clone())),
        (Action::OuvrirAvec, Programme::OuvrirAvec(e.deux.clone())),
    ] {
        e.choisir(&[&e.deux]);
        e.action(action);
        assert_eq!(e.fictif.lances.take(), [attendu], "{action:?}");
    }
    e.choisir(&[&e.dossier]);
    e.action(Action::ClaudeCode);
    e.action(Action::Codex);
    e.action(Action::Terminal);
    let dossier = e.dossier.clone();
    assert_eq!(
        e.fictif.lances.take(),
        [
            Programme::ClaudeCode(dossier.clone()),
            Programme::Codex(dossier.clone()),
            Programme::Terminal(dossier)
        ]
    );
    e.choisir(&[&e.un]);
    e.action(Action::OuvrirEmplacement);
    e.attendre(|e| rang_de(e.numero, &e.chemin(r"a\un.txt")) == Some(0));
    assert_eq!(chemins_choisis(e.numero), std::slice::from_ref(&e.un));
    // Un dossier s'ouvre dans l'onglet.
    e.aux_recents();
    e.ouvrir(&e.dossier);
    assert_eq!(
        crate::liaison::essais::dossier_montre(e.numero),
        Some(e.dossier.clone())
    );
}

#[test]
fn le_menu_des_recents_ne_montre_que_ce_qui_s_y_fait() {
    let e = Trois::nouveaux();
    let rang = e.rang(&e.un);
    e.geste(|p| p.invoke_menu_ligne(UN, rang, 300.0, 200.0, false));
    let lignes: Vec<_> = slint::Model::iter(&e.ui.get_menu_actions()).collect();
    // Ni le marque-page des pages, ni la corbeille.
    let retrait = lignes.iter().find(|l| l.action == ActionUi::Supprimer);
    let retrait = retrait.expect("de quoi retirer");
    assert!(retrait.oublie && !retrait.retire && !retrait.danger);
    let lignes: Vec<(ActionUi, String)> = (lignes.iter())
        .map(|ligne| (ligne.action, ligne.libelle.to_string()))
        .collect();
    let libelle = |action| {
        let sienne = lignes.iter().find(|(a, _)| *a == action);
        sienne.map(|(_, libelle)| libelle.as_str())
    };
    assert_eq!(libelle(ActionUi::Supprimer), Some("Retirer des Récents"));
    assert!(libelle(ActionUi::OuvrirEmplacement).is_some());
    for absente in [
        ActionUi::Renommer,
        ActionUi::Couper,
        ActionUi::Coller,
        ActionUi::PlusDOptions,
    ] {
        assert_eq!(libelle(absente), None, "{absente:?}");
    }
}

/// « Tout effacer… » demande, puis vide la liste, le fichier et ses copies, sans rien rendre ensuite.
#[test]
fn tout_effacer_vide_la_liste_et_le_fichier_sans_toucher_aux_elements() {
    let e = Trois::nouveaux();
    let copie = e.chemin("recents.json.bak");
    fs::write(&copie, "des chemins").unwrap();
    e.choisir(&[&e.un]);
    e.suppr(false);
    let avant = photo(&e.racine);
    e.action(Action::EffacerLesRecents);
    assert!(e.boite().get_ouverte());
    assert_eq!(e.boite().get_signe(), recif_ui::SigneDeBoite::Gomme);
    e.boite().invoke_renoncer();
    e.tourner();
    assert_eq!(retenus().len(), 2);

    e.action(Action::EffacerLesRecents);
    e.boite().invoke_confirmer();
    e.tourner();
    assert!(retenus().is_empty());
    assert_eq!(
        e.avis(),
        "Les Récents sont effacés. Aucun fichier n'a été touché."
    );
    assert_eq!(rang_de(e.numero, &e.deux), None);
    assert!(recents::vider(GARDE_FOU));
    assert!(!copie.exists());
    let ecrit = fs::read_to_string(e.chemin("recents.json")).unwrap();
    assert!(!ecrit.contains("txt"), "{ecrit}");
    // Le retrait d'avant ne revient pas.
    e.texte("z", true, false);
    assert!(retenus().is_empty());
    assert_eq!(photo(&e.racine), avant);
}

/// Un seul historique : ce qu'une fenêtre note, retire ou efface, l'autre le montre.
#[test]
fn deux_fenetres_un_seul_historique() {
    let e = Trois::nouveaux();
    e.banc.ouvrir(Some("a"));
    e.banc.naitre();
    let montrees = e.banc.montrees();
    let autre = *montrees.iter().find(|n| **n != e.numero).unwrap();
    tourner(&e.boucle, autre);
    let ui = e.banc.vie(|vie| {
        let fenetre = vie.fenetres.iter().find(|f| f.numero == autre);
        fenetre.unwrap().ui.clone_strong()
    });
    let panneaux = ui.global::<Panneaux>();
    panneaux.invoke_saisir(UN);
    panneaux.invoke_valider_saisie(UN, "récents".into());
    tourner(&e.boucle, autre);
    let vus = |numero| {
        e.tous()
            .iter()
            .filter(|c| rang_de(numero, c).is_some())
            .count()
    };
    assert_eq!((vus(e.numero), vus(autre)), (3, 3));

    e.choisir(&[&e.un]);
    e.suppr(false);
    tourner(&e.boucle, autre);
    assert_eq!((vus(e.numero), vus(autre)), (2, 2));
    e.action(Action::EffacerLesRecents);
    e.boite().invoke_confirmer();
    e.tourner();
    tourner(&e.boucle, autre);
    assert_eq!((vus(e.numero), vus(autre)), (0, 0));
}

/// Le journal, `debug` compris, ne nomme rien de ce qui est dans les Récents. Les lignes de l'extérieur
/// fictif, qui n'existent pas dans l'appli, disent leur cible.
#[test]
fn le_journal_ne_nomme_aucun_element_des_recents() {
    const SECRET: &str = "secret-7c2e";
    let e = Essai::avec(|racine| {
        let chemin = racine.join(format!(r"b\{SECRET}.txt"));
        fs::write(&chemin, "").unwrap();
        noter(&chemin);
        noter(&racine.join(format!("{SECRET}-parti")));
        fs::create_dir(racine.join(SECRET)).unwrap();
        noter(&racine.join(SECRET));
    });
    let chemin = e.chemin(&format!(r"b\{SECRET}.txt"));
    e.aller(Path::new("récents"));
    for en_panne in [false, true] {
        e.fictif.lancements_en_panne.set(en_panne);
        e.ouvrir(&chemin);
        for action in [
            Action::Copier,
            Action::CopierChemin,
            Action::Terminal,
            Action::VsCode,
            Action::Proprietes,
            Action::PlusDOptions,
            Action::Renommer,
            Action::SupprimerDefinitivement,
        ] {
            e.choisir(&[&chemin]);
            e.action(action);
            e.passer(1);
        }
    }
    e.choisir(&[&chemin]);
    e.action(Action::Supprimer);
    e.action(Action::Annuler);
    // Le dossier s'ouvre, puis le fichier depuis son propre dossier, où rien ne dit qu'il est retenu.
    e.ouvrir(&e.chemin(SECRET));
    e.aller(&e.chemin("b"));
    e.ouvrir(&chemin);
    e.passer(1);
    recents::effacer_tout();
    e.tourner();
    let dites = crate::journal::essai::lignes_avec(SECRET);
    let reelles: Vec<_> = (dites.iter())
        .filter(|l| !l.contains("fictif") && !l.contains("fictive"))
        .collect();
    assert_eq!(reelles, Vec::<&String>::new());
}
