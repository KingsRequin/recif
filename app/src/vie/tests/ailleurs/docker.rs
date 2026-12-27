//! Les conteneurs d'un serveur, par les vrais rappels de l'interface : rien ne se demande à Docker sans un geste, et aucun
//! geste de fichier n'y agit.

mod gestes;
mod regard;

use recif_core::depot::{EffetsDepot, Touches};
use recif_core::distant::Panne;
use recif_core::distant::commande::{CommandeDeTerminal, CommandeDocker};
use recif_core::distant::docker::PanneDocker;
use recif_ui::{
    ActionUi, BoutonDeDocker, DockerUi, GenreMenuUi, LigneDockerUi, PastilleUi, VueListe,
};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{LogicalPosition, Model};

use super::rapporter::{Copie, contient};
use super::*;
use crate::actions::Action;
use crate::journal::essai::lignes_avec;
use crate::liaison::depot::{Lache, refus_du_glisse};
use crate::liaison::essais::vide_de;

/// Les lignes de la section « Ailleurs ».
const SERVEUR: i32 = 1;
const DOCKER: i32 = 2;

/// « boutique » (web en marche, taches arrêté), « piege » au dossier douteux, « relais » sans projet, chez « alpha ».
fn avec_des_conteneurs() -> Essai {
    crate::jour::fixer(recif_core::groupes::Jour {
        annee: 2026,
        mois: 1,
        jour: 10,
    });
    let e = Essai::rouvrant(Vec::new());
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    faux.fichier(&alpha, "/srv/boutique/compose.yaml", "abc");
    faux.conteneur(
        &alpha,
        "boutique",
        "web",
        "running",
        "Up 12 hours (healthy)",
    );
    faux.conteneur(
        &alpha,
        "boutique",
        "taches",
        "exited",
        "Exited (0) 3 weeks ago",
    );
    e.brut([
        "pot",
        "exemple/pot",
        "paused",
        "Up 2 days (Paused)",
        "piege",
        "srv/../etc",
        "pot",
    ]);
    faux.conteneur(&alpha, "", "relais", "running", "Up 2 days");
    e
}

const LIGNES: [&str; 7] = [
    "boutique",
    "taches",
    "web",
    "piege",
    "pot",
    "Sans projet",
    "relais",
];

impl Essai {
    fn alpha(&self) -> Hote {
        self.fictif.lieux.serveur("alpha")
    }

    fn brut(&self, champs: [&str; 7]) {
        self.brut_rendu(champs);
    }

    fn brut_rendu(&self, champs: [&str; 7]) -> recif_core::distant::docker::IdConteneur {
        self.fictif.lieux.conteneur_brut(&self.alpha(), champs)
    }

    fn barre(&self, rang: i32, nouvel_onglet: bool) {
        (self.ui.global::<SectionAilleurs>()).invoke_ouvrir(rang, nouvel_onglet);
        self.tourner();
    }

    fn chez_docker() -> Self {
        let e = avec_des_conteneurs();
        e.barre(DOCKER, false);
        e
    }

    fn vue(&self) -> recif_ui::VueDockerUi {
        self.ui.global::<DockerUi>().get_vue_1()
    }

    fn lignes(&self) -> Vec<LigneDockerUi> {
        self.vue().lignes.iter().collect()
    }

    fn noms_docker(&self) -> Vec<String> {
        self.lignes().iter().map(|l| l.nom.to_string()).collect()
    }

    fn ligne(&self, nom: &str) -> LigneDockerUi {
        let ligne = self.lignes().into_iter().find(|ligne| ligne.nom == nom);
        ligne.expect("une ligne")
    }

    fn choisie(&self) -> String {
        let lignes = self.lignes();
        let choisies: Vec<_> = lignes.iter().filter(|l| l.choisie).collect();
        assert!(choisies.len() <= 1);
        choisies
            .first()
            .map(|l| l.nom.to_string())
            .unwrap_or_default()
    }

    fn docker(&self, geste: impl FnOnce(DockerUi)) {
        geste(self.ui.global::<DockerUi>());
        self.tourner();
    }

    fn prendre(&self, nom: &str) {
        let cle = self.ligne(nom).cle;
        self.docker(|d| d.invoke_choisir(UN, cle));
        assert_eq!(self.choisie(), nom);
    }

    fn bouton_du_projet(&self, nom: &str, bouton: BoutonDeDocker, nouvel: bool) {
        let cle = self.ligne(nom).cle;
        self.docker(|d| d.invoke_bouton(UN, cle, bouton, nouvel));
    }

    fn taper(&self, touche: Key) {
        self.texte(&char::from(touche).to_string(), false, false);
    }

    fn demandes_a_docker(&self) -> usize {
        self.fictif.lieux.commandes_docker(&self.alpha()).len()
    }

    fn avis(&self) -> String {
        self.ui.get_etat_avis().texte.into()
    }

    fn message(&self) -> String {
        self.ui.global::<Panneaux>().get_liste_1().message.into()
    }

    fn souris(&self, evenement: WindowEvent) {
        self.ui.window().dispatch_event(evenement);
        self.tourner();
    }

    fn cliquer(&self, (x, y): (f32, f32), button: PointerEventButton) {
        let position = LogicalPosition::new(x, y);
        self.souris(WindowEvent::PointerMoved { position });
        self.souris(WindowEvent::PointerPressed { position, button });
        self.souris(WindowEvent::PointerReleased { position, button });
    }

    fn nombre_d_onglets(&self) -> usize {
        let onglets = self.ui.global::<Panneaux>().get_onglets_1().onglets;
        onglets.row_count()
    }

    fn partis(&self) -> Vec<Programme> {
        self.fictif.lances.take()
    }

    fn terminal(&self, quoi: fn(CheminDistant) -> CommandeDeTerminal) -> Programme {
        let Hote::Serveur(alias) = self.alpha() else {
            unreachable!()
        };
        Programme::Distant {
            alias,
            quoi: quoi(CheminDistant::new("/srv/boutique").unwrap()),
        }
    }
}

#[test]
fn ouvrir_recif_ne_demande_rien_a_docker() {
    let e = avec_des_conteneurs();
    e.banc.vivre(Duration::from_secs(600));
    e.tourner();
    // Ni regarder le serveur lui-même.
    e.barre(SERVEUR, false);
    assert_eq!(e.demandes_a_docker(), 0);
    e.barre(DOCKER, false);
    assert_eq!(
        e.fictif.lieux.commandes_docker(&e.alpha()),
        [CommandeDocker::Lister]
    );
    assert_eq!(e.ui.global::<SectionAilleurs>().get_ouvert(), DOCKER);
}

#[test]
fn soixante_secondes_sur_l_onglet_ne_demandent_rien() {
    let e = Essai::chez_docker();
    e.banc.vivre(Duration::from_secs(60));
    e.tourner();
    assert_eq!(e.demandes_a_docker(), 1);
    // Un autre onglet, et retour : ce qui était lu se montre encore.
    e.barre(SERVEUR, true);
    assert!(!e.vue().montree);
    e.geste(|p| p.invoke_activer_onglet(UN, 0));
    assert_eq!(e.noms_docker(), LIGNES);
    assert_eq!(e.demandes_a_docker(), 1);
    e.taper(Key::F5);
    assert_eq!(e.demandes_a_docker(), 2);
}

#[test]
fn la_vue_dit_tout_a_la_place_de_la_liste() {
    let e = Essai::chez_docker();
    let vue = e.vue();
    assert!(vue.montree);
    assert_eq!(vue.compte, "4 conteneurs, 2 en marche");
    assert_eq!(vue.lu, "Lu à 14:32");
    assert_eq!(e.noms_docker(), LIGNES);
    assert_eq!(e.message(), "");
    let boutique = e.ligne("boutique");
    assert!(boutique.groupe && boutique.a_boutons && boutique.refus.is_empty());
    assert_eq!(boutique.dossier, "/srv/boutique");
    assert!(!e.ligne("Sans projet").a_boutons);
    let web = e.ligne("web");
    assert_eq!(web.etat, "En marche · en bonne santé · depuis 12 h");
    assert_eq!(web.pastille, PastilleUi::Pleine);
    assert_eq!(e.ligne("taches").pastille, PastilleUi::Vide);
    assert_eq!(e.ligne("pot").pastille, PastilleUi::Barree);
    // La barre du bas n'en compte rien, et ne propose pas de vue.
    let panneaux = e.ui.global::<Panneaux>();
    let etat = panneaux.get_etat_1();
    assert_eq!((etat.elements.as_str(), etat.selection.as_str()), ("", ""));
    let liste = panneaux.get_liste_1();
    assert!(liste.vue == VueListe::Docker && !liste.entete);

    e.fictif.lieux.docker_par_sudo(&e.alpha(), true);
    e.taper(Key::F5);
    assert_eq!(e.vue().lu, "Lu avec sudo · Lu à 14:32");
}

/// Chaque action, chaque touche et chaque geste de fichier, un projet puis un conteneur choisi.
#[test]
fn aucun_geste_de_fichier_ne_vise_un_conteneur() {
    let e = Essai::chez_docker();
    let terminaux = [Action::Terminal, Action::ClaudeCode, Action::Codex];
    let touche = |t: Key| char::from(t).to_string();
    for nom in ["boutique", "web", "relais"] {
        for action in TOUTES {
            e.prendre(nom);
            e.ui.invoke_choisir_action(vers_ui(action));
            e.tourner();
            e.intact(&format!("{action:?}"));
            let lances = e.partis().len();
            let attendus = usize::from(nom == "boutique" && terminaux.contains(&action));
            assert_eq!(lances, attendus, "{action:?} sur {nom}");
            assert_eq!(e.noms_docker(), LIGNES, "{action:?}");
        }
        for (texte, ctrl, maj) in [
            (touche(Key::Delete), false, false),
            (touche(Key::Delete), false, true),
            (touche(Key::F2), false, false),
            (touche(Key::F7), false, false),
            (touche(Key::F8), false, false),
            (touche(Key::Space), false, false),
            ("a".into(), true, false),
            ("c".into(), true, false),
            ("x".into(), true, false),
            ("v".into(), true, false),
            ("z".into(), true, false),
            ("n".into(), true, true),
            ("c".into(), true, true),
        ] {
            e.prendre(nom);
            e.texte(&texte, ctrl, maj);
            e.intact(&format!("{texte:?} {ctrl} {maj}"));
            assert_eq!(e.noms_docker(), LIGNES, "{texte:?}");
        }
        e.geste(|p| p.invoke_cliquer_ligne(UN, 0, false, false));
        e.geste(|p| p.invoke_ouvrir_ligne(UN, 0));
        e.geste(|p| p.invoke_glisser_ligne(UN, 0, false));
        for maj in [false, true] {
            e.geste(|p| p.invoke_menu_ligne(UN, 0, 300.0, 200.0, maj));
            e.geste(|p| p.invoke_menu_fond(UN, 300.0, 600.0, maj));
            assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Aucun);
        }
        e.intact("ouvrir, glisser, menu");
    }
    // Et rien n'a été demandé à Docker que sa liste.
    assert_eq!(
        e.fictif.lieux.commandes_docker(&e.alpha()),
        [CommandeDocker::Lister]
    );
}

/// Un dossier relatif, qui remonte, ou coupé par un signe : ni onglet, ni terminal, et la raison.
#[test]
fn un_dossier_hostile_n_ouvre_rien() {
    let e = Essai::rouvrant(Vec::new());
    let hostiles = [
        "srv/pot",
        "/srv/../etc",
        "/srv\0/pot",
        "/srv\n/pot",
        "~/pot",
    ];
    for (n, dossier) in hostiles.iter().enumerate() {
        let (nom, projet) = (format!("pot{n}"), format!("piege{n}"));
        e.brut([
            &nom,
            "exemple/pot",
            "running",
            "Up 2 days",
            &projet,
            dossier,
            "pot",
        ]);
    }
    e.barre(DOCKER, false);
    let noms = e.noms_docker();
    assert_eq!(noms.len(), 2 * hostiles.len());
    for (n, dossier) in hostiles.iter().enumerate() {
        let piege = e.ligne(&format!("piege{n}"));
        assert!(!piege.refus.is_empty(), "{dossier:?}");
        assert_eq!(piege.dossier, "");
        for bouton in [
            BoutonDeDocker::Ouvrir,
            BoutonDeDocker::Terminal,
            BoutonDeDocker::ClaudeCode,
            BoutonDeDocker::Codex,
        ] {
            for nouvel in [false, true] {
                e.bouton_du_projet(&piege.nom, bouton, nouvel);
                assert_eq!(e.avis(), format!("{}.", piege.refus), "{dossier:?}");
            }
        }
        e.taper(Key::Return);
        f12(&e.ui, false);
        e.tourner();
        assert_eq!(e.partis(), [], "{dossier:?}");
        assert_eq!(e.nombre_d_onglets(), 1);
        assert_eq!(e.noms_docker(), noms, "l'onglet n'a pas bougé");
    }
}

/// Le dossier d'un projet, dans l'onglet ou un autre, et ses trois programmes ; par ses boutons, son menu et le clavier.
#[test]
fn un_projet_ouvre_son_dossier_et_ses_programmes() {
    let e = Essai::chez_docker();
    for (bouton, attendu) in [
        (
            BoutonDeDocker::Terminal,
            e.terminal(CommandeDeTerminal::Shell),
        ),
        (
            BoutonDeDocker::ClaudeCode,
            e.terminal(CommandeDeTerminal::Claude),
        ),
        (BoutonDeDocker::Codex, e.terminal(CommandeDeTerminal::Codex)),
    ] {
        e.bouton_du_projet("boutique", bouton, false);
        assert_eq!(e.partis(), [attendu]);
    }
    f12(&e.ui, false);
    e.tourner();
    f12(&e.ui, true);
    e.tourner();
    let assistants = [
        e.terminal(CommandeDeTerminal::Claude),
        e.terminal(CommandeDeTerminal::Codex),
    ];
    assert_eq!(e.partis(), assistants);
    // Sur un conteneur, F12 dit quoi choisir.
    e.prendre("web");
    f12(&e.ui, false);
    e.tourner();
    assert_eq!(e.partis(), []);
    assert_eq!(e.avis(), "Choisis d'abord un projet.");

    e.bouton_du_projet("boutique", BoutonDeDocker::Ouvrir, true);
    assert_eq!(e.nombre_d_onglets(), 2);
    assert_eq!(e.noms(Cote::Premier), ["compose.yaml"]);
    e.geste(|p| p.invoke_activer_onglet(UN, 0));
    e.prendre("boutique");
    e.taper(Key::Return);
    assert_eq!(e.noms(Cote::Premier), ["compose.yaml"]);
    assert_eq!(e.nombre_d_onglets(), 2);
    assert!(!e.vue().montree);
    // Précédent y revient, et relit.
    e.geste(|p| p.invoke_precedent(UN));
    assert_eq!(e.noms_docker(), LIGNES);
    assert_eq!(e.choisie(), "boutique");
}

#[test]
fn le_menu_d_un_projet() {
    let e = Essai::chez_docker();
    let cle = |nom: &str| e.ligne(nom).cle;
    let au_menu = || {
        let lignes = e.ui.get_menu_actions();
        assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Actions);
        lignes.iter().filter(|l| !l.separateur).collect::<Vec<_>>()
    };
    e.docker(|d| d.invoke_menu(UN, cle("boutique"), 300.0, 200.0, 0.0));
    assert_eq!(e.choisie(), "boutique");
    let lignes = au_menu();
    assert_eq!(lignes.len(), 8);
    assert!(lignes.iter().all(|l| l.active));
    e.ui.invoke_choisir_action(ActionUi::Terminal);
    e.tourner();
    assert_eq!(e.partis(), [e.terminal(CommandeDeTerminal::Shell)]);
    assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Aucun);

    e.docker(|d| d.invoke_menu(UN, cle("piege"), 300.0, 200.0, 0.0));
    let du_dossier = &au_menu()[..5];
    assert!((du_dossier.iter()).all(|l| !l.active && !l.pourquoi.is_empty()));
    e.ui.invoke_fermer_menu_actions();
    e.tourner();
    // La touche Menu, sur un projet puis un conteneur ; « Sans projet » n'en a pas.
    e.prendre("boutique");
    e.taper(Key::Menu);
    assert_eq!(au_menu().len(), 8);
    e.ui.invoke_choisir_action(ActionUi::OuvrirNouvelOnglet);
    e.tourner();
    assert_eq!(e.nombre_d_onglets(), 2);
    assert_eq!(e.noms(Cote::Premier), ["compose.yaml"]);
    e.geste(|p| p.invoke_activer_onglet(UN, 0));
    e.docker(|d| d.invoke_menu(UN, cle("web"), 300.0, 200.0, 0.0));
    assert_eq!(e.choisie(), "web");
    assert_eq!(au_menu().len(), 5);
    e.ui.invoke_fermer_menu_actions();
    e.tourner();
    e.taper(Key::Menu);
    assert_eq!(au_menu().len(), 5);
    e.ui.invoke_fermer_menu_actions();
    e.prendre("Sans projet");
    e.taper(Key::Menu);
    assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Aucun);
}

#[test]
fn le_clavier_parcourt_les_conteneurs() {
    let e = Essai::chez_docker();
    e.taper(Key::DownArrow);
    assert_eq!(e.choisie(), "boutique");
    e.taper(Key::LeftArrow);
    assert_eq!(e.noms_docker().len(), LIGNES.len() - 2);
    e.taper(Key::RightArrow);
    e.taper(Key::RightArrow);
    assert_eq!(e.choisie(), "taches");
    e.taper(Key::End);
    assert_eq!(e.choisie(), "relais");
    e.taper(Key::PageUp);
    assert_eq!(e.choisie(), "boutique");
    e.taper(Key::Home);
    // Rien à y chercher : ni par une lettre, ni par Ctrl+F.
    let panneaux = e.ui.global::<Panneaux>();
    assert_eq!(
        panneaux.get_liste_1().refus_de_chercher,
        "Rien à chercher ici"
    );
    e.texte("a", false, false);
    assert_eq!(e.avis(), "Rien à chercher ici.");
    e.geste(|p| p.invoke_chercher(UN, true));
    assert!(!panneaux.get_adresse_1().cherche);
    // « Sans projet » se plie.
    e.prendre("Sans projet");
    e.taper(Key::Return);
    assert!(e.ligne("Sans projet").replie);
    e.intact("clavier");
}

#[test]
fn la_session_ne_retient_pas_docker() {
    let e = Essai::nouveau();
    e.fictif
        .lieux
        .conteneur(&e.alpha(), "boutique", "web", "running", "Up 2 days");
    e.dans_app();
    e.barre(DOCKER, false);
    assert!(e.vue().montree);
    e.barre(DOCKER, true);
    e.banc.vivre(Duration::from_secs(60));
    e.tourner();
    assert!((e.banc).vie(|vie| vie.ecrivain.vider(Duration::from_secs(60))));
    let ecrit = std::fs::read_to_string(e.banc.chemin("etat.json")).unwrap();
    assert!(!ecrit.contains("ocker") && !ecrit.contains("boutique"));
    let session = lire_json::<Etat>(&e.banc.chemin("etat.json"))
        .valeurs
        .session;
    let onglets = session.unwrap().fenetres[0].rangees[0].onglets.clone();
    assert!(
        onglets[0] == OngletRetenu::Ailleurs { ailleurs: app() },
        "l'endroit d'avant"
    );
}

#[test]
fn un_nom_qui_trompe_se_montre_sans_tromper() {
    let e = Essai::rouvrant(Vec::new());
    let long = "x".repeat(5000);
    let piege = "web\u{202e}gpj.exe";
    e.brut([
        piege,
        "image\u{200b}\u{202e}",
        "running",
        "Up 2 days",
        piege,
        "/srv/\u{202e}a",
        piege,
    ]);
    e.brut([
        &long,
        &long,
        "running",
        "Up 2 days",
        &long,
        &format!("/{long}"),
        &long,
    ]);
    e.barre(DOCKER, false);
    let lignes = e.lignes();
    assert_eq!(lignes.len(), 4);
    for ligne in &lignes {
        for texte in [&ligne.nom, &ligne.dossier, &ligne.image, &ligne.infobulle] {
            assert!(!texte.contains(['\u{202e}', '\u{200b}']), "{texte:?}");
        }
        for texte in [&ligne.nom, &ligne.dossier, &ligne.image] {
            assert!(texte.chars().count() <= 201);
        }
    }
    // Ils se choisissent quand même.
    for ligne in lignes {
        e.docker(|d| d.invoke_choisir(UN, ligne.cle.clone()));
        assert_eq!(e.choisie(), ligne.nom.as_str());
    }
}

#[test]
fn le_journal_ne_nomme_rien() {
    let e = Essai::rouvrant(Vec::new());
    e.brut([
        "nom-7c1d",
        "image-7c1d",
        "running",
        "Up 2 days",
        "projet-7c1d",
        "/srv/7c1d",
        "s-7c1d",
    ]);
    e.barre(DOCKER, false);
    assert_eq!(e.noms_docker(), ["projet-7c1d", "nom-7c1d"]);
    e.bouton_du_projet("projet-7c1d", BoutonDeDocker::Terminal, false);
    e.fictif
        .lieux
        .docker_en_panne(&e.alpha(), Some(PanneDocker::Eteint));
    e.taper(Key::F5);
    assert_eq!(lignes_avec("7c1d"), Vec::<String>::new());
    let dites = lignes_avec("Docker chez un serveur");
    assert!(dites.iter().any(|ligne| ligne.contains("1 conteneurs, ")));
    assert!(dites.iter().all(|ligne| !ligne.contains("alpha")));
}

/// Docker n'y est pas : la ligne s'éteint dans la barre latérale, jusqu'à F5 ou un prochain lancement.
#[test]
fn un_serveur_sans_docker_eteint_sa_ligne() {
    let e = avec_des_conteneurs();
    let eteintes = || {
        let hotes = e.ui.global::<SectionAilleurs>().get_hotes();
        hotes.iter().filter(|h| h.eteinte).count()
    };
    assert_eq!(eteintes(), 0);
    e.fictif
        .lieux
        .docker_en_panne(&e.alpha(), Some(PanneDocker::Absent));
    e.barre(DOCKER, false);
    assert_eq!(e.message(), PanneDocker::Absent.phrase());
    assert_eq!(e.ui.global::<Panneaux>().get_liste_1().bouton, "");
    assert_eq!(eteintes(), 1);
    // Il s'installe : F5 le trouve.
    e.fictif.lieux.docker_en_panne(&e.alpha(), None);
    e.taper(Key::F5);
    assert_eq!(eteintes(), 0);
    assert_eq!(e.noms_docker(), LIGNES);
}

/// Le clic droit d'un serveur, seul chemin quand la barre est repliée.
#[test]
fn le_menu_d_un_serveur_ouvre_ses_conteneurs() {
    let e = avec_des_conteneurs();
    let menu = |rang| {
        (e.ui.global::<SectionAilleurs>()).invoke_menu(rang, 40.0, 300.0);
        e.tourner();
        e.ui.get_menu_genre()
    };
    assert_eq!(menu(0), GenreMenuUi::Aucun, "le téléphone");
    assert_eq!(menu(DOCKER), GenreMenuUi::Aucun);
    assert_eq!(menu(SERVEUR), GenreMenuUi::Actions);
    assert_eq!(e.demandes_a_docker(), 0);
    e.ui.invoke_choisir_action(ActionUi::Docker);
    e.tourner();
    assert_eq!(e.noms_docker(), LIGNES);
    menu(SERVEUR);
    e.ui.invoke_choisir_action(ActionUi::OuvrirNouvelOnglet);
    e.tourner();
    assert_eq!(e.nombre_d_onglets(), 2);
    assert_eq!(e.noms(Cote::Premier), ["jeux"]);
}

/// Un refus de `sudo` se retient : seul « Réessayer » le lui redemande, même quand la liste se montre encore.
#[test]
fn reessayer_redemande_a_sudo() {
    let e = Essai::chez_docker();
    let reessais = || e.fictif.lieux.reessais_de_docker(&e.alpha());
    let bouton = || e.ui.global::<Panneaux>().get_etat_1().bouton;
    e.fictif
        .lieux
        .docker_en_panne(&e.alpha(), Some(PanneDocker::SudoRefuse));
    e.taper(Key::F5);
    assert_eq!(e.noms_docker(), LIGNES);
    assert_eq!((bouton().as_str(), reessais()), ("Réessayer", 0));
    e.geste(|p| p.invoke_agir_ailleurs(UN, "Réessayer".into()));
    assert_eq!(reessais(), 1);
    e.fictif.lieux.docker_en_panne(&e.alpha(), None);
    e.geste(|p| p.invoke_agir_ailleurs(UN, "Réessayer".into()));
    assert_eq!((bouton().as_str(), reessais()), ("", 2));
}

#[test]
fn une_panne_se_dit_et_se_reessaie() {
    let e = avec_des_conteneurs();
    e.fictif
        .lieux
        .rater_docker(&e.alpha(), Panne::Injoignable.into());
    e.barre(DOCKER, false);
    assert!(!e.vue().montree);
    assert_eq!(e.message(), Panne::Injoignable.phrase());
    e.geste(|p| p.invoke_agir_ailleurs(UN, "Réessayer".into()));
    assert_eq!(e.noms_docker(), LIGNES);
    // Ratée ensuite, la liste reste, et la barre d'état le dit.
    e.fictif.lieux.rater_docker(&e.alpha(), PanneDocker::Eteint);
    e.taper(Key::F5);
    assert_eq!(e.noms_docker(), LIGNES);
    let etat = e.ui.global::<Panneaux>().get_etat_1();
    assert_eq!(etat.chemin.texte, PanneDocker::Eteint.phrase());
}

/// Des fichiers de ce PC, en face des conteneurs : ni F7, ni F8, ni la souris ne les y envoient, et le glisser dit pourquoi.
#[test]
fn rien_de_ce_pc_n_arrive_chez_les_conteneurs() {
    let c = Copie::nouvelle();
    c.poser("z.txt", "zzz");
    (c.e.fictif.lieux).conteneur(&c.e.alpha(), "", "relais", "running", "Up 2 days");
    c.e.geste(|p| p.invoke_prendre(UN));
    c.e.barre(DOCKER, false);
    assert_eq!(c.e.noms_docker(), ["Sans projet", "relais"]);
    let avant = c.chez();
    c.choisir_en_face(0);
    for touche in [Key::F7, Key::F8] {
        c.touche(touche, false);
        assert_eq!(c.question(), None);
    }
    let sources = [c.e.banc.chemin(r"b\z.txt")];
    let (x, y) = vide_de(c.e.numero, Cote::Premier);
    let lache = Lache {
        x,
        y,
        touches: Touches::default(),
    };
    assert_eq!(
        refus_du_glisse(c.e.numero, lache, EffetsDepot::COPIE, &sources),
        Some("Rien ne se dépose chez les conteneurs")
    );
    c.e.fictif.lache.set(Some(lache));
    c.e.geste(|p| p.invoke_glisser_ligne(CoteUi::Second, 0, false));
    c.tourner();
    assert_eq!(c.question(), None);
    assert_eq!(c.chez(), avant);
    assert_eq!(c.arrives(), contient([("z.txt", "zzz")]));
}
