//! Win+E, de la touche à la fenêtre : le clavier est inventé (`win_e::faux`), les fenêtres sont celles de la vie.

use recif_core::historique::Lieu;
use recif_core::session::{FenetreRetenue, RangeeRetenue};
use recif_lien::choix::DossierDAilleurs::{self, Fenetre as EnFenetre, Onglet as EnOnglet};

use super::session::Banc;
use super::*;
use crate::vie::fenetres::TOUR_DE_PLUS;
use crate::win_e::Demande;
use crate::win_e::TROP_TARD;
use crate::win_e::faux::Fait::{AWindows, Explorateur, Pose, Releve, Retrait};
use crate::win_e::faux::{self, Monde};

/// L'instance, l'interrupteur allumé, l'écoute posée.
struct Essai {
    banc: Banc,
    monde: Monde,
    ecoute: faux::Banc,
}

impl Essai {
    fn sur(banc: Banc) -> Self {
        let (monde, mut ecoute) = Monde::nouveau(true);
        ecoute.tourner();
        assert_eq!(monde.faits(), [Pose]);
        Self {
            banc,
            monde,
            ecoute,
        }
    }

    fn neuf() -> Self {
        Self::sur(Banc::vide())
    }

    fn traiter(&mut self, demandes: Vec<Demande>, conduite: DossierDAilleurs) {
        for demande in demandes {
            self.banc
                .vie(move |vie| vie.recevoir_win_e(demande, conduite));
        }
        self.ecoute.tourner();
    }

    /// Win+E, que l'interface traite aussitôt.
    fn win_e(&mut self) {
        self.monde.presser();
        let recues = self.monde.recues();
        self.traiter(recues, EnFenetre);
    }

    /// Windows crée les fenêtres montrées, qui se peignent.
    fn paraitre(&mut self) {
        self.banc.vie(|vie| {
            vie.fenetres.iter_mut().for_each(|f| f.sans_barre = true);
            vie.relancer_les_demandes();
        });
        self.ecoute.tourner();
    }

    /// Une seconde a passé : ce que l'Explorateur a ouvert.
    fn explorateurs(&self) -> usize {
        self.monde.filet();
        let faits = self.monde.faits();
        faits.iter().filter(|fait| **fait == Explorateur).count()
    }

    fn lieux(&self) -> Vec<Vec<Lieu>> {
        let montrees = self.banc.montrees().into_iter();
        let onglets = |n| liaison::emplacements(n).unwrap().remove(0).onglets;
        montrees.map(onglets).collect()
    }

    fn lieu(&self, nom: &str) -> Lieu {
        Lieu::sur(self.banc.chemin(nom))
    }
}

/// Une session à un onglet sur `dossier`.
fn session(dossier: PathBuf) -> FenetreRetenue {
    FenetreRetenue {
        rangees: vec![RangeeRetenue {
            onglets: vec![dossier.as_path().into()],
            actif: 0,
        }],
        ..FenetreRetenue::default()
    }
}

#[test]
fn win_e_ouvre_le_dossier_de_demarrage_et_pas_l_explorateur() {
    let mut e = Essai::neuf();
    e.win_e();
    assert_eq!(e.lieux(), [[e.lieu("f")]]);
    e.paraitre();
    assert_eq!(e.explorateurs(), 0);
    // La fenêtre fermée reste prête : la même revient.
    let numero = e.banc.montrees()[0];
    e.banc.vie(move |vie| vie.fermer(numero));
    e.win_e();
    e.paraitre();
    assert_eq!(e.banc.montrees(), [numero]);
    assert_eq!(e.explorateurs(), 0);
}

#[test]
fn win_e_ne_rend_pas_la_session_en_attente() {
    let banc =
        Banc::nouveau(|dossier| vec![session(dossier.join("a")), session(dossier.join("b"))]);
    let mut e = Essai::sur(banc);
    e.win_e();
    e.paraitre();
    assert_eq!(e.lieux(), [[e.lieu("f")]]);
    let attente = e.banc.vie(|vie| vie.session_en_attente.fenetres.len());
    assert_eq!(attente, 2);
}

/// Créée mais pas encore peinte, elle ne se dit pas montrée : rien ne se verrait si l'interface se figeait là.
#[test]
fn la_fenetre_se_dit_montree_a_son_image() {
    let mut e = Essai::neuf();
    e.win_e();
    let numero = e.banc.montrees()[0];
    // La vraie barre de titre dirait sa création, puis son image.
    e.banc.vie(move |vie| vie.win_e_prete(numero));
    e.ecoute.tourner();
    assert_eq!(
        e.explorateurs(),
        1,
        "peinte sans être créée : rien ne se voit"
    );
}

/// Windows ne l'a pas encore créée quand on la demande devant : la demande l'attend, jusqu'à son image.
#[test]
fn une_fenetre_neuve_se_demande_devant_une_fois_creee() {
    let mut e = Essai::neuf();
    e.win_e();
    let devant = |vie: &mut Vie| vie.fenetres[0].a_mettre_devant.get();
    assert!(e.banc.vie(devant));
    let numero = e.banc.montrees()[0];
    e.banc.vie(move |vie| vie.peinte(numero));
    assert!(!e.banc.vie(devant));
}

#[test]
fn vingt_win_e_de_suite_n_ouvrent_aucun_explorateur() {
    // Pressés pendant que la première fenêtre s'ouvre : elle leur suffit.
    let mut e = Essai::neuf();
    for _ in 0..20 {
        e.win_e();
    }
    assert_eq!(e.banc.montrees().len(), 1);
    e.paraitre();
    assert_eq!(e.explorateurs(), 0);
    // L'un après l'autre : chacun la sienne.
    for rang in 2..=20 {
        e.win_e();
        e.paraitre();
        assert_eq!(e.banc.montrees().len(), rang);
    }
    assert_eq!(e.explorateurs(), 0);
}

#[test]
fn win_e_attend_la_naissance_d_une_autre_fenetre() {
    let mut e = Essai::neuf();
    e.banc.ouvrir(Some("a"));
    e.win_e();
    e.win_e();
    assert_eq!(e.lieux(), [[e.lieu("a")]], "pas encore son tour");
    e.paraitre();
    assert_eq!(e.lieux(), [[e.lieu("a")], [e.lieu("f")]]);
    e.paraitre();
    assert_eq!(e.explorateurs(), 0);
}

/// Récif figé : l'Explorateur s'ouvre, et rien ne s'ouvre ensuite.
#[test]
fn l_interface_muette_laisse_une_seule_fenetre_a_l_explorateur() {
    let mut e = Essai::neuf();
    e.monde.presser();
    assert_eq!(e.explorateurs(), 1);
    let recues = e.monde.recues_en_retard();
    e.traiter(recues, EnFenetre);
    e.paraitre();
    assert!(e.banc.montrees().is_empty());
    // Elle répond de nouveau.
    e.win_e();
    e.paraitre();
    assert_eq!((e.banc.montrees().len(), e.explorateurs()), (1, 0));
}

/// Prise à temps, créée après la limite : l'Explorateur s'ouvre, elle s'efface.
#[test]
fn une_fenetre_nee_trop_tard_se_ferme() {
    let mut e = Essai::neuf();
    e.win_e();
    e.banc.vie(|vie| vie.vieillir_win_e(TROP_TARD));
    e.paraitre();
    assert!(e.banc.montrees().is_empty());
    assert_eq!(e.explorateurs(), 1);
    // Rien à rouvrir : personne ne l'a voulue ainsi.
    let attente = e.banc.vie(|vie| vie.session_en_attente.fenetres.len());
    assert_eq!(attente, 0);
    e.win_e();
    e.paraitre();
    assert_eq!((e.banc.montrees().len(), e.explorateurs()), (1, 0));
}

/// Un second Win+E, encore à temps, la partageait : elle reste.
#[test]
fn une_fenetre_tardive_reste_pour_une_demande_a_temps() {
    let mut e = Essai::neuf();
    e.win_e();
    e.banc.vie(|vie| vie.vieillir_win_e(TROP_TARD));
    e.win_e();
    e.paraitre();
    assert_eq!(e.banc.montrees().len(), 1);
}

/// Éteint entre-temps, plus rien n'ouvrira l'Explorateur : tardive, elle reste.
#[test]
fn une_fenetre_tardive_reste_si_l_ecoute_est_partie() {
    let mut e = Essai::neuf();
    e.win_e();
    e.monde.interrupteur(Some(false));
    e.ecoute.suivre();
    e.banc.vie(|vie| vie.vieillir_win_e(TROP_TARD));
    e.paraitre();
    assert_eq!((e.banc.montrees().len(), e.explorateurs()), (1, 0));
}

/// Son tour vient trop tard.
#[test]
fn une_demande_vieillie_dans_la_file_ne_s_ouvre_pas() {
    let mut e = Essai::neuf();
    e.banc.ouvrir(Some("a"));
    e.monde.presser();
    let recues = e.monde.recues_en_retard();
    e.traiter(recues, EnFenetre);
    e.paraitre();
    assert_eq!(e.lieux(), [[e.lieu("a")]]);
    assert_eq!(e.explorateurs(), 1);
}

/// Windows ne crée jamais la fenêtre : l'Explorateur la remplace, et le Win+E suivant ne l'attend pas.
#[test]
fn une_fenetre_jamais_creee_laisse_l_explorateur() {
    let mut e = Essai::neuf();
    e.win_e();
    e.banc.passer(Duration::from_millis(900));
    e.ecoute.tourner();
    assert_eq!(e.explorateurs(), 1);
    e.banc.passer(Duration::from_secs(3));
    e.banc.passer(TOUR_DE_PLUS);
    assert!(e.banc.montrees().is_empty(), "lâchée");
    e.win_e();
    e.paraitre();
    assert_eq!((e.banc.montrees().len(), e.explorateurs()), (1, 0));
}

/// En onglet, dans la dernière fenêtre utilisée : elle se voit déjà.
#[test]
fn en_onglet_win_e_va_dans_la_derniere_fenetre() {
    let mut e = Essai::neuf();
    for tour in 1..=2 {
        e.monde.presser();
        let recues = e.monde.recues();
        e.traiter(recues, EnOnglet);
        if tour == 1 {
            e.paraitre();
        }
    }
    assert_eq!(e.lieux(), [[e.lieu("f"), e.lieu("f")]]);
    assert_eq!(e.explorateurs(), 0);
}

/// Une seule fenêtre par Win+E, celle de Récif ou celle de Windows, dans chaque cas.
#[test]
fn sans_ecoute_la_touche_est_a_windows() {
    let mut e = Essai::neuf();
    e.win_e();
    e.paraitre();
    assert_eq!(e.monde.faits(), []);
    assert_eq!(e.banc.montrees().len(), 1);
    // Retirée par Windows sans le dire.
    e.monde.perdre_le_crochet();
    e.win_e();
    assert_eq!(e.monde.faits(), [AWindows]);
    assert_eq!((e.banc.montrees().len(), e.explorateurs()), (1, 0));
    // Une fenêtre de Récif revient : l'écoute se repose.
    e.ecoute.suivre();
    assert_eq!(e.monde.faits(), [Releve]);
    // Récif arrêté : plus d'écoute.
    e.ecoute.finir();
    e.win_e();
    assert_eq!(e.monde.faits(), [Retrait, AWindows]);
    // Récif figé : `l_interface_muette_laisse_une_seule_fenetre_a_l_explorateur`.
}

/// Éteint pendant qu'un Win+E attend son tour : l'Explorateur, et Récif n'ouvre rien ensuite.
#[test]
fn eteint_pendant_l_attente_recif_n_ouvre_rien() {
    let mut e = Essai::neuf();
    e.banc.ouvrir(Some("a"));
    e.win_e();
    e.monde.interrupteur(Some(false));
    e.ecoute.suivre();
    assert_eq!(e.monde.faits(), [Retrait, Explorateur]);
    e.paraitre();
    assert_eq!(e.lieux(), [[e.lieu("a")]]);
}
