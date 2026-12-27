//! Les gestes sur les fiches d'une page, par les vrais rappels de l'interface, d'une fenêtre que rien ne
//! montre : ce que chacun change à la page, et l'extérieur fictif qui n'en reçoit jamais une opération qui
//! toucherait au vrai dossier (R1201).

mod adresse;
mod ajouter;
mod archives;
mod assistants;
mod avis;
mod barre;
mod barre_des_reglages;
mod chacun;
mod depots;
mod doublons;
mod entieres;
mod favoris;
mod general;
mod glisser;
mod jeux;
mod lien;
mod lot;
mod menus;
mod mesure;
mod mise_a_jour;
mod muet;
mod ordre;
mod outils;
mod page_des_reglages;
mod partout;
mod pc_neuf;
mod raccourcis;
mod reglages;
mod revue;
mod tous;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use recif_core::depot::Touches;
use recif_core::disposition::Cote;
use recif_core::entree::Entree;
use recif_core::magasins::Presence;
use recif_core::pages::{Element, IdPage, Page, Pages};
use recif_core::session::{FenetreRetenue, OngletRetenu, RangeeRetenue};
use recif_sys::operations::Demande;
use recif_ui::{Boites, CoteUi, FenetrePrincipale, Panneaux};
use slint::PhysicalSize;
use slint::platform::{Key, WindowEvent};

use super::session::Banc;
use super::*;
use crate::actions::Action;
use crate::actions::chantier::retenues;
use crate::exterieur::{self, Exterieur, Fictif};
use crate::incidents::boucle_d_essai::{self, Travail};
use crate::liaison::depot::Lache;
use crate::liaison::essais::{Liste, centre_de, chemins_choisis, liste_montree, vers_ui, vide_de};
use crate::navigation::decrit::FenetreDecrite;
use crate::pages;

/// Ce que la page réunit, dans l'ordre : deux dossiers, un fichier, et un dossier qui n'est plus là.
const FICHES: [&str; 4] = [r"a\projet", r"b\autre", r"a\note.txt", r"d\parti"];
const DOSSIER: i32 = 0;
const AUTRE: i32 = 1;
const FICHIER: i32 = 2;
const PARTI: i32 = 3;

/// Un vrai fichier dont la page n'a pas de fiche, à côté de celui qui n'est plus là.
const SEUL: &str = r"d\seul.txt";

const UN: CoteUi = CoteUi::Premier;

/// Le jeu que la page Jeux trouve dans le premier dossier de [`FICHES`].
const TROUVE: &str = "10";

/// Une page (Projets, sauf dit autrement) dans le premier panneau, l'actif, et derrière elle le dossier `e` ; en
/// face, le dossier `c`, et derrière lui la même page.
struct Essai {
    tenue: IdPage,
    banc: Banc,
    ui: FenetrePrincipale,
    fictif: Rc<Fictif>,
    numero: u64,
    boucle: Receiver<Travail>,
}

impl Drop for Essai {
    fn drop(&mut self) {
        pages::lacher();
        crate::jeux::lacher();
    }
}

fn fenetre(racine: &Path, tenue: &IdPage) -> FenetreRetenue {
    let rangee = |onglets| RangeeRetenue { onglets, actif: 0 };
    let page = || OngletRetenu::Page {
        page: tenue.clone(),
    };
    FenetreRetenue {
        double: true,
        rangees: vec![
            rangee(vec![page(), racine.join("e").as_path().into()]),
            rangee(vec![racine.join("c").as_path().into(), page()]),
        ],
        ..FenetreRetenue::default()
    }
}

/// La boucle tourne jusqu'à ce que tout ce qui est né du geste soit fait, et que la fenêtre `numero` n'attende
/// plus rien de ses ouvriers.
pub(super) fn tourner(boucle: &Receiver<Travail>, numero: u64) {
    let mut calme = 0;
    while calme < 5 {
        slint::platform::update_timers_and_animations();
        calme += 1;
        while let Ok(travail) = boucle.try_recv() {
            travail();
            calme = 0;
        }
        if calme == 5 && !liaison::au_repos(numero) {
            let attendu = boucle.recv_timeout(Duration::from_secs(60));
            attendu.unwrap_or_else(|_| panic!("{}", liaison::ce_qui_la_retient(numero)))();
            calme = 0;
        }
    }
}

impl Essai {
    fn neuf() -> Self {
        Self::sur_la_page_de(IdPage::projets())
    }

    fn sur_la_page_de(tenue: IdPage) -> Self {
        let boucle = boucle_d_essai::tenir();
        let fictif = Rc::new(Fictif::default());
        exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
        let banc = Banc::nouveau(|racine| vec![fenetre(racine, &tenue)]);
        for dossier in [r"a\projet", r"b\autre"] {
            fs::create_dir(banc.chemin(dossier)).unwrap();
        }
        fs::write(banc.chemin(r"a\note.txt"), "note").unwrap();
        fs::write(banc.chemin(SEUL), "seul").unwrap();
        let trouves = [FICHES[0], FICHES[1], FICHES[2], SEUL].map(|nom| Entree {
            nom: banc.chemin(nom).into(),
            est_dossier: !nom.ends_with(".txt"),
            ..Entree::default()
        });
        fictif.indexes.replace(trouves.into());
        if tenue == IdPage::jeux() {
            let jeu = (TROUVE, banc.chemin(FICHES[0]));
            fictif.jeux.installer(&[jeu], Presence::Presente);
        }
        banc.ouvrir(None);
        let ui = banc.fenetre();
        ui.window().set_size(PhysicalSize::new(1600, 900));
        let numero = banc.montrees()[0];
        let essai = Self {
            tenue,
            banc,
            ui,
            fictif,
            numero,
            boucle,
        };
        essai.remettre();
        essai
    }

    /// Les pages et la fenêtre comme au départ ; rien n'est choisi, ni sur le presse-papiers.
    fn remettre(&self) {
        let racine = self.banc.chemin("");
        // Un jeu trouvé n'est pas écrit dans la page.
        let trouves = usize::from(self.tenue == IdPage::jeux());
        let ajoutes = FICHES[trouves..].iter();
        let elements = ajoutes.map(|&nom| Element::nouveau(racine.join(nom), nom != FICHES[2]));
        pages::changer(|p| {
            *p = Pages::default();
            p.ajouter(&self.tenue, elements);
        })
        .unwrap();
        // Ce que répondent les prochaines boîtes de Windows : un dossier, puis un fichier.
        let reponses = ["e", SEUL].map(|nom| self.banc.chemin(nom));
        (self.fictif.boites.choix).replace(match trouves {
            0 => Vec::new().into(),
            _ => reponses.into(),
        });
        self.fictif.presse_papiers.take();
        self.fictif.lache.take();
        self.fictif.choix_du_menu.take();
        liaison::suspendre(self.numero);
        self.tourner();
        let decrite = Depart::Fenetre(FenetreDecrite::depuis(&fenetre(&racine, &self.tenue), None));
        liaison::recommencer(self.numero, decrite, false);
        self.tourner();
        assert!(self.sur_la_page());
        self.oublier();
    }

    /// Ce que l'extérieur a noté est oublié.
    fn oublier(&self) {
        self.fictif.demandes.take();
        self.fictif.glisses.take();
        self.fictif.lances.take();
    }

    fn tourner(&self) {
        tourner(&self.boucle, self.numero);
    }

    fn geste(&self, geste: impl FnOnce(Panneaux)) {
        geste(self.ui.global::<Panneaux>());
        self.tourner();
    }

    fn choisir(&self, rangs: &[i32]) {
        for (n, &rang) in rangs.iter().enumerate() {
            self.geste(|p| p.invoke_cliquer_ligne(UN, rang, n > 0, false));
        }
        assert_eq!(chemins_choisis(self.numero).len(), rangs.len());
    }

    fn action(&self, action: Action) {
        self.ui.invoke_choisir_action(vers_ui(action));
        self.tourner();
    }

    fn texte(&self, texte: &str, ctrl: bool, maj: bool) {
        (self.ui).invoke_touche_liste(texte.into(), ctrl, maj, false, false, false);
        self.tourner();
    }

    fn touche(&self, touche: Key) {
        self.texte(&char::from(touche).to_string(), false, false);
    }

    /// Une vraie touche, celle que reçoit l'élément qui a le clavier.
    fn presser(&self, touche: impl Into<slint::SharedString>) {
        let text = touche.into();
        for evenement in [
            WindowEvent::KeyPressed { text: text.clone() },
            WindowEvent::KeyReleased { text },
        ] {
            self.ui.window().dispatch_event(evenement);
        }
        self.tourner();
    }

    /// Une vraie touche tenue : pressée, puis répétée.
    fn tenir(&self, touche: Key) {
        let text = slint::SharedString::from(touche);
        let repetee = || WindowEvent::KeyPressRepeated { text: text.clone() };
        for evenement in [
            WindowEvent::KeyPressed { text: text.clone() },
            repetee(),
            repetee(),
            WindowEvent::KeyReleased { text: text.clone() },
        ] {
            self.ui.window().dispatch_event(evenement);
            self.tourner();
        }
    }

    fn sur_la_page(&self) -> bool {
        liste_montree(self.numero, None) == Liste::Page
    }

    /// La recherche de tous les vrais éléments de l'essai, sur tous les disques.
    fn partout(&self) {
        self.geste(|p| p.invoke_filtrer(UN, "t".into()));
        self.geste(|p| p.invoke_changer_portee(UN, true));
    }

    fn page<R>(&self, lire: impl FnOnce(&Page) -> R) -> R {
        pages::avec(|p| lire(p.page(&self.tenue).unwrap())).unwrap()
    }

    /// Le chemin de chaque fiche de la page, dans l'ordre ; des jeux, sans les masqués.
    fn chemins(&self) -> Vec<PathBuf> {
        if self.tenue != IdPage::jeux() {
            return self.sur(&self.tenue);
        }
        let jeux = pages::avec(|p| crate::jeux::avec(|releve| p.jeux(releve))).unwrap();
        (jeux.into_iter())
            .filter(|jeu| !jeu.reglages.masque)
            .map(|jeu| jeu.chemin)
            .collect()
    }

    /// Les fiches de la page, dans l'ordre.
    fn fiches(&self) -> Vec<String> {
        let racine = self.banc.chemin("");
        let relatif = |chemin: &Path| {
            let chemin = chemin.strip_prefix(&racine).unwrap_or(chemin);
            chemin.display().to_string()
        };
        self.chemins().iter().map(|c| relatif(c)).collect()
    }

    /// Les noms que l'utilisateur a donnés, dans l'ordre de la page.
    fn noms(&self) -> Vec<String> {
        self.page(|page| page.elements.iter().filter_map(|e| e.nom.clone()).collect())
    }

    /// Les chemins des éléments de n'importe quelle page.
    fn sur(&self, page: &IdPage) -> Vec<PathBuf> {
        let chemins = |p: &Page| p.elements.iter().map(|e| e.chemin.clone()).collect();
        pages::avec(|p| chemins(p.page(page).unwrap())).unwrap()
    }

    fn jeux(&self) -> Vec<PathBuf> {
        self.sur(&IdPage::jeux())
    }

    /// Le nom que l'utilisateur a donné à cette fiche.
    fn nom(&self, rang: i32) -> Option<String> {
        self.page(|page| page.elements[rang as usize].nom.clone())
    }

    fn avis(&self) -> String {
        self.ui.get_etat_avis().texte.to_string()
    }

    fn boite_ouverte(&self) -> bool {
        self.ui.global::<Boites>().get_ouverte()
    }

    /// « Supprimer », dans la boîte.
    fn confirmer(&self) {
        self.ui.global::<Boites>().invoke_confirmer();
        self.tourner();
    }

    fn demandes(&self) -> Vec<Demande> {
        self.fictif.demandes.borrow().clone()
    }

    /// Le chemin réel de ce dossier, celui d'un onglet qui l'a lu : le dossier temporaire peut être dit par
    /// son nom court.
    fn reel(&self, nom: &str) -> PathBuf {
        let reel = fs::canonicalize(self.banc.chemin(nom)).unwrap();
        let reel = reel.to_str().unwrap();
        reel.strip_prefix(r"\\?\").unwrap_or(reel).into()
    }

    /// Le prochain glisser parti de la fenêtre y sera lâché ici.
    fn lacher_a(&self, (x, y): (f32, f32), touches: Touches) {
        self.fictif.lache.set(Some(Lache { x, y, touches }));
    }

    fn glisser(&self, rang: i32, vers: (f32, f32), touches: Touches) {
        self.lacher_a(vers, touches);
        self.geste(|p| p.invoke_glisser_ligne(UN, rang, touches.droit));
    }

    /// Tous les fichiers de l'essai, vrais ou non.
    fn disque(&self) -> Vec<String> {
        let mut vus = Vec::new();
        let mut a_lire = ["a", "b", "c", "d", "e", "f"]
            .map(|n| self.banc.chemin(n))
            .to_vec();
        while let Some(dossier) = a_lire.pop() {
            for element in fs::read_dir(&dossier).unwrap() {
                let chemin = element.unwrap().path();
                vus.push(chemin.display().to_string());
                if chemin.is_dir() {
                    a_lire.push(chemin);
                }
            }
        }
        vus.sort();
        vus
    }
}

/// Vrai si `demande` enlève un élément d'où il est, ou lui change son nom.
fn est_destructrice(demande: &Demande) -> bool {
    match demande {
        Demande::Copier { .. }
        | Demande::Compresser { .. }
        | Demande::Extraire { .. }
        | Demande::Creer { .. }
        | Demande::Inverse(_) => false,
        Demande::Deplacer { .. }
        | Demande::Corbeille { .. }
        | Demande::Supprimer { .. }
        | Demande::Renommer { .. }
        | Demande::RenommerEnLot { .. }
        // Rien n'en part d'une page.
        | Demande::Distante(_) => true,
    }
}
