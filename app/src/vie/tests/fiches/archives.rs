//! Compresser et extraire, par les menus et le clavier : ce qui part, et la boîte où une archive attend une réponse. Fermée
//! sans réponse, d'où que cela vienne, elle ne laisse rien au chantier.

use recif_core::extraction::Mot;
use recif_sys::operations::{BilanDArchive, Manque};
use recif_ui::{Extraction, GenreBoite};
use slint::LogicalPosition;
use slint::platform::PointerEventButton;

use super::*;
use crate::actions::chantier::{Chantier, avec_chantier};
use crate::liaison::essais::ouvrir_une_boite_d_outil;

const MOT: Manque = Manque::MotDePasse(Mot::Absent);
const SANS_REPONSE: &str = "« a.7z » attendait une réponse : rien n'a été fait.";
const FAUX: Manque = Manque::MotDePasse(Mot::Faux);
const DOUTE: Manque = Manque::MotDePasse(Mot::Douteux);

/// Un vrai dossier de ces fichiers, montré, la fenêtre ayant le clavier.
fn dans_un_dossier(noms: &[&str]) -> Essai {
    let e = Essai::neuf();
    for nom in noms {
        fs::write(e.banc.chemin("e").join(nom), "").unwrap();
    }
    e.geste(|p| p.invoke_activer_onglet(UN, 1));
    (e.ui.window()).dispatch_event(WindowEvent::WindowActiveChanged(true));
    e
}

/// L'extraction de `a.7z` attend cette réponse.
fn qui_demande(manque: Manque) -> Essai {
    let e = dans_un_dossier(&["a.7z", "b.txt"]);
    e.il_manquera(manque);
    e.extraire(&[0]);
    e
}

fn en_suspens() -> usize {
    avec_chantier(|c| c.en_suspens()).unwrap()
}

impl Essai {
    fn question(&self) -> Extraction<'_> {
        self.ui.global::<Extraction>()
    }

    fn demande_une_reponse(&self) -> bool {
        self.ui.global::<Boites>().get_genre() == GenreBoite::Extraction
    }

    /// La prochaine archive menée le dira.
    fn il_manquera(&self, manque: Manque) {
        self.fictif.archives.borrow_mut().push_back(BilanDArchive {
            manque: Some(manque),
            ..BilanDArchive::default()
        });
    }

    fn extraire(&self, rangs: &[i32]) {
        self.choisir(rangs);
        self.action(Action::ExtraireIci);
    }

    fn taper(&self, texte: &str) {
        for lettre in texte.chars() {
            self.presser(lettre);
        }
    }

    /// Rien ne reste de la question : ni boîte, ni mot de passe, ni opération.
    fn verifier_l_oubli(&self, comment: &str) {
        self.tourner();
        assert!(!self.demande_une_reponse(), "{comment}");
        assert_eq!(en_suspens(), 0, "{comment}");
        assert_eq!(self.question().get_mot_de_passe(), "", "{comment}");
        assert!(!self.question().get_visible(), "{comment}");
    }

    /// Les extractions demandées : le nom de l'archive, à côté de laquelle chacune arrive.
    fn extraites(&self) -> Vec<String> {
        let demandes = self.demandes();
        let nom = |demande: &Demande| {
            let Demande::Extraire { archive, dossier } = demande else {
                panic!("{demande:?}");
            };
            assert_eq!(archive.parent(), Some(dossier.as_path()));
            archive.file_name().unwrap().to_str().unwrap().to_owned()
        };
        demandes.iter().map(nom).collect()
    }

    /// La seule compression demandée : ses sources et son zip, depuis le dossier de l'essai.
    fn compressee(&self) -> (Vec<String>, String) {
        let demandes = self.demandes();
        let [Demande::Compresser { sources, archive }] = &demandes[..] else {
            panic!("{demandes:?}");
        };
        let racines = [self.banc.chemin(""), self.reel("")];
        let relatif = |chemin: &Path| {
            let relatif = racines.iter().find_map(|r| chemin.strip_prefix(r).ok());
            relatif.unwrap_or(chemin).display().to_string()
        };
        (
            sources.iter().map(|s| relatif(s)).collect(),
            relatif(archive),
        )
    }
}

/// Une touche déjà partie quand la question surgit n'y répond pas, et ne se garde pas pour plus tard.
#[test]
fn une_touche_deja_partie_ne_repond_pas() {
    let e = qui_demande(Manque::Taux);
    for touche in [Key::Return, Key::Space] {
        e.presser(touche);
        assert!(e.demande_une_reponse());
    }
    e.banc.laisser_lire(&e.ui);
    e.tourner();
    assert!(e.demande_une_reponse());
    e.presser(Key::Return);
    assert!(!e.demande_une_reponse());
}

#[test]
fn chaque_archive_s_extrait_a_son_tour() {
    let e = dans_un_dossier(&["a.zip", "b.tar.gz", "c.txt"]);
    e.fictif.retenir.set(true);
    e.extraire(&[0, 1]);
    let en_cours = avec_chantier(|c| c.libelles_en_cours()).unwrap();
    assert_eq!(en_cours.len(), 2, "{en_cours:?}");
    assert!(en_cours[1].starts_with("En attente"), "{en_cours:?}");
    e.fictif.retenir.set(false);
    e.fictif.finir();
    e.tourner();
    assert_eq!(e.extraites(), ["a.zip", "b.tar.gz"]);
    // Avec autre chose qu'une archive, rien ne part.
    e.oublier();
    e.extraire(&[0, 2]);
    assert!(e.demandes().is_empty());
}

/// Les volumes d'une même archive : une extraction, par le premier s'il est choisi. L'ouvrier le retrouve sinon.
#[test]
fn des_volumes_choisis_ensemble_font_une_extraction() {
    let noms = [
        "a.zip",
        "x.PART2.rar",
        "x.part1.rar",
        "x.part3.rar",
        "y.r00",
        "y.r01",
        "y.rar",
        "z.r00",
        "z.r01",
    ];
    let e = dans_un_dossier(&noms);
    e.extraire(&[0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(e.extraites(), ["a.zip", "x.part1.rar", "y.rar", "z.r00"]);
    e.oublier();
    e.extraire(&[2]);
    assert_eq!(e.extraites(), ["x.PART2.rar"]);
}

/// Deux archives entières ne sont pas les volumes d'une seule, même si leurs noms le font croire.
#[test]
fn des_archives_entieres_aux_noms_de_volumes_s_extraient_toutes() {
    let e = dans_un_dossier(&["Cours.part1.rar", "Cours.part2.rar"]);
    let donnees =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/recif-apercu/tests/donnees");
    let poser = |source: &str, nom: &str| {
        fs::copy(donnees.join(source), e.banc.chemin("e").join(nom)).unwrap();
    };
    poser("version.rar", "Cours.part1.rar");
    poser("version.rar", "Cours.part2.rar");
    e.extraire(&[0, 1]);
    e.tourner();
    assert_eq!(e.extraites(), ["Cours.part1.rar", "Cours.part2.rar"]);
    e.oublier();
    // Un vrai premier volume, et une suite illisible.
    poser("archive.part1.rar", "Cours.part1.rar");
    fs::write(e.banc.chemin("e").join("Cours.part2.rar"), "").unwrap();
    e.extraire(&[0, 1]);
    e.tourner();
    assert_eq!(e.extraites(), ["Cours.part1.rar"]);
}

#[test]
fn le_zip_se_fait_a_cote_au_nom_de_l_element_ou_du_dossier() {
    let e = dans_un_dossier(&["a.txt", "b.txt"]);
    e.choisir(&[0]);
    e.action(Action::Compresser);
    let un = (vec![r"e\a.txt".to_owned()], r"e\a.zip".to_owned());
    assert_eq!(e.compressee(), un);
    e.oublier();
    e.choisir(&[0, 1]);
    e.action(Action::Compresser);
    let deux = [r"e\a.txt", r"e\b.txt"].map(str::to_owned).to_vec();
    assert_eq!(e.compressee(), (deux, r"e\e.zip".to_owned()));
}

/// Le zip est déjà là, comme si l'opération simulée l'avait écrit.
#[test]
fn le_zip_arrive_choisi_son_nom_ouvert() {
    let e = dans_un_dossier(&["a.txt", "a.zip", "b.txt"]);
    e.choisir(&[0]);
    e.action(Action::Compresser);
    assert_eq!(chemins_choisis(e.numero), [e.reel(r"e\a.zip")]);
    assert_eq!(e.ui.get_rang_edite(), 1);
}

/// D'une page, des Récents ou de « Partout », il n'y a pas de dossier montré : tout se fait à côté des vrais éléments.
#[test]
fn hors_d_un_dossier_tout_se_fait_a_cote_du_vrai_element() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    e.action(Action::Compresser);
    let un = (vec![r"a\projet".to_owned()], r"a\projet.zip".to_owned());
    assert_eq!(e.compressee(), un);
    e.oublier();
    e.choisir(&[AUTRE, FICHIER]);
    e.action(Action::Compresser);
    let (sources, zip) = e.compressee();
    assert_eq!(sources, [r"b\autre", r"a\note.txt"]);
    assert_eq!(zip, r"b\b.zip");

    let archive = e.banc.chemin(r"d\t.7z");
    fs::write(&archive, "").unwrap();
    e.fictif.indexes.borrow_mut().push(Entree {
        nom: archive.into(),
        ..Entree::default()
    });
    e.oublier();
    e.partout();
    e.geste(|p| p.invoke_filtrer(UN, "7z".into()));
    e.extraire(&[0]);
    assert_eq!(e.extraites(), ["t.7z"]);
}

/// L'avis de fin de `action`, faite depuis Partout sur une archive et sur une autre qui n'existe plus.
fn avis_depuis_partout(action: Action) -> String {
    let e = Essai::neuf();
    for nom in ["la.7z", "parti.7z"] {
        let archive = e.banc.chemin("d").join(nom);
        if nom == "la.7z" {
            fs::write(&archive, "").unwrap();
        }
        e.fictif.indexes.borrow_mut().push(Entree {
            nom: archive.into(),
            ..Entree::default()
        });
    }
    e.partout();
    e.geste(|p| p.invoke_filtrer(UN, "7z".into()));
    e.fictif.archives.borrow_mut().push_back(BilanDArchive {
        fichiers: 1,
        ..BilanDArchive::default()
    });
    e.choisir(&[0, 1]);
    e.action(action);
    e.avis()
}

#[test]
fn une_extraction_depuis_partout_dit_ce_qui_n_existe_plus() {
    let avis = avis_depuis_partout(Action::ExtraireIci);
    assert_eq!(
        avis,
        "1 fichier extrait dans « d ». 1 élément n'existe plus."
    );
}

#[test]
fn une_compression_depuis_partout_dit_ce_qui_n_existe_plus() {
    let avis = avis_depuis_partout(Action::Compresser);
    assert_eq!(
        avis,
        "1 fichier compressé dans « d ». 1 élément n'existe plus."
    );
}

/// Le clavier seul : le mot se tape, Entrée répond, et rien n'en reste.
#[test]
fn le_mot_de_passe_se_tape_et_repart_avec_l_archive() {
    let e = qui_demande(MOT);
    assert!(e.demande_une_reponse());
    e.banc.laisser_lire(&e.ui);
    assert!(e.question().get_message().contains("« a.7z »"));
    assert_eq!(e.question().get_erreur(), "");
    e.presser(Key::Return);
    assert!(e.demande_une_reponse(), "rien n'est tapé");
    assert_eq!((e.extraites().len(), en_suspens()), (1, 1));
    e.taper("clé");
    assert_eq!(e.question().get_mot_de_passe(), "clé");
    e.presser(Key::Return);
    e.verifier_l_oubli("répondu");
    assert_eq!(e.extraites(), ["a.7z", "a.7z"]);
    let secrets = e.fictif.secrets.borrow();
    assert_eq!(*secrets, ["Secret(aucun)", "Secret(…)"]);
    assert!(!e.avis().contains("clé"));
}

#[test]
fn tab_mene_a_l_oeil_et_aux_boutons() {
    let e = qui_demande(MOT);
    e.banc.laisser_lire(&e.ui);
    e.presser("a");
    e.presser(Key::Tab);
    e.presser(" ");
    assert!(e.question().get_visible());
    e.presser(Key::Return);
    assert!(!e.question().get_visible());
    e.presser(Key::Backtab);
    e.presser("b");
    assert_eq!(e.question().get_mot_de_passe(), "ab");
    // « Extraire », puis « Annuler ».
    e.presser(Key::Backtab);
    e.presser(Key::Backtab);
    e.presser(" ");
    e.verifier_l_oubli("« Annuler » au clavier");
    assert_eq!(e.extraites().len(), 1);
}

/// Trois mots refusés (R1712) : l'archive n'est plus demandée, et l'avis le dit. Il n'accuse le mot de passe que si l'archive
/// sait reconnaître le sien.
#[test]
fn un_mot_refuse_se_redemande_trois_fois_au_plus() {
    refuser_trois_mots(
        FAUX,
        "Ce mot de passe n'est pas le bon.",
        "« a.7z » n'est pas extrait : mot de passe refusé trois fois.",
    );
}

#[test]
fn un_mot_qui_n_ouvre_pas_se_redemande_trois_fois_au_plus() {
    refuser_trois_mots(
        DOUTE,
        "Ce mot de passe n'ouvre pas l'archive.",
        "« a.7z » n'est pas extrait : mot de passe refusé trois fois, ou archive abîmée.",
    );
}

fn refuser_trois_mots(refus: Manque, erreur: &str, avis: &str) {
    let e = dans_un_dossier(&["a.7z", "b.txt"]);
    e.il_manquera(MOT);
    e.extraire(&[0]);
    for essai in 1..=3 {
        assert!(e.demande_une_reponse(), "essai {essai}");
        let dit = e.question().get_erreur();
        assert_eq!(dit, if essai == 1 { "" } else { erreur }, "essai {essai}");
        assert_eq!(e.question().get_mot_de_passe(), "");
        e.il_manquera(refus);
        e.taper("non");
        e.banc.laisser_lire(&e.ui);
        e.presser(Key::Return);
    }
    e.verifier_l_oubli("trois essais");
    assert_eq!(e.extraites().len(), 4);
    assert_eq!(e.avis(), avis);
}

/// Un piège possible : Entrée seule n'extrait rien.
#[test]
fn un_contenu_demesure_ne_continue_que_si_on_le_dit() {
    let e = qui_demande(Manque::Taux);
    assert!(e.demande_une_reponse() && !e.question().get_secret());
    e.banc.laisser_lire(&e.ui);
    e.presser(Key::Return);
    e.verifier_l_oubli("prudence");
    assert_eq!(e.extraites().len(), 1);
    e.il_manquera(Manque::Taux);
    e.extraire(&[0]);
    e.banc.laisser_lire(&e.ui);
    e.presser(Key::Tab);
    e.presser(Key::Return);
    e.verifier_l_oubli("continué");
    assert_eq!(e.extraites().len(), 3);
}

fn clic_sur_le_voile(e: &Essai) {
    let position = LogicalPosition::new(4.0, 4.0);
    let button = PointerEventButton::Left;
    for evenement in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        e.ui.window().dispatch_event(evenement);
    }
    e.tourner();
}

/// La boîte surgit sous la souris de l'utilisateur : le clic qu'il faisait ailleurs ne lui répond pas, le clavier si.
#[test]
fn un_clic_qui_suit_la_question_de_trop_pres_ne_compte_pas() {
    let e = qui_demande(MOT);
    clic_sur_le_voile(&e);
    assert!(e.demande_une_reponse(), "aussitôt");
    e.banc.passer(Duration::from_millis(390));
    clic_sur_le_voile(&e);
    assert!(e.demande_une_reponse(), "avant 400 ms");
    e.banc.passer(Duration::from_millis(20));
    // Une autre question, dans la même boîte.
    e.il_manquera(FAUX);
    e.taper("non");
    e.presser(Key::Return);
    e.tourner();
    clic_sur_le_voile(&e);
    assert!(e.demande_une_reponse(), "la question suivante");
    e.banc.passer(Duration::from_millis(410));
    clic_sur_le_voile(&e);
    e.verifier_l_oubli("le voile, après 400 ms");
    assert!(!e.avis().contains("attendait"), "il a renoncé lui-même");
}

#[test]
fn echap_annuler_ou_le_voile_oublient_la_question() {
    type Fermeture<'a> = (&'a str, &'a dyn Fn(&Essai));
    let fermetures: [Fermeture; 3] = [
        ("Échap", &|e| e.presser(Key::Escape)),
        ("Annuler", &|e| {
            e.ui.global::<Boites>().invoke_renoncer();
        }),
        ("le voile", &|e| {
            e.banc.passer(Duration::from_millis(410));
            clic_sur_le_voile(e);
        }),
    ];
    let e = dans_un_dossier(&["a.7z"]);
    for (comment, fermer) in fermetures {
        e.il_manquera(MOT);
        e.extraire(&[0]);
        e.taper("secret");
        assert_eq!(en_suspens(), 1, "{comment}");
        fermer(&e);
        e.verifier_l_oubli(comment);
        assert!(!e.avis().contains("attendait"), "{comment}");
        assert_eq!(e.extraites().len(), 1, "{comment}");
        e.oublier();
    }
}

#[test]
fn un_autre_onglet_oublie_la_question() {
    let e = qui_demande(MOT);
    e.taper("secret");
    assert_eq!(en_suspens(), 1);
    e.geste(|p| p.invoke_activer_onglet(UN, 0));
    e.verifier_l_oubli("un autre onglet");
    assert_eq!(e.avis(), SANS_REPONSE);
}

/// La boîte ouverte, et celle qui attend son tour derrière elle.
#[test]
fn une_fenetre_qui_se_cache_oublie_ses_questions() {
    let e = dans_un_dossier(&["a.7z", "b.7z"]);
    e.il_manquera(MOT);
    e.il_manquera(MOT);
    e.extraire(&[0, 1]);
    e.taper("secret");
    assert_eq!(en_suspens(), 2);
    liaison::suspendre(e.numero);
    e.verifier_l_oubli("cachée");
}

#[test]
fn une_fenetre_detruite_oublie_ses_questions() {
    let e = dans_un_dossier(&["a.7z", "b.7z"]);
    e.il_manquera(MOT);
    e.il_manquera(MOT);
    e.extraire(&[0, 1]);
    e.taper("secret");
    e.banc.ouvrir(Some("c"));
    e.banc.naitre();
    e.tourner();
    assert_eq!((e.banc.montrees().len(), en_suspens()), (2, 2));
    e.banc.fermer(e.numero);
    let calme = std::iter::from_fn(|| e.boucle.try_recv().ok());
    calme.for_each(|travail| travail());
    slint::platform::update_timers_and_animations();
    assert_eq!(en_suspens(), 0);
    let avis = e.banc.fenetre().get_etat_avis().texte;
    assert!(avis.contains("attendait une réponse"), "{avis}");
}

/// La fenêtre est partie avant la question : rien n'attend une réponse que personne ne donnera.
#[test]
fn sans_sa_fenetre_la_question_ne_se_garde_pas() {
    let e = dans_un_dossier(&["a.7z"]);
    e.fictif.retenir.set(true);
    e.il_manquera(MOT);
    e.extraire(&[0]);
    e.banc.ouvrir(Some("c"));
    e.banc.naitre();
    e.banc.fermer(e.numero);
    let reste = e.banc.montrees()[0];
    e.fictif.retenir.set(false);
    e.fictif.finir();
    super::tourner(&e.boucle, reste);
    assert_eq!(en_suspens(), 0);
    let avis = e.banc.fenetre().get_etat_avis().texte;
    assert_eq!(avis, SANS_REPONSE);
}

#[test]
fn recif_qui_quitte_oublie_les_questions() {
    let _e = qui_demande(MOT);
    assert_eq!(en_suspens(), 1);
    avec_chantier(Chantier::tout_arreter);
    assert_eq!(en_suspens(), 0);
}

/// Ce que l'utilisateur fait quand la question arrive, et comment il le finit. Elle attend, sans rien lui prendre.
#[test]
fn la_question_attend_que_l_utilisateur_ait_fini() {
    type Geste = (
        &'static str,
        &'static dyn Fn(&Essai),
        &'static dyn Fn(&Essai),
    );
    let gestes: [Geste; 5] = [
        (
            "un nom",
            &|e| {
                e.choisir(&[1]);
                e.touche(Key::F2);
                assert_eq!(e.ui.get_rang_edite(), 1);
            },
            &|e| e.presser(Key::Escape),
        ),
        ("un chemin", &|e| e.geste(|p| p.invoke_saisir(UN)), &|e| {
            e.presser(Key::Escape)
        }),
        ("une recherche", &|e| e.presser("b"), &|e| {
            e.presser(Key::Escape)
        }),
        ("un menu", &|e| e.clic_droit(1), &|e| e.presser(Key::Escape)),
        (
            "une autre boîte",
            &|e| assert!(ouvrir_une_boite_d_outil(e.numero, &Rc::default())),
            &|e| {
                e.ui.global::<Boites>().invoke_renoncer();
                e.tourner();
            },
        ),
    ];
    let e = dans_un_dossier(&["a.7z", "b.txt"]);
    for (quoi, commencer, finir) in gestes {
        e.fictif.retenir.set(true);
        e.il_manquera(MOT);
        e.extraire(&[0]);
        commencer(&e);
        e.fictif.retenir.set(false);
        e.fictif.finir();
        e.tourner();
        assert!(!e.demande_une_reponse(), "pendant {quoi}");
        assert_eq!(en_suspens(), 1, "pendant {quoi}");
        finir(&e);
        e.tourner();
        assert!(e.demande_une_reponse(), "après {quoi}");
        e.taper("x");
        assert_eq!(e.question().get_mot_de_passe(), "x", "après {quoi}");
        e.presser(Key::Escape);
        e.verifier_l_oubli(quoi);
    }
}

/// Revenu d'une autre appli, il retrouve le chemin qu'il tapait.
#[test]
fn dans_une_fenetre_inactive_un_chemin_commence_se_finit_d_abord() {
    let e = dans_un_dossier(&["a.7z"]);
    e.fictif.retenir.set(true);
    e.il_manquera(MOT);
    e.extraire(&[0]);
    e.geste(|p| p.invoke_saisir(UN));
    let active = |oui| {
        (e.ui.window()).dispatch_event(WindowEvent::WindowActiveChanged(oui));
        liaison::activite(e.numero, oui);
        e.tourner();
    };
    active(false);
    e.fictif.retenir.set(false);
    e.fictif.finir();
    e.tourner();
    assert!(!e.demande_une_reponse(), "inactive");
    active(true);
    assert!(!e.demande_une_reponse(), "de retour dans le chemin");
    e.presser(Key::Escape);
    e.tourner();
    assert!(e.demande_une_reponse());
}

/// L'archive a changé de main pendant que sa boîte est ouverte : la boîte s'en va, et l'avis dit pourquoi.
#[test]
fn une_question_retiree_ferme_sa_boite() {
    let e = qui_demande(MOT);
    e.taper("secret");
    let retirer = |archive: &str| {
        let operation = avec_chantier(|c| c.question_de(archive)).unwrap();
        liaison::essais::retirer_la_question(e.numero, operation.unwrap());
        e.tourner();
    };
    retirer("a.7z");
    assert!(!e.demande_une_reponse());
    assert_eq!(e.question().get_mot_de_passe(), "");
}
