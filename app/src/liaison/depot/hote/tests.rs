//! Les essais de l'hôte, sans fenêtre ni OLE : une fenêtre et des cibles du shell d'essai, qui
//! notent ce qu'on leur demande, et des objets de données en mémoire. Les appels qu'OLE
//! ferait entrer pendant un appel sortant sont faits par la cible du shell d'essai elle-même.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use recif_core::depot::{Cible, Defilement, EffetsDepot, Touches};
use recif_core::disposition::Cote;
use recif_core::distant::{Alias, CheminDistant, Genre, Hote, LieuDistant, NomDistant};
use recif_core::pages::IdPage;
use recif_sys::depot::{Hote as _, IDataObject, Issue};
use recif_sys::donnees::{
    donnees_a_glisser, donnees_de_fichiers, donnees_de_texte, fichiers_d_un_autre,
};
use recif_ui::{CibleUi, CoteUi, GenreCible};

use super::{
    DEPOSER_APRES_LE_RENOMMAGE, Description, Envoi, Fenetre, HoteDepot, Preparation, Remise, Shell,
};
use crate::actions::chantier::ARenommer;
use crate::liaison::ailleurs::rapporter::Distants;
use crate::liaison::depot::decision::{Decision, Pointeur};
use crate::liaison::depot::ordre::{self, Rangement};
use crate::liaison::depot::page::VersUnePage;
use crate::liaison::depot::zones::Visee;

const PERMIS: EffetsDepot = EffetsDepot(EffetsDepot::COPIE.0 | EffetsDepot::DEPLACEMENT.0);

/// Une remise notée : la préparation, et le dépôt sans son objet asynchrone.
type RemiseVue = (
    Preparation,
    Vec<PathBuf>,
    PathBuf,
    EffetsDepot,
    Option<Vec<EffetsDepot>>,
);

/// Une fenêtre d'essai : elle vise ce qu'on lui dit, et note le reste.
#[derive(Default)]
struct FenetreEssai {
    visee: RefCell<Option<Visee>>,
    /// Ce que `preparer` rend (pris une fois) ; `None` : refusé.
    preparation: RefCell<Option<Preparation>>,
    partie: Cell<bool>,
    aspects: RefCell<Vec<CibleUi>>,
    pas: RefCell<Vec<(Cote, Defilement)>>,
    remises: RefCell<Vec<RemiseVue>>,
    /// Pour chaque remise, si elle vient d'un autre programme.
    d_ailleurs: RefCell<Vec<bool>>,
    refus: RefCell<Vec<(Preparation, &'static str)>>,
    rapports: RefCell<Vec<(Rc<Distants>, PathBuf)>>,
    envois: RefCell<Vec<(Vec<PathBuf>, LieuDistant)>>,
    rangements: RefCell<Vec<Rangement>>,
    ajouts: RefCell<Vec<(IdPage, Vec<PathBuf>)>>,
}

impl Fenetre for Rc<FenetreEssai> {
    fn viser(&self, _: Pointeur, _: &[PathBuf]) -> Option<Visee> {
        self.visee.borrow().clone()
    }

    fn poser_l_aspect(&self, aspect: CibleUi) {
        self.aspects.borrow_mut().push(aspect);
    }

    fn defiler(&self, cote: Cote, sens: Defilement) -> bool {
        self.pas.borrow_mut().push((cote, sens));
        !self.partie.get()
    }

    fn preparer(&self) -> Option<Preparation> {
        self.preparation.borrow_mut().take()
    }

    fn remettre(&self, preparation: Preparation, remise: Remise) {
        let menu = remise.menu.map(|(proposes, _)| proposes);
        self.d_ailleurs.borrow_mut().push(remise.d_ailleurs);
        self.remises.borrow_mut().push((
            preparation,
            remise.sources,
            remise.dossier,
            remise.effet,
            menu,
        ));
    }

    fn rapporter(&self, _: Preparation, distants: Rc<Distants>, dossier: PathBuf) {
        self.rapports.borrow_mut().push((distants, dossier));
    }

    fn envoyer(&self, _: Preparation, envoi: Envoi) {
        self.envois.borrow_mut().push((envoi.sources, envoi.vers));
    }

    fn ranger(&self, _: Preparation, rangement: Rangement) {
        self.rangements.borrow_mut().push(rangement);
    }

    fn ajouter(&self, _: Preparation, page: IdPage, sources: Vec<PathBuf>) {
        self.ajouts.borrow_mut().push((page, sources));
    }

    fn refuser(&self, preparation: Preparation, avis: &'static str) {
        self.refus.borrow_mut().push((preparation, avis));
    }
}

/// Ce que les cibles du shell d'essai ont fait, dans l'ordre : « entrer A », « quitter A »…
type Journal = Rc<RefCell<Vec<String>>>;

/// Une cible du shell d'essai pour un dossier.
struct ShellEssai {
    nom: String,
    journal: Journal,
    accepte: bool,
    /// Un appel d'OLE qui entre pendant l'entrée (une sortie, un dépôt), une fois.
    pendant_l_entree: RefCell<Option<Box<dyn FnOnce()>>>,
    /// Ce qui se passe pendant que la cible écrit le dépôt (elle pompe des messages), une fois.
    pendant_le_depot: RefCell<Option<Box<dyn FnOnce()>>>,
}

impl Shell for ShellEssai {
    fn entrer(&self, _: &IDataObject, _: Option<isize>, _: Pointeur) -> Option<EffetsDepot> {
        self.journal
            .borrow_mut()
            .push(format!("entrer {}", self.nom));
        let rentrant = self.pendant_l_entree.borrow_mut().take();
        if let Some(rentrant) = rentrant {
            rentrant();
        }
        self.accepte.then_some(EffetsDepot::COPIE)
    }

    fn survoler(&self, _: Option<isize>, _: Pointeur) -> EffetsDepot {
        self.journal
            .borrow_mut()
            .push(format!("survoler {}", self.nom));
        EffetsDepot::COPIE
    }

    fn quitter(&self) {
        self.journal
            .borrow_mut()
            .push(format!("quitter {}", self.nom));
    }

    fn deposer(&self, _: &IDataObject, _: Option<isize>, _: Pointeur) -> EffetsDepot {
        self.journal
            .borrow_mut()
            .push(format!("deposer {}", self.nom));
        let pendant = self.pendant_le_depot.borrow_mut().take();
        if let Some(pendant) = pendant {
            pendant();
        }
        EffetsDepot::COPIE
    }
}

/// Ce qu'on règle des cibles du shell d'essai avant qu'elles naissent.
#[derive(Default)]
struct Reglage {
    refusees: Cell<bool>,
    pendant_l_entree: RefCell<Option<Box<dyn FnOnce()>>>,
    pendant_le_depot: RefCell<Option<Box<dyn FnOnce()>>>,
}

struct Banc {
    hote: Rc<HoteDepot>,
    fenetre: Rc<FenetreEssai>,
    journal: Journal,
    reglage: Rc<Reglage>,
}

fn banc() -> Banc {
    let fenetre = Rc::new(FenetreEssai::default());
    let journal = Journal::default();
    let reglage = Rc::new(Reglage::default());
    let (j, r) = (journal.clone(), reglage.clone());
    let hote = HoteDepot::nouveau(
        Box::new(fenetre.clone()),
        Box::new(move |dossier: &Path, _| {
            let nom = dossier.file_name()?.to_string_lossy().into_owned();
            Some(Rc::new(ShellEssai {
                nom,
                journal: j.clone(),
                accepte: !r.refusees.get(),
                pendant_l_entree: RefCell::new(r.pendant_l_entree.borrow_mut().take()),
                pendant_le_depot: RefCell::new(r.pendant_le_depot.borrow_mut().take()),
            }) as Rc<dyn Shell>)
        }),
    );
    Banc {
        hote,
        fenetre,
        journal,
        reglage,
    }
}

impl Banc {
    /// Le pointeur vise la ligne `rang` du premier panneau, un dossier `nom` qui reçoit des
    /// fichiers avec `effet`.
    fn viser(&self, rang: usize, nom: &str, effet: EffetsDepot, defilement: Option<Defilement>) {
        self.viser_en(Cote::Premier, rang, nom, effet, defilement);
    }

    /// Le même, dans le panneau de ce côté.
    fn viser_en(
        &self,
        cote: Cote,
        rang: usize,
        nom: &str,
        effet: EffetsDepot,
        defilement: Option<Defilement>,
    ) {
        *self.fenetre.visee.borrow_mut() = Some(Visee {
            decision: Decision {
                cible: Some(Cible::Ligne(cote, rang)),
                dossier: Some(dossier(nom)),
                effet,
            },
            marquee: true,
            defilement: defilement.map(|sens| (cote, sens)),
            ..Visee::default()
        });
    }

    /// Le pointeur vise cette page, de rang `rang` dans la barre latérale.
    fn viser_la_page(&self, rang: usize, page: IdPage) {
        *self.fenetre.visee.borrow_mut() = Some(Visee {
            decision: Decision {
                cible: Some(Cible::Page(rang)),
                dossier: None,
                effet: EffetsDepot::LIEN,
            },
            marquee: true,
            ajout: Some(VersUnePage {
                page,
                nom: Some("Essai".to_owned()),
                effet: EffetsDepot::LIEN,
            }),
            ..Visee::default()
        });
    }

    fn deposer(&self, y: i32) -> Issue {
        *self.fenetre.preparation.borrow_mut() = Some(Preparation::default());
        (self.hote).deposer(&fichiers(), 10, y, Touches::default(), PERMIS)
    }

    /// Le pointeur porte des fiches au-dessus de leur page.
    fn viser_sa_page(&self) -> Rangement {
        let rangement = Rangement {
            page: IdPage::projets(),
            fiches: vec![dossier("A")],
            devant: Some(dossier("C")),
        };
        *self.fenetre.visee.borrow_mut() = Some(Visee {
            decision: Decision {
                cible: Some(Cible::Ligne(Cote::Premier, 1)),
                dossier: None,
                effet: EffetsDepot::LIEN,
            },
            rangement: Some(rangement.clone()),
            ..Visee::default()
        });
        rangement
    }

    fn survoler(&self, donnees: &IDataObject) -> EffetsDepot {
        self.hote
            .survol(donnees, 10, 20, Touches::default(), PERMIS)
    }

    fn journal(&self) -> Vec<String> {
        self.journal.borrow().clone()
    }
}

fn dossier(nom: &str) -> PathBuf {
    PathBuf::from(r"C:\b").join(nom)
}

fn fichiers() -> IDataObject {
    donnees_de_fichiers(&[PathBuf::from(r"Z:\a\x.txt")], EffetsDepot::COPIE)
}

fn ligne(rang: i32) -> CibleUi {
    CibleUi {
        cote: CoteUi::Premier,
        genre: GenreCible::Ligne,
        rang,
    }
}

#[test]
fn le_shell_entre_et_sort_par_paires() {
    let b = banc();
    let texte = donnees_de_texte("une image");
    b.hote.entree(None);
    b.viser(1, "A", EffetsDepot::AUCUN, None);
    assert_eq!(b.survoler(&texte), EffetsDepot::COPIE);
    assert_eq!(b.survoler(&texte), EffetsDepot::COPIE);
    // Un autre dossier : l'ancienne cible voit le glissé sortir avant que la nouvelle le voie
    // entrer.
    b.viser(2, "B", EffetsDepot::AUCUN, None);
    b.survoler(&texte);
    b.hote.sortie();
    assert_eq!(
        b.journal(),
        [
            "entrer A",
            "survoler A",
            "quitter A",
            "entrer B",
            "quitter B"
        ]
    );
    assert_eq!(
        *b.fenetre.aspects.borrow(),
        [ligne(1), ligne(2), CibleUi::default()]
    );

    // Déposé par le shell : il n'en sort pas ensuite.
    b.journal.borrow_mut().clear();
    *b.fenetre.preparation.borrow_mut() = Some(Preparation::default());
    b.hote.entree(None);
    b.survoler(&texte);
    let issue = b.hote.deposer(&texte, 10, 20, Touches::default(), PERMIS);
    assert_eq!(issue, Issue::ParLeShell(EffetsDepot::COPIE));
    assert_eq!(b.journal(), ["entrer B", "survoler B", "deposer B"]);
}

#[test]
fn une_entree_refusee_n_est_jamais_quittee() {
    let b = banc();
    b.reglage.refusees.set(true);
    let texte = donnees_de_texte("une image");
    b.hote.entree(None);
    b.viser(1, "A", EffetsDepot::AUCUN, None);
    assert_eq!(b.survoler(&texte), EffetsDepot::AUCUN);
    assert_eq!(b.survoler(&texte), EffetsDepot::AUCUN);
    b.hote.sortie();
    assert_eq!(b.journal(), ["entrer A"]);
    assert!(b.fenetre.aspects.borrow().is_empty(), "jamais marquée");
}

#[test]
fn une_sortie_pendant_l_entree_du_shell_ne_laisse_rien() {
    // OLE fait entrer la sortie pendant l'appel au shell : le glissé finit tout de suite, la
    // cible où il venait d'entrer le voit sortir, et rien ne passe au glissé suivant.
    let b = banc();
    let hote = Rc::downgrade(&b.hote);
    *b.reglage.pendant_l_entree.borrow_mut() = Some(Box::new(move || {
        hote.upgrade().unwrap().sortie();
    }));
    let texte = donnees_de_texte("une image");
    b.hote.entree(None);
    b.viser(1, "A", EffetsDepot::AUCUN, None);
    assert_eq!(b.survoler(&texte), EffetsDepot::AUCUN);
    assert_eq!(b.journal(), ["entrer A", "quitter A"]);
    assert!(b.hote.glisse.borrow().charge.is_none());
    assert!(b.hote.glisse.borrow().shell.is_none());
    assert!(b.fenetre.aspects.borrow().is_empty());

    // Le glissé suivant porte des fichiers : sa charge est lue de nouveau.
    b.hote.entree(None);
    b.viser(1, "A", EffetsDepot::COPIE, None);
    assert_eq!(b.survoler(&fichiers()), EffetsDepot::COPIE);
    assert_eq!(b.journal(), ["entrer A", "quitter A"], "plus de shell");
}

/// Le fichier d'une archive, l'image d'un navigateur : une page ne les prend pas, et le survol dit pourquoi.
#[test]
fn ce_qui_n_est_pas_sur_le_disque_est_refuse_par_une_page_qui_le_dit() {
    let b = banc();
    let texte = donnees_de_texte("une image");
    let dit = || b.hote.avec_glisse(|g| g.description.take()).flatten();
    b.viser_la_page(1, IdPage::projets());
    b.hote.entree(None);
    assert_eq!(b.survoler(&texte), EffetsDepot::AUCUN);
    assert_eq!(dit(), Some(Description::PasSurLeDisque));
    *b.fenetre.preparation.borrow_mut() = Some(Preparation::default());
    let issue = (b.hote).deposer(&texte, 10, 20, Touches::default(), PERMIS);
    assert_eq!(issue, Issue::ParRecif(EffetsDepot::AUCUN));
    assert!(b.fenetre.ajouts.borrow().is_empty());
    // Un dossier les prend, et dit ce qu'il en fait.
    b.viser(1, "A", EffetsDepot::AUCUN, None);
    b.hote.entree(None);
    b.survoler(&texte);
    let attendue = Description::Deposer(EffetsDepot::COPIE, "A".to_owned());
    assert_eq!(dit(), Some(attendue));
}

/// La barre latérale change entre le dernier survol et le dépôt : la page annoncée le reçoit, et rien n'arrive
/// dans une page que rien n'annonçait.
#[test]
fn un_depot_va_a_la_page_annoncee() {
    let b = banc();
    let sources = vec![PathBuf::from(r"Z:\a\x.txt")];
    let survoler = |page: IdPage| {
        b.viser_la_page(1, page);
        b.hote.entree(None);
        assert_eq!(b.survoler(&fichiers()), EffetsDepot::LIEN);
    };
    let annoncee = [(IdPage::jeux(), sources)];
    let rien = Issue::ParRecif(EffetsDepot::AUCUN);
    // La source garde ce qu'elle a donné.
    survoler(IdPage::jeux());
    assert_eq!(b.deposer(20), rien);
    assert_eq!(b.fenetre.ajouts.take(), annoncee);
    // Une autre page a pris sa place, un dossier, ou plus rien.
    survoler(IdPage::jeux());
    b.viser_la_page(1, IdPage::projets());
    assert_eq!(b.deposer(20), rien);
    assert_eq!(b.fenetre.ajouts.take(), annoncee);
    for effet in [EffetsDepot::COPIE, EffetsDepot::AUCUN] {
        survoler(IdPage::jeux());
        b.viser(1, "A", effet, None);
        assert_eq!(b.deposer(20), rien);
        assert_eq!(b.fenetre.ajouts.take(), annoncee);
        assert!(b.fenetre.remises.borrow().is_empty());
    }
    // Un dossier était annoncé : une page à sa place ne reçoit rien.
    b.viser(1, "A", EffetsDepot::COPIE, None);
    b.hote.entree(None);
    b.survoler(&fichiers());
    b.viser_la_page(1, IdPage::projets());
    assert_eq!(b.deposer(20), rien);
    assert!(b.fenetre.ajouts.borrow().is_empty());
    assert!(b.fenetre.remises.borrow().is_empty());
    // Le pointeur a bougé depuis : c'est ce nouveau point qui compte.
    survoler(IdPage::jeux());
    b.viser_la_page(0, IdPage::projets());
    b.deposer(50);
    assert_eq!(b.fenetre.ajouts.take()[0].0, IdPage::projets());
}

/// Sur leur page, des fiches se rangent : aucun fichier n'est remis, au bouton droit non plus ; parties
/// ailleurs avant d'être lâchées, elles s'y déposent.
#[test]
fn des_fiches_se_rangent_sans_rien_deposer() {
    let b = banc();
    let droit = Touches {
        droit: true,
        ..Touches::default()
    };
    for touches in [Touches::default(), droit] {
        *b.fenetre.preparation.borrow_mut() = Some(Preparation::default());
        let rangement = b.viser_sa_page();
        b.hote.entree(None);
        b.survoler(&fichiers());
        let issue = b.hote.deposer(&fichiers(), 10, 20, touches, PERMIS);
        assert_eq!(issue, Issue::ParRecif(EffetsDepot::LIEN));
        assert_eq!(b.fenetre.rangements.take(), [rangement]);
        assert!(b.fenetre.remises.borrow().is_empty());
    }
    *b.fenetre.preparation.borrow_mut() = Some(Preparation::default());
    b.viser_sa_page();
    b.hote.entree(None);
    b.survoler(&fichiers());
    b.viser(1, "A", EffetsDepot::COPIE, None);
    (b.hote).deposer(&fichiers(), 10, 20, Touches::default(), PERMIS);
    assert!(b.fenetre.rangements.borrow().is_empty());
    assert_eq!(b.fenetre.remises.borrow().len(), 1);
    // Le nom saisi est refusé : rien ne se range.
    b.viser_sa_page();
    b.hote.entree(None);
    let issue = (b.hote).deposer(&fichiers(), 10, 20, Touches::default(), PERMIS);
    assert_eq!(issue, Issue::ParRecif(EffetsDepot::AUCUN));
    assert!(b.fenetre.rangements.borrow().is_empty());
}

#[test]
fn une_fin_pendant_l_emprunt_attend_sa_liberation() {
    let b = banc();
    b.hote.entree(None);
    b.viser(1, "A", EffetsDepot::COPIE, None);
    b.survoler(&fichiers());
    assert!(b.hote.glisse.borrow().charge.is_some());
    // Une sortie et un dépôt qui trouvent le glissé pris : le dépôt est refusé, et la fin se
    // fait à la libération.
    b.hote.avec_glisse(|_| {
        b.hote.sortie();
        let issue = b
            .hote
            .deposer(&fichiers(), 10, 20, Touches::default(), PERMIS);
        assert_eq!(issue, Issue::ParRecif(EffetsDepot::AUCUN));
        assert!(b.hote.fin_en_attente.get());
    });
    assert!(!b.hote.fin_en_attente.get());
    assert!(b.hote.glisse.borrow().charge.is_none());
    assert_eq!(b.fenetre.aspects.borrow().last(), Some(&CibleUi::default()));
    assert!(b.fenetre.remises.borrow().is_empty());
}

#[test]
fn le_defilement_s_arrete_a_la_sortie_et_sans_fenetre() {
    let b = banc();
    b.hote.entree(None);
    b.viser(1, "A", EffetsDepot::COPIE, Some(Defilement::Bas));
    b.survoler(&fichiers());
    assert!(b.hote.minuterie.running());
    // Le tic avance la liste, puis revise ce qui est visé.
    b.hote.defiler();
    assert_eq!(*b.fenetre.pas.borrow(), [(Cote::Premier, Defilement::Bas)]);
    assert!(b.hote.minuterie.running());
    b.hote.sortie();
    assert!(!b.hote.minuterie.running());

    // Hors de la bande, il s'arrête aussi.
    b.hote.entree(None);
    b.survoler(&fichiers());
    assert!(b.hote.minuterie.running());
    b.viser(1, "A", EffetsDepot::COPIE, None);
    b.survoler(&fichiers());
    assert!(!b.hote.minuterie.running());

    // La fenêtre détruite en plein glissé : le tic suivant l'arrête.
    b.viser(1, "A", EffetsDepot::COPIE, Some(Defilement::Haut));
    b.survoler(&fichiers());
    assert!(b.hote.minuterie.running());
    b.fenetre.partie.set(true);
    b.hote.defiler();
    assert!(!b.hote.minuterie.running());
}

#[test]
fn defiler_vise_le_panneau_sous_le_pointeur() {
    let b = banc();
    b.hote.entree(None);
    b.viser_en(
        Cote::Second,
        1,
        "A",
        EffetsDepot::COPIE,
        Some(Defilement::Bas),
    );
    b.survoler(&fichiers());
    let marque = b.fenetre.aspects.borrow().last().cloned().unwrap();
    assert_eq!(marque.cote, CoteUi::Second);
    b.hote.defiler();
    // Le pointeur passe dans l'autre panneau : c'est lui qui défile au tic suivant.
    b.viser(1, "B", EffetsDepot::COPIE, Some(Defilement::Haut));
    b.survoler(&fichiers());
    b.hote.defiler();
    assert_eq!(
        *b.fenetre.pas.borrow(),
        [
            (Cote::Second, Defilement::Bas),
            (Cote::Premier, Defilement::Haut)
        ]
    );
}

#[test]
fn la_liste_ne_defile_plus_pendant_que_le_shell_depose() {
    // Le dépôt tombe dans une bande de défilement : la minuterie est arrêtée avant que la
    // cible du shell n'écrive (elle pompe des messages, où un tic ferait défiler la liste).
    let b = banc();
    let hote = Rc::downgrade(&b.hote);
    let tournait = Rc::new(Cell::new(None));
    let vu = tournait.clone();
    *b.reglage.pendant_le_depot.borrow_mut() = Some(Box::new(move || {
        vu.set(Some(hote.upgrade().unwrap().minuterie.running()));
    }));
    *b.fenetre.preparation.borrow_mut() = Some(Preparation::default());
    let texte = donnees_de_texte("une image");
    b.hote.entree(None);
    b.viser(1, "A", EffetsDepot::AUCUN, Some(Defilement::Bas));
    b.survoler(&texte);
    assert!(b.hote.minuterie.running());
    let issue = b.hote.deposer(&texte, 10, 20, Touches::default(), PERMIS);
    assert_eq!(issue, Issue::ParLeShell(EffetsDepot::COPIE));
    assert_eq!(
        tournait.get(),
        Some(false),
        "la liste défilait pendant le dépôt"
    );
    assert!(!b.hote.minuterie.running());
}

#[test]
fn le_tic_ne_demande_rien_au_shell() {
    let b = banc();
    let texte = donnees_de_texte("une image");
    b.hote.entree(None);
    b.viser(1, "A", EffetsDepot::AUCUN, Some(Defilement::Bas));
    b.survoler(&texte);
    b.hote.defiler();
    // Le même dossier : l'effet gardé ; un autre : rien avant le survol suivant d'OLE.
    assert_eq!(b.fenetre.aspects.borrow().last(), Some(&ligne(1)));
    b.viser(2, "B", EffetsDepot::AUCUN, Some(Defilement::Bas));
    b.hote.defiler();
    assert_eq!(b.fenetre.aspects.borrow().last(), Some(&CibleUi::default()));
    assert_eq!(b.journal(), ["entrer A"]);
}

#[test]
fn un_depot_refuse_par_la_fenetre_ne_remet_rien() {
    // La boîte de confirmation ouverte, ou le nom saisi refusé : la fenêtre ne se prépare pas.
    let b = banc();
    b.hote.entree(None);
    b.viser(1, "A", EffetsDepot::COPIE, None);
    b.survoler(&fichiers());
    let issue = b
        .hote
        .deposer(&fichiers(), 10, 20, Touches::default(), PERMIS);
    assert_eq!(issue, Issue::ParRecif(EffetsDepot::AUCUN));
    assert!(b.fenetre.remises.borrow().is_empty());
    assert_eq!(b.fenetre.aspects.borrow().last(), Some(&CibleUi::default()));
}

#[test]
fn un_renommage_valide_passe_avant_le_depot() {
    let b = banc();
    let renommage = || ARenommer {
        origine: 1.into(),
        chemin: PathBuf::from(r"C:\b\n.txt"),
        nom: "m.txt".into(),
        resultat: false,
    };
    let preparee = || Preparation {
        origine: 1.into(),
        renommage: Some(renommage().into()),
    };

    // Des fichiers : remis avec le renommage, que le chantier fait passer d'abord.
    *b.fenetre.preparation.borrow_mut() = Some(preparee());
    b.hote.entree(None);
    b.viser(1, "A", EffetsDepot::COPIE, None);
    let issue = b
        .hote
        .deposer(&fichiers(), 10, 20, Touches::default(), PERMIS);
    assert_eq!(issue, Issue::ParRecif(EffetsDepot::COPIE));
    assert_eq!(
        *b.fenetre.remises.borrow(),
        [(
            preparee(),
            vec![PathBuf::from(r"Z:\a\x.txt")],
            dossier("A"),
            EffetsDepot::COPIE,
            None
        )]
    );

    // D'autres données : le shell ne peut pas attendre ; refusé, avec un avis, et le
    // renommage se fait quand même.
    *b.fenetre.preparation.borrow_mut() = Some(preparee());
    let texte = donnees_de_texte("une image");
    b.hote.entree(None);
    let issue = b.hote.deposer(&texte, 10, 20, Touches::default(), PERMIS);
    assert_eq!(issue, Issue::ParRecif(EffetsDepot::AUCUN));
    assert_eq!(
        *b.fenetre.refus.borrow(),
        [(preparee(), DEPOSER_APRES_LE_RENOMMAGE)]
    );
    assert_eq!(b.journal(), ["entrer A", "quitter A"]);
}

#[test]
fn un_glisse_de_recif_se_distingue_de_celui_d_un_autre() {
    let b = banc();
    let autre = fichiers_d_un_autre(&[PathBuf::from(r"Z:\a\x.txt")]);
    for donnees in [fichiers(), autre] {
        *b.fenetre.preparation.borrow_mut() = Some(Preparation::default());
        b.hote.entree(None);
        b.viser(1, "A", EffetsDepot::COPIE, None);
        b.hote.deposer(&donnees, 10, 20, Touches::default(), PERMIS);
    }
    assert_eq!(*b.fenetre.d_ailleurs.borrow(), [false, true]);
}

/// Des éléments distants : une copie dans un dossier, Maj comprise, et rien ailleurs. Un objet de Récif sans rien qui glisse est
/// d'une autre instance : refusé.
#[test]
fn des_elements_distants_se_copient_dans_un_dossier() {
    let distants = Distants {
        annonces: false,
        incomplets: false,
        pour_deplacer: false,
        de: LieuDistant {
            hote: Hote::Serveur(Alias::new("alpha").unwrap()),
            chemin: CheminDistant::new("/srv").unwrap(),
        },
        elements: vec![(NomDistant::new("a").unwrap(), Genre::Fichier)],
    };
    let b = banc();
    let donnees = donnees_a_glisser(&[], &["a".into()]).unwrap();
    let maj = Touches {
        maj: true,
        ..Touches::default()
    };
    let lacher = |touches, permis| {
        *b.fenetre.preparation.borrow_mut() = Some(Preparation::default());
        b.hote.entree(None);
        (b.hote).deposer(&donnees, 10, 20, touches, permis)
    };
    let refus = Issue::ParRecif(EffetsDepot::AUCUN);
    b.viser(1, "A", EffetsDepot::AUCUN, None);
    assert_eq!(
        lacher(Touches::default(), PERMIS),
        refus,
        "d'une autre instance"
    );

    ordre::noter_les_distants(distants.clone());
    for touches in [Touches::default(), maj] {
        let issue = lacher(touches, PERMIS);
        assert_eq!(issue, Issue::ParRecif(EffetsDepot::COPIE));
        let rapports = b.fenetre.rapports.take();
        assert_eq!(rapports, [(Rc::new(distants.clone()), dossier("A"))]);
    }
    assert_eq!(lacher(maj, EffetsDepot::DEPLACEMENT), refus);
    b.viser_la_page(0, IdPage::projets());
    assert_eq!(lacher(Touches::default(), EffetsDepot::COPIE), refus);
    ordre::oublier();
    b.viser(1, "A", EffetsDepot::COPIE, None);
    assert_eq!(lacher(Touches::default(), PERMIS), refus, "fini");
    assert!(b.fenetre.rapports.borrow().is_empty() && b.fenetre.ajouts.borrow().is_empty());
    assert_eq!(b.journal(), [""; 0], "le shell n'y est pour rien");
}

#[test]
fn au_bouton_droit_le_menu_propose_le_depot() {
    let b = banc();
    *b.fenetre.preparation.borrow_mut() = Some(Preparation::default());
    b.hote.entree(None);
    b.viser(1, "A", EffetsDepot::DEPLACEMENT, None);
    let droit = Touches {
        droit: true,
        ..Touches::default()
    };
    let issue = b.hote.deposer(&fichiers(), 10, 20, droit, PERMIS);
    // Rien n'est fait avant le choix : la source n'efface rien.
    assert_eq!(issue, Issue::ParRecif(EffetsDepot::AUCUN));
    let remises = b.fenetre.remises.borrow();
    let (_, _, _, defaut, menu) = &remises[0];
    assert_eq!(*defaut, EffetsDepot::DEPLACEMENT);
    assert_eq!(
        menu.as_deref(),
        Some([EffetsDepot::DEPLACEMENT, EffetsDepot::COPIE].as_slice())
    );
}
