//! La mise à jour de Récif, vue de l'appli (R3000 à R3003) : ce qu'elle fait seule, ce que l'interface en montre
//! ([`vue`], [`bouton`], par `liaison::mise_a_jour`) et les deux gestes de l'utilisateur ([`Demande`]). Le reste est dans
//! `recif-pose`.
//!
//! Tout vit sur le fil de l'interface, sauf ce qui touche au réseau ou au disque, qui part sur un ouvrier. Seul un Récif
//! installé a une mise à jour ; seule une version publiée la cherche.

mod ici;
mod veilleur;

use std::cell::RefCell;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

pub use recif_pose::Version;
use recif_pose::attente::Occasion;
use recif_pose::epreuve::{self, Avis, FENETRE, VECU};
use recif_pose::manifeste::{Fichier, Refus};
use recif_pose::monde::APRES_POSE;
use recif_pose::source::{DEPOT, Offre, encore_proposee, page_de_telechargement};
use recif_pose::veilleur::{self as pose, Empechement};
use recif_pose::{
    Attente, Lieux, Panne, Prete, Reprise, Situation, Source, peut_se_faire, reprendre,
};
use recif_sys::instance::{self, Recepteur};
use recif_sys::systeme;
use slint::{Timer, TimerMode};

use crate::actions::chantier::avec_chantier;
use crate::ailleurs::ouverts;
use crate::exterieur::{self, Exterieur};
use crate::incidents::{signaler, sur_la_boucle};
use crate::lancement::Lancement;
use crate::vie::nom::NOM;
use crate::vie::{self, dire_des_que_possible, dire_des_que_possible_puis};
use crate::{journal, liaison, lien, ouvriers};
use ici::Ici;
pub use ici::actuelle;
use veilleur::{Suite, Veilleur};

pub use veilleur::{POSER, Travail};

/// Après le départ, puis entre deux recherches (R3000).
const PREMIERE: Duration = Duration::from_secs(60);
const ENTRE_DEUX: Duration = Duration::from_secs(12 * 60 * 60);
/// Une version prête attend le bon moment, regardé à ce rythme.
const REGARD: Duration = Duration::from_secs(60);

const MIS_A_JOUR: &str = "Récif a été mis à jour";
const PAS_PU_REDEMARRER: &str = "Récif n'a pas pu redémarrer. Réessaie dans un moment.";

/// Où en est la mise à jour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Etat {
    /// Ce Récif ne se met pas à jour : compilé ici, lancé hors du dossier où il s'installe, ou sous un autre nom.
    Eteinte,
    /// Il ne s'est encore rien passé.
    PasEncore,
    AJour,
    Cherche,
    Telecharge(Version),
    /// « Récif x.y.z est prêt » : voir [`bouton`].
    Prete(Version),
    /// Récif va s'arrêter et revenir.
    Echange(Version),
    /// Elle a été essayée ici et n'a pas tenu : elle ne reviendra pas.
    Refusee(Version),
    HorsLigne,
    /// Récif ne peut pas écrire dans son dossier : à télécharger à la main ([`page`]).
    SansEcriture,
    /// Elle était prête, et ne s'est pas installée : il n'en reste rien.
    Manquee(Version),
    /// Autre chose ; la phrase se montre telle quelle.
    Empechee(String),
}

/// Ce que l'interface montre.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vue {
    pub etat: Etat,
    /// La dernière recherche qui a eu sa réponse.
    pub derniere: Option<SystemTime>,
    /// Celle qui attend de s'installer : elle reste là pendant qu'une autre se cherche.
    pub prete: Option<Version>,
    /// Ce qu'a donné le dernier « Redémarrer Récif », s'il n'a rien changé ; jusqu'au prochain état.
    pub reponse: Option<String>,
}

/// Ce que l'utilisateur demande.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Demande {
    /// « Chercher maintenant ». Sans effet pendant une recherche ou un échange.
    Chercher,
    /// « Redémarrer Récif » : l'échange, puis les fenêtres reviennent. Sans effet si [`bouton`] est éteint.
    Redemarrer,
}

struct Suivi {
    ici: Ici,
    recherches: Timer,
    regard: Timer,
    /// Les minutes vécues, une à une : un PC en veille n'en compte qu'une.
    vecu: Timer,
}

thread_local! {
    static VUE: RefCell<Vue> = const {
        RefCell::new(Vue {
            etat: Etat::Eteinte,
            derniere: None,
            prete: None,
            reponse: None,
        })
    };
    /// Aucun hors de l'instance installée.
    static SUIVI: RefCell<Option<Suivi>> = const { RefCell::new(None) };
}

/// Ce Récif vient d'être lancé par un veilleur : il ne recommence pas l'échange aussitôt.
static APRES: AtomicBool = AtomicBool::new(false);
/// Une épreuve est en cours, ou va commencer : pas d'autre échange.
static EPREUVE: AtomicBool = AtomicBool::new(false);
/// Aucune fenêtre de cette version n'a encore tenu : la prochaine se suit.
static A_VOIR: AtomicBool = AtomicBool::new(false);

/// La page où prendre Récif à la main.
pub fn page() -> String {
    page_de_telechargement()
}

/// L'adresse du code de Récif, sans son « https:// ».
pub fn depot() -> String {
    format!("github.com/{DEPOT}")
}

/// La page de ce que cette version a de neuf.
pub fn nouveautes(version: Version) -> String {
    format!("https://{}/releases/tag/v{version}", depot())
}

/// Ce que l'interface montre maintenant.
pub fn vue() -> Vue {
    VUE.with_borrow(Vue::clone)
}

/// L'interface montrera cela, et rien ne se cherche : pour un essai ou un rendu.
pub fn poser(vue: Vue) {
    VUE.set(vue);
    liaison::mise_a_jour_changee();
}

/// « Redémarrer Récif » : allumé, ou éteint pour cette raison, qui se montre telle quelle. À relire quand le bouton se
/// montre et chaque fois que l'interface change.
pub fn bouton() -> Result<(), String> {
    match vue().etat {
        Etat::Cherche | Etat::Telecharge(_) => Err("Récif cherche une version plus récente".into()),
        Etat::Echange(_) => Err("Récif va redémarrer".into()),
        _ => peut_se_faire(&situation(Occasion::Clic)).map_err(|attente| attente.to_string()),
    }
}

/// Le vrai geste, par `Exterieur::mettre_a_jour`.
pub fn faire(demande: Demande) {
    match demande {
        Demande::Chercher => chercher(),
        Demande::Redemarrer => echanger(Occasion::Clic),
    }
}

/// Ce que Récif fait, une fois ce qui restait d'une mise à jour réglé.
pub enum Depart {
    /// Démarrer ; avec la main, si elle est déjà prise.
    Continuer(Option<Recepteur>),
    /// Un veilleur prend la suite.
    Sortir,
}

/// À appeler tout au début, avant que Récif lise ou écrive quoi que ce soit de l'utilisateur. La main se garde d'un bout à
/// l'autre : ce qu'il demande entre-temps passe avant la mise à jour.
pub fn au_depart(lancement: &Lancement) -> Depart {
    // SAFETY: sur Windows, l'environnement se change sans condition. Les programmes que Récif lancera n'en hériteront pas.
    let apres = std::env::var_os(APRES_POSE).is_some();
    unsafe { std::env::remove_var(APRES_POSE) };
    APRES.store(apres, Ordering::Relaxed);
    let ouvrir = match lancement {
        Lancement::Fond => false,
        Lancement::Ouvrir(_) => true,
        _ => return Depart::Continuer(None),
    };
    let Some(ici) = Ici::trouver() else {
        return Depart::Continuer(None);
    };
    let seul = !ouvrir && !apres && ici.cherche() && !systeme::est_administrateur();
    regler(ici, ouvrir, seul, |ici, version, abandonne| {
        preparer_l_echange(ici, version, false, abandonne)
            .inspect_err(|quoi| {
                let quoi = quoi.as_ref().map(Empechement::to_string);
                let quoi = quoi.unwrap_or("le moment a passé".into());
                journal::avertissement(format_args!("La mise à jour attendra : {quoi}"));
            })
            .ok()
    })
}

/// Répare ce qui doit l'être, puis `prepare` l'échange, si Récif peut le faire de lui-même (`seul`) et si c'est le moment.
/// `ouvrir` : ce départ montrera une fenêtre.
fn regler(
    ici: Ici,
    ouvrir: bool,
    seul: bool,
    preparer: impl FnOnce(&Ici, Version, &AtomicBool) -> Option<Veilleur> + Send + 'static,
) -> Depart {
    let a_poser = seul.then(|| a_poser_seul(&ici.lieux)).flatten();
    if !recif_pose::reprise::a_faire(&ici.lieux) && a_poser.is_none() {
        return Depart::Continuer(None);
    }
    // Un Récif tourne déjà : c'est lui qui répare et qui échange, ou son veilleur.
    let Ok(Some(main)) = instance::prendre(&ici.instance) else {
        return Depart::Continuer(None);
    };
    let veilleur = match reprendre(&ici.lieux) {
        Reprise::Sortir => {
            journal::info("La version d'avant revient : ce Récif lui laisse la place");
            return Depart::Sortir;
        }
        Reprise::Revenir => {
            journal::avertissement("Cette version ne tient pas : celle d'avant revient");
            // Une fenêtre demandée entre-temps s'ouvrira dans celle d'avant.
            let revenue = Veilleur::revenir(&ici, || {
                main.porte().fermer();
                ouvrir || main.a_une_demande()
            });
            match revenue {
                Ok(veilleur) => Some(veilleur),
                Err(erreur) => {
                    journal::avertissement(format_args!(
                        "La version d'avant ne peut pas revenir : {erreur}"
                    ));
                    recif_pose::reprise::rester(&ici.lieux);
                    main.porte().rouvrir();
                    None
                }
            }
        }
        reprise => {
            match reprise {
                Reprise::Finie(version) => journal::info(format_args!(
                    "Mise à jour coupée, finie : version {version}"
                )),
                Reprise::Defaite(version) => journal::info(format_args!(
                    "Mise à jour coupée, défaite : version {version}"
                )),
                _ => {}
            }
            if ouvrir && let Err(erreur) = epreuve::fenetre_montree(&ici.lieux) {
                journal::avertissement(format_args!(
                    "La première fenêtre ne s'est pas notée : {erreur}"
                ));
            }
            a_poser
                .filter(|_| epreuve::est_finie(&ici.lieux))
                .and_then(|version| {
                    en_tenant_la_main(&main, move |abandonne| preparer(&ici, version, abandonne))
                })
        }
    };
    let Some(_attend) = veilleur else {
        return Depart::Continuer(Some(main));
    };
    veilleur::laisser_partir();
    journal::info("Un veilleur prend la suite");
    Depart::Sortir
}

/// La version prête, si elle peut s'essayer sans qu'on le demande.
fn a_poser_seul(lieux: &recif_pose::Lieux) -> Option<Version> {
    let version = Prete::retrouver(lieux)?.version;
    epreuve::peut_s_essayer(lieux, version, SystemTime::now()).then_some(version)
}

/// Fait `preparer` sur un autre fil, en tenant la main. Si l'on demande quelque chose à Récif avant la fin, plus rien ne se
/// prépare (le drapeau se lève), et ce Récif servira la demande. Sinon la porte est fermée : le lancement suivant prendra
/// la main une fois celle-ci rendue.
fn en_tenant_la_main<T: Send + 'static>(
    main: &Recepteur,
    preparer: impl FnOnce(&AtomicBool) -> Option<T> + Send + 'static,
) -> Option<T> {
    let abandonne = Arc::new(AtomicBool::new(false));
    let (rendre, issue) = mpsc::channel();
    let drapeau = abandonne.clone();
    // Rendu trop tard, ce qu'il a préparé se perd avec le message.
    sur_un_ouvrier("recif-maj-depart", move || {
        let _ = rendre.send(preparer(&drapeau));
    });
    let prete = loop {
        if main.a_une_demande() {
            break None;
        }
        match issue.recv_timeout(Duration::from_millis(25)) {
            Ok(prete) => break prete,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break None,
        }
    };
    main.porte().fermer();
    let prete = prete.filter(|_| !main.a_une_demande());
    if prete.is_none() {
        abandonne.store(true, Ordering::Relaxed);
        main.porte().rouvrir();
    }
    prete
}

/// Tout ce qui se fait pendant que Récif tourne encore ; rendu, le veilleur n'attend plus que sa fin. En erreur, ce qui
/// empêche, ou rien si seul le moment manquait. Sur un ouvrier : cela lit le réseau et le disque.
fn preparer_l_echange(
    ici: &Ici,
    version: Version,
    ouvrir: bool,
    abandonne: &AtomicBool,
) -> Result<Veilleur, Option<Empechement>> {
    let lieux = &ici.lieux;
    // Ce Récif peut être né d'un veilleur, qui a commencé son épreuve après son départ (R3119).
    if epreuve::en_cours(lieux) {
        return Err(None);
    }
    if let Some(Ok(source)) = ici.source()
        && !encore_proposee(&*source, lieux, version)
    {
        journal::info(format_args!(
            "Mise à jour : la version {version} n'est plus proposée, elle s'efface"
        ));
        return Err(None);
    }
    if abandonne.load(Ordering::Relaxed) {
        return Err(None);
    }
    let veilleur = Veilleur::poser(ici, ouvrir).inspect_err(|quoi| {
        pose::noter_l_empechement(lieux, version, quoi);
    })?;
    match veilleur.attendre(abandonne) {
        Suite::Partir => Ok(veilleur),
        Suite::Rester => Err(None),
    }
}

/// Personne ne pose ni ne répare Récif tant que ce qui est rendu vit ; attend un peu celui qui le ferait.
pub fn tenir_l_installation() -> std::io::Result<impl Sized> {
    let absent = || std::io::Error::other("ce Récif n'est pas celui qui est installé");
    let ici = Ici::trouver().ok_or_else(absent)?;
    for _ in 0..300 {
        if let Some(tenue) = pose::tenir(&ici.lieux) {
            return Ok(tenue);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(std::io::Error::other(Empechement::DejaEnCours.to_string()))
}

/// La porte et le clic droit suivent la version installée (R3010). Une instance d'essai n'y touche pas. Sur un ouvrier : cela
/// lit et écrit le disque, le registre et les paquets de Windows.
fn renouveler_le_lien(ici: &Ici) {
    if ici.instance == NOM {
        // Un échec est déjà au journal, et se retentera au prochain lancement.
        let _ = lien::installation::apres_la_mise_a_jour();
    }
}

/// L'instance a la main et a lu son état : le reste se fait quand sa boucle tourne.
pub fn demarrer() {
    let Some(ici) = Ici::trouver() else {
        return;
    };
    let cherche = ici.cherche();
    let etat = if cherche {
        Etat::PasEncore
    } else {
        Etat::Eteinte
    };
    // Lancé par un veilleur, il a une épreuve qui commencera après lui.
    EPREUVE.store(!epreuve::est_finie(&ici.lieux), Ordering::Relaxed);
    A_VOIR.store(epreuve::attend_une_fenetre(&ici.lieux), Ordering::Relaxed);
    VUE.with_borrow_mut(|vue| vue.etat = etat);
    SUIVI.set(Some(Suivi {
        ici: ici.clone(),
        recherches: Timer::default(),
        regard: Timer::default(),
        vecu: Timer::default(),
    }));
    Timer::single_shot(Duration::ZERO, move || {
        let a_dire = ici.clone();
        sur_un_ouvrier("recif-maj-vie", move || {
            if let Err(erreur) = epreuve::je_vis(&a_dire.lieux) {
                signaler(format_args!(
                    "Le veilleur ne saura pas que Récif vit : {erreur}"
                ));
            }
            let avis = epreuve::avis(&a_dire.lieux);
            // Aussi après une épreuve finie : un fichier que Windows tenait se reprend au lancement suivant.
            if epreuve::est_finie(&a_dire.lieux) {
                renouveler_le_lien(&a_dire);
            }
            let prete = cherche.then(|| Prete::retrouver(&a_dire.lieux)).flatten();
            sur_la_boucle(
                || "la mise à jour prête",
                move || {
                    if let Some(avis) = avis {
                        dire(avis, a_dire.lieux);
                    }
                    if let Some(prete) = prete {
                        est_prete(prete.version);
                    }
                },
            );
        });
    });
    if EPREUVE.load(Ordering::Relaxed) {
        let minutes = std::cell::Cell::new(0);
        avec(|suivi| {
            suivi.vecu.start(TimerMode::Repeated, REGARD, move || {
                minutes.set(minutes.get() + 1);
                if REGARD * minutes.get() >= VECU {
                    a_vecu();
                }
            });
        });
    }
    if cherche {
        let premiere = match ici::fausse_release() {
            Some(_) => Duration::ZERO,
            None => PREMIERE,
        };
        Timer::single_shot(premiere, chercher);
        avec(|suivi| {
            suivi
                .recherches
                .start(TimerMode::Repeated, ENTRE_DEUX, chercher)
        });
    }
}

/// Le veilleur a pu commencer l'épreuve après le départ : elle se cherche au bout du compte.
fn a_vecu() {
    avec(|suivi| {
        suivi.vecu.stop();
        let ici = suivi.ici.clone();
        sur_un_ouvrier("recif-maj-epreuve", move || {
            let issue = epreuve::eprouvee(&ici.lieux);
            EPREUVE.store(!epreuve::est_finie(&ici.lieux), Ordering::Relaxed);
            sur_la_boucle(|| "la fin de l'épreuve", liaison::mise_a_jour_changee);
            match issue {
                Ok(true) => {
                    journal::info("Cette version a fait ses preuves");
                    renouveler_le_lien(&ici);
                }
                Ok(false) => {}
                Err(erreur) => signaler(format_args!(
                    "La fin de l'épreuve ne s'est pas notée : {erreur}"
                )),
            }
        });
    });
}

/// Une fenêtre se montre : tant qu'aucune n'a tenu, la version d'avant se garde, et tomber maintenant la ramène.
pub fn fenetre_montree() {
    if A_VOIR.swap(false, Ordering::Relaxed) {
        noter_la_fenetre(epreuve::fenetre_montree);
        suivre_la_fenetre(0);
    }
}

fn suivre_la_fenetre(deja: u32) {
    // Le veilleur regarde encore, tout au plus une minute.
    const FOIS: u32 = 12;
    Timer::single_shot(FENETRE, move || {
        if vie::cachees_depuis().is_some() {
            A_VOIR.store(true, Ordering::Relaxed);
            noter_la_fenetre(epreuve::fenetre_cachee);
            return;
        }
        noter_la_fenetre(move |lieux| {
            if !epreuve::fenetre_tenue(lieux)? && deja < FOIS {
                sur_la_boucle(
                    || "la suite d'une première fenêtre",
                    move || suivre_la_fenetre(deja + 1),
                );
            }
            Ok(())
        });
    });
}

fn noter_la_fenetre(
    geste: impl FnOnce(&recif_pose::Lieux) -> std::io::Result<()> + Send + 'static,
) {
    avec(|suivi| {
        let lieux = suivi.ici.lieux.clone();
        sur_un_ouvrier("recif-maj-fenetre", move || {
            if let Err(erreur) = geste(&lieux) {
                signaler(format_args!(
                    "La première fenêtre ne s'est pas notée : {erreur}"
                ));
            }
        });
    });
}

/// Récif s'arrête parce qu'on le lui demande, ou que la session se ferme : ce n'est pas une chute (R3006), ni un accord pour
/// l'échange qu'un veilleur prépare. Une petite écriture, et seulement pendant une épreuve.
pub fn finir() {
    veilleur::renvoyer_celui_qui_attend();
    let lieux = SUIVI.with_borrow(|suivi| Some(suivi.as_ref()?.ici.lieux.clone()));
    let Some(lieux) = lieux else {
        return;
    };
    if let Err(erreur) = epreuve::finie_proprement(&lieux) {
        signaler(format_args!("L'arrêt voulu ne s'est pas noté : {erreur}"));
    }
}

fn avec(action: impl FnOnce(&mut Suivi)) {
    SUIVI.with_borrow_mut(|suivi| {
        if let Some(suivi) = suivi {
            action(suivi);
        }
    });
}

fn changer(etat: Etat) {
    VUE.with_borrow_mut(|vue| {
        vue.etat = etat;
        vue.reponse = None;
    });
    liaison::mise_a_jour_changee();
}

fn sur_un_ouvrier(nom: &str, travail: impl FnOnce() + Send + 'static) -> bool {
    ouvriers::lancer(nom, travail)
        .inspect_err(|erreur| signaler(format_args!("La mise à jour attendra : {erreur}")))
        .is_ok()
}

/// Dit cet avis de `lieux` à la première fenêtre qui se voit, une seule fois.
pub fn dire(avis: Avis, lieux: Lieux) {
    if let Avis::MisAJour(version) = avis
        && version != lieux.actuelle
    {
        // Personne ne l'a lu, puis une autre version a été remise à la main.
        return oublier(lieux);
    }
    dire_des_que_possible_puis(phrase(&avis), move || {
        if let Avis::MisAJour(version) = avis {
            liaison::offrir_les_nouveautes(MIS_A_JOUR, version);
        }
        oublier(lieux);
    });
}

fn phrase(avis: &Avis) -> String {
    match avis {
        Avis::MisAJour(_) => MIS_A_JOUR.to_owned(),
        Avis::Refusee(version) => {
            format!("La version {version} n'a pas démarré ; Récif est revenu à la précédente.")
        }
        Avis::Empechee(version, quoi) => pas_pu(*version, quoi),
    }
}

fn pas_pu(version: Version, quoi: &str) -> String {
    format!("La version {version} n'a pas pu s'installer : {quoi}.")
}

fn oublier(lieux: Lieux) {
    sur_un_ouvrier("recif-maj-avis", move || {
        if let Err(erreur) = epreuve::oublier_l_avis(&lieux) {
            journal::avertissement(format_args!(
                "Mise à jour : son avis reviendra au prochain départ : {erreur}"
            ));
        }
    });
}

/// Une version est prête : elle attend le clic, ou le calme.
fn est_prete(version: Version) {
    VUE.with_borrow_mut(|vue| vue.prete = Some(version));
    avec(|suivi| {
        suivi.regard.start(TimerMode::Repeated, REGARD, || {
            if let Some(depuis) = vie::cachees_depuis() {
                echanger(Occasion::ToutCache(depuis));
            }
        });
    });
    changer(Etat::Prete(version));
}

/// Un seul travail de mise à jour à la fois.
fn occupee() -> bool {
    matches!(
        vue().etat,
        Etat::Cherche | Etat::Telecharge(_) | Etat::Echange(_)
    )
}

fn chercher() {
    let ici = SUIVI.with_borrow(|suivi| Some(suivi.as_ref()?.ici.clone()));
    let Some(ici) = ici.filter(|_| !occupee()) else {
        return;
    };
    if !ici.cherche() {
        return;
    }
    changer(Etat::Cherche);
    let parti = sur_un_ouvrier("recif-maj", move || {
        let trouvee = match ici.source() {
            Some(Ok(source)) => {
                let source = Annoncee {
                    source,
                    version: Mutex::new(None),
                };
                recif_pose::preparer(&source, &ici.lieux)
            }
            Some(Err(panne)) => Err(panne),
            None => Err(Panne::RienDeNeuf),
        };
        sur_la_boucle(
            || "la fin d'une recherche de mise à jour",
            move || recevoir(trouvee),
        );
    });
    if !parti {
        changer(match vue().prete {
            Some(version) => Etat::Prete(version),
            None => Etat::Empechee("le PC est trop occupé".into()),
        });
    }
}

pub(crate) fn recevoir(trouvee: Result<Prete, Panne>) {
    if !matches!(trouvee, Err(Panne::Reseau(_))) {
        VUE.with_borrow_mut(|vue| vue.derniere = Some(SystemTime::now()));
    }
    match &trouvee {
        Ok(prete) => journal::info(format_args!(
            "Mise à jour : la version {} est prête",
            prete.version
        )),
        Err(Panne::RienDeNeuf) => journal::info("Mise à jour : rien de neuf"),
        Err(panne) => journal::avertissement(format_args!("Mise à jour : {panne}")),
    }
    match (trouvee, vue().prete) {
        (Ok(prete), _) => est_prete(prete.version),
        // Celle d'avant attend toujours : rien ne s'est perdu.
        (Err(Panne::Reseau(_)), Some(version)) => changer(Etat::Prete(version)),
        (Err(panne), _) => {
            plus_de_prete();
            changer(apres_la_panne(panne));
        }
    }
}

fn plus_de_prete() {
    VUE.with_borrow_mut(|vue| vue.prete = None);
    avec(|suivi| suivi.regard.stop());
}

fn apres_la_panne(panne: Panne) -> Etat {
    match panne {
        Panne::RienDeNeuf | Panne::Refusee(Refus::PasPlusRecente(_)) => Etat::AJour,
        Panne::DejaRefusee(version) => Etat::Refusee(version),
        Panne::Reseau(_) => Etat::HorsLigne,
        autre => Etat::Empechee(autre.en_clair().into()),
    }
}

/// Dit à l'interface qu'un téléchargement a commencé.
struct Annoncee {
    source: Box<dyn Source>,
    version: Mutex<Option<Version>>,
}

impl Source for Annoncee {
    fn derniere(&self, actuelle: Version) -> Result<Option<Offre>, Panne> {
        self.source.derniere(actuelle)
    }

    fn prendre(&self, version: Version, quoi: &Fichier, vers: &mut dyn Write) -> Result<(), Panne> {
        let deja = self
            .version
            .lock()
            .is_ok_and(|mut dite| dite.replace(version).is_some());
        if !deja {
            sur_la_boucle(
                || "un téléchargement qui commence",
                move || changer(Etat::Telecharge(version)),
            );
        }
        self.source.prendre(version, quoi, vers)
    }
}

/// Tout ce qui retient un échange, relevé d'un coup sur le fil de l'interface.
pub(crate) fn situation(occasion: Occasion) -> Situation {
    let (renommage, boite) = liaison::saisies_ouvertes();
    Situation {
        occasion,
        // Le chantier pris à l'instant travaille.
        operation: avec_chantier(|chantier| chantier.occupe()).unwrap_or(true)
            || liaison::actions::suites_en_attente(),
        fiche_en_route: ouverts::une_fiche_s_ecrit(),
        a_renvoyer: ouverts::reste_a_renvoyer(),
        coupes: avec_chantier(|chantier| chantier.a_des_coupes()).unwrap_or(true),
        renommage,
        boite,
        plein_ecran: occasion != Occasion::Clic && exterieur::avec(Exterieur::ecran_pris),
        en_epreuve: EPREUVE.load(Ordering::Relaxed),
    }
}

/// Fait l'échange si c'est le moment : un veilleur prépare tout, puis Récif s'arrête.
fn echanger(occasion: Occasion) {
    let ici = SUIVI.with_borrow(|suivi| Some(suivi.as_ref()?.ici.clone()));
    let Some((ici, version)) = ici.zip(vue().prete).filter(|_| !occupee()) else {
        return;
    };
    if let Err(attente) = peut_se_faire(&situation(occasion)) {
        if occasion == Occasion::Clic {
            journal::info(format_args!("Mise à jour : pas maintenant ({attente})"));
        }
        return;
    }
    let ouvrir = occasion == Occasion::Clic;
    // Avec ces droits, l'échange lirait des dossiers que tout programme de l'utilisateur peut écrire : il faut le demander.
    if !ouvrir && systeme::est_administrateur() {
        return;
    }
    changer(Etat::Echange(version));
    let manquee = Manquee {
        version,
        clic: ouvrir,
        quoi: None,
        attente: None,
        avis: None,
        encore: Some(version),
        suspendre: false,
    };
    let (sans_ouvrier, a_dire) = (manquee.clone(), ici.lieux.clone());
    let parti = sur_un_ouvrier("recif-maj-echange", move || {
        let lieux = ici.lieux.clone();
        let rates = epreuve::essais_rates(&lieux, version);
        let trop_tot = !ouvrir && a_poser_seul(&lieux).is_none();
        let rester = move |quoi: Option<Empechement>, attente: Option<Attente>| {
            // Le veilleur a dit pourquoi au journal, et dans un avis si l'utilisateur doit le savoir.
            let refuse = epreuve::essais_rates(&lieux, version) != rates
                || epreuve::est_refusee(&lieux, version);
            let avis = refuse.then(|| epreuve::avis(&lieux)).flatten();
            let encore = Prete::retrouver(&lieux).map(|prete| prete.version);
            let manquee = Manquee {
                quoi,
                attente,
                avis,
                encore,
                suspendre: refuse || trop_tot,
                ..manquee
            };
            sur_la_boucle(
                || "un échange qui n'a pas eu lieu",
                move || pas_echangee(manquee, lieux),
            );
        };
        if trop_tot {
            return rester(None, None);
        }
        let jamais = AtomicBool::new(false);
        let veilleur = match preparer_l_echange(&ici, version, ouvrir, &jamais) {
            Ok(veilleur) => veilleur,
            Err(quoi) => return rester(quoi, None),
        };
        // Du temps a passé : le moment se regarde de nouveau, et l'arrêt part dans le même tour.
        let (dire, refus) = std::sync::mpsc::channel();
        sur_la_boucle(
            || "l'arrêt pour la mise à jour",
            move || {
                let mut occasion = occasion;
                if let Occasion::ToutCache(_) = occasion {
                    occasion = vie::cachees_depuis().map_or(Occasion::Rien, Occasion::ToutCache);
                }
                let moment = peut_se_faire(&situation(occasion));
                let _ = dire.send(moment);
                if moment.is_ok() {
                    // Avant l'arrêt, qui renverrait le veilleur.
                    veilleur::laisser_partir();
                    journal::info("Récif s'arrête pour sa mise à jour");
                    vie::quitter();
                }
            },
        );
        // Sinon une opération est née entre-temps, et le veilleur est renvoyé.
        let attente = match refus.recv() {
            Ok(Ok(())) => {
                veilleur.attendre_la_fin();
                None
            }
            Ok(Err(attente)) => Some(attente),
            Err(_) => None,
        };
        drop(veilleur);
        rester(None, attente);
    });
    if !parti {
        pas_echangee(sans_ouvrier, a_dire);
    }
}

/// Un échange qui n'a pas eu lieu.
#[derive(Clone, Debug)]
pub(crate) struct Manquee {
    pub version: Version,
    /// L'utilisateur l'a demandé : il doit voir ce qui s'est passé.
    pub clic: bool,
    pub quoi: Option<Empechement>,
    /// Ce qui a commencé pendant la préparation, et retient le redémarrage.
    pub attente: Option<Attente>,
    /// Ce que le veilleur, ou la préparation, a laissé à dire.
    pub avis: Option<Avis>,
    /// La version prête l'est toujours.
    pub encore: Option<Version>,
    /// Le PC a refusé, et non le moment ; recommencer chaque minute recopierait tout pour rien. Seuls le clic, la recherche
    /// suivante ou le prochain départ réessaieront.
    pub suspendre: bool,
}

impl Manquee {
    /// Après un clic, ce qui se dit quand aucun avis n'est à lire.
    fn en_clair(&self) -> String {
        let version = self.version;
        match (&self.quoi, self.attente) {
            (Some(quoi), _) => pas_pu(version, quoi.en_clair()),
            (None, Some(attente)) => attente.to_string(),
            (None, None) if self.encore.is_none() => {
                format!("La version {version} n'est plus proposée. Récif en cherchera une autre.")
            }
            (None, None) => PAS_PU_REDEMARRER.into(),
        }
    }

    /// La même chose sous « Redémarrer Récif », dans « À propos ». Ce qui retient s'y lit déjà, tant que cela dure.
    fn reponse(&self) -> Option<String> {
        let dit = match &self.avis {
            _ if !self.clic => return None,
            Some(avis) => phrase(avis),
            None if self.attente.is_some() => PAS_PU_REDEMARRER.to_owned(),
            None => self.en_clair(),
        };
        Some(dit.trim_end_matches('.').to_owned())
    }
}

pub(crate) fn pas_echangee(manquee: Manquee, lieux: Lieux) {
    if let Some(quoi) = &manquee.quoi {
        journal::avertissement(format_args!("Mise à jour : {quoi}"));
    }
    if manquee.suspendre {
        avec(|suivi| suivi.regard.stop());
    }
    if manquee.encore.is_none() {
        plus_de_prete();
    }
    changer(match (&manquee.avis, manquee.encore) {
        _ if manquee.quoi == Some(Empechement::SansEcriture) => Etat::SansEcriture,
        (_, Some(version)) => Etat::Prete(version),
        (Some(Avis::Refusee(version)), None) => Etat::Refusee(*version),
        (_, None) => Etat::Manquee(manquee.version),
    });
    VUE.with_borrow_mut(|vue| vue.reponse = manquee.reponse());
    if let Some(avis) = manquee.avis {
        dire(avis, lieux);
    } else if manquee.clic {
        dire_des_que_possible(manquee.en_clair());
    }
}

/// L'épreuve d'une version, comme si elle durait.
#[cfg(test)]
pub(crate) fn poser_une_epreuve(dure: bool) {
    EPREUVE.store(dure, Ordering::Relaxed);
}

#[cfg(test)]
mod etat_de_demain;
#[cfg(test)]
mod tests;
