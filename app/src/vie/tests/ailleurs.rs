//! Un onglet dans un lieu distant, par les vrais rappels de l'interface, d'une fenêtre que rien ne montre : rien de ce qui
//! s'y fait ne touche ce PC, et personne n'est joint sans un geste.

mod apercu;
mod caches;
mod coller;
mod comparer;
mod connexion;
mod dehors;
mod docker;
mod enchainer;
mod la_bas;
mod manques;
mod miniatures;
mod moment;
mod offre;
mod originaux;
mod ouvrir;
mod racine;
mod rapporter;
mod tableau;
mod terminal;

use std::path::Path;
use std::sync::mpsc::Receiver;

use recif_core::disposition::Cote;
use recif_core::distant::{CheminDistant, Hote, LieuDistant};
use recif_core::historique::Lieu;
use recif_core::session::{FenetreRetenue, OngletRetenu, RangeeRetenue};
use recif_core::stockage::lire_json;
use recif_distant::faux::Geste;
use recif_ui::{Boites, Conflit, CoteUi, FenetrePrincipale, GenreBoite, Panneaux, SectionAilleurs};
use slint::PhysicalSize;
use slint::platform::Key;

use super::fiches::tourner;
use super::session::Banc;
use super::*;
use crate::actions::chantier::{avec_chantier, retenues};
use crate::actions::{Action, TOUTES};
use crate::ailleurs::tout_oublier;
use crate::exterieur::{self, Exterieur, Fictif, Programme};
use crate::incidents::boucle_d_essai::{self, Travail};
use crate::liaison::essais::{aller, chemins_choisis, lignes_de, noms_choisis, vers_ui};

const UN: CoteUi = CoteUi::Premier;
/// Le même nom qu'un vrai dossier et qu'un vrai fichier du dossier courant de l'essai, dans l'ordre de la liste.
const NOMS: [&str; 2] = ["src", "Cargo.toml"];
const DOSSIER: usize = 0;
const FICHIER: usize = 1;

struct Essai {
    banc: Banc,
    ui: FenetrePrincipale,
    fictif: Rc<Fictif>,
    numero: u64,
    boucle: Receiver<Travail>,
}

/// F12, ou Maj+F12.
fn f12(ui: &FenetrePrincipale, maj: bool) {
    assert!(ui.invoke_raccourci(Key::F12.into(), false, maj, false, false, false));
}

fn lieu(hote: Hote, chemin: &str) -> LieuDistant {
    LieuDistant {
        hote,
        chemin: CheminDistant::new(chemin).unwrap(),
    }
}

/// `/srv/app` chez « alpha ».
fn app() -> LieuDistant {
    lieu(recif_distant::Faux::default().serveur("alpha"), "/srv/app")
}

fn retenus(lieux: Vec<LieuDistant>) -> RangeeRetenue {
    let onglets = lieux.into_iter();
    RangeeRetenue {
        onglets: onglets
            .map(|ailleurs| OngletRetenu::Ailleurs { ailleurs })
            .collect(),
        actif: 0,
    }
}

impl Essai {
    /// La session rouvre `/srv/app`, qui porte [`NOMS`].
    fn nouveau() -> Self {
        Self::rouvrant(vec![retenus(vec![app()])])
    }

    /// La session rouvre ces panneaux ; « alpha », « beta » et un téléphone sont là, et rien ne leur parle depuis le fil de
    /// l'interface.
    fn rouvrant(rangees: Vec<RangeeRetenue>) -> Self {
        Self::rouvrant_dans(|_| rangees)
    }

    /// `rangees` reçoit le dossier de l'essai.
    fn rouvrant_dans(rangees: impl FnOnce(&Path) -> Vec<RangeeRetenue>) -> Self {
        let boucle = boucle_d_essai::tenir();
        let fictif = Rc::new(Fictif::default());
        let lieux = &fictif.lieux;
        let alpha = lieux.serveur("alpha");
        lieux.dossier(&alpha, "/root/jeux");
        lieux.fichier(&alpha, "/srv/app/src/a.txt", "abc");
        lieux.fichier(&alpha, "/srv/app/Cargo.toml", "abc");
        let beta = lieux.serveur("beta");
        lieux.fichier(&beta, "/root/b.txt", "abc");
        let telephone = lieux.telephone("SERIE-1", "Téléphone d'essai");
        lieux.dossier(&telephone, "/sdcard/DCIM");
        lieux.jamais_sur_ce_fil();
        exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
        tout_oublier();
        let banc = Banc::nouveau(|racine| {
            let rangees = rangees(racine);
            vec![FenetreRetenue {
                double: rangees.len() > 1,
                rangees,
                ..FenetreRetenue::default()
            }]
        });
        banc.tenir_l_horloge();
        banc.ouvrir(None);
        let essai = Self {
            ui: banc.fenetre(),
            numero: banc.montrees()[0],
            banc,
            fictif,
            boucle,
        };
        essai.ui.window().set_size(PhysicalSize::new(1600, 900));
        essai.tourner();
        essai
    }

    /// L'onglet montré est dans `/srv/app`, lu.
    #[track_caller]
    fn dans_app(&self) {
        aller(self.numero, Lieu::ailleurs(app()));
        self.tourner();
        assert_eq!(self.noms(Cote::Premier), NOMS);
    }

    fn noms(&self, cote: Cote) -> Vec<String> {
        let lignes = lignes_de(self.numero, cote).into_iter();
        lignes.map(|ligne| ligne.nom.to_string()).collect()
    }

    fn tourner(&self) {
        tourner(&self.boucle, self.numero);
    }

    fn geste(&self, geste: impl FnOnce(Panneaux)) {
        geste(self.ui.global::<Panneaux>());
        self.tourner();
    }

    fn texte(&self, texte: &str, ctrl: bool, maj: bool) {
        (self.ui).invoke_touche_liste(texte.into(), ctrl, maj, false, false, false);
        self.tourner();
    }

    fn choisir(&self, rang: usize) {
        self.geste(|p| p.invoke_cliquer_ligne(UN, rang as i32, false, false));
        assert_eq!(noms_choisis(self.numero).len(), 1);
        assert!(chemins_choisis(self.numero).is_empty());
    }

    /// La question ouverte, s'il y en a une, reçoit « Annuler ».
    fn renoncer(&self) {
        if self.ui.global::<Boites>().get_genre() == GenreBoite::Conflit {
            self.ui.global::<Conflit>().invoke_repondre(0);
            self.tourner();
        }
    }

    /// Rien n'est parti vers ce PC, et rien n'a changé chez un hôte.
    #[track_caller]
    fn intact(&self, quoi: &str) {
        let f = &self.fictif;
        assert!(f.demandes.borrow().is_empty(), "{quoi}");
        // Un terminal s'ouvre chez l'hôte.
        let la_bas = |quoi: &Programme| matches!(quoi, Programme::Distant { .. });
        assert!(f.lances.borrow().iter().all(la_bas), "{quoi}");
        // Un glisser part sans aucun chemin.
        let glisses = f.glisses.borrow();
        assert!(glisses.iter().all(|d| d.chemins.is_empty()), "{quoi}");
        assert!(f.presse_papiers.borrow().is_none(), "{quoi}");
        // L'adresse d'un élément de là-bas, jamais un chemin d'ici.
        let texte = f.texte.borrow();
        let d_ici = |t: &std::ffi::OsString| !t.to_string_lossy().starts_with("alpha:/srv/app");
        assert!(!texte.as_ref().is_some_and(d_ici), "{quoi}");
        assert!(f.verbes_de_windows.borrow().is_empty(), "{quoi}");
        let lit = |geste: Geste| {
            let lectures = [
                Geste::Ouvrir,
                Geste::Depart,
                Geste::Lister,
                Geste::Etat,
                Geste::CheminReel,
                Geste::EstProtege,
                Geste::Volume,
                Geste::Place,
            ];
            lectures.contains(&geste)
        };
        assert!(
            f.lieux.gestes().iter().all(|(_, g)| lit(*g)),
            "{quoi} : {:?}",
            f.lieux.gestes()
        );
        assert_eq!(avec_chantier(|c| c.occupe()), Some(false), "{quoi}");
        assert_eq!(retenues(), 0, "la garde a servi : {quoi}");
    }
}

/// Chaque action, chaque touche et chaque geste, sur des noms qui existent aussi dans le dossier courant. Créer et
/// déplacer chez l'hôte ont leurs essais, et supprimer s'arrête à sa question.
#[test]
fn aucun_geste_ailleurs_ne_touche_ce_pc() {
    assert!(NOMS.iter().all(|nom| Path::new(nom).exists()));
    let e = Essai::nouveau();
    for rang in [DOSSIER, FICHIER] {
        let changent = [
            Action::NouveauDossier,
            Action::NouveauFichier,
            Action::DeplacerEnFace,
        ];
        for action in TOUTES.into_iter().filter(|a| !changent.contains(a)) {
            e.dans_app();
            e.choisir(rang);
            e.ui.invoke_choisir_action(vers_ui(action));
            e.tourner();
            e.renoncer();
            e.intact(&format!("{action:?}"));
        }
        let touche = |t: Key| char::from(t).to_string();
        for (texte, ctrl, maj) in [
            (touche(Key::Delete), false, false),
            (touche(Key::Delete), false, true),
            (touche(Key::Return), false, false),
            (touche(Key::Return), true, false),
            (touche(Key::F2), false, false),
            (touche(Key::F5), false, false),
            (touche(Key::F7), false, false),
            (touche(Key::F12), false, false),
            ("c".into(), true, false),
            ("x".into(), true, false),
            ("v".into(), true, false),
            ("z".into(), true, false),
            ("c".into(), true, true),
        ] {
            e.dans_app();
            e.choisir(rang);
            e.texte(&texte, ctrl, maj);
            e.renoncer();
            e.intact(&format!("{texte:?} {ctrl} {maj}"));
        }
        e.dans_app();
        e.choisir(rang);
        e.geste(|p| p.invoke_ouvrir_ligne(UN, rang as i32));
        e.dans_app();
        e.geste(|p| p.invoke_glisser_ligne(UN, rang as i32, false));
        e.geste(|p| p.invoke_menu_ligne(UN, rang as i32, 300.0, 200.0, true));
        e.geste(|p| p.invoke_menu_fond(UN, 300.0, 600.0, true));
        e.banc.vivre(Duration::from_millis(50));
        e.tourner();
        e.intact("ouvrir, glisser, menu");
    }
}

/// Rouvert avec la session, il garde son adresse sans joindre personne (R2223), et la session le garde.
#[test]
fn la_session_rouvre_un_onglet_distant_sans_le_joindre() {
    let e = Essai::nouveau();
    e.intact("rouvert");
    assert!(e.fictif.lieux.gestes().is_empty());
    assert!(e.fictif.dossiers_lus.borrow().is_empty());
    let onglets = || {
        assert!((e.banc).vie(|vie| vie.ecrivain.vider(Duration::from_secs(60))));
        let lu = lire_json::<Etat>(&e.banc.chemin("etat.json")).valeurs;
        lu.session.unwrap().fenetres[0].rangees[0].onglets.clone()
    };
    e.geste(|p| p.invoke_nouvel_onglet(UN));
    e.banc.vivre(Duration::from_secs(60));
    e.tourner();
    let ecrits = onglets();
    assert_eq!(ecrits.len(), 2);
    let retenu = OngletRetenu::Ailleurs { ailleurs: app() };
    assert!(ecrits[0] == retenu, "le lieu distant d'abord");
    e.intact("écrit");
    assert!(e.fictif.lieux.gestes().is_empty());
}
