//! Lancer un jeu : l'extérieur fictif note ce qui serait parti, et rien ne part.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use recif_core::magasins::{
    ArticleEpic, Cible, ContenuEa, Galaxy, Lancement, LogicielXbox, Numero, NumeroSteam,
    ProgrammeGog,
};

use slint::LogicalPosition;
use slint::platform::PointerEventButton;

use super::*;
use crate::apercu::horloge;
use crate::exterieur::Programme;
use crate::liaison::essais::place_de;

impl Essai {
    /// Ce qui serait parti depuis la dernière fois, avec le dossier de chaque jeu.
    fn partis(&self) -> Vec<(PathBuf, Cible)> {
        let partis = self.fictif.lances.take().into_iter();
        let jeu = |quoi| match quoi {
            Programme::Jeu(jeu) => (jeu.dossier, jeu.jeu.cible()),
            autre => panic!("{autre:?}"),
        };
        partis.map(jeu).collect()
    }

    /// Une horloge que l'essai avance, en secondes.
    fn horloge(&self) -> Rc<Cell<u64>> {
        let secondes = Rc::new(Cell::new(100));
        let lue = secondes.clone();
        horloge::poser(Rc::new(move || Duration::from_secs(lue.get())));
        secondes
    }
}

fn steam(id: &str) -> Cible {
    Cible::Adresse(format!("steam://rungameid/{id}"))
}

#[test]
fn chaque_jeu_demande_l_adresse_exacte_de_son_magasin() {
    let e = Essai::neuf();
    let gog = e.dossier_du_jeu("GOG");
    let client = e.banc.chemin("GalaxyClient.exe");
    let numero = Numero::lire("44").unwrap();
    let xbox = LogicielXbox::lire("Studio.Phare", "CN=Essai", "Game").unwrap();
    let programme = gog.join("jeu.exe");
    let galaxy = Galaxy::lire(client.to_str().unwrap(), numero, gog.to_str().unwrap());
    let cas = [
        (
            "Steam",
            Lancement::Steam(NumeroSteam::lire("10").unwrap()),
            Cible::Adresse("steam://rungameid/10".into()),
        ),
        (
            "Epic",
            Lancement::Epic(ArticleEpic::lire("esp", "art", "App").unwrap()),
            Cible::Adresse(
                "com.epicgames.launcher://apps/esp%3Aart%3AApp?action=launch&silent=true".into(),
            ),
        ),
        (
            "EA",
            Lancement::Ea(ContenuEa::lire("OFB-EAST:12").unwrap()),
            Cible::Adresse("origin2://game/launch?offerIds=OFB-EAST:12".into()),
        ),
        (
            "Ubisoft",
            Lancement::Ubisoft(numero),
            Cible::Adresse("uplay://launch/44/0".into()),
        ),
        (
            "Xbox",
            Lancement::Xbox(xbox.clone()),
            Cible::Application(format!("{}!Game", xbox.famille())),
        ),
        (
            "GOG",
            Lancement::Gog(ProgrammeGog::lire(programme.to_str().unwrap(), &gog).unwrap()),
            Cible::Programme {
                programme,
                arguments: Vec::new(),
                dossier: gog.clone(),
            },
        ),
        (
            "Galaxy",
            Lancement::Galaxy(galaxy.unwrap()),
            Cible::Programme {
                dossier: client.parent().unwrap().into(),
                programme: client,
                arguments: vec![
                    "/launchViaAutostart".into(),
                    "/gameId=44".into(),
                    "/command=runGame".into(),
                    format!("/path={}", gog.display()),
                ],
            },
        ),
    ];
    let jeux = cas.each_ref().map(|(id, lancement, _)| {
        fs::create_dir_all(e.dossier_du_jeu(id)).unwrap();
        (*id, e.dossier_du_jeu(id), lancement.clone())
    });
    (e.fictif.jeux).installer_des_magasins(jeux, Presence::Presente);
    e.choix_du_menu(PAGE_JEUX, ActionUi::OuvrirLaPage);
    for (id, _, attendu) in cas {
        let montres = e.montres();
        let rang = montres.iter().position(|nom| *nom == format!("Phare {id}"));
        e.choisir(&[rang.unwrap() as i32]);
        e.action(Action::LancerLeJeu);
        assert_eq!(e.partis(), [(e.dossier_du_jeu(id), attendu)]);
    }
}

#[test]
fn un_double_clic_ne_lance_qu_une_fois() {
    let e = Essai::aux_jeux(&["1", "2"], &[]);
    let heure = e.horloge();
    e.choisir(&[0]);
    e.action(Action::LancerLeJeu);
    assert_eq!(e.avis(), "Lancement de « Phare 1 »…");
    e.action(Action::LancerLeJeu);
    assert_eq!(e.avis(), "« Phare 1 » est déjà en route.");
    // Maj+Entrée fait comme le menu.
    e.texte(&char::from(Key::Return).to_string(), false, true);
    assert_eq!(e.partis(), [(e.dossier_du_jeu("1"), steam("1"))]);
    // Un autre jeu, lui, part.
    e.choisir(&[1]);
    e.texte(&char::from(Key::Return).to_string(), false, true);
    assert_eq!(e.partis(), [(e.dossier_du_jeu("2"), steam("2"))]);
    heure.set(106);
    e.choisir(&[0]);
    e.action(Action::LancerLeJeu);
    assert_eq!(e.partis().len(), 1, "plus tard, il se relance");
    assert!(e.sur_la_page());
}

#[test]
fn un_jeu_qui_ne_part_pas_le_dit_et_se_retente_aussitot() {
    let e = Essai::aux_jeux(&["1"], &[]);
    e.horloge();
    e.choisir(&[0]);
    e.fictif.lancements_en_panne.set(true);
    e.action(Action::LancerLeJeu);
    assert_eq!(e.avis(), "Le jeu ne s'est pas lancé (panne simulée).");
    e.partis();
    e.fictif.lancements_en_panne.set(false);
    e.action(Action::LancerLeJeu);
    assert_eq!(e.partis().len(), 1);
}

/// La page ne sait pas encore que son dossier vient de partir.
#[test]
fn un_jeu_dont_le_dossier_vient_de_disparaitre_ne_se_lance_pas() {
    let e = Essai::aux_jeux(&["1"], &[]);
    e.choisir(&[0]);
    fs::remove_dir(e.dossier_du_jeu("1")).unwrap();
    e.action(Action::LancerLeJeu);
    assert_eq!(e.partis(), []);
    let avis = "« jeu 1 » n'existe plus : le jeu ne s'est pas lancé.";
    assert_eq!(e.avis(), avis);
}

/// Le relevé arrive entre l'appui sur « Lancer » et le relâchement : le jeu lancé reste celui que l'on visait.
#[test]
fn un_releve_qui_arrive_pendant_un_clic_ne_change_pas_la_cible() {
    let e = Essai::aux_jeux(&["2", "3"], &[]);
    let carte = place_de(e.numero, Cote::Premier, 0);
    let position = LogicalPosition::new(carte.x + carte.largeur / 2.0 - 60.0, carte.y + 242.0);
    let button = PointerEventButton::Left;
    let geste = |evenement| {
        e.ui.window().dispatch_event(evenement);
        e.tourner();
    };
    // Ses boutons paraissent sous le pointeur.
    geste(WindowEvent::PointerMoved { position });
    geste(WindowEvent::PointerMoved { position });
    geste(WindowEvent::PointerPressed { position, button });
    // « Phare 1 » prendrait le rang du jeu visé : le relevé est là, et la page l'attend, bouton tenu.
    e.installer(&["1", "2", "3"]);
    crate::jeux::demander(crate::jeux::Quand::Toujours, Rc::new(|_| {}));
    e.tourner();
    let releves = crate::jeux::avec(|releve| pages::avec(|p| p.jeux(releve))).unwrap();
    assert_eq!(releves.len(), 3);
    assert_eq!(e.montres(), ["Phare 2", "Phare 3"]);
    assert_eq!(e.partis(), []);
    geste(WindowEvent::PointerReleased { position, button });
    assert_eq!(e.partis(), [(e.dossier_du_jeu("2"), steam("2"))]);
}

/// Entrée et le double-clic ouvrent le dossier (R1208).
#[test]
fn entree_ouvre_le_dossier_et_ne_lance_rien() {
    let e = Essai::aux_jeux(&["1"], &[]);
    e.choisir(&[0]);
    e.touche(Key::Return);
    assert!(!e.sur_la_page());
    assert_eq!(e.partis(), []);
}

#[test]
fn hors_de_la_page_jeux_maj_entree_ouvre() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    e.texte(&char::from(Key::Return).to_string(), false, true);
    assert!(!e.sur_la_page());
    assert_eq!(e.partis(), []);
}
