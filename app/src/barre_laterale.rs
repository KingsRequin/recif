//! La barre latérale : les favoris des réglages, les pages, les lieux, les disques de la machine et les hôtes distants.
//!
//! Les disques se relisent à l'ouverture de la fenêtre, à chaque arrivée ou départ d'un volume
//! (`recif_sys::peripheriques`) et à F5, jamais sur un minuteur. L'espace du disque du dossier montré se relit
//! seul à chaque changement de dossier ou d'onglet, et après chaque salve de la surveillance de ce dossier (un
//! téléchargement qui grossit). Les lectures se font sur des ouvriers : un disque réseau qui ne répond pas
//! retient la liste jusqu'à [`DELAI_DISQUES`], et l'espace (un seul fil, qui vit autant que la barre) toujours.

pub mod ailleurs;
pub mod favoris;
pub mod lieux;
pub mod pages;
mod reseau;
mod suivi_espace;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use recif_core::disposition::Cote;
use recif_core::disque::{
    espace_lisible, famille_du_disque, infobulle_disque, jauge_en_danger, nom_du_disque,
    remplissage,
};
use recif_core::pages::Pages;
use recif_core::reglages::Reglages;

use recif_sys::disques::{Disque, espace, lister_disques};
use recif_ui::{DisqueVue, FavoriVue, FenetrePrincipale};
use slint::{ModelRc, VecModel};

use crate::exterieur::{self, Exterieur};
use crate::incidents::signaler;
use crate::liste::famille_ui;
use crate::modeles::poser;
use crate::ouvriers::{Retour, lancer};
use crate::reglages;
use ailleurs::{HotesMontres, ServeursLus};
use favoris::{FavoriMontre, vue_favori};
use pages::PagesMontrees;
use suivi_espace::SuiviEspace;

/// Le temps laissé à chaque disque pour répondre ; au-delà, il est montré injoignable.
const DELAI_DISQUES: Duration = Duration::from_secs(2);

/// Ce que les ouvriers de la barre latérale rapportent au fil de l'interface.
#[derive(Debug)]
pub enum Rapport {
    /// Tous les disques.
    Disques(Vec<Disque>),
    /// L'espace `(total, libre)` d'un disque, ou `None` s'il n'a pas répondu à temps.
    Espace(char, Option<(u64, u64)>),
    /// Les serveurs que ce PC sait joindre.
    Serveurs(ServeursLus),
    Reseau(reseau::Lecture),
}

/// La barre latérale d'une fenêtre.
pub struct BarreLaterale {
    /// Dans l'ordre des réglages.
    favoris: Vec<FavoriMontre>,
    modele_favoris: Rc<VecModel<FavoriVue>>,
    pages: PagesMontrees,
    hotes: HotesMontres,
    disques: Disques,
    espace: SuiviEspace,
    /// L'ouvrier qui lit l'espace, une lecture à la fois (voir [`ouvrier_espace`]) ; créé à la
    /// première, recréé s'il s'est arrêté.
    ouvrier_espace: Option<mpsc::Sender<char>>,
    retour: Retour<Rapport>,
    modele_disques: Rc<VecModel<DisqueVue>>,
}

impl BarreLaterale {
    /// Montre les favoris des réglages dans `ui`, et lit les disques ; `retour` rapporte
    /// chaque lecture au fil de l'interface.
    pub fn nouvelle(ui: &FenetrePrincipale, retour: Retour<Rapport>) -> Self {
        let modele_favoris = Rc::new(VecModel::default());
        ui.set_favoris(ModelRc::from(modele_favoris.clone()));
        let modele_disques = Rc::new(VecModel::default());
        ui.set_disques(ModelRc::from(modele_disques.clone()));
        let mut barre = Self {
            favoris: Vec::new(),
            modele_favoris,
            pages: PagesMontrees::nouvelles(ui),
            hotes: HotesMontres::nouveaux(ui),
            disques: Disques::default(),
            espace: SuiviEspace::default(),
            ouvrier_espace: None,
            retour,
            modele_disques,
        };
        barre.suivre_les_favoris();
        barre.relire();
        barre
    }

    /// La fenêtre s'ouvre, ou F5 : les disques et les serveurs se relisent.
    pub fn relire(&mut self) {
        self.relire_disques();
        self.relire_les_hotes();
        self.hotes.reseau.relire(&self.retour);
        self.hotes.montrer();
    }

    pub fn actualiser(&mut self) {
        self.hotes.reseau.actualiser_disques(&self.retour);
        self.relire();
    }

    pub fn ouvrir_reseau(&mut self, rang: usize) -> Option<std::path::PathBuf> {
        let i = rang.checked_sub(self.hotes.debut_reseau())?;
        let dossier = self.hotes.reseau.ouvrir(i, &self.retour);
        self.hotes.montrer();
        dossier
    }

    pub fn relire_les_hotes(&mut self) {
        self.hotes.relire(&self.retour);
    }

    /// Les favoris des réglages ont changé, ou les rôles et les couleurs des disques, d'où vient la leur.
    pub fn suivre_les_favoris(&mut self) {
        let variable = |nom: &str| exterieur::avec(|e| e.variable(nom));
        self.favoris = reglages::avec(|r| FavoriMontre::tous(&r.favoris, &variable));
        self.suivre_les_pages();
    }

    /// Les pages ont changé, ou viennent de se lire : leur section, et la couleur des favoris de leur nom.
    pub fn suivre_les_pages(&mut self) {
        let mut montrer = |pages: Option<&Pages>| {
            self.pages.montrer(pages);
            let vues = reglages::avec(|reglages| {
                let favoris = reglages.favoris.iter().zip(&self.favoris);
                let vues = favoris.map(|(f, montre)| vue_favori(f, montre, reglages, pages));
                vues.collect()
            });
            poser(&self.modele_favoris, vues);
        };
        if crate::pages::avec(|pages| montrer(Some(pages))).is_err() {
            montrer(None);
        }
    }

    /// Les pages de la section.
    pub fn pages(&self) -> &PagesMontrees {
        &self.pages
    }

    /// Les hôtes distants de la section « Ailleurs ».
    pub fn hotes(&self) -> &HotesMontres {
        &self.hotes
    }

    /// Relit les disques sur un ouvrier. Les demandes faites pendant une lecture n'en font
    /// qu'une de plus, à sa fin.
    pub fn relire_disques(&mut self) {
        if self.disques.demander() {
            self.lancer_lecture();
        }
    }

    /// Lit les disques sur un ouvrier ; l'extérieur fictif répond par le même chemin, sans
    /// ouvrier.
    fn lancer_lecture(&mut self) {
        let retour = self.retour.clone();
        if let Some(fictif) = exterieur::avec(Exterieur::fictif) {
            retour(Rapport::Disques(fictif.disques.borrow().clone()));
            return;
        }
        if let Err(e) = lancer("recif-disques", move || {
            retour(Rapport::Disques(lister_disques(DELAI_DISQUES)))
        }) {
            signaler(format_args!("Lecture des disques impossible : {e}"));
            self.disques.abandonner();
        }
    }

    /// Le dossier montré de ce côté : l'espace de son disque se relit s'il a changé de dossier ou
    /// d'onglet (`onglet` : son numéro), ou après une `salve` de sa surveillance.
    pub fn suivre_espace(&mut self, cote: Cote, onglet: u64, chemin: &Path, salve: bool) {
        if let Some(lettre) = self.espace.demander(cote, onglet, chemin, salve) {
            self.lancer_espace(lettre);
        }
    }

    /// Le panneau de ce côté s'est refermé : rouvert, l'espace de son disque se relira.
    pub fn oublier_le_dossier(&mut self, cote: Cote) {
        self.espace.oublier(cote);
    }

    /// Lit l'espace du disque `lettre` sur l'ouvrier de l'espace ; l'extérieur fictif répond
    /// par le même chemin, sans ouvrier.
    fn lancer_espace(&mut self, lettre: char) {
        if let Some(fictif) = exterieur::avec(Exterieur::fictif) {
            (self.retour)(Rapport::Espace(lettre, fictif.espace(lettre)));
            return;
        }
        if self.ouvrier_espace.is_none() {
            match ouvrier_espace(self.retour.clone(), espace) {
                Ok(envoi) => self.ouvrier_espace = Some(envoi),
                Err(e) => {
                    signaler(format_args!(
                        "Lecture de l'espace de {lettre}: impossible : {e}"
                    ));
                    self.espace.abandonner();
                    return;
                }
            }
        }
        let envoye = self
            .ouvrier_espace
            .as_ref()
            .is_some_and(|envoi| envoi.send(lettre).is_ok());
        if !envoye {
            // L'ouvrier s'est arrêté : la demande suivante en crée un autre.
            signaler(format_args!(
                "Lecture de l'espace de {lettre}: impossible : l'ouvrier s'est arrêté"
            ));
            self.ouvrier_espace = None;
            self.espace.abandonner();
        }
    }

    /// Une lecture d'un ouvrier : elle se montre (seules les lignes changées se réécrivent),
    /// puis la lecture suivante part si une demande est venue pendant elle. Pour la liste des
    /// disques, rend les lettres apparues depuis la précédente (des onglets ont pu perdre leur
    /// disque, voir [`Self::a_le_disque`], ou le retrouver).
    pub fn recevoir(&mut self, rapport: Rapport) -> Result<Option<Vec<char>>, &'static str> {
        Ok(match rapport {
            Rapport::Disques(disques) => {
                let apparus = self.disques.apparus(&disques);
                let relancer = self.disques.recue(disques);
                self.montrer_disques();
                if relancer {
                    self.lancer_lecture();
                }
                Some(apparus)
            }
            Rapport::Espace(lettre, espace) => {
                self.recevoir_espace(lettre, espace);
                if let Some(lettre) = self.espace.finie() {
                    self.lancer_espace(lettre);
                }
                None
            }
            Rapport::Reseau(lu) => {
                let erreur = self.hotes.reseau.recevoir(lu);
                self.hotes.montrer();
                if let Some(message) = erreur {
                    return Err(message);
                }
                None
            }
            Rapport::Serveurs(lus) => {
                self.hotes.recevoir(lus, &self.retour);
                None
            }
        })
    }

    /// Ce que la barre attend encore de ses ouvriers (disques, espace) ; vide au repos.
    pub fn attentes(&self) -> Vec<&'static str> {
        [
            ("lecture des disques", self.disques.lectures.occupee()),
            ("lecture de l'espace", self.espace.occupee()),
            ("lecture des serveurs", self.hotes.occupes()),
        ]
        .into_iter()
        .filter_map(|(quoi, occupee)| occupee.then_some(quoi))
        .collect()
    }

    /// Ceux de la dernière liste, par lettre.
    pub fn disques(&self) -> &[Disque] {
        &self.disques.liste
    }

    /// Vrai si le disque `lettre` est dans la dernière liste, joignable ou non.
    pub fn a_le_disque(&self, lettre: char) -> bool {
        self.disques.liste.iter().any(|d| d.lettre == lettre)
    }

    /// L'espace relu d'un disque : voir [`Disques::espace`].
    fn recevoir_espace(&mut self, lettre: char, espace: Option<(u64, u64)>) {
        // Pas de réponse : la dernière lecture reste montrée.
        let Some((total, libre)) = espace else {
            return;
        };
        match self.disques.espace(lettre, total, libre) {
            SuiteEspace::Montrer => self.montrer_disques(),
            SuiteEspace::Relire => self.lancer_lecture(),
            SuiteEspace::Rien => {}
        }
    }

    pub fn montrer_disques(&self) {
        let disques = self.disques.liste.iter();
        let vues = reglages::avec(|r| disques.map(|d| vue_disque(d, r)).collect());
        poser(&self.modele_disques, vues);
    }

    /// La racine du disque de rang `i` : `E:\`.
    pub fn chemin_du_disque(&self, i: usize) -> Option<String> {
        self.disques
            .liste
            .get(i)
            .map(|d| format!(r"{}:\", d.lettre))
    }

    /// Ce que la barre d'état dit de l'espace du disque `lettre` (« 313 Go libres », « Lecture
    /// seule »), s'il a répondu à la dernière lecture.
    pub fn libre(&self, lettre: char) -> Option<String> {
        self.disques
            .liste
            .iter()
            .find(|d| d.lettre == lettre)
            .filter(|d| d.joignable)
            .and_then(|d| espace_lisible(d.genre, d.total, d.libre))
    }
}

/// Lance l'ouvrier de l'espace : un fil qui vit tant que l'envoi rendu vit, et rapporte
/// l'espace de chaque lettre reçue, une à la fois (`lire` : [`espace`], qui peut bloquer sur
/// un partage qui ne répond pas ; les demandes suivantes attendent alors dans [`SuiviEspace`],
/// la dernière de chaque côté seulement, et la barre garde ce qu'elle montrait). Chaque lettre
/// reçoit une réponse, même si la lecture panique (en débogage : la version publiée s'arrête
/// net), pour que la suivante parte.
fn ouvrier_espace(
    retour: Retour<Rapport>,
    lire: fn(char) -> Option<(u64, u64)>,
) -> std::io::Result<mpsc::Sender<char>> {
    let (envoi, reception) = mpsc::channel::<char>();
    lancer("recif-espace", move || {
        for lettre in reception {
            let lu = catch_unwind(AssertUnwindSafe(|| lire(lettre))).unwrap_or_default();
            retour(Rapport::Espace(lettre, lu));
        }
    })?;
    Ok(envoi)
}

/// Les disques de la dernière lecture et leurs relectures.
#[derive(Debug, Default)]
struct Disques {
    /// Par lettre.
    liste: Vec<Disque>,
    lectures: File<()>,
    /// Les disques dont l'espace a répondu alors que la liste les disait injoignables (ou ne
    /// les avait pas) : chacun ne fait relire la liste qu'une fois, jusqu'à ce qu'une liste
    /// le dise joignable. Sinon un partage lent dont seul l'espace répond ferait relire tous
    /// les disques à chaque salve, et chaque lecture y laisserait un fil bloqué.
    relances: Vec<char>,
    /// La lettre dont la relance attend sa lecture : si elle ne part pas, la lettre quitte
    /// `relances` (elle n'a pas eu sa lecture).
    relance_en_vol: Option<char>,
}

/// Un disque dont on peut lire les dossiers : joignable, et avec un support (un lecteur
/// optique vide répond, mais sans rien : 0 octet).
fn utilisable(d: &Disque) -> bool {
    d.joignable && d.total > 0
}

/// Ce que l'espace relu d'un disque demande.
#[derive(Debug, PartialEq, Eq)]
enum SuiteEspace {
    /// Il a changé dans la liste : la montrer.
    Montrer,
    /// Relire toute la liste, tout de suite (son nom n'est pas encore lu).
    Relire,
    Rien,
}

impl Disques {
    /// Une lecture de la liste est voulue ; vrai s'il faut la lancer tout de suite (sinon
    /// elle suivra celle en cours).
    fn demander(&mut self) -> bool {
        self.lectures.demander(()).is_some()
    }

    /// Les lettres de `liste` que la dernière liste n'avait pas, ou dont le disque redevient
    /// utilisable : un support remis dans un lecteur optique (sa lettre n'a pas quitté la
    /// liste), un partage qui répond de nouveau.
    fn apparus(&self, liste: &[Disque]) -> Vec<char> {
        liste
            .iter()
            .filter(|d| match self.liste.iter().find(|a| a.lettre == d.lettre) {
                None => true,
                Some(avant) => !utilisable(avant) && utilisable(d),
            })
            .map(|d| d.lettre)
            .collect()
    }

    /// La liste lue ; vrai s'il faut en lancer une autre, demandée pendant celle-ci.
    fn recue(&mut self, liste: Vec<Disque>) -> bool {
        self.relance_en_vol = None;
        self.relances
            .retain(|&l| !liste.iter().any(|d| d.lettre == l && d.joignable));
        self.liste = liste;
        self.lectures.finie().is_some()
    }

    /// La lecture de la liste n'a pas pu partir ; la relance qui l'attendait n'a pas eu lieu.
    fn abandonner(&mut self) {
        if let Some(lettre) = self.relance_en_vol.take() {
            self.relances.retain(|&l| l != lettre);
        }
        self.lectures.abandonner();
    }

    /// L'espace relu du disque `lettre`. Un disque injoignable qui répond, ou absent de la
    /// liste (arrivé depuis), la fait relire, une fois par disque et jamais pendant une
    /// lecture (au plus une en vol).
    fn espace(&mut self, lettre: char, total: u64, libre: u64) -> SuiteEspace {
        match self.liste.iter_mut().find(|d| d.lettre == lettre) {
            Some(d) if d.joignable => {
                (d.total, d.libre) = (total, libre);
                SuiteEspace::Montrer
            }
            // La lecture en cours le montrera ; sinon, son prochain espace la relancera.
            _ if self.lectures.occupee() => SuiteEspace::Rien,
            _ if self.relances.contains(&lettre) => SuiteEspace::Rien,
            _ => {
                self.relances.push(lettre);
                self.relance_en_vol = Some(lettre);
                self.lectures.demander(());
                SuiteEspace::Relire
            }
        }
    }
}

/// Des lectures sur un ouvrier : une seule à la fois, et au plus une en attente, la plus
/// récente des demandes faites pendant la lecture en cours.
#[derive(Debug)]
struct File<T> {
    en_cours: bool,
    suivante: Option<T>,
}

impl<T> Default for File<T> {
    fn default() -> Self {
        Self {
            en_cours: false,
            suivante: None,
        }
    }
}

impl<T> File<T> {
    /// Une demande de lecture ; rendue s'il faut la lancer tout de suite.
    fn demander(&mut self, demande: T) -> Option<T> {
        if self.en_cours {
            self.suivante = Some(demande);
            return None;
        }
        self.en_cours = true;
        Some(demande)
    }

    /// La lecture en cours est finie ; rend la suivante à lancer, s'il y en a une.
    fn finie(&mut self) -> Option<T> {
        let suivante = self.suivante.take();
        self.en_cours = suivante.is_some();
        suivante
    }

    /// Vrai pendant une lecture.
    fn occupee(&self) -> bool {
        self.en_cours
    }

    /// La lecture n'a pas pu partir : la demande suivante la relancera.
    fn abandonner(&mut self) {
        *self = Self::default();
    }
}

/// Ce que Slint montre d'un disque : son rôle (sinon son volume, sinon son genre), son espace
/// libre, sa jauge.
fn vue_disque(d: &Disque, reglages: &Reglages) -> DisqueVue {
    let role = reglages.role_du_disque(d.lettre);
    let nom = nom_du_disque(role, &d.nom, d.genre);
    let espace = d.joignable.then_some((d.total, d.libre));
    DisqueVue {
        lettre: format!("{}:", d.lettre).into(),
        libre: espace
            .and_then(|(total, libre)| espace_lisible(d.genre, total, libre))
            .unwrap_or_default()
            .into(),
        infobulle: infobulle_disque(d.lettre, &nom, d.genre, espace).into(),
        rempli: if d.joignable {
            remplissage(d.total, d.libre)
        } else {
            0.0
        },
        famille: famille_ui(famille_du_disque(
            role.unwrap_or_default(),
            reglages.couleur_du_disque(d.lettre),
        )),
        danger: d.joignable && jauge_en_danger(d.genre, d.total, d.libre),
        joignable: d.joignable,
        nom: nom.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;
    use std::thread;

    use recif_sys::disques::GenreDisque;
    use recif_ui::Famille;

    const GO: u64 = 1 << 30;
    const MO: u64 = 1 << 20;

    fn disque(
        lettre: char,
        volume: &str,
        genre: GenreDisque,
        (total, libre): (u64, u64),
        joignable: bool,
    ) -> Disque {
        Disque {
            lettre,
            nom: volume.into(),
            total,
            libre,
            genre,
            joignable,
        }
    }

    fn fixe(lettre: char, volume: &str, espace: (u64, u64)) -> Disque {
        disque(lettre, volume, GenreDisque::Fixe, espace, true)
    }

    #[test]
    fn disque_nomme_par_son_role_et_colore_par_sa_famille() {
        let v = vue_disque(
            &fixe('E', "Volume 1", (932 * GO, 313 * GO)),
            &Reglages {
                roles_disques: [('E', "Données".to_owned())].into(),
                ..Reglages::default()
            },
        );
        assert_eq!(v.lettre, "E:");
        assert_eq!(v.nom, "Données");
        assert_eq!(v.libre, "313 Go libres");
        assert_eq!(v.infobulle, "E: Données : 313 Go libres sur 932 Go");
        assert_eq!(v.famille, Famille::Document);
        assert!(v.joignable && !v.danger);
        assert!((v.rempli - 0.664).abs() < 0.001, "{}", v.rempli);
    }

    #[test]
    fn disque_sans_role_garde_son_volume_sinon_son_genre() {
        let reglages = Reglages::default();
        let v = vue_disque(&fixe('J', "Rapide [J]", (10 * GO, 5 * GO)), &reglages);
        assert_eq!(v.nom, "Rapide [J]");
        assert_eq!(v.famille, Famille::Autre);
        let v = vue_disque(&fixe('J', "", (10 * GO, 5 * GO)), &reglages);
        assert_eq!(v.nom, "Disque local");
        let reseau = disque('K', "", GenreDisque::Reseau, (10 * GO, 5 * GO), true);
        assert_eq!(vue_disque(&reseau, &reglages).nom, "Lecteur réseau");
        let cle = disque('L', "", GenreDisque::Amovible, (GO, GO), true);
        assert_eq!(vue_disque(&cle, &reglages).nom, "Disque amovible");
    }

    #[test]
    fn jauge_rouge_a_90_pour_cent() {
        let reglages = Reglages::default();
        assert!(vue_disque(&fixe('C', "", (100 * GO, 10 * GO)), &reglages).danger);
        assert!(!vue_disque(&fixe('C', "", (100 * GO, 11 * GO)), &reglages).danger);
    }

    #[test]
    fn volume_optique_plein_en_lecture_seule_jamais_en_danger() {
        let iso = disque(
            'I',
            "RECIF_ESSAI",
            GenreDisque::Optique,
            (700 * MO, 0),
            true,
        );
        let v = vue_disque(&iso, &Reglages::default());
        assert_eq!(v.nom, "RECIF_ESSAI");
        assert_eq!(v.libre, "Lecture seule");
        assert_eq!(v.infobulle, "I: RECIF_ESSAI : lecture seule, 700 Mo");
        assert!(!v.danger, "jauge à la couleur de sa famille");
        assert_eq!(v.famille, Famille::Autre);
        assert_eq!(v.rempli, 1.0);
        let vide = disque('I', "", GenreDisque::Optique, (0, 0), true);
        let v = vue_disque(&vide, &Reglages::default());
        assert_eq!(v.nom, "Lecteur de DVD");
        assert_eq!(v.libre, "");
    }

    #[test]
    fn disque_injoignable_jauge_eteinte() {
        let z = disque('Z', "", GenreDisque::Reseau, (0, 0), false);
        let v = vue_disque(&z, &Reglages::default());
        assert!(!v.joignable);
        assert_eq!(v.libre, "");
        assert_eq!(v.rempli, 0.0);
        assert!(!v.danger);
        assert_eq!(v.infobulle, "Z: Lecteur réseau : injoignable");
    }

    #[test]
    fn lecteur_sans_support_ni_libre_ni_jauge() {
        let v = vue_disque(&fixe('F', "", (0, 0)), &Reglages::default());
        assert!(v.joignable);
        assert_eq!(v.libre, "");
        assert_eq!(v.rempli, 0.0);
        assert_eq!(v.infobulle, "F: Disque local");
    }

    #[test]
    fn demandes_pendant_une_lecture_fondues_en_une_seule() {
        let mut l = File::default();
        assert!(!l.occupee());
        assert_eq!(l.demander(()), Some(()), "rien en cours : on lit");
        assert!(l.occupee());
        assert_eq!(l.demander(()), None);
        assert_eq!(l.demander(()), None);
        assert_eq!(
            l.finie(),
            Some(()),
            "deux demandes pendant la lecture : une de plus"
        );
        assert_eq!(l.demander(()), None, "la relecture est en cours");
        assert_eq!(l.finie(), Some(()));
        assert_eq!(l.finie(), None, "plus rien à relire");
        assert!(!l.occupee());
        assert_eq!(l.demander(()), Some(()));
    }

    #[test]
    fn lecture_qui_n_a_pas_pu_partir_n_attend_rien() {
        let mut l = File::default();
        assert_eq!(l.demander('E'), Some('E'));
        assert_eq!(l.demander('C'), None);
        l.abandonner();
        assert_eq!(l.demander('D'), Some('D'), "la demande suivante relance");
    }

    #[test]
    fn la_plus_recente_des_demandes_en_attente_l_emporte() {
        let mut l = File::default();
        assert_eq!(l.demander('E'), Some('E'));
        assert_eq!(l.demander('C'), None);
        assert_eq!(l.demander('D'), None);
        assert_eq!(l.finie(), Some('D'));
        assert_eq!(l.finie(), None);
    }

    fn reseau(lettre: char, joignable: bool) -> Disque {
        disque(lettre, "", GenreDisque::Reseau, (0, 0), joignable)
    }

    #[test]
    fn partage_lent_dont_seul_l_espace_repond_ne_relit_la_liste_qu_une_fois() {
        let mut d = Disques::default();
        assert!(d.demander());
        assert!(!d.recue(vec![fixe('C', "", (9 * GO, 3 * GO)), reseau('Z', false)]));

        // L'espace de Z: répond alors que la liste le dit injoignable : une relecture.
        assert_eq!(d.espace('Z', 5 * GO, GO), SuiteEspace::Relire);
        // Pendant elle, et après elle si la liste le dit encore injoignable : plus aucune.
        assert_eq!(d.espace('Z', 5 * GO, GO), SuiteEspace::Rien);
        assert!(!d.recue(vec![fixe('C', "", (9 * GO, 3 * GO)), reseau('Z', false)]));
        for _ in 0..5 {
            assert_eq!(d.espace('Z', 5 * GO, GO), SuiteEspace::Rien);
        }
        // Les disques joignables se montrent toujours.
        assert_eq!(d.espace('C', 9 * GO, 2 * GO), SuiteEspace::Montrer);
        assert_eq!(d.liste[0].libre, 2 * GO);

        // Une liste qui le dit joignable l'oublie : s'il se perd de nouveau, une relecture.
        assert!(d.demander());
        assert!(!d.recue(vec![reseau('Z', true)]));
        assert_eq!(d.espace('Z', 5 * GO, GO), SuiteEspace::Montrer);
        assert!(d.demander());
        assert!(!d.recue(vec![reseau('Z', false)]));
        assert_eq!(d.espace('Z', 5 * GO, GO), SuiteEspace::Relire);
    }

    #[test]
    fn disque_absent_de_la_liste_qui_repond_la_fait_relire_une_fois() {
        let mut d = Disques::default();
        assert!(d.demander());
        assert!(!d.recue(Vec::new()));
        assert_eq!(d.espace('F', GO, GO), SuiteEspace::Relire);
        assert!(!d.recue(Vec::new()), "toujours absent : rien de plus");
        assert_eq!(d.espace('F', GO, GO), SuiteEspace::Rien);
    }

    #[test]
    fn lettres_apparues_depuis_la_liste_precedente() {
        let mut d = Disques::default();
        let c = fixe('C', "", (9 * GO, 3 * GO));
        assert_eq!(d.apparus(&[c.clone(), reseau('Z', false)]), ['C', 'Z']);
        d.demander();
        d.recue(vec![c.clone(), reseau('Z', false)]);
        // Un disque déjà listé qui reste ce qu'il était n'apparaît pas.
        assert!(d.apparus(&[c.clone(), reseau('Z', false)]).is_empty());
        d.demander();
        d.recue(vec![c.clone()]);
        assert_eq!(
            d.apparus(&[c, reseau('I', true), reseau('Z', true)]),
            ['I', 'Z']
        );
    }

    #[test]
    fn un_disque_qui_redevient_utilisable_reapparait() {
        let mut d = Disques::default();
        let c = fixe('C', "", (9 * GO, 3 * GO));
        let optique = |total| disque('D', "", GenreDisque::Optique, (total, 0), true);
        let partage = |joignable| {
            let espace = if joignable { (5 * GO, GO) } else { (0, 0) };
            disque('Z', "", GenreDisque::Reseau, espace, joignable)
        };
        d.demander();
        d.recue(vec![c.clone(), optique(0), partage(false)]);
        // Le support remis dans le lecteur (sa lettre n'a jamais quitté la liste), le partage
        // qui répond de nouveau : tous deux reviennent.
        assert_eq!(
            d.apparus(&[c.clone(), optique(650 * MO), partage(true)]),
            ['D', 'Z']
        );
        d.demander();
        d.recue(vec![c.clone(), optique(650 * MO), partage(true)]);
        // Déjà utilisables : rien.
        assert!(
            d.apparus(&[c.clone(), optique(650 * MO), partage(true)])
                .is_empty()
        );
        // Le support retiré, le partage perdu : ils partent sans apparaître.
        assert!(d.apparus(&[c, optique(0), partage(false)]).is_empty());
    }

    #[test]
    fn relance_dont_la_lecture_ne_part_pas_reste_possible() {
        let mut d = Disques::default();
        assert!(d.demander());
        assert!(!d.recue(vec![reseau('Z', false)]));
        assert_eq!(d.espace('Z', 5 * GO, GO), SuiteEspace::Relire);
        // La lecture n'a pas pu partir : la lettre pourra la redemander.
        d.abandonner();
        assert_eq!(d.espace('Z', 5 * GO, GO), SuiteEspace::Relire);
        // Partie cette fois, et toujours injoignable : plus de relance.
        assert!(!d.recue(vec![reseau('Z', false)]));
        assert_eq!(d.espace('Z', 5 * GO, GO), SuiteEspace::Rien);
    }

    #[test]
    fn au_plus_une_lecture_de_la_liste_en_vol() {
        let mut d = Disques::default();
        assert!(d.demander());
        // F5 pendant la lecture : une seule de plus, à sa fin.
        assert!(!d.demander());
        assert!(!d.demander());
        // L'espace d'un disque inconnu ne la double pas.
        assert_eq!(d.espace('Z', GO, GO), SuiteEspace::Rien);
        assert!(d.recue(Vec::new()), "la demande faite pendant elle part");
        assert!(!d.recue(Vec::new()));
        // Une lecture qui n'a pas pu partir n'empêche pas la suivante.
        assert!(d.demander());
        d.abandonner();
        assert!(d.demander());
    }

    /// Un ouvrier d'espace dont la lecture rend la lettre et le fil qui l'a faite.
    fn ouvrier_essai(
        lire: fn(char) -> Option<(u64, u64)>,
    ) -> (
        mpsc::Sender<char>,
        mpsc::Receiver<(Rapport, thread::ThreadId)>,
    ) {
        let (envoi, reception) = mpsc::channel();
        let envoi = std::sync::Mutex::new(envoi);
        let retour: Retour<Rapport> = Arc::new(move |rapport| {
            let _ = envoi
                .lock()
                .unwrap()
                .send((rapport, thread::current().id()));
        });
        (ouvrier_espace(retour, lire).unwrap(), reception)
    }

    fn rapport(
        reception: &mpsc::Receiver<(Rapport, thread::ThreadId)>,
    ) -> (char, Option<(u64, u64)>, thread::ThreadId) {
        match reception.recv_timeout(Duration::from_secs(5)).unwrap() {
            (Rapport::Espace(lettre, espace), fil) => (lettre, espace, fil),
            (autre, _) => panic!("rapport inattendu : {autre:?}"),
        }
    }

    #[test]
    fn un_seul_fil_persistant_lit_l_espace_de_chaque_salve() {
        let (envoi, reception) = ouvrier_essai(|l| Some((u64::from(l), 1)));
        let mut fils = Vec::new();
        for lettre in ['C', 'D', 'C'] {
            envoi.send(lettre).unwrap();
            let (lue, espace, fil) = rapport(&reception);
            assert_eq!((lue, espace), (lettre, Some((u64::from(lettre), 1))));
            fils.push(fil);
        }
        assert!(fils.iter().all(|f| *f == fils[0]), "toujours le même fil");
        assert_ne!(fils[0], thread::current().id());
    }

    #[test]
    fn une_lecture_qui_panique_rapporte_sans_espace_et_l_ouvrier_reste() {
        let (envoi, reception) = ouvrier_essai(|l| {
            assert!(l != 'X', "panique voulue");
            Some((1, 1))
        });
        envoi.send('X').unwrap();
        assert_eq!(rapport(&reception).1, None, "la file se libère");
        envoi.send('C').unwrap();
        assert_eq!(rapport(&reception).1, Some((1, 1)));
    }
}
