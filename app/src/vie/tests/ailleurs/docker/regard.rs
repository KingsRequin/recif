//! Ce que la vue des conteneurs montre et dit, et ce qui ne doit pas la relire (relecture de la tâche 13b).

use super::*;
use crate::apercu::modele::SANS_APERCU;
use recif_ui::ApercuUi;

impl Essai {
    fn onglets(&self) -> Vec<recif_ui::OngletVue> {
        let onglets = self.ui.global::<Panneaux>().get_onglets_1().onglets;
        onglets.iter().collect()
    }

    fn adresse(&self) -> recif_ui::AdresseUi {
        self.ui.global::<Panneaux>().get_adresse_1()
    }

    /// Un clic sur « Fichiers cachés », dans le menu des options.
    fn basculer_les_caches(&self) {
        self.geste(|p| p.invoke_ouvrir_options(UN, 600.0, 700.0));
        let options = self.ui.get_menu_options();
        let rang = options.iter().position(|o| o.libelle == "Fichiers cachés");
        self.ui.invoke_choisir_option(rang.unwrap() as i32);
        self.tourner();
        self.ui.invoke_fermer_menu_actions();
        self.tourner();
    }

    /// Des points de la ligne de ce projet, d'un bout à l'autre : le menu au clavier s'ouvre sous elle.
    fn points_de(&self, projet: &str) -> Vec<(f32, f32)> {
        self.ui.window().take_snapshot().unwrap();
        self.prendre(projet);
        self.taper(Key::Menu);
        let place = self.ui.get_menu_actions_place();
        self.ui.invoke_fermer_menu_actions();
        self.tourner();
        let depart = place.x - 24.0;
        let droite = 1600.0;
        let mut points = Vec::new();
        let mut x = depart;
        while x < droite {
            points.push((x, place.y - 18.0));
            x += 12.0;
        }
        points
    }
}

/// Un réglage d'affichage ne joint personne : ni les conteneurs, ni un dossier distant, montrés ou non.
#[test]
fn les_fichiers_caches_ne_relisent_aucun_serveur() {
    let e = Essai::chez_docker();
    let faux = &e.fictif.lieux;
    faux.fichier(&e.alpha(), "/srv/app/.secret", "abc");
    // Un second onglet Docker, puis un dossier distant, et retour au premier : deux onglets cachés, un montré.
    e.barre(DOCKER, true);
    e.geste(|p| p.invoke_nouvel_onglet(UN));
    e.dans_app();
    e.geste(|p| p.invoke_activer_onglet(UN, 0));
    let (docker, gestes) = (e.demandes_a_docker(), faux.gestes().len());
    e.basculer_les_caches();
    assert_eq!(e.noms_docker(), LIGNES);
    e.geste(|p| p.invoke_activer_onglet(UN, 1));
    assert_eq!(e.noms_docker(), LIGNES, "caché, il garde sa liste");
    e.geste(|p| p.invoke_activer_onglet(UN, 2));
    let mut noms = e.noms(Cote::Premier);
    noms.sort();
    assert_eq!(noms, [".secret", "Cargo.toml", "src"]);
    e.basculer_les_caches();
    assert_eq!(e.noms(Cote::Premier), NOMS);
    assert_eq!(
        (e.demandes_a_docker(), faux.gestes().len()),
        (docker, gestes)
    );
}

/// Repliée, la barre cache la ligne « Docker » : c'est le serveur qu'elle marque.
#[test]
fn la_barre_repliee_marque_le_serveur_de_ses_conteneurs() {
    let e = Essai::chez_docker();
    let section = e.ui.global::<SectionAilleurs>();
    let marques = |rail: bool| {
        let rangs = 0..section.get_hotes().row_count() as i32;
        rangs
            .filter(|&rang| section.invoke_est_ouvert(rang, rail))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (marques(false), marques(true)),
        (vec![DOCKER], vec![SERVEUR])
    );
    e.barre(SERVEUR, false);
    assert_eq!(
        (marques(false), marques(true)),
        (vec![SERVEUR], vec![SERVEUR])
    );
}

/// Entrée fait ce que dit le bouton : elle redemande à `sudo`.
#[test]
fn entree_redemande_a_sudo() {
    let e = avec_des_conteneurs();
    let bouton = || e.ui.global::<Panneaux>().get_liste_1().bouton;
    let docker = |panne| e.fictif.lieux.docker_en_panne(&e.alpha(), panne);
    docker(Some(PanneDocker::SudoRefuse));
    e.barre(DOCKER, false);
    assert_eq!(bouton(), "Réessayer");
    docker(None);
    e.taper(Key::Return);
    assert_eq!(e.fictif.lieux.reessais_de_docker(&e.alpha()), 1);
    assert_eq!(e.noms_docker(), LIGNES);
}

/// Et elle ouvre le terminal annoncé, puis relit.
#[test]
fn entree_ouvre_le_terminal_annonce() {
    let e = avec_des_conteneurs();
    e.fictif
        .lieux
        .rater_docker(&e.alpha(), Panne::HoteInconnu.into());
    e.barre(DOCKER, false);
    let bouton = || e.ui.global::<Panneaux>().get_liste_1().bouton;
    assert_eq!(bouton(), "Ouvrir un terminal");
    e.taper(Key::Return);
    let Hote::Serveur(alias) = e.alpha() else {
        unreachable!()
    };
    let quoi = CommandeDeTerminal::Connexion;
    assert_eq!(e.partis(), [Programme::Distant { alias, quoi }]);
    assert_eq!(bouton(), "Réessayer");
    e.taper(Key::Return);
    assert_eq!(e.noms_docker(), LIGNES);
}

/// Deux onglets de deux serveurs se distinguent, même quand le chemin se replie.
#[test]
fn l_onglet_dit_le_serveur() {
    let e = Essai::chez_docker();
    let onglet = e.onglets().remove(0);
    assert_eq!(onglet.titre, "Docker · alpha");
    assert_eq!(onglet.chemin, "alpha › Docker");
    assert_eq!(onglet.signe.picto, "container");
    let segments = e.adresse().segments;
    let segments: Vec<_> = segments.iter().map(|s| s.nom.to_string()).collect();
    assert_eq!(segments, ["alpha", "Docker"]);
}

#[test]
fn monter_mene_au_serveur() {
    let e = Essai::chez_docker();
    assert!(e.adresse().peut_monter);
    e.geste(|p| p.invoke_parent(UN));
    assert_eq!(e.onglets()[0].chemin, "alpha:/");
    e.geste(|p| p.invoke_precedent(UN));
    assert_eq!(e.noms_docker(), LIGNES);
}

/// L'aperçu ne demande pas de choisir un fichier là où il n'y en a pas.
#[test]
fn l_apercu_ne_promet_aucun_fichier() {
    let e = Essai::nouveau();
    let dit = || e.ui.global::<ApercuUi>().get_vue().message.to_string();
    let avant = dit();
    assert_ne!(avant, SANS_APERCU);
    e.barre(DOCKER, false);
    assert_eq!(dit(), SANS_APERCU);
    e.dans_app();
    assert_eq!(dit(), avant);
}

/// Le défilement est celui d'un onglet : la vue se replace quand `onglet` change, et ne bouge pas à une relecture.
#[test]
fn chaque_onglet_a_son_numero() {
    let e = Essai::chez_docker();
    let premier = e.vue().onglet;
    e.taper(Key::F5);
    assert_eq!(e.vue().onglet, premier);
    e.barre(DOCKER, true);
    let second = e.vue().onglet;
    assert_ne!(second, premier);
    e.geste(|p| p.invoke_activer_onglet(UN, 0));
    assert_eq!(e.vue().onglet, premier);
    // Un autre serveur, dans le même onglet.
    e.barre(DOCKER + 2, false);
    assert_ne!(e.vue().onglet, premier);
}

/// Une vue neuve commence en haut ; on retrouve la sienne où on l'a laissée, après un autre onglet, un dossier ou un autre serveur.
#[test]
fn chaque_onglet_a_sa_place() {
    let e = Essai::rouvrant(Vec::new());
    for rang in 10..50 {
        let nom = format!("poste-{rang}");
        (e.fictif.lieux).conteneur(&e.alpha(), "usine", &nom, "running", "Up 2 days");
    }
    e.barre(DOCKER, false);
    let (x, y) = e.points_de("usine")[2];
    let position = LogicalPosition::new(x, y + 5.0 * 36.0);
    let sous_la_souris = || {
        e.ui.window().take_snapshot().unwrap();
        e.cliquer((position.x, position.y), PointerEventButton::Left);
        e.choisie()
    };
    assert_eq!(sous_la_souris(), "poste-14");
    e.souris(WindowEvent::PointerScrolled {
        position,
        delta_x: 0.0,
        delta_y: -360.0,
    });
    let ici = sous_la_souris();
    assert_eq!(ici, "poste-24");
    e.taper(Key::F5);
    assert_eq!(sous_la_souris(), ici, "relu");
    e.barre(DOCKER, true);
    assert_eq!(sous_la_souris(), "poste-14", "un onglet neuf");
    e.geste(|p| p.invoke_activer_onglet(UN, 0));
    assert_eq!(sous_la_souris(), ici, "de retour d'un autre onglet");
    e.dans_app();
    e.ui.window().take_snapshot().unwrap();
    e.geste(|p| p.invoke_precedent(UN));
    assert_eq!(sous_la_souris(), ici, "de retour d'un dossier");
    e.barre(DOCKER + 2, false);
    e.ui.window().take_snapshot().unwrap();
    e.geste(|p| p.invoke_precedent(UN));
    assert_eq!(sous_la_souris(), ici, "de retour d'un autre serveur");
}

/// D'un bout à l'autre de la ligne d'un projet : le clic du milieu n'ouvre que son dossier, le clic droit son menu.
#[test]
fn le_milieu_et_le_droit_sur_toute_la_ligne() {
    let e = Essai::chez_docker();
    let points = e.points_de("boutique");
    let mut ouverts = 0;
    for &point in &points {
        e.cliquer(point, PointerEventButton::Middle);
        assert_eq!(e.partis(), [], "{point:?}");
        if e.nombre_d_onglets() > 1 {
            ouverts += 1;
            assert_eq!(e.noms(Cote::Premier), ["compose.yaml"]);
            e.geste(|p| p.invoke_fermer_onglet(UN, 1));
            e.geste(|p| p.invoke_activer_onglet(UN, 0));
        }
    }
    assert!(ouverts > 0, "« Ouvrir » n'a pas été trouvé");
    let avec_menu = |point: (f32, f32)| {
        e.cliquer(point, PointerEventButton::Right);
        let ouvert = e.ui.get_menu_genre() == GenreMenuUi::Actions;
        e.ui.invoke_fermer_menu_actions();
        e.tourner();
        ouvert
    };
    let avec: Vec<bool> = points.iter().map(|&point| avec_menu(point)).collect();
    // Le reste des points est hors de la liste.
    let largeur = avec.iter().rposition(|oui| *oui).unwrap();
    assert!(avec[..=largeur].iter().all(|oui| *oui), "{avec:?}");
    assert!(points[largeur].0 > points[0].0 + 500.0);
    assert!(!e.ligne("boutique").replie);
}

/// Le projet s'en va sous son menu ouvert : le menu se ferme, et le dit.
#[test]
fn le_menu_d_un_projet_disparu_le_dit() {
    let e = Essai::rouvrant(Vec::new());
    let faux = &e.fictif.lieux;
    let web = faux.conteneur(&e.alpha(), "boutique", "web", "running", "Up 2 days");
    faux.conteneur(&e.alpha(), "atelier", "four", "running", "Up 2 days");
    e.barre(DOCKER, false);
    let cle = e.ligne("boutique").cle;
    e.docker(|d| d.invoke_menu(UN, cle, 300.0, 200.0, 0.0));
    e.taper(Key::F5);
    assert_eq!(
        e.ui.get_menu_genre(),
        GenreMenuUi::Actions,
        "relu, il y est"
    );
    faux.enlever_le_conteneur(&e.alpha(), &web);
    e.taper(Key::F5);
    assert_eq!(e.noms_docker(), ["atelier", "four"]);
    assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Aucun);
    assert_eq!(e.avis(), "Ce projet n'est plus là.");
}

/// Le menu d'un serveur est le seul chemin quand la barre est repliée : il mène aussi à un nouvel onglet.
#[test]
fn docker_s_ouvre_dans_un_nouvel_onglet_depuis_le_menu() {
    let e = avec_des_conteneurs();
    e.barre(SERVEUR, false);
    (e.ui.global::<SectionAilleurs>()).invoke_menu(SERVEUR, 40.0, 300.0);
    e.tourner();
    let lignes = e.ui.get_menu_actions();
    assert!(
        lignes
            .iter()
            .any(|l| l.action == ActionUi::DockerNouvelOnglet)
    );
    e.ui.invoke_choisir_action(ActionUi::DockerNouvelOnglet);
    e.tourner();
    assert_eq!(e.nombre_d_onglets(), 2);
    assert_eq!(e.noms_docker(), LIGNES);
}

/// Les assistants disent où ils s'ouvrent : aucun dossier n'est montré.
#[test]
fn les_assistants_nomment_le_dossier_du_projet() {
    let e = Essai::chez_docker();
    e.prendre("boutique");
    assert_eq!(e.adresse().ou_ouvrir, "le dossier de boutique");
    e.dans_app();
    assert_eq!(e.adresse().ou_ouvrir, "ce dossier");
}

/// Deux onglets sur le même serveur : chacun a sa réponse, et Docker n'a jamais deux demandes à la fois.
#[test]
fn deux_onglets_sur_le_meme_serveur_attendent_leur_tour() {
    let e = avec_des_conteneurs();
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    faux.taire(&alpha, true);
    let section = e.ui.global::<SectionAilleurs>();
    section.invoke_ouvrir(DOCKER, false);
    section.invoke_ouvrir(DOCKER, true);
    faux.taire(&alpha, false);
    e.tourner();
    assert_eq!(e.noms_docker(), LIGNES);
    e.geste(|p| p.invoke_activer_onglet(UN, 0));
    assert_eq!(e.noms_docker(), LIGNES);
    assert_eq!(e.demandes_a_docker(), 2);
    assert_eq!(faux.docker_au_plus(&alpha), 1);
}
