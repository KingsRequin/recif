//! La session : ce qui se rouvre, ce qui attend, ce qui s'écrit, sur de vraies fenêtres de Slint que
//! rien ne montre. Windows n'en crée aucune : chacune reste « en naissance », et celles qui suivent
//! attendent dans la file jusqu'à [`Banc::naitre`].

use std::cell::Cell;
use std::path::Path;

use recif_core::disposition::{Arrangement, Cote};
use recif_core::historique::Lieu;
use recif_core::pages::{Couleur, Element, Pages, Picto};
use recif_core::place::{Ecran, PlaceRetenue, place_par_defaut};
use recif_core::reglages::Reglages;
use recif_core::session::{FenetreRetenue, OngletRetenu, RangeeRetenue};
use recif_core::stockage::lire_json;
use recif_ui::{CoteUi, FenetrePrincipale, Panneaux};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Key, Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, PlatformError, SharedString};
use tempfile::TempDir;

use super::*;
use crate::actions::chantier::Suite;
use crate::apercu::horloge;
use crate::exterieur::Fictif;
use crate::fenetre;
use crate::navigation::decrit::{FenetreDecrite, OngletDecrit, RangeeDecrite};
use crate::onglets_fermes::{self, Ferme};
use crate::pages;
use crate::panneau::DECRITS;
use crate::vie::fenetres::TOUR_DE_PLUS;
use crate::vie::placement::{ecran_voulu, place_dans_la_session, sert_sur};

/// La plateforme de Slint de ce fil : des fenêtres en mémoire, une horloge à soi. Sans mandataire, il
/// n'y en a qu'un par processus : la boucle ne s'arrête pas, et ce qu'un ouvrier rapporte se perd.
struct HorsEcran(Rc<Cell<Duration>>);

thread_local! {
    /// La dernière fenêtre née, pour mesurer son dessin.
    pub(super) static DERNIERE: Cell<Option<Rc<MinimalSoftwareWindow>>> = const { Cell::new(None) };
}

impl Platform for HorsEcran {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let fenetre = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        DERNIERE.set(Some(Rc::clone(&fenetre)));
        Ok(fenetre)
    }

    fn duration_since_start(&self) -> Duration {
        self.0.get()
    }
}

/// Une instance dont l'état est dans un dossier temporaire, avec les dossiers `a` à `f`.
pub(super) struct Banc {
    dossier: TempDir,
    horloge: Rc<Cell<Duration>>,
}

impl Banc {
    /// `fenetres` : celles de la session lue.
    pub(super) fn nouveau(fenetres: impl FnOnce(&Path) -> Vec<FenetreRetenue>) -> Self {
        Self::pour(true, fenetres)
    }

    pub(super) fn vide() -> Self {
        Self::nouveau(|_| Vec::new())
    }

    fn pour(instance: bool, fenetres: impl FnOnce(&Path) -> Vec<FenetreRetenue>) -> Self {
        Self::lisant(instance, false, fenetres)
    }

    /// `reouverture` : le repère de l'état lu.
    fn lisant(
        instance: bool,
        reouverture: bool,
        fenetres: impl FnOnce(&Path) -> Vec<FenetreRetenue>,
    ) -> Self {
        // Tel que Windows le dit : une opération réelle rend de tels chemins.
        let temporaire = recif_sys::liste::vraie_casse(&std::env::temp_dir()).unwrap();
        let dossier = tempfile::tempdir_in(temporaire).unwrap();
        for nom in ["a", "b", "c", "d", "e", "f"] {
            std::fs::create_dir(dossier.path().join(nom)).unwrap();
        }
        let horloge = Rc::<Cell<Duration>>::default();
        slint::platform::set_platform(Box::new(HorsEcran(Rc::clone(&horloge)))).unwrap();
        let etat = Etat {
            session: Some(Session {
                fenetres: fenetres(dossier.path()),
            })
            .filter(|session| !session.est_vide()),
            reouverture,
            ..Etat::default()
        };
        let fichier = dossier.path().join("etat.json");
        let ecrivain = Ecrivain::demarrer("l'état", fichier, etat.clone(), || {});
        reglages::poser(Reglages {
            dossier_demarrage: dossier.path().join("f").to_str().unwrap().to_owned(),
            ..Reglages::default()
        });
        commencer(Vie::nouvelle(etat, ecrivain, instance));
        Self { dossier, horloge }
    }

    pub(super) fn chemin(&self, nom: &str) -> PathBuf {
        self.dossier.path().join(nom)
    }

    /// Fait `action` sur la vie, puis les minuteries dues.
    pub(super) fn vie<T: 'static>(&self, action: impl FnOnce(&mut Vie) -> T) -> T {
        let rendu = VIE.with_borrow_mut(|vie| action(vie.as_mut().unwrap()));
        slint::platform::update_timers_and_animations();
        rendu
    }

    pub(super) fn ouvrir(&self, chemin: Option<&str>) {
        let chemin = chemin.map(|nom| self.chemin(nom));
        self.vie(|vie| vie.ouvrir(chemin, Instant::now()));
    }

    /// Celles de la file s'ouvrent, comme après la naissance de chacune.
    pub(super) fn naitre(&self) {
        while self.vie(Vie::relancer_la_premiere) {}
    }

    pub(super) fn montrees(&self) -> Vec<u64> {
        self.vie(|vie| {
            let visibles = vie.fenetres.iter().filter(|f| f.visible);
            visibles.map(|f| f.numero).collect()
        })
    }

    /// La première fenêtre montrée.
    pub(super) fn fenetre(&self) -> FenetrePrincipale {
        self.vie(|vie| {
            let mut visibles = vie.fenetres.iter().filter(|f| f.visible);
            visibles.next().unwrap().ui.clone_strong()
        })
    }

    /// La dernière ouverte de celles qui se montrent.
    pub(super) fn derniere_fenetre(&self) -> FenetrePrincipale {
        self.vie(|vie| {
            let visibles = vie.fenetres.iter().filter(|f| f.visible);
            visibles.max_by_key(|f| f.numero).unwrap().ui.clone_strong()
        })
    }

    /// Un geste dans la première fenêtre montrée, par un rappel de Slint.
    fn geste(&self, geste: impl FnOnce(Panneaux)) {
        geste(self.fenetre().global::<Panneaux>());
        slint::platform::update_timers_and_animations();
    }

    fn nouvel_onglet(&self) {
        self.geste(|panneaux| panneaux.invoke_nouvel_onglet(CoteUi::Premier));
    }

    /// Récif a renommé ou déplacé des éléments, dans l'ordre : ce que le chantier en dit.
    pub(super) fn deplacer(&self, deplacements: &[(&str, &str)]) {
        let suite = |(ancien, nouveau): &(&str, &str)| Suite::Deplace {
            ancien: self.chemin(ancien),
            nouveau: self.chemin(nouveau),
        };
        liaison::actions::appliquer(deplacements.iter().map(suite).collect());
        slint::platform::update_timers_and_animations();
    }

    pub(super) fn fermer(&self, numero: u64) {
        self.vie(|vie| vie.fermer(numero));
    }

    /// Le temps passe, les fenêtres montrées créées par Windows à temps.
    pub(super) fn vivre(&self, duree: Duration) {
        self.vie(|vie| vie.garde_naissance.stop());
        self.passer(duree);
    }

    /// Ce qui compte le temps par l'horloge de l'appli lit celle des minuteries.
    pub(super) fn tenir_l_horloge(&self) {
        let lue = Rc::clone(&self.horloge);
        horloge::poser(Rc::new(move || lue.get()));
    }

    /// Le temps passe, et Windows ne crée rien.
    pub(super) fn passer(&self, duree: Duration) {
        self.horloge.set(self.horloge.get() + duree);
        slint::platform::update_timers_and_animations();
    }

    /// Une question qui surgit n'entend ni clic ni touche pendant 400 ms.
    pub(super) fn laisser_lire(&self, ui: &FenetrePrincipale) {
        // Sans dessin, la boîte ne naît qu'au premier événement, et ce délai avec elle.
        let text = SharedString::from(Key::Shift);
        for evenement in [
            WindowEvent::KeyPressed { text: text.clone() },
            WindowEvent::KeyReleased { text },
        ] {
            ui.window().dispatch_event(evenement);
        }
        self.passer(Duration::from_millis(500));
    }

    /// Ce qui est écrit, une fois l'écrivain passé.
    fn ecrite(&self) -> Vec<String> {
        self.vie(|vie| assert!(vie.ecrivain.vider(Duration::from_secs(60))));
        self.dans_le_fichier()
    }

    fn dans_le_fichier(&self) -> Vec<String> {
        let lu = lire_json::<Etat>(&self.chemin("etat.json")).valeurs;
        self.resume(lu.session)
    }

    /// Le repère de la réouverture, tel qu'il est écrit.
    fn repere(&self) -> bool {
        self.ecrite();
        let lu = lire_json::<Etat>(&self.chemin("etat.json"));
        lu.valeurs.reouverture
    }

    /// Ce que dit la barre d'état de la dernière fenêtre montrée.
    fn avis(&self) -> String {
        self.vie(|vie| {
            let montree = vie.fenetres.iter().rfind(|f| f.visible).unwrap();
            montree.ui.get_etat_avis().texte.to_string()
        })
    }

    fn decrite(&self) -> Vec<String> {
        let session = self.vie(|vie| vie.decrire_la_session());
        self.resume(session)
    }

    fn en_attente(&self) -> Vec<String> {
        let session = self.vie(|vie| vie.session_en_attente.clone());
        self.resume(Some(session))
    }

    /// Une ligne par fenêtre : « a [b] | *[c] », le montré entre crochets, l'actif après l'étoile,
    /// un second panneau refermé entre parenthèses.
    fn resume(&self, session: Option<Session>) -> Vec<String> {
        let nom = |chemin: PathBuf| {
            let essai = chemin.strip_prefix(self.dossier.path());
            essai.unwrap_or(&chemin).display().to_string()
        };
        let rangee = |r: &RangeeRetenue| {
            let onglets = r.onglets.iter().enumerate().map(|(i, onglet)| {
                let nom = nom(onglet.dossier().expect("aucune page"));
                if i == r.actif {
                    format!("[{nom}]")
                } else {
                    nom
                }
            });
            onglets.collect::<Vec<_>>().join(" ")
        };
        let fenetre = |f: &FenetreRetenue| {
            let mut texte = String::new();
            for (i, r) in f.rangees.iter().enumerate() {
                let actif = if f.second_actif == (i == 1) { "*" } else { "" };
                match (i, f.double) {
                    (0, false) => texte = rangee(r),
                    (0, true) => texte = format!("{actif}{}", rangee(r)),
                    (_, false) => texte += &format!(" ({})", rangee(r)),
                    (_, true) => texte += &format!(" | {actif}{}", rangee(r)),
                }
            }
            texte
        };
        let fenetres = session.unwrap_or_default().fenetres;
        fenetres.iter().map(fenetre).collect()
    }
}

impl Drop for Banc {
    fn drop(&mut self) {
        // Les fenêtres avant la plateforme du fil.
        drop(VIE.take());
    }
}

fn rangee(racine: &Path, noms: &[&str], actif: usize) -> RangeeRetenue {
    let chemin = |nom: &&str| racine.join(nom).as_path().into();
    RangeeRetenue {
        onglets: noms.iter().map(chemin).collect(),
        actif,
    }
}

/// Une fenêtre d'un seul panneau.
fn simple(racine: &Path, noms: &[&str], actif: usize) -> FenetreRetenue {
    FenetreRetenue {
        rangees: vec![rangee(racine, noms, actif)],
        ..FenetreRetenue::default()
    }
}

/// Deux fenêtres : la première de deux panneaux, le second actif, un onglet sur un dossier absent.
fn deux_fenetres(racine: &Path) -> Vec<FenetreRetenue> {
    vec![
        FenetreRetenue {
            double: true,
            second_actif: true,
            force: Some(Arrangement::Empiles),
            rangees: vec![
                rangee(racine, &["a", "b"], 1),
                rangee(racine, &["absent", "c"], 0),
            ],
            ..FenetreRetenue::default()
        },
        simple(racine, &["d", "e"], 0),
    ]
}

const DEUX: [&str; 2] = ["a [b] | *[absent] c", "[d] e"];

#[test]
fn sans_chemin_la_session_revient_et_n_est_plus_en_attente() {
    let b = Banc::nouveau(deux_fenetres);
    assert_eq!(b.en_attente(), DEUX);
    b.ouvrir(None);
    assert!(b.en_attente().is_empty());
    b.naitre();
    assert_eq!(b.montrees().len(), 2);
    assert_eq!(b.decrite(), DEUX);
    let force = |vie: &mut Vie| vie.decrire_la_session().unwrap().fenetres[0].force;
    assert_eq!(b.vie(force), Some(Arrangement::Empiles));
    // Récif ouvert de nouveau sans chemin : plus rien n'attend, le dossier de démarrage.
    b.ouvrir(None);
    b.naitre();
    assert_eq!(b.decrite(), [DEUX[0], DEUX[1], "[f]"]);
}

/// Le Récif du plan 7 devant un onglet de la corbeille, dont il ne connaît pas l'identifiant ; une page
/// supprimée ici tient ce rôle. Le dossier de l'utilisateur le remplace, et les autres onglets reviennent.
#[test]
fn un_lieu_inconnu_de_la_session_mene_au_dossier_de_l_utilisateur() {
    pages::lues(Pages::default());
    let inconnu = pages::changer(|p| {
        let id = p.creer("Passagère", Picto::Photo, Couleur::Ciel).unwrap();
        p.supprimer(&id);
        id
    });
    let page = inconnu.unwrap();
    let b = Banc::nouveau(|racine| {
        let mut fenetre = simple(racine, &["a", "b"], 2);
        (fenetre.rangees[0].onglets).push(OngletRetenu::Page { page });
        vec![fenetre]
    });
    b.ouvrir(None);
    assert_eq!(b.decrite(), [r"a b [C:\Users\Essai]"]);
    pages::lacher();
}

#[test]
fn la_reouverture_se_marque_le_temps_de_savoir_si_recif_y_survit() {
    let b = Banc::nouveau(deux_fenetres);
    b.ouvrir(None);
    // Arrêté net ici, Récif retrouverait au lancement toute la session, et le repère.
    assert!(b.repere());
    assert_eq!(b.ecrite().len(), 2);
    b.naitre();
    b.vivre(Duration::from_secs(5));
    assert!(b.repere(), "les écritures d'ici là le gardent");
    b.vivre(Duration::from_secs(5));
    assert!(!b.repere());
    assert_eq!(b.ecrite(), DEUX);
    assert_eq!(b.avis(), "");
}

#[test]
fn deux_avis_avant_la_premiere_fenetre_se_disent_ensemble() {
    let b = Banc::lisant(true, true, deux_fenetres);
    super::dire_des_que_possible("Autre chose");
    b.ouvrir(None);
    b.naitre();
    let avis = b.avis();
    assert!(
        avis.starts_with("Autre chose. Récif s'était arrêté"),
        "{avis}"
    );
}

/// Récif démarre en fond : un avis n'est donné que quand une fenêtre se montre.
#[test]
fn un_avis_n_est_remis_qu_a_une_fenetre_montree() {
    let b = Banc::lisant(true, true, deux_fenetres);
    let remis = Rc::new(Cell::new(0));
    let dire = |texte: &str| {
        let remis = Rc::clone(&remis);
        super::dire_des_que_possible_puis(texte, move || remis.set(remis.get() + 1));
    };
    dire("Un");
    slint::platform::update_timers_and_animations();
    assert_eq!(remis.get(), 0);
    b.ouvrir(None);
    b.naitre();
    assert_eq!(remis.get(), 1);
    dire("Deux");
    slint::platform::update_timers_and_animations();
    assert_eq!(remis.get(), 2);
    assert!(b.avis().ends_with("Deux"), "{}", b.avis());
}

#[test]
fn arretee_a_la_reouverture_la_session_attend_une_seconde_demande() {
    let b = Banc::lisant(true, true, deux_fenetres);
    // Un dossier demandé s'ouvre comme d'habitude.
    b.ouvrir(Some("c"));
    b.naitre();
    assert_eq!(b.avis(), "");
    b.ouvrir(None);
    b.naitre();
    assert_eq!(b.en_attente(), DEUX, "rien ne s'en perd");
    assert_eq!(b.decrite(), [DEUX[0], DEUX[1], "[c]", "[f]"]);
    assert!(b.avis().contains("encore une fois"), "{}", b.avis());
    // Ce qui se dit aussi au lancement s'y ajoute, avant ou après.
    super::dire_des_que_possible("Autre chose");
    slint::platform::update_timers_and_animations();
    let avis = b.avis();
    assert!(
        avis.contains("encore une fois") && avis.ends_with("Autre chose"),
        "{avis}"
    );
    b.vie(Vie::ecrire);
    assert!(!b.repere());
    // L'avis lu, Récif ouvert encore une fois la rend, sous le même repère.
    b.ouvrir(None);
    assert!(b.repere());
    b.naitre();
    assert!(b.en_attente().is_empty());
    assert_eq!(b.montrees().len(), 4);
    assert_eq!(b.avis(), "");
}

#[test]
fn un_arret_voulu_pendant_la_reouverture_n_est_pas_un_plantage() {
    for arreter in [Vie::quitter, Vie::retenir_avant_la_fin_de_session] {
        std::thread::spawn(move || {
            let b = Banc::nouveau(deux_fenetres);
            b.ouvrir(None);
            b.naitre();
            assert!(b.repere());
            b.vie(arreter);
            assert!(!b.repere());
            assert_eq!(b.ecrite(), DEUX);
        })
        .join()
        .unwrap();
    }
    // Arrêté avant qu'on ait rien demandé : le doute reste entier.
    let b = Banc::lisant(true, true, deux_fenetres);
    b.vie(Vie::quitter);
    assert!(b.vie(|vie| vie.etat.reouverture));
}

#[test]
fn un_chemin_relatif_vaut_sans_chemin() {
    let b = Banc::nouveau(deux_fenetres);
    b.vie(|vie| vie.ouvrir(Some("a".into()), Instant::now()));
    b.naitre();
    assert_eq!(b.decrite(), DEUX);
}

#[test]
fn un_chemin_n_efface_pas_la_session() {
    let b = Banc::nouveau(deux_fenetres);
    b.ouvrir(Some("c"));
    assert_eq!(b.montrees().len(), 1, "une fenêtre qui ne montre que lui");
    assert_eq!(b.en_attente(), DEUX);
    b.vie(Vie::ecrire);
    assert_eq!(b.ecrite(), [DEUX[0], DEUX[1], "[c]"]);
}

#[test]
fn la_derniere_fenetre_fermee_attend_la_prochaine_ouverture() {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.ouvrir(Some("b"));
    b.naitre();
    let [premiere, derniere] = b.montrees()[..] else {
        panic!("deux fenêtres");
    };
    // Une autre reste : elle quitte la session.
    b.fermer(premiere);
    assert!(b.en_attente().is_empty());
    assert_eq!(b.ecrite(), ["[b]"]);
    b.fermer(derniere);
    assert_eq!(b.en_attente(), ["[b]"]);
    assert_eq!(b.ecrite(), ["[b]"]);
    b.ouvrir(None);
    assert_eq!(b.montrees(), [derniere], "la fenêtre cachée resert");
    assert_eq!(b.decrite(), ["[b]"]);
    assert!(b.en_attente().is_empty());
}

#[test]
fn fermee_alors_qu_une_session_attend_elle_la_rejoint() {
    let b = Banc::nouveau(deux_fenetres);
    b.ouvrir(Some("c"));
    b.fermer(b.montrees()[0]);
    assert_eq!(b.en_attente(), [DEUX[0], DEUX[1], "[c]"]);
    assert_eq!(b.ecrite(), [DEUX[0], DEUX[1], "[c]"]);
    // Le même dossier ouvert puis fermé encore : une seule fois.
    b.ouvrir(Some("c"));
    b.fermer(b.montrees()[0]);
    assert_eq!(b.en_attente(), [DEUX[0], DEUX[1], "[c]"]);
}

#[test]
fn la_fenetre_cachee_reprend_ses_deux_panneaux() {
    let b = Banc::nouveau(|racine| deux_fenetres(racine).into_iter().take(1).collect());
    b.ouvrir(Some("d"));
    let numero = b.montrees()[0];
    b.fermer(numero);
    // La session, plus ancienne, se rouvre la première : dans la fenêtre cachée.
    b.ouvrir(None);
    assert_eq!(b.montrees(), [numero]);
    let panneaux = liaison::emplacements(numero).unwrap();
    let cotes: Vec<_> = (panneaux.iter())
        .map(|p| (p.cote, p.actif, p.onglets.len(), p.montre))
        .collect();
    assert_eq!(
        cotes,
        [(Cote::Premier, false, 2, 1), (Cote::Second, true, 2, 0)]
    );
    b.naitre();
    assert_eq!(b.decrite(), [DEUX[0], "[d]"]);
    // Et elle repart, sur un dossier, avec un seul panneau.
    b.fermer(b.montrees()[1]);
    b.fermer(numero);
    b.ouvrir(Some("e"));
    assert_eq!(liaison::emplacements(numero).unwrap().len(), 1);
}

#[test]
fn quitter_garde_la_session() {
    let b = Banc::nouveau(|racine| vec![simple(racine, &["e"], 0)]);
    b.ouvrir(Some("a"));
    b.ouvrir(Some("b"));
    b.naitre();
    // Une dernière n'est pas encore née.
    b.ouvrir(Some("c"));
    let toutes = ["[e]", "[c]", "[a]", "[b]"];
    b.vie(Vie::ecrire);
    assert_eq!(b.ecrite(), toutes);
    b.vie(Vie::quitter);
    assert!(b.montrees().is_empty());
    assert_eq!(b.ecrite(), toutes);
    // Le filet de la fin de session de Windows, puis une écriture tardive.
    b.vie(Vie::retenir_avant_la_fin_de_session);
    b.vie(Vie::ecrire);
    assert_eq!(b.ecrite(), toutes);
    // Sans mandataire, la boucle n'a pas pu s'arrêter : Récif continue, et tout revient.
    b.ouvrir(None);
    b.naitre();
    assert_eq!(b.montrees().len(), 4);
    assert_eq!(b.decrite(), toutes);
}

#[test]
fn quitter_retient_ce_qui_vient_de_changer() {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.vivre(Duration::from_secs(3));
    assert_eq!(b.ecrite(), ["[a]"]);
    b.nouvel_onglet();
    b.vie(Vie::quitter);
    assert_eq!(b.ecrite(), ["a [a]"]);
}

#[test]
fn la_fin_de_session_de_windows_garde_la_session() {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.ouvrir(Some("b"));
    b.naitre();
    b.vie(Vie::retenir_avant_la_fin_de_session);
    // Rien d'autre ne tourne après elle : le fichier est déjà écrit.
    assert_eq!(b.dans_le_fichier(), ["[a]", "[b]"]);
}

/// Un antivirus tient le fichier quand un changement s'écrit, et tant que l'ouvrier essaie. Rien ne
/// change ensuite, et pourtant `arreter` écrit tout.
fn malgre_un_fichier_tenu(arreter: fn(&mut Vie)) {
    use std::os::windows::fs::OpenOptionsExt;
    let b = Banc::nouveau(|racine| vec![simple(racine, &["e"], 0)]);
    b.ouvrir(Some("a"));
    b.vivre(Duration::from_secs(2));
    assert_eq!(b.ecrite(), ["[e]", "[a]"]);
    let mut options = std::fs::OpenOptions::new();
    let tenu = options.read(true).share_mode(0);
    let tenu = tenu.open(b.chemin("etat.json")).unwrap();
    b.nouvel_onglet();
    b.deplacer(&[("e", "z")]);
    b.vivre(Duration::from_secs(2));
    b.vie(|vie| assert!(!vie.ecrivain.vider(Duration::from_secs(60))));
    drop(tenu);
    assert_eq!(b.dans_le_fichier(), ["[e]", "[a]"]);
    b.vie(arreter);
    assert_eq!(b.ecrite(), ["[z]", "a [a]"]);
}

#[test]
fn quitter_ecrit_ce_qui_ne_l_a_pas_ete() {
    malgre_un_fichier_tenu(Vie::quitter);
}

#[test]
fn la_fin_de_session_ecrit_ce_qui_ne_l_a_pas_ete() {
    malgre_un_fichier_tenu(Vie::retenir_avant_la_fin_de_session);
}

/// Un gros lot vient de finir : ses déplacements attendent leur tour de la boucle quand `arreter` écrit.
fn malgre_un_gros_lot_en_attente(arreter: fn(&Banc)) {
    let b = Banc::nouveau(|racine| vec![simple(racine, &["e"], 0)]);
    b.ouvrir(Some("a"));
    b.vivre(Duration::from_secs(2));
    assert_eq!(b.ecrite(), ["[e]", "[a]"]);
    let autres: Vec<_> = (0..1_500)
        .map(|i| (format!("ici{i}"), format!("la{i}")))
        .collect();
    let mut lot = vec![("e", "z")];
    lot.extend(autres.iter().map(|(a, n)| (a.as_str(), n.as_str())));
    b.deplacer(&lot);
    assert_eq!(b.en_attente(), ["[e]"], "le tour n'est pas venu");
    arreter(&b);
    slint::platform::update_timers_and_animations();
    assert_eq!(b.ecrite(), ["[z]", "[a]"]);
}

#[test]
fn quitter_suit_d_abord_un_gros_lot_en_attente() {
    malgre_un_gros_lot_en_attente(|b| b.vie(Vie::quitter));
}

/// Le renvoi d'un fichier d'ailleurs vient de finir, et sa fiche s'écrit : sans elle, ce qu'il a posé là-bas passerait pour le travail
/// d'un autre.
#[test]
fn quitter_attend_la_fiche_d_un_renvoi() {
    let b = Banc::nouveau(|racine| vec![simple(racine, &["e"], 0)]);
    b.ouvrir(Some("a"));
    let ecriture = crate::ailleurs::ouverts::Ecriture::commencer();
    b.vie(Vie::quitter);
    assert!(!b.montrees().is_empty());
    b.passer(Duration::from_secs(1));
    assert!(!b.montrees().is_empty(), "elle s'écrit encore");
    drop(ecriture);
    b.passer(Duration::from_secs(1));
    assert!(b.montrees().is_empty());
}

#[test]
fn la_fin_de_session_suit_d_abord_un_gros_lot_en_attente() {
    malgre_un_gros_lot_en_attente(|_| fin_de_session());
}

#[test]
fn la_fin_de_session_pendant_un_traitement_laisse_l_ecrit() {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.vivre(Duration::from_secs(2));
    assert_eq!(b.ecrite(), ["[a]"]);
    b.nouvel_onglet();
    // Windows se ferme pendant que la vie travaille : rien ne se fait, rien ne se perd.
    b.vie(|_| fin_de_session());
    assert_eq!(b.ecrite(), ["[a]"]);
    // La fenêtre suivante, prévenue à son tour, l'écrit.
    fin_de_session();
    assert_eq!(b.dans_le_fichier(), ["a [a]"]);
}

#[test]
fn la_seule_montree_fermee_quitte_la_session_et_la_suivante_a_ses_deux_secondes() {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.ouvrir(Some("b"));
    b.ouvrir(Some("c"));
    b.ouvrir(Some("d"));
    b.passer(Duration::from_millis(1500));
    b.fermer(b.montrees()[0]);
    assert!(b.en_attente().is_empty(), "d'autres attendent de naître");
    assert_eq!(b.ecrite(), ["[b]", "[c]", "[d]"]);
    // « b » commence à naître, 1,5 s après la première demande : elle a tout son temps.
    b.vie(Vie::relancer_les_demandes);
    assert_eq!(
        b.decrite(),
        ["[c]", "[d]", "[b]"],
        "la file, puis la montrée"
    );
    b.passer(Duration::from_millis(1500));
    assert!(b.en_attente().is_empty(), "pas encore lâchée");
    b.passer(Duration::from_millis(500));
    b.passer(TOUR_DE_PLUS);
    assert_eq!(b.en_attente(), ["[b]"]);
    // Et « c » le sien.
    b.passer(Duration::from_millis(1500));
    assert_eq!(b.en_attente(), ["[b]"]);
    b.passer(Duration::from_millis(500));
    b.passer(TOUR_DE_PLUS);
    assert_eq!(b.en_attente(), ["[b]", "[c]"]);
}

#[test]
fn une_fenetre_creee_sans_sa_barre_de_titre_est_gardee() {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.ouvrir(Some("b"));
    // Le crochet de la barre de titre a échoué, mais la fenêtre se voit.
    fenetre::CREEES_SANS_BARRE.set(true);
    b.passer(Duration::from_secs(2));
    b.passer(TOUR_DE_PLUS);
    assert_eq!(b.montrees().len(), 2, "« a » est gardée, « b » passe");
    fenetre::CREEES_SANS_BARRE.set(false);
    b.passer(Duration::from_secs(2));
    b.passer(TOUR_DE_PLUS);
    assert_eq!(b.montrees().len(), 1, "« b » n'est pas née");
    assert_eq!(b.en_attente(), ["[b]"]);
    // La suite ne l'attend plus.
    b.ouvrir(Some("c"));
    assert_eq!(b.montrees().len(), 2);
}

#[test]
fn une_fenetre_seule_qui_ne_nait_pas_est_lachee() {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.passer(Duration::from_millis(1900));
    assert_eq!(b.montrees().len(), 1);
    // L'interface était peut-être prise tout ce temps : Windows a encore un tour pour la créer.
    b.passer(Duration::from_millis(100));
    // Les minuteries repassent dans le même tour, après un événement : ce n'en est pas un de plus.
    b.passer(Duration::ZERO);
    b.passer(Duration::ZERO);
    assert_eq!(b.montrees().len(), 1, "un tour de plus");
    b.passer(TOUR_DE_PLUS);
    assert!(b.montrees().is_empty());
    assert_eq!(b.en_attente(), ["[a]"]);
    assert_eq!(b.ecrite(), ["[a]"]);
    // La dernière de la file, seule à son tour, a la même garde.
    b.ouvrir(Some("b"));
    b.ouvrir(Some("c"));
    for _ in 0..2 {
        b.passer(Duration::from_secs(2));
        b.passer(TOUR_DE_PLUS);
    }
    assert!(b.montrees().is_empty());
    assert_eq!(b.en_attente(), ["[a]", "[b]", "[c]"]);
}

#[test]
fn l_onglet_sorti_dont_la_fenetre_ne_nait_pas_se_rouvre() {
    let b = Banc::vide();
    let onglet = OngletDecrit {
        pas: vec![Lieu::sur(b.chemin("c"))],
        ..OngletDecrit::default()
    };
    let ferme = Ferme {
        fenetre: 0,
        cote: Cote::Premier,
        rang: 0,
        onglet: onglet.clone(),
    };
    let decrite = FenetreDecrite {
        rangees: vec![RangeeDecrite::seul(onglet.clone())],
        a_rendre: Some(Box::new(ferme)),
        ..FenetreDecrite::default()
    };
    b.vie(|vie| vie.ouvrir_fenetre(Depart::Fenetre(decrite), Instant::now()));
    b.passer(Duration::from_secs(2));
    b.passer(TOUR_DE_PLUS);
    assert_eq!(onglets_fermes::reprendre().map(|f| f.onglet), Some(onglet));
    assert!(b.en_attente().is_empty(), "jamais les deux");
}

#[test]
fn ecrire_la_session_ne_decrit_ni_historique_ni_choix() {
    let b = Banc::nouveau(deux_fenetres);
    b.ouvrir(None);
    b.naitre();
    DECRITS.set(0);
    b.vie(Vie::ecrire);
    assert_eq!(b.ecrite(), DEUX);
    assert_eq!(DECRITS.get(), 0);
}

#[test]
fn une_fenetre_en_file_compte_dans_la_session() {
    let b = Banc::nouveau(deux_fenetres);
    b.ouvrir(None);
    assert_eq!(b.montrees().len(), 1, "l'autre attend sa naissance");
    b.ouvrir(Some("c"));
    let en_file: Vec<_> = b.vie(|vie| {
        vie.en_attente
            .iter()
            .filter_map(EnAttente::retenue)
            .collect()
    });
    assert_eq!(
        b.resume(Some(Session { fenetres: en_file })),
        [DEUX[1], "[c]"]
    );
    let mut decrite = b.decrite();
    decrite.sort();
    assert_eq!(decrite, ["[c]", DEUX[1], DEUX[0]]);
}

#[test]
fn la_session_en_attente_suit_les_deplacements_de_recif() {
    let b = Banc::nouveau(|racine| {
        vec![
            FenetreRetenue {
                double: true,
                second_actif: true,
                rangees: vec![
                    rangee(racine, &["a", r"a\sous", "b"], 1),
                    rangee(racine, &["ab", r"A\X\y"], 1),
                ],
                ..FenetreRetenue::default()
            },
            // Le second panneau refermé (F10) garde ses onglets : ils suivent aussi.
            FenetreRetenue {
                rangees: vec![rangee(racine, &["c"], 0), rangee(racine, &["a"], 0)],
                ..FenetreRetenue::default()
            },
        ]
    });
    b.ouvrir(Some("f"));
    b.vivre(Duration::from_secs(2));
    let avant = b.ecrite();
    // Un voisin dont le nom commence pareil : rien.
    b.deplacer(&[("absent", "z"), ("a b", "z")]);
    assert_eq!(b.en_attente(), avant[..2]);
    assert!(!b.vie(|vie| vie.minuterie_session.running()));

    b.deplacer(&[("a", "z")]);
    let renommee = [r"z [z\sous] b | *ab [z\X\y]", "[c] ([z])"];
    assert_eq!(b.en_attente(), renommee);
    b.vivre(Duration::from_secs(2));
    assert_eq!(b.ecrite(), [renommee[0], renommee[1], "[f]"]);

    // Déplacé puis renommé, par deux opérations.
    b.deplacer(&[("z", r"b\z")]);
    b.deplacer(&[(r"b\z", r"b\w")]);
    let deplacee = [r"b\w [b\w\sous] b | *ab [b\w\X\y]", r"[c] ([b\w])"];
    assert_eq!(b.en_attente(), deplacee);
    // Ctrl+Z rend l'inverse, par la même suite.
    b.deplacer(&[(r"b\w", "a")]);
    b.vivre(Duration::from_secs(2));
    let rendue = [r"a [a\sous] b | *ab [a\X\y]", "[c] ([a])", "[f]"];
    assert_eq!(b.ecrite(), rendue);
    b.ouvrir(None);
    b.naitre();
    let mut rouverte = b.decrite();
    rouverte.sort();
    let mut rendue = rendue.to_vec();
    rendue.sort_unstable();
    assert_eq!(rouverte, rendue);
}

#[test]
fn une_fenetre_en_file_suit_les_deplacements_de_recif() {
    let b = Banc::nouveau(deux_fenetres);
    b.ouvrir(None);
    // Elle, un dossier demandé, et l'onglet sorti d'une fenêtre, qui se rendrait si la sienne ne
    // naissait pas.
    b.ouvrir(Some("d"));
    let onglet = |nom| OngletDecrit {
        pas: vec![Lieu::sur(b.chemin(nom)), Lieu::sur(b.chemin("c"))],
        ..OngletDecrit::default()
    };
    let sorti = FenetreDecrite {
        rangees: vec![RangeeDecrite::seul(onglet("d"))],
        a_rendre: Some(Box::new(Ferme {
            fenetre: b.montrees()[0],
            cote: Cote::Premier,
            rang: 0,
            onglet: onglet("d"),
        })),
        ..FenetreDecrite::default()
    };
    b.vie(|vie| vie.ouvrir_fenetre(Depart::Fenetre(sorti), Instant::now()));
    b.deplacer(&[("d", "z")]);
    let rendu = b.vie(|vie| match vie.en_attente.back() {
        Some(EnAttente::Fenetre(depart, _)) => depart.a_rendre(),
        _ => None,
    });
    assert_eq!(rendu.unwrap().onglet, onglet("z"));
    b.naitre();
    assert_eq!(b.decrite(), [DEUX[0], "[z] e", "[z]"]);
}

/// Un lot échange les noms de deux dossiers : chaque onglet, montré, fermé ou d'une session en attente, suit le sien.
#[test]
fn les_onglets_suivent_un_echange() {
    let b = Banc::nouveau(|racine| {
        vec![FenetreRetenue {
            rangees: vec![rangee(racine, &["a", r"b\sous", "c"], 0)],
            ..FenetreRetenue::default()
        }]
    });
    b.ouvrir(Some("a"));
    let onglet = OngletDecrit {
        pas: ["b", "a"].map(|nom| Lieu::sur(b.chemin(nom))).to_vec(),
        ..OngletDecrit::default()
    };
    onglets_fermes::retenir(Ferme {
        fenetre: b.montrees()[0],
        cote: Cote::Premier,
        rang: 0,
        onglet,
    });
    assert_eq!(b.decrite().last().unwrap(), "[a]");
    b.deplacer(&[("a", "b"), ("b", "a")]);
    assert_eq!(b.en_attente(), [r"[b] a\sous c"]);
    assert_eq!(b.decrite().last().unwrap(), "[b]");
    let ferme = onglets_fermes::reprendre().unwrap().onglet;
    let pas: Vec<_> = ferme.pas.iter().map(|lieu| lieu.chemin.clone()).collect();
    assert_eq!(pas, ["a", "b"].map(|nom| b.chemin(nom)));
}

/// Un dossier que tient un autre programme en plein échange garde un nom provisoire : sa fiche et son onglet le suivent
/// là, sans prendre l'autre ; Ctrl+Z, lâché, remet chacun chez soi.
#[test]
fn un_dossier_tenu_en_plein_echange_garde_sa_fiche_et_son_onglet() {
    echanger_en_tenant(false);
}

#[test]
fn un_dossier_tenu_pendant_le_ctrl_z_garde_sa_fiche_et_son_onglet() {
    echanger_en_tenant(true);
}

fn echanger_en_tenant(pendant_le_retour: bool) {
    pages::lues(Pages::default());
    let b = Banc::nouveau(|racine| vec![simple(racine, &["a", "b"], 0)]);
    b.ouvrir(None);
    let [a, bb] = ["a", "b"].map(|nom| b.chemin(nom));
    for dossier in [&a, &bb] {
        let marque = dossier.file_name().unwrap().to_str().unwrap();
        std::fs::write(dossier.join("marque"), marque).unwrap();
    }
    let page = IdPage::projets();
    let fiches = [&a, &bb].map(|chemin| Element::nouveau(chemin, true));
    pages::changer(|p| p.ajouter(&page, fiches)).unwrap();
    let fictif = Rc::new(Fictif::dans(b.dossier.path().to_owned()));
    exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
    let (envoi, reception) = std::sync::mpsc::channel();
    let mut chantier = Chantier::new(std::sync::Arc::new(move |nouvelle| {
        let _ = envoi.send(nouvelle);
    }));
    let fenetre = b.montrees()[0];
    // Finit ce qui est en cours ; `tenir` : dès que ce chemin est quitté, le dossier qui en est parti se bloque.
    let finir = |chantier: &mut Chantier, tenir: Option<(&str, &str)>| {
        let mut tenu = None;
        if let Some((parti, marque)) = tenir {
            let (retenue, arrivee) = fictif.tenir_au_depart_de(b.chemin(parti));
            let suites = match pendant_le_retour {
                false => chantier.renommer_en_lot(
                    fenetre,
                    vec![(a.clone(), bb.clone()), (bb.clone(), a.clone())],
                ),
                true => chantier.annuler(fenetre),
            };
            liaison::actions::appliquer(suites);
            assert!(arrivee.recv().unwrap());
            tenu = Some(bloquer(&dossier_marque(b.dossier.path(), marque)));
            retenue.lacher();
        }
        while chantier.occupe() {
            let suites = chantier.recevoir(reception.recv().unwrap());
            liaison::actions::appliquer(suites);
            slint::platform::update_timers_and_animations();
        }
        drop(tenu);
    };
    // Chaque onglet et chaque fiche, d'après ce que leur dossier contient.
    let chacun = || {
        let lire = |chemin: PathBuf| std::fs::read_to_string(chemin.join("marque")).unwrap();
        let session = b.vie(|vie| vie.decrire_la_session()).unwrap();
        let onglets = &session.fenetres[0].rangees[0].onglets;
        let onglets: Vec<_> = onglets.iter().map(|o| lire(o.dossier().unwrap())).collect();
        let fiches = pages::avec(|p| {
            let elements = &p.page(&page).unwrap().elements;
            elements
                .iter()
                .map(|e| lire(e.chemin.to_path_buf()))
                .collect::<Vec<_>>()
        });
        (onglets, fiches.unwrap())
    };
    let intacts = (
        vec!["a".to_owned(), "b".to_owned()],
        vec!["a".to_owned(), "b".to_owned()],
    );

    if pendant_le_retour {
        let echange = vec![(a.clone(), bb.clone()), (bb.clone(), a.clone())];
        liaison::actions::appliquer(chantier.renommer_en_lot(fenetre, echange));
        finir(&mut chantier, None);
        assert_eq!(chacun(), intacts);
        finir(&mut chantier, Some(("b", "a")));
    } else {
        finir(&mut chantier, Some(("a", "a")));
    }
    let ici = dossier_marque(b.dossier.path(), "a");
    assert!(recif_core::lot::est_provisoire(ici.file_name().unwrap()));
    assert_eq!(chacun(), intacts, "{pendant_le_retour}");

    liaison::actions::appliquer(chantier.annuler(fenetre));
    finir(&mut chantier, None);
    assert_eq!(chacun(), intacts, "{pendant_le_retour}");
    for (dossier, marque) in [(&a, "a"), (&bb, "b")] {
        assert_eq!(
            std::fs::read_to_string(dossier.join("marque")).unwrap(),
            marque
        );
    }
    assert_eq!(chantier.annulable(), None);
    pages::lacher();
}

/// Le dossier de `racine` dont c'est la marque, quel que soit son nom.
fn dossier_marque(racine: &Path, marque: &str) -> PathBuf {
    let dossiers = std::fs::read_dir(racine)
        .unwrap()
        .map(|e| e.unwrap().path());
    let mut marques = dossiers
        .filter(|d| std::fs::read_to_string(d.join("marque")).is_ok_and(|lue| lue == marque));
    marques.next().unwrap()
}

/// Tant que la poignée vit, le dossier ne se renomme pas.
fn bloquer(dossier: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let mut options = std::fs::File::options();
    options
        .read(true)
        .share_mode(3)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    options.open(dossier).unwrap()
}

#[test]
fn un_onglet_ferme_suit_les_deplacements_de_recif() {
    let b = Banc::vide();
    b.ouvrir(Some("f"));
    let ferme = |noms: [&str; 2]| Ferme {
        fenetre: b.montrees()[0],
        cote: Cote::Premier,
        rang: 0,
        onglet: OngletDecrit {
            pas: noms.map(|nom| Lieu::sur(b.chemin(nom))).to_vec(),
            ..OngletDecrit::default()
        },
    };
    onglets_fermes::retenir(ferme(["ab", "c"]));
    onglets_fermes::retenir(ferme(["c", r"a\sous"]));
    b.deplacer(&[("a", "z")]);
    assert_eq!(onglets_fermes::reprendre(), Some(ferme(["c", r"z\sous"])));
    assert_eq!(onglets_fermes::reprendre(), Some(ferme(["ab", "c"])));
}

#[test]
fn une_naissance_ratee_retourne_a_l_attente() {
    let b = Banc::nouveau(deux_fenetres);
    b.ouvrir(None);
    b.vie(Vie::naissance_trop_longue);
    assert_eq!(b.en_attente(), [DEUX[0]]);
    assert_eq!(b.montrees().len(), 1, "la suivante a son tour");
    assert_eq!(b.ecrite(), DEUX);
    // L'onglet sorti d'une autre fenêtre attend, lui, Ctrl+Maj+T, et rien d'autre (R698).
    let onglet = OngletDecrit {
        pas: vec![Lieu::sur(b.chemin("c"))],
        ..OngletDecrit::default()
    };
    let decrite = FenetreDecrite {
        rangees: vec![RangeeDecrite::seul(onglet.clone())],
        a_rendre: Some(Box::new(Ferme {
            fenetre: b.montrees()[0],
            cote: Cote::Premier,
            rang: 0,
            onglet: onglet.clone(),
        })),
        ..FenetreDecrite::default()
    };
    b.vie(|vie| vie.ouvrir_fenetre(Depart::Fenetre(decrite), Instant::now()));
    b.vie(Vie::naissance_trop_longue);
    b.vie(Vie::naissance_trop_longue);
    assert_eq!(b.en_attente(), DEUX);
    assert_eq!(onglets_fermes::reprendre().unwrap().onglet, onglet);
}

#[test]
fn apres_fond_la_session_revient_sur_son_ecran() {
    let ecran = |nom: &str, gauche: i32| {
        let rect = Rect {
            gauche,
            haut: 0,
            droite: gauche + 1920,
            bas: 1080,
        };
        Ecran {
            nom: nom.into(),
            rect,
            travail: rect,
            dpi: 96,
        }
    };
    let (souris, autre) = (ecran("1", 0), ecran("2", 1920));
    let sienne = place_par_defaut(&autre);
    let retenue = FenetreRetenue {
        place: Some(PlaceRetenue::de(&autre, &sienne)),
        ..simple(Path::new(r"C:\"), &["a"], 0)
    };
    let ecrans = [souris.clone(), autre.clone()];
    let voulue = place_dans_la_session(&retenue, &[], &ecrans, Some(&souris)).unwrap();
    assert_eq!((&voulue.ecran, voulue.place), (&autre, sienne));
    // La fenêtre préparée en fond est sur l'écran de la souris : elle n'y sert pas.
    let depart = Depart::Fenetre(FenetreDecrite::depuis(&retenue, Some(voulue)));
    let sur = ecran_voulu(&depart, || Some(souris.clone())).unwrap();
    assert!(!sert_sur(&souris, &sur));
    assert_eq!(depart.retenue(), retenue, "et rien ne s'en perd");
    // Son écran parti, elle s'ouvre dans celle-là.
    let voulue = place_dans_la_session(&retenue, &[], &ecrans[..1], Some(&souris)).unwrap();
    assert!(sert_sur(&souris, &voulue.ecran));
    assert_eq!(place_dans_la_session(&retenue, &[], &ecrans, None), None);

    // Préparée en fond, elle ne compte pas : la session attend, telle quelle.
    let b = Banc::nouveau(deux_fenetres);
    b.vie(|vie| vie.preparer_en_fond(Instant::now()));
    assert_eq!(b.decrite(), DEUX);
    assert_eq!(b.en_attente(), DEUX);
    b.vivre(Duration::from_secs(3));
    assert!(!b.chemin("etat.json").exists(), "rien n'a changé");
}

#[test]
fn la_fenetre_d_essai_ne_touche_pas_a_la_session() {
    let b = Banc::pour(false, deux_fenetres);
    b.ouvrir(None);
    assert_eq!(b.montrees().len(), 1, "le dossier de démarrage, seul");
    assert!(b.vie(|vie| vie.en_attente.is_empty()));
    b.fermer(b.montrees()[0]);
    b.vie(Vie::quitter);
    b.vie(Vie::retenir_avant_la_fin_de_session);
    assert!(b.en_attente().is_empty() && b.ecrite().is_empty());
    assert!(!b.vie(|vie| vie.minuterie_session.running()));
}

#[test]
fn la_fenetre_d_essai_s_ouvre_sur_deux_dossiers() {
    let b = Banc::pour(false, |_| Vec::new());
    let essai = EssaiFenetre {
        place: Rect {
            gauche: 0,
            haut: 0,
            droite: 1920,
            bas: 1040,
        },
        dossier: Some(b.chemin("a")),
        second: Some(b.chemin("b")),
        choisir: None,
        apercu: Some(true),
        instance: None,
        rafale: None,
        regle: None,
    };
    b.vie(|vie| vie.ouvrir_l_essai(essai, Instant::now()));
    let decrites = b.vie(|vie| vie.fenetres.iter().map(Fenetre::decrire).collect());
    assert_eq!(
        b.resume(Some(Session { fenetres: decrites })),
        ["*[a] | [b]"]
    );
}

#[test]
fn un_changement_s_ecrit_en_deux_secondes_et_rien_sans_changement() {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.vivre(Duration::from_secs(1));
    // Un autre changement ne repousse pas l'écriture du premier.
    b.nouvel_onglet();
    assert!(b.ecrite().is_empty());
    b.vivre(Duration::from_secs(1));
    assert_eq!(b.ecrite(), ["a [a]"]);
    // Au repos, plus rien ne bat ; un choix ou une recherche n'est pas un changement.
    let arme = |b: &Banc| b.vie(|vie| vie.minuterie_session.running());
    assert!(!arme(&b));
    let numero = b.montrees()[0];
    liaison::descendre(numero);
    assert!(!arme(&b));
    // Un onglet montré à la place d'un autre en est un ; revenu avant l'écriture, rien ne s'écrit.
    std::fs::remove_file(b.chemin("etat.json")).unwrap();
    for rang in [0, 1] {
        b.geste(|panneaux| panneaux.invoke_activer_onglet(CoteUi::Premier, rang));
        assert!(arme(&b));
    }
    b.vivre(Duration::from_secs(2));
    assert!(!arme(&b));
    b.ecrite();
    assert!(!b.chemin("etat.json").exists());
}
