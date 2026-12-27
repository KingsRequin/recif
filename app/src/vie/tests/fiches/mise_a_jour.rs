//! Ce que l'utilisateur voit de la mise à jour : la ligne au bas de la barre latérale, la rubrique « À propos », et les
//! avis. Rien ici ne va au réseau, ni ne redémarre : l'état se pose, et l'extérieur fictif note les demandes.

use std::time::{Instant, UNIX_EPOCH};

use recif_pose::epreuve::{self, Avis};
use recif_pose::veilleur::Empechement;
use recif_pose::{Attente, Lieux, Panne};
use recif_ui::{
    ApercuUi, GenreBoite, LicencesUi, LigneDeReglage, MiseAJourUi, PlaceVue, SorteDeLigne,
};
use slint::platform::PointerEventButton;
use slint::{LogicalPosition, Model};

use super::*;
use crate::ailleurs::ouverts;
use crate::exterieur::Programme;
use crate::maj::{self, Demande, Etat, Manquee, Version, Vue};

/// Assez large pour que la barre se déplie à deux panneaux, et assez haute pour la ligne, quels que soient les disques du PC.
const FENETRE: PhysicalSize = PhysicalSize::new(1900, 2000);
/// Le milieu de « Redémarrer Récif », dans la barre dépliée de cette fenêtre.
const BOUTON: LogicalPosition = LogicalPosition::new(70.0, 1926.0);

pub(super) fn neuve() -> Version {
    "0.9.0".parse().unwrap()
}

/// Un dossier de mise à jour où le veilleur a laissé cet avis.
fn lieux_avec(dossier: &Path, avis: &str) -> Lieux {
    let maj = dossier.join("maj");
    fs::create_dir(&maj).unwrap();
    fs::write(maj.join("avis.json"), avis).unwrap();
    Lieux {
        programme: dossier.to_owned(),
        maj,
        etats: None,
        porte: None,
        cles: Vec::new(),
        actuelle: neuve(),
    }
}

/// L'avis s'oublie sur un ouvrier.
fn attendre_l_oubli(lieux: &Lieux) {
    let debut = Instant::now();
    while epreuve::avis(lieux).is_some() {
        assert!(debut.elapsed() < Duration::from_secs(30), "l'avis reste");
        std::thread::yield_now();
    }
}

impl Essai {
    fn maj(&self, etat: Etat) {
        self.maj_avec(etat, None);
    }

    fn maj_avec(&self, etat: Etat, prete: Option<Version>) {
        maj::poser(Vue {
            etat,
            derniere: Some(UNIX_EPOCH),
            prete,
            reponse: None,
        });
        self.tourner();
    }

    fn version_montree(&self) -> (String, String) {
        let maj = self.ui.global::<MiseAJourUi>();
        (maj.get_prete().into(), maj.get_refus().into())
    }

    fn cliquer_le_bouton(&self) {
        self.ui.window().set_size(FENETRE);
        self.tourner();
        let (position, button) = (BOUTON, PointerEventButton::Left);
        for evenement in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            self.ui.window().dispatch_event(evenement);
        }
        self.tourner();
    }

    fn a_propos(&self) -> Vec<LigneDeReglage> {
        if self.ui.global::<Boites>().get_genre() != GenreBoite::Reglages {
            self.ouvrir_les_reglages();
        }
        self.aller_a_la_rubrique("À propos");
        self.page_de_reglages().get_lignes().iter().collect()
    }

    fn a_propos_dit(&self) -> String {
        self.a_propos()[0].detail.to_string()
    }

    /// Le geste de cette ligne, et pourquoi il est éteint.
    fn bouton_de(&self, cle: &str) -> Option<(String, String)> {
        let lignes = self.a_propos();
        let ligne = lignes.iter().find(|ligne| ligne.cle == cle)?;
        let geste = ligne.gestes.row_data(0)?;
        Some((geste.libelle.into(), geste.refus.into()))
    }

    fn presser_le_bouton_de(&self, cle: &str) {
        let rang = self.montrer_la_ligne(cle) as i32;
        self.page_de_reglages().invoke_faire(rang, 0);
        self.tourner();
    }

    fn presser_avec_ctrl(&self, lettre: &str) {
        let ctrl = slint::SharedString::from(Key::Control);
        let window = self.ui.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: ctrl.clone() });
        self.presser(lettre);
        window.dispatch_event(WindowEvent::KeyReleased { text: ctrl });
    }

    fn demandees(&self) -> Vec<Demande> {
        self.fictif.mises_a_jour.take()
    }
}

/// Une copie part et finit : le bouton suit, dans la barre et dans « À propos », sans qu'on y touche.
#[test]
fn le_bouton_s_eteint_pendant_une_copie_et_le_dit() {
    let e = Essai::neuf();
    e.maj(Etat::Prete(neuve()));
    assert_eq!(e.version_montree(), ("0.9.0".into(), String::new()));
    e.cliquer_le_bouton();
    assert_eq!(e.demandees(), [Demande::Redemarrer]);

    e.fictif.retenir.set(true);
    e.choisir(&[FICHIER]);
    e.action(Action::Copier);
    e.geste(|p| p.invoke_prendre(CoteUi::Second));
    e.action(Action::Coller);
    let raison = Attente::Operation.to_string();
    assert_eq!(e.version_montree().1, raison);
    e.cliquer_le_bouton();
    assert_eq!(e.demandees(), []);
    let eteint = Some(("Redémarrer Récif".to_owned(), raison.clone()));
    assert_eq!(e.bouton_de("version"), eteint);
    assert_eq!(e.a_propos()[0].note, raison);
    e.presser_le_bouton_de("version");
    assert_eq!(e.demandees(), []);

    e.fictif.retenir.set(false);
    e.fictif.finir();
    e.tourner();
    assert_eq!(e.version_montree().1, "");
    assert_eq!(e.bouton_de("version").unwrap().1, "");
    e.presser_le_bouton_de("version");
    assert_eq!(e.demandees(), [Demande::Redemarrer]);
}

/// Un nom qui s'écrit et une boîte l'éteignent de même ; un menu, qui se ferme au clic, et la page de réglages, où il est, non.
#[test]
fn ce_qui_se_perdrait_eteint_le_bouton() {
    let e = Essai::neuf();
    e.maj(Etat::Prete(neuve()));
    e.choisir(&[DOSSIER]);
    e.touche(Key::F2);
    assert_eq!(e.version_montree().1, Attente::Renommage.to_string());
    e.presser(Key::Escape);
    assert_eq!(e.version_montree().1, "");
    e.geste(|p| p.invoke_menu_ligne(UN, DOSSIER, 10.0, 10.0, false));
    assert!(e.ui.get_interrompt());
    assert_eq!(e.version_montree().1, "");
    e.ui.invoke_fermer_menu_actions();
    e.tourner();
    e.a_propos();
    assert_eq!(e.version_montree().1, "");
    // Une boîte ouverte depuis cette page : elle ne s'est pas fermée entre les deux.
    e.fictif.licences.set(Some("# Licences"));
    e.presser_le_bouton_de("licences");
    assert_eq!(e.version_montree().1, Attente::Boite.to_string());
    e.presser(Key::Escape);
    assert_eq!(e.version_montree().1, "");
}

/// La fiche d'une copie d'ailleurs finit de s'écrire sur un ouvrier : personne d'autre ne le dirait.
#[test]
fn la_fin_d_une_fiche_rallume_le_bouton() {
    let e = Essai::neuf();
    let ecriture = ouverts::Ecriture::commencer();
    let derniere = ouverts::Ecriture::commencer();
    e.maj(Etat::Prete(neuve()));
    assert_eq!(e.version_montree().1, Attente::Fiche.to_string());
    for (ecriture, reste) in [
        (ecriture, Attente::Fiche.to_string()),
        (derniere, "".into()),
    ] {
        let fin = boucle_d_essai::transmise(move || drop(ecriture));
        std::thread::scope(|fils| fils.spawn(fin).join()).unwrap();
        e.tourner();
        assert_eq!(e.version_montree().1, reste);
    }
}

/// Ce qui a commencé sans que l'interface le sache : le clic le découvre, et le dit.
#[test]
fn un_clic_trop_tard_dit_pourquoi() {
    let e = Essai::neuf();
    e.maj(Etat::Prete(neuve()));
    e.choisir(&[DOSSIER]);
    let maj = e.ui.global::<MiseAJourUi>();
    maj.invoke_redemarrer();
    // Avant que le clic ne se traite.
    e.ui.invoke_choisir_action(vers_ui(Action::Renommer));
    e.tourner();
    assert_eq!(e.demandees(), []);
    assert_eq!(e.avis(), Attente::Renommage.to_string());
}

/// Au premier lancement après une mise à jour, sans fenêtre encore, puis au suivant.
#[test]
fn l_avis_ne_se_dit_qu_une_fois() {
    let boucle = boucle_d_essai::tenir();
    let fictif = Rc::new(Fictif::default());
    exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
    let banc = Banc::vide();
    let dossier = tempfile::tempdir().unwrap();
    let lieux = lieux_avec(dossier.path(), r#"{"MisAJour":"0.9.0"}"#);
    let avis = epreuve::avis(&lieux).expect("un avis");
    assert_eq!(avis, Avis::MisAJour(neuve()));
    maj::dire(avis, lieux.clone());
    assert!(epreuve::avis(&lieux).is_some(), "personne ne l'a lu");

    banc.ouvrir(Some("a"));
    let numero = banc.montrees()[0];
    tourner(&boucle, numero);
    let ui = banc.fenetre();
    let bouton = || ui.global::<Panneaux>().get_avis_bouton();
    assert_eq!(ui.get_etat_avis().texte, "Récif a été mis à jour");
    assert_eq!(bouton(), "Nouveautés");
    ui.global::<Panneaux>().invoke_agir_sur_l_avis();
    tourner(&boucle, numero);
    let page = maj::nouveautes(neuve());
    assert!(page.ends_with("/releases/tag/v0.9.0"), "{page}");
    assert_eq!(fictif.lances.take(), [Programme::Adresse(page)]);

    attendre_l_oubli(&lieux);
}

/// D'autres avis de départ le précèdent et le suivent, avant la fenêtre puis après elle : « Nouveautés » reste.
#[test]
fn un_autre_avis_ne_retire_pas_les_nouveautes() {
    let boucle = boucle_d_essai::tenir();
    exterieur::poser(Exterieur::Fictif(Rc::default()));
    let banc = Banc::vide();
    let dossier = tempfile::tempdir().unwrap();
    let lieux = lieux_avec(dossier.path(), r#"{"MisAJour":"0.9.0"}"#);
    crate::vie::dire_des_que_possible("Avant");
    maj::dire(Avis::MisAJour(neuve()), lieux.clone());
    crate::vie::dire_des_que_possible("Après");
    banc.ouvrir(Some("a"));
    tourner(&boucle, banc.montrees()[0]);
    let ui = banc.fenetre();
    let montre = || {
        let bouton = ui.global::<Panneaux>().get_avis_bouton();
        (ui.get_etat_avis().texte.to_string(), bouton.to_string())
    };
    let dit = "Avant. Récif a été mis à jour. Après";
    assert_eq!(montre(), (dit.into(), "Nouveautés".into()));
    crate::vie::dire_des_que_possible("Encore");
    tourner(&boucle, banc.montrees()[0]);
    assert_eq!(montre(), (format!("{dit}. Encore"), "Nouveautés".into()));
    attendre_l_oubli(&lieux);
}

/// Chaque fenêtre montre la ligne et l'éteint avec les autres ; l'avis, lui, ne va qu'à une.
#[test]
fn deux_fenetres_disent_la_meme_chose() {
    let boucle = boucle_d_essai::tenir();
    let fictif = Rc::new(Fictif::default());
    exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
    let banc = Banc::vide();
    banc.ouvrir(Some("a"));
    banc.ouvrir(Some("b"));
    banc.naitre();
    let numeros = banc.montrees();
    assert_eq!(numeros.len(), 2);
    let tourner_les_deux = || {
        for &numero in &numeros {
            tourner(&boucle, numero);
        }
    };
    let deux = [banc.fenetre(), banc.derniere_fenetre()];
    maj::poser(Vue {
        etat: Etat::Prete(neuve()),
        derniere: None,
        prete: None,
        reponse: None,
    });
    tourner_les_deux();
    let montre = |ui: &FenetrePrincipale| {
        let maj = ui.global::<MiseAJourUi>();
        (maj.get_prete().to_string(), maj.get_refus().to_string())
    };
    assert_eq!(
        deux.each_ref().map(montre),
        [
            ("0.9.0".into(), String::new()),
            ("0.9.0".into(), String::new())
        ]
    );

    let ecriture = ouverts::Ecriture::commencer();
    deux[0].global::<MiseAJourUi>().invoke_regarder();
    tourner_les_deux();
    let fiche = ("0.9.0".to_owned(), Attente::Fiche.to_string());
    assert_eq!(deux.each_ref().map(montre), [fiche.clone(), fiche]);
    drop(ecriture);
    tourner_les_deux();
    deux[1].global::<MiseAJourUi>().invoke_redemarrer();
    tourner_les_deux();
    assert_eq!(fictif.mises_a_jour.take(), [Demande::Redemarrer]);

    let dossier = tempfile::tempdir().unwrap();
    let lieux = lieux_avec(dossier.path(), r#"{"MisAJour":"0.9.0"}"#);
    maj::dire(Avis::MisAJour(neuve()), lieux.clone());
    tourner_les_deux();
    let mut boutons = deux
        .each_ref()
        .map(|ui| ui.global::<Panneaux>().get_avis_bouton().to_string());
    boutons.sort();
    assert_eq!(boutons, ["", "Nouveautés"]);
    attendre_l_oubli(&lieux);
}

#[test]
fn une_version_refusee_se_dit() {
    let e = Essai::neuf();
    let dossier = tempfile::tempdir().unwrap();
    let lieux = lieux_avec(dossier.path(), r#"{"Refusee":"0.9.0"}"#);
    maj::dire(epreuve::avis(&lieux).unwrap(), lieux.clone());
    e.tourner();
    let phrase = "La version 0.9.0 n'a pas démarré ; Récif est revenu à la précédente.";
    assert_eq!(e.avis(), phrase);
    assert_eq!(e.ui.global::<Panneaux>().get_avis_bouton(), "");
    attendre_l_oubli(&lieux);
    e.maj(Etat::Refusee(neuve()));
    assert_eq!(e.version_montree().0, "");
    assert_eq!(e.a_propos_dit(), phrase.trim_end_matches('.'));
}

/// Un PC hors ligne n'est pas une panne : « À propos » le dit, et rien d'autre.
#[test]
fn sans_reseau_aucun_avis() {
    let e = Essai::neuf();
    e.maj(Etat::Cherche);
    maj::recevoir(Err(Panne::Reseau("introuvable (os error 11001)".into())));
    e.tourner();
    assert_eq!(maj::vue().etat, Etat::HorsLigne);
    assert_eq!(maj::vue().derniere, Some(UNIX_EPOCH), "rien n'a répondu");
    assert_eq!(e.avis(), "");
    assert_eq!(e.version_montree().0, "");
    assert!(!e.boite_ouverte());
    assert!(e.a_propos_dit().starts_with("Pas de réseau"));
}

/// Deux fois par jour, une recherche passe : la version prête reste montrée, et revient cliquable si rien ne l'a remplacée.
#[test]
fn une_recherche_ne_cache_pas_la_version_prete() {
    let e = Essai::neuf();
    for etat in [Etat::Cherche, Etat::Telecharge("1.0.0".parse().unwrap())] {
        e.maj_avec(etat, Some(neuve()));
        let cherche = "Récif cherche une version plus récente";
        assert_eq!(e.version_montree(), ("0.9.0".into(), cherche.into()));
        e.ui.global::<MiseAJourUi>().invoke_redemarrer();
        e.tourner();
        assert_eq!(e.avis(), cherche);
        assert_eq!(e.demandees(), []);
    }
    maj::recevoir(Err(Panne::Reseau("coupé".into())));
    e.tourner();
    assert_eq!(e.version_montree(), ("0.9.0".into(), String::new()));
    maj::recevoir(Err(Panne::DisquePlein(1)));
    e.tourner();
    assert_eq!(maj::vue().prete, None);
    assert_eq!(e.version_montree().0, "");
}

/// Celui qui la proposait l'a retirée, et ce qui était téléchargé s'est effacé : plus rien n'est prêt.
#[test]
fn une_version_retiree_n_est_plus_prete() {
    let e = Essai::neuf();
    e.maj_avec(Etat::Cherche, Some(neuve()));
    maj::recevoir(Err(Panne::RienDeNeuf));
    e.tourner();
    assert_eq!(maj::vue().etat, Etat::AJour);
    assert_eq!(maj::vue().prete, None);
    assert_eq!(e.version_montree().0, "");
    assert_eq!(e.avis(), "");
}

/// Mise à jour jamais vue, puis l'ancienne version remise à la main : elle ne dit pas qu'elle est neuve.
#[test]
fn une_version_remise_a_la_main_ne_se_dit_pas_mise_a_jour() {
    let e = Essai::neuf();
    let dossier = tempfile::tempdir().unwrap();
    let lieux = Lieux {
        actuelle: maj::actuelle(),
        ..lieux_avec(dossier.path(), r#"{"MisAJour":"0.9.0"}"#)
    };
    maj::dire(Avis::MisAJour(neuve()), lieux.clone());
    e.tourner();
    assert_eq!(e.avis(), "");
    attendre_l_oubli(&lieux);
}

/// Chaque façon de ne pas redémarrer : l'état qui reste, et ce que voit celui qui a cliqué.
#[test]
fn un_echange_manque_se_dit_toujours_apres_un_clic() {
    let rien = Manquee {
        version: neuve(),
        clic: true,
        quoi: None,
        attente: None,
        avis: None,
        encore: Some(neuve()),
        suspendre: false,
    };
    let empechee = |dit: &str| Some(Avis::Empechee(neuve(), dit.into()));
    let pas_pu = "La version 0.9.0 n'a pas pu s'installer : ";
    let cas = [
        // Rien n'explique : le moment a passé, ou l'ouvrier n'est pas parti.
        (
            rien.clone(),
            Etat::Prete(neuve()),
            "Récif n'a pas pu redémarrer. Réessaie dans un moment.".to_owned(),
        ),
        // Une copie a commencé pendant la préparation.
        (
            Manquee {
                attente: Some(Attente::Operation),
                ..rien.clone()
            },
            Etat::Prete(neuve()),
            "Une opération est en cours".into(),
        ),
        // Refusé avant le veilleur, sans avis.
        (
            Manquee {
                quoi: Some(Empechement::Disque("Accès refusé. (os error 5)".into())),
                ..rien.clone()
            },
            Etat::Prete(neuve()),
            format!("{pas_pu}Windows a refusé un fichier. Redémarre le PC si ça continue."),
        ),
        (
            Manquee {
                quoi: Some(Empechement::SansEcriture),
                avis: empechee("Récif ne peut pas écrire dans son dossier"),
                suspendre: true,
                ..rien.clone()
            },
            Etat::SansEcriture,
            format!("{pas_pu}Récif ne peut pas écrire dans son dossier."),
        ),
        // Le veilleur l'a dit, et la version attend encore.
        (
            Manquee {
                avis: empechee("elle n'a pas démarré. Récif réessaiera"),
                suspendre: true,
                ..rien.clone()
            },
            Etat::Prete(neuve()),
            format!("{pas_pu}elle n'a pas démarré. Récif réessaiera."),
        ),
        // Abîmée, elle est effacée.
        (
            Manquee {
                avis: empechee("le téléchargement est abîmé, il sera refait. Récif réessaiera"),
                encore: None,
                ..rien.clone()
            },
            Etat::Manquee(neuve()),
            format!("{pas_pu}le téléchargement est abîmé, il sera refait. Récif réessaiera."),
        ),
        (
            Manquee {
                avis: Some(Avis::Refusee(neuve())),
                encore: None,
                ..rien.clone()
            },
            Etat::Refusee(neuve()),
            "La version 0.9.0 n'a pas démarré ; Récif est revenu à la précédente.".into(),
        ),
        // Retirée par celui qui la proposait.
        (
            Manquee {
                encore: None,
                ..rien.clone()
            },
            Etat::Manquee(neuve()),
            "La version 0.9.0 n'est plus proposée. Récif en cherchera une autre.".into(),
        ),
    ];
    let e = Essai::neuf();
    let dossier = tempfile::tempdir().unwrap();
    let lieux = lieux_avec(dossier.path(), "{}");
    for (manquee, etat, attendu) in cas {
        for clic in [true, false] {
            e.maj_avec(Etat::Echange(neuve()), Some(neuve()));
            crate::liaison::dire(e.numero, String::new());
            e.tourner();
            let parle = clic || manquee.avis.is_some();
            let manquee = Manquee {
                clic,
                ..manquee.clone()
            };
            maj::pas_echangee(manquee.clone(), lieux.clone());
            e.tourner();
            assert_eq!(maj::vue().etat, etat, "{manquee:?}");
            assert_eq!(maj::vue().prete, manquee.encore, "{manquee:?}");
            let attendu = if parle { attendu.as_str() } else { "" };
            assert_eq!(e.avis(), attendu, "{manquee:?}");
        }
    }
}

/// La barre d'état est derrière la page : la réponse se lit sous la version, jusqu'au clic suivant.
#[test]
fn a_propos_repond_au_clic_rate() {
    let e = Essai::neuf();
    let dossier = tempfile::tempdir().unwrap();
    let lieux = lieux_avec(dossier.path(), "{}");
    let empechee = "le disque est trop plein. Libère de la place. Récif réessaiera";
    let manquee = Manquee {
        version: neuve(),
        clic: true,
        quoi: None,
        attente: None,
        avis: None,
        encore: Some(neuve()),
        suspendre: false,
    };
    let rate = "Récif n'a pas pu redémarrer. Réessaie dans un moment";
    let cas = [
        (manquee.clone(), rate.to_owned()),
        // L'opération est peut-être déjà finie : si elle dure, le bouton éteint le dit.
        (
            Manquee {
                attente: Some(Attente::Operation),
                ..manquee.clone()
            },
            rate.to_owned(),
        ),
        (
            Manquee {
                avis: Some(Avis::Empechee(neuve(), empechee.into())),
                ..manquee.clone()
            },
            format!("La version 0.9.0 n'a pas pu s'installer : {empechee}"),
        ),
    ];
    for (manquee, dit) in cas {
        let clic = manquee.clic;
        assert!(clic);
        maj::pas_echangee(manquee.clone(), lieux.clone());
        e.tourner();
        assert_eq!(e.a_propos()[0].note, dit);
        assert_eq!(e.bouton_de("version").unwrap().1, "", "il reste allumé");
        e.maj_avec(Etat::Echange(neuve()), Some(neuve()));
        assert_ne!(e.a_propos()[0].note, dit);
        // De lui-même, Récif ne répond à personne.
        let seul = Manquee {
            clic: false,
            ..manquee
        };
        maj::pas_echangee(seul, lieux.clone());
        e.tourner();
        assert_eq!(e.a_propos()[0].note, "");
    }
}

/// Cliquer trois fois ne dit pas trois fois la même chose ; un autre avis, si.
#[test]
fn le_meme_avis_ne_s_empile_pas() {
    let e = Essai::neuf();
    let dit = "Récif n'a pas pu redémarrer. Réessaie dans un moment.";
    for _ in 0..3 {
        crate::vie::dire_des_que_possible(dit);
        e.tourner();
    }
    assert_eq!(e.avis(), dit);
    for _ in 0..2 {
        crate::vie::dire_des_que_possible("Autre chose");
        crate::vie::dire_des_que_possible(dit);
        e.tourner();
    }
    assert_eq!(e.avis(), format!("{dit} Autre chose"));
}

/// Au bas de la fenêtre, l'aperçu peut être une vidéo, dans sa propre fenêtre : elle s'efface sous la bulle.
#[test]
fn la_bulle_du_pictogramme_passe_devant_la_video() {
    let e = Essai::neuf();
    e.ui.window().set_size(PhysicalSize::new(1900, 560));
    e.maj(Etat::Prete(neuve()));
    let apercu = e.ui.global::<ApercuUi>();
    apercu.set_place(PlaceVue::Bas);
    apercu.set_taille(200.0);
    let survoler = |x| {
        let position = LogicalPosition::new(x, 532.0);
        (e.ui.window()).dispatch_event(WindowEvent::PointerMoved { position });
        e.tourner();
        e.banc.passer(Duration::from_millis(600));
        e.tourner();
        e.ui.get_recouvre_apercu()
    };
    assert!(survoler(195.0));
    assert!(!survoler(900.0));
}

/// Rétrécie, la boîte recoupe ses lignes : on lit toujours le même endroit.
#[test]
fn les_licences_gardent_la_place_lue() {
    let e = Essai::neuf();
    // Le texte tient sur une ligne, puis sur deux.
    let texte: String = (100..400)
        .map(|n| format!("https://exemple.fr/{n}\n{}\n", "mot ".repeat(17)))
        .collect();
    e.fictif.licences.set(Some(texte.leak()));
    e.a_propos();
    e.presser_le_bouton_de("licences");
    let lue = |largeur| {
        e.ui.window().set_size(PhysicalSize::new(largeur, 480));
        e.tourner();
        // La première adresse qui se voit, du haut vers le bas.
        for rang in 0..8 {
            let (position, button) = (
                LogicalPosition::new(60.0, 80.0 + 18.0 * rang as f32),
                PointerEventButton::Left,
            );
            for evenement in [
                WindowEvent::PointerMoved { position },
                WindowEvent::PointerPressed { position, button },
                WindowEvent::PointerReleased { position, button },
            ] {
                e.ui.window().dispatch_event(evenement);
            }
            e.tourner();
            if let Some(Programme::Adresse(adresse)) = e.fictif.lances.take().pop() {
                let numero = adresse.rsplit('/').next().unwrap();
                return numero.parse::<i32>().unwrap();
            }
        }
        panic!("aucune adresse ne se voit");
    };
    let lignes = || e.ui.global::<LicencesUi>().get_lignes().row_count();
    assert_eq!(lue(640), 100);
    let larges = lignes();
    for _ in 0..12 {
        e.presser(Key::PageDown);
    }
    let avant = lue(640);
    assert!(avant > 150, "{avant}");
    let etroite = lue(440);
    assert!(lignes() > larges, "les lignes se recoupent");
    // À une demi-page près ; au même décalage, on serait revenu des dizaines d'adresses plus haut.
    assert!((avant - etroite).abs() <= 6, "{avant} puis {etroite}");
}

/// Un nom s'écrit quand la version devient prête : les lettres suivantes y vont, même après un clic sur la ligne.
#[test]
fn la_ligne_ne_prend_pas_le_clavier() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    e.touche(Key::F2);
    e.presser("a");
    e.maj(Etat::Prete(neuve()));
    assert_eq!(e.version_montree().0, "0.9.0");
    e.presser("b");
    e.cliquer_le_bouton();
    e.presser("c");
    assert_eq!(e.ui.get_texte_edite(), "abc");
    assert_eq!(e.demandees(), []);
    // Le nom validé, le bouton marche, et la liste garde le clavier.
    e.presser(Key::Return);
    assert_eq!(e.nom(DOSSIER).as_deref(), Some("abc"));
    e.cliquer_le_bouton();
    assert_eq!(e.demandees(), [Demande::Redemarrer]);
    e.presser(Key::F2);
    assert_ne!(e.ui.get_rang_edite(), -1);
}

/// Un Récif qui ne se met pas à jour ne le propose pas.
#[test]
fn a_propos_dit_ou_en_est_recif() {
    let e = Essai::neuf();
    let cles = |lignes: &[LigneDeReglage]| -> Vec<String> {
        lignes.iter().map(|ligne| ligne.cle.to_string()).collect()
    };
    let lignes = e.a_propos();
    assert_eq!(lignes[0].libelle, format!("Récif {}", maj::actuelle()));
    let sans = [
        "version",
        "nouveautes",
        "titre.fait-avec",
        "slint",
        "code",
        "licences",
    ];
    assert_eq!(cles(&lignes), sans);
    assert!(
        lignes
            .iter()
            .any(|ligne| ligne.sorte == SorteDeLigne::Slint)
    );

    e.maj(Etat::AJour);
    assert_eq!(e.a_propos_dit(), "Récif est à jour");
    let recherche = &e.a_propos()[1];
    assert_eq!(recherche.cle, "chercher");
    assert!(
        recherche
            .detail
            .starts_with("Dernière recherche : le 01/01")
    );
    e.presser_le_bouton_de("chercher");
    assert_eq!(e.demandees(), [Demande::Chercher]);
    e.maj(Etat::Cherche);
    assert_ne!(e.bouton_de("chercher").unwrap().1, "");
    e.presser_le_bouton_de("chercher");
    assert_eq!(e.demandees(), []);

    e.maj(Etat::SansEcriture);
    e.presser_le_bouton_de("version");
    e.presser_le_bouton_de("nouveautes");
    e.presser_le_bouton_de("code");
    let adresses = [
        maj::page(),
        maj::nouveautes(maj::actuelle()),
        format!("https://{}", maj::depot()),
    ];
    assert_eq!(
        e.fictif.lances.take(),
        adresses.map(Programme::Adresse).to_vec()
    );
}

/// Les licences se lisent dans Récif, et leur boîte rend la page de réglages en se fermant.
#[test]
fn les_licences_se_lisent_puis_a_propos_revient() {
    const LUES: &str = "# Licences\n\n| Paquet | Licence |\n| --- | --- |\n| a | MIT |\n\nVoir <https://exemple.fr/a>.";
    let e = Essai::neuf();
    assert_eq!(e.bouton_de("licences"), None);
    e.fictif.licences.set(Some(LUES));
    assert_eq!(e.bouton_de("licences").unwrap().0, "Lire");
    e.presser_le_bouton_de("licences");
    let boites = e.ui.global::<Boites>();
    assert_eq!(boites.get_genre(), GenreBoite::Licences);
    let lignes = e.ui.global::<LicencesUi>().get_lignes();
    let textes: Vec<_> = lignes
        .iter()
        .map(|l| (l.texte.to_string(), l.titre))
        .collect();
    let attendues = [
        ("Licences", true),
        ("", false),
        ("Paquet · Licence", false),
        ("a · MIT", false),
        ("", false),
        ("Voir https://exemple.fr/a.", false),
    ];
    assert_eq!(
        textes,
        attendues.map(|(texte, titre)| (texte.to_owned(), titre))
    );
    let lien = lignes.row_data(5).unwrap();
    assert_eq!((&*lien.adresse, lien.retrait), ("https://exemple.fr/a", 5));
    assert_eq!(lignes.row_data(0).unwrap().adresse, "");
    let licences = e.ui.global::<LicencesUi>();
    licences.invoke_ouvrir(lien.adresse.clone());
    e.tourner();
    let adresse = Programme::Adresse(lien.adresse.into());
    assert_eq!(e.fictif.lances.take(), [adresse]);
    // Ctrl+C, puis le bouton : le texte entier.
    let copie = Some(LUES.replace('\n', "\r\n").into());
    e.presser_avec_ctrl("c");
    assert_eq!(e.fictif.texte.take(), copie);
    assert_eq!(licences.get_message(), "Texte copié.");
    e.presser(Key::Tab);
    e.presser(Key::Return);
    assert_eq!(e.fictif.texte.take(), copie);
    e.presser(Key::Escape);
    assert_eq!(boites.get_genre(), GenreBoite::Reglages);
    assert_eq!(e.rubrique(), "À propos");
    assert_eq!(e.ui.global::<LicencesUi>().get_lignes().row_count(), 0);
}
