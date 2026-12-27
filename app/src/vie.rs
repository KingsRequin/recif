//! La vie de l'appli (conception, 6.9) : une seule instance par session, qui vit en fond. Un
//! lancement (`lancement`) quand elle tourne déjà lui passe sa demande, puis sort. Seuls l'essai
//! de fluidité (`essai`) et le rendu hors écran (`rendu`) vivent hors de cette règle : ils n'ont
//! ni mutex ni demande transmise.
//!
//! Fermer une fenêtre la détruit, sauf la dernière : elle est cachée et gardée prête pour le
//! prochain affichage, le processus continue. Cachée, elle ne surveille plus rien (son volume
//! reste éjectable) ; elle relit son dossier en se remontrant. Au bout de 5 minutes où tout est
//! caché, les caches de la liste se vident (conception, 6.9) ; si la mémoire dépasse encore
//! 80 Mo, la fenêtre cachée est détruite (conception, partie 4 ; avec le moteur logiciel,
//! 41 Mo, cela n'arrive pas : la règle sert à l'option `femtovg`). L'affichage qui suit le
//! dit, au journal et dans la barre d'état (R33).
//!
//! La place des fenêtres est retenue écran par écran (`recif_core::place`), dans
//! `%APPDATA%\Recif\etat.json`, à chaque fin de déplacement, à chaque fermeture et à la fin de
//! la session. Une fenêtre s'ouvre sur l'écran de la souris, à la place retenue pour lui, sinon
//! agrandie. Celle d'un onglet lâché hors de la sienne s'ouvre sous la souris (R625), celles de la
//! session (`session`) sur leur écran (R633).
//!
//! Tout se passe sur le fil de l'interface. Ce qui arrive d'ailleurs (une demande, un message
//! d'une fenêtre) passe par la boucle d'événements, puis par [`avec_vie`].
//!
//! Une opération sur des fichiers n'est jamais coupée au milieu par un arrêt : `--quit` attend
//! la fin de la dernière (R126), et la fin de la session est retenue tant qu'il y en a une, dans
//! la mesure où Windows le permet (R127).

mod depuis_windows;
mod fenetres;
pub mod nom;
mod placement;
mod regle;
pub mod relais;
mod reserve;
mod session;
#[cfg(test)]
mod tests;
pub mod win_e;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::error::Error;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use recif_core::etat::Etat;
use recif_core::noms_suivis::Deplacements;
use recif_core::pages::IdPage;
use recif_core::place::Rect;
use recif_core::session::Session;
use recif_core::tri::Tri;
use recif_core::vues::{Affichage, Vue};
use recif_sys::chrome::BarreDeTitre;
use recif_sys::instance::{self, Arret, Demande, Porte, Recepteur};
use recif_sys::{menu_windows, presse_papiers};
use slint::ComponentHandle;

use crate::actions::chantier::{Chantier, avec_chantier, laisser_le_presse_papiers};
use crate::ailleurs;
use crate::ailleurs::ouverts::une_fiche_s_ecrit;
use crate::apercu::mpv;
use crate::caches;
use crate::ecrivain::Ecrivain;
use crate::essai::lot::Terrain;
use crate::essai::page::fabrique::Fabrique;
use crate::etat;
use crate::exterieur::{self, Exterieur, archives};
use crate::incidents::{self, signaler};
use crate::journal::decimale;
use crate::lancement::{EssaiFenetre, Lancement};
use crate::liaison;
use crate::navigation::decrit::Depart;
use crate::recents::{self, HISTORIQUE};
use crate::{
    choix, essai, etiquettes, fenetre, jeux, journal, lien, lots_coupes, maj, pages, raccourcis,
    reglages, rendu, vues,
};
use depuis_windows::Ailleurs;
use fenetres::{EnAttente, Fenetre};
use nom::nom_de_l_instance;
use relais::Relais;
use win_e::WinE;

/// La sortie en erreur d'un essai qui n'a pas pu mesurer ; sa raison est au journal.
const ESSAI_RATE: &str = "l'essai n'a pas pu mesurer (voir le journal)";
/// Ce que l'écran de fermeture de Windows dit de Récif pendant une opération (R127).
const RAISON_RETENUE: &str = "Une opération sur des fichiers est en cours.";
/// Le battement de l'interface pendant une opération (voir `Porte::battre`), bien en deçà de
/// `instance::FRAICHEUR_POULS` : un `--quit` n'entend « figée » que d'une interface qui l'est.
const POULS: Duration = Duration::from_secs(1);
/// Le temps qu'une fiche s'écrive, avant que l'arrêt regarde de nouveau.
const ATTENTE_D_UNE_FICHE: Duration = Duration::from_millis(20);

/// Lance Récif selon `lancement`, avec la main si elle est déjà `prise` ; `dossier` est `%APPDATA%\Recif`, s'il est connu. `debut` est
/// le début du processus : le premier affichage d'un lancement à froid se compte depuis lui.
pub fn lancer(
    lancement: Lancement,
    prise: Option<Recepteur>,
    dossier: Option<PathBuf>,
    debut: Instant,
) -> Result<(), Box<dyn Error>> {
    let (recepteur, premiere) = match lancement {
        // Le rendu hors écran, lui aussi hors de l'instance unique, n'a ni fenêtre ni boucle
        // d'événements de Windows : il a sa propre plateforme Slint.
        Lancement::Rendu {
            scenario,
            sortie,
            echelle,
            theme,
        } => return rendu::lancer(&scenario, &sortie, echelle, theme),
        Lancement::RenduImpossible(raison)
        | Lancement::EssaiFenetreImpossible(raison)
        | Lancement::OptionInconnue(raison) => {
            return Err(raison.into());
        }
        // Hors de l'instance unique : ni mutex ni transmission, l'instance installée qui tourne
        // en fond n'en saura rien. Rien à faire défiler : il s'arrête là, sans fenêtre.
        Lancement::EssaiDefilement {
            dossier: mesure,
            place,
            vue,
        } => {
            if !essai::peut_mesurer(&mesure) {
                return Err(ESSAI_RATE.into());
            }
            return tourner(Mode::EssaiDefilement(mesure, place, vue), dossier, debut);
        }
        Lancement::EssaiRecherche {
            dossier: mesure,
            texte,
            place,
        } => {
            if !essai::peut_mesurer(&mesure) {
                return Err(ESSAI_RATE.into());
            }
            return tourner(Mode::EssaiRecherche(mesure, texte, place), dossier, debut);
        }
        Lancement::EssaiLot {
            dossier: ou,
            place,
            masquee,
        } => {
            let terrain = Terrain::fabriquer(&ou, essai::lot::nombre_voulu())
                .map_err(|e| format!("--essai-lot {} : {e}", ou.display()))?;
            tourner(Mode::EssaiLot(&terrain, place, masquee), dossier, debut)?;
            if !terrain.est_intact()? {
                return Err("--essai-lot : tous les fichiers ne sont pas revenus".into());
            }
            return Ok(());
        }
        Lancement::EssaiPage { page, place } => {
            let fabrique = Fabrique::nouvelle(&std::env::temp_dir(), &page, essai::page::FICHES)
                .map_err(|e| format!("--essai-page : rien n'a pu être fabriqué : {e}"))?;
            return tourner(Mode::EssaiPage(page, &fabrique, place), dossier, debut);
        }
        // Ni fenêtre ni boucle : le moteur de l'outil, sur ce fil.
        Lancement::EssaiOutils(outil) => {
            return essai::outils::mesurer(outil)
                .map_err(|e| format!("--essai-outils : {e}").into());
        }
        Lancement::EssaiWinE => {
            // Avant toute fenêtre : deux écoutes en ouvriraient deux par Win+E.
            if recif_sys::win_e::deja_posee() {
                return Err("--essai-win-e : un autre Récif écoute déjà Win+E ; l'éteindre dans ses réglages, le temps de l'essai".into());
            }
            let fin = essai::win_e::assurer_la_fin()?;
            // L'utilisateur l'apprend aussi quand l'essai a échoué.
            let rendu = tourner(Mode::EssaiWinE, dossier, debut);
            essai::win_e::annoncer_la_fin(fin);
            return rendu;
        }
        // Hors de l'instance unique, elle aussi (R325) ; un dossier illisible ou un nom absent
        // l'arrêtent avant toute fenêtre.
        Lancement::EssaiFenetre(demande) => {
            demande.verifier()?;
            let recepteur = match &demande.instance {
                Some(nom) => Some(
                    instance::prendre(nom)?
                        .ok_or_else(|| format!("--instance {nom} : déjà prise"))?,
                ),
                None => None,
            };
            return tourner(
                Mode::EssaiFenetre(demande, recepteur.as_ref()),
                dossier,
                debut,
            );
        }
        Lancement::Poser(travail) => return travail.faire().map_err(Into::into),
        Lancement::Quitter => {
            let annoncer = || {
                let texte = "Récif finit une opération en cours : il s'arrêtera après elle, \
                             attente de sa fin";
                journal::info(format_args!("--quit : {texte}"));
                // Sur la sortie d'erreur aussi : le script d'installation la montre.
                eprintln!("{texte}");
            };
            match instance::arreter(&nom_de_l_instance(), &annoncer)? {
                Arret::AucuneInstance => journal::info("--quit : aucune instance ne tournait"),
                Arret::Faite { attendue } => journal::info(format_args!(
                    "--quit : l'instance s'est arrêtée{}",
                    if attendue {
                        " après ses opérations"
                    } else {
                        ""
                    }
                )),
            }
            return Ok(());
        }
        Lancement::Fond => {
            let main = match prise {
                Some(prise) => Some(prise),
                None => instance::prendre(&nom_de_l_instance())?,
            };
            match main {
                Some(recepteur) => (recepteur, None),
                None => return Ok(()),
            }
        }
        Lancement::Ouvrir(chemin) => {
            let demande = Demande::Ouvrir {
                chemin: chemin.as_deref().map(instance::unites_du_chemin),
            };
            let main = match prise {
                Some(prise) => Some(prise),
                None => instance::prendre_ou_transmettre(&nom_de_l_instance(), &demande)?,
            };
            match main {
                Some(recepteur) => (recepteur, Some(demande)),
                None => return Ok(()),
            }
        }
    };
    tourner(
        Mode::Instance {
            recepteur: &recepteur,
            premiere,
        },
        dossier,
        debut,
    )
}

/// Ce que fait le processus qui tourne.
enum Mode<'a> {
    /// L'instance qui tient la main : elle reçoit les demandes des autres lancements jusqu'à
    /// `--quit`. La première est celle de son propre lancement ; aucune en fond.
    Instance {
        recepteur: &'a Recepteur,
        premiere: Option<Demande>,
    },
    /// L'essai de fluidité sur ce dossier : il sort seul à la fin de ses mesures. Posée à une place
    /// donnée, sa fenêtre ne s'active jamais ; le dossier se montre dans la vue donnée.
    EssaiDefilement(PathBuf, Option<Rect>, Option<Vue>),
    /// L'essai de recherche de ce texte dans ce dossier, avec le vrai Everything ; sa place comme pour
    /// l'autre.
    EssaiRecherche(PathBuf, String, Option<Rect>),
    /// L'essai d'un gros lot sur ce terrain ; sa place comme pour les autres, sa fenêtre masquée ou non.
    EssaiLot(&'a Terrain, Option<Rect>, bool),
    /// L'essai de cette page, complétée par ce qui est fabriqué ; sa place comme pour les autres.
    EssaiPage(IdPage, &'a Fabrique, Option<Rect>),
    /// L'essai de Win+E : ses fenêtres vivent comme celles de l'instance, premier plan compris.
    EssaiWinE,
    /// La fenêtre d'essai (R325) : elle sort quand on la ferme. Elle ne reçoit de demandes que sous
    /// un nom à elle.
    EssaiFenetre(EssaiFenetre, Option<&'a Recepteur>),
}

impl Mode<'_> {
    fn poser_l_exterieur(&self) {
        match self {
            Self::Instance { .. } => exterieur::poser(Exterieur::Reel),
            // L'essai de fluidité garde l'extérieur fictif.
            Self::EssaiDefilement(..) => {}
            Self::EssaiFenetre(..)
            | Self::EssaiRecherche(..)
            | Self::EssaiLot(..)
            | Self::EssaiPage(..)
            | Self::EssaiWinE => exterieur::poser_pour_les_mesures(),
        }
    }
}

/// Fait tourner Récif selon `mode` jusqu'à la fin de sa boucle d'événements.
fn tourner(mode: Mode, dossier: Option<PathBuf>, debut: Instant) -> Result<(), Box<dyn Error>> {
    mode.poser_l_exterieur();
    if matches!(
        mode,
        Mode::EssaiFenetre(..)
            | Mode::EssaiRecherche(..)
            | Mode::EssaiLot(..)
            | Mode::EssaiPage(..)
            | Mode::EssaiWinE
    ) {
        mpv::rendre_muet();
    }
    if matches!(mode, Mode::EssaiLot(_, _, true) | Mode::EssaiPage(..)) {
        exterieur::se_passer_d_everything();
    }
    // OLE pour le fil de l'interface, avant que winit et Slint ne touchent à COM : le
    // presse-papiers en a besoin tant que les fenêtres vivent, et après elles pour y laisser nos
    // fichiers copiés. Rendu à la toute fin.
    let ole = presse_papiers::OleDeLInterface::initialiser()
        .inspect_err(|e| {
            journal::avertissement(format_args!(
                "OLE n'a pas pu être initialisé sur le fil de l'interface : {e} ; le \
                 presse-papiers ne marchera pas"
            ));
        })
        .ok();
    // Une fenêtre d'essai à une place donnée ne s'active jamais, même à son premier affichage (R325).
    let place_d_essai = match &mode {
        Mode::EssaiFenetre(demande, _) => Some(demande.place),
        Mode::EssaiDefilement(_, place, _) | Mode::EssaiRecherche(_, _, place) => *place,
        Mode::EssaiLot(_, place, _) | Mode::EssaiPage(_, _, place) => {
            Some(place.unwrap_or(essai::PLACE))
        }
        Mode::Instance { .. } | Mode::EssaiWinE => None,
    };
    let moteur = fenetre::choisir_moteur(place_d_essai.is_none())?;
    journal::info(format_args!(
        "Récif {} démarre (processus {}, {moteur}{})",
        env!("CARGO_PKG_VERSION"),
        std::process::id(),
        match &mode {
            Mode::EssaiDefilement(..) => ", essai de défilement",
            Mode::EssaiRecherche(..) => ", essai de recherche",
            Mode::EssaiLot(..) => ", essai d'un gros lot",
            Mode::EssaiPage(..) => ", essai d'une page",
            Mode::EssaiWinE => ", essai de Win+E",
            Mode::EssaiFenetre(..) => ", fenêtre d'essai hors de l'instance unique",
            Mode::Instance { premiere: None, .. } => ", en fond",
            Mode::Instance {
                premiere: Some(_), ..
            } => "",
        }
    ));
    // Lus avant la boucle de Slint : une fois elle lancée, le fil de l'interface ne touche plus
    // au disque. Les essais lisent l'état et les pages mais ne les écrivent pas : l'instance
    // installée, qui tourne en même temps, en est la seule autrice.
    let fichier = |nom: &str| dossier.as_ref().map(|d| d.join(nom));
    let instance = matches!(mode, Mode::Instance { .. });
    let nom = nom_de_l_instance();
    reglages::charger(fichier(&nom::fichier_des_reglages(&nom)), instance);
    raccourcis::dire_les_faux();
    if instance && nom == nom::NOM {
        lien::permettre();
    }
    choix::charger();
    let (mut etat, ecrivain) = etat::charger(fichier(&nom::fichier_de_l_etat(&nom)), instance);
    if matches!(mode, Mode::EssaiPage(..)) {
        // Autant de cartes d'une mesure à l'autre, que l'utilisateur ait laissé l'aperçu ouvert ou non.
        etat.apercu_ferme = true;
    }
    pages::charger(fichier(&nom::fichier_des_pages(&nom)), instance);
    etiquettes::charger(fichier(&nom::fichier_des_etiquettes(&nom)), instance);
    let des_recents = fichier(&nom::fichier_des_recents(&nom));
    recents::charger(des_recents, instance && HISTORIQUE);
    // L'essai d'une page part sans relevé retenu : il mesure l'ouverture à froid.
    let releve = fichier(&nom::fichier_des_jeux(&nom));
    jeux::charger(
        releve.filter(|_| !matches!(mode, Mode::EssaiPage(..))),
        instance,
    );
    lots_coupes::charger(fichier(&nom::fichier_des_lots(&nom)), instance);
    archives::charger(fichier(&nom::fichier_des_archives(&nom)), instance);
    let recepteur = match &mode {
        Mode::Instance { recepteur, .. } => Some(*recepteur),
        Mode::EssaiFenetre(_, recepteur) => *recepteur,
        Mode::EssaiDefilement(..)
        | Mode::EssaiRecherche(..)
        | Mode::EssaiLot(..)
        | Mode::EssaiPage(..)
        | Mode::EssaiWinE => None,
    };
    caches::montrer(reglages::avec(|r| r.voir_caches));
    let mut vie = Vie::nouvelle(etat, ecrivain, instance);
    vie.porte = recepteur.map(Recepteur::porte);
    vie.place_d_essai = place_d_essai;
    if let Mode::EssaiFenetre(demande, _) = &mode {
        vie.regle_d_essai = demande.regle;
    }
    vie.essai_masque = matches!(mode, Mode::EssaiLot(_, _, true));
    commencer(vie);
    if instance {
        reglages::dire_un_fichier_mal_ecrit();
    }
    lien::verifier();
    if instance {
        maj::demarrer();
    }
    choix::relire();
    // Dans cet ordre : un dossier provisoire d'archive peut être dans un dossier qui attend encore son nom.
    lots_coupes::reparer(archives::faire_le_menage);
    ailleurs::reprendre(instance);
    match mode {
        Mode::Instance {
            premiere: Some(demande),
            ..
        } => avec_vie(move |vie| vie.traiter(demande, debut)),
        // En fond, une fenêtre est préparée sans se voir : la première demandée s'affiche comme
        // une fenêtre gardée cachée (conception, 6.9 ; R28).
        Mode::Instance { premiere: None, .. } => avec_vie(move |vie| vie.preparer_en_fond(debut)),
        Mode::EssaiDefilement(mesure, _, vue) => avec_vie(move |vie| {
            essai::garde_fou(essai::GARDE_FOU);
            if let Some(vue) = vue {
                let tri = Tri::default();
                vues::avec_retenues(|vues| vues.retenir(&mesure, &Affichage { vue, tri }));
            }
            let demandee = Instant::now();
            vie.ouvrir_fenetre(Depart::Dossier(mesure.clone()), debut);
            match vie.fenetres.first() {
                Some(f) => essai::lancer(
                    f.numero,
                    f.ui.as_weak(),
                    f.barre.clone(),
                    &mesure,
                    moteur,
                    demandee,
                ),
                None => essai::echouer("aucune fenêtre n'a pu être créée"),
            }
        }),
        Mode::EssaiRecherche(mesure, texte, _) => avec_vie(move |vie| {
            essai::garde_fou(essai::GARDE_FOU);
            vie.ouvrir_fenetre(Depart::Dossier(mesure), debut);
            match vie.fenetres.first() {
                Some(f) => essai::recherche::lancer(f.numero, f.barre.clone(), texte),
                None => essai::echouer("aucune fenêtre n'a pu être créée"),
            }
        }),
        Mode::EssaiLot(terrain, ..) => {
            let depart = Depart::sur(terrain.a.clone(), Some(terrain.b.clone()));
            let nombre = terrain.nombre;
            avec_vie(move |vie| {
                essai::garde_fou(essai::lot::GARDE_FOU);
                vie.ouvrir_fenetre(depart, debut);
                match vie.fenetres.first() {
                    Some(f) => essai::lot::lancer(f.numero, &f.barre, nombre),
                    None => essai::echouer("aucune fenêtre n'a pu être créée"),
                }
            });
        }
        Mode::EssaiPage(page, fabrique, _) => {
            let depart = Depart::Dossier(fabrique.depart.clone());
            let demande = essai::page::Demande {
                page,
                fabriques: fabrique.elements.clone(),
                dire: essai::page::au_journal(),
            };
            avec_vie(move |vie| {
                essai::garde_fou(essai::page::GARDE_FOU);
                vie.ouvrir_fenetre(depart, debut);
                match vie.fenetres.first() {
                    Some(f) => essai::page::lancer(f.numero, f.ui.as_weak(), &f.barre, demande),
                    None => essai::echouer("aucune fenêtre n'a pu être créée"),
                }
            });
        }
        Mode::EssaiWinE => avec_vie(move |vie| {
            vie.preparer_en_fond(debut);
            vie.win_e.temoin = Some(essai::win_e::lancer());
        }),
        Mode::EssaiFenetre(demande, _) => avec_vie(move |vie| vie.ouvrir_l_essai(demande, debut)),
    }
    if let Some(recepteur) = recepteur {
        // Chaque demande arrive datée de son acceptation, même gardée jusqu'ici (démarrage lent) :
        // un arrêt trop vieux n'agit pas (R136).
        recepteur.recevoir(Box::new(|demande, acceptee| {
            if journal::detaille() {
                journal::debug(format_args!("Demande reçue : {demande:?}"));
            }
            // Un arrêt n'attend pas la fermeture d'un menu de Windows ouvert : la boucle de
            // l'interface y est prise, et ne verrait la demande qu'après lui (R255).
            if demande == Demande::Quitter && menu_windows::fermer_le_menu_montre() {
                journal::info("Arrêt demandé (--quit) : le menu de Windows ouvert est fermé");
            }
            let dite = format!("{demande:?}");
            incidents::sur_la_boucle(
                || format!("la demande d'un autre lancement ({dite})"),
                move || avec_vie(move |vie| vie.traiter(demande, acceptee)),
            );
        }));
    }
    crate::win_e::demarrer();
    let boucle = slint::run_event_loop_until_quit();
    incidents::boucle_finie();
    crate::win_e::arreter();
    // Filet : l'arrêt attend la fin des opérations (R126). Si la boucle s'est arrêtée quand même,
    // le journal dit ce que la sortie du processus coupe.
    if let Some(coupees) = arreter_les_operations()
        && !coupees.is_empty()
    {
        signaler(format_args!(
            "Récif s'arrête pendant des opérations, coupées : {}",
            coupees.join(", ")
        ));
    }
    // Les dépôts qui attendaient encore la boucle (un menu du bouton droit ouvert, une remise,
    // une opération coupée) disent leur fin à leur source asynchrone pendant qu'OLE vit.
    liaison::depot::finir_les_depots();
    session::tout_lacher();
    // Ce qui est copié reste sur le presse-papiers après la sortie ; puis OLE est rendu.
    laisser_le_presse_papiers();
    drop(ole);
    maj::finir();
    journal::info("Récif s'arrête");
    boucle?;
    if essai::a_echoue() {
        return Err(ESSAI_RATE.into());
    }
    Ok(())
}

thread_local! {
    /// La vie de l'appli, sur le fil de l'interface, tant que la boucle tourne.
    static VIE: RefCell<Option<Vie>> = const { RefCell::new(None) };
}

/// `vie` est celle de l'appli, et ce que les fenêtres demandent lui parvient.
fn commencer(vie: Vie) {
    VIE.set(Some(vie));
    relais::poser(Relais {
        ouvrir: Box::new(|decrite| {
            slint::Timer::single_shot(Duration::ZERO, move || {
                avec_vie(move |vie| {
                    vie.ouvrir_fenetre(Depart::Fenetre(decrite), Instant::now());
                });
            });
        }),
        session_changee: Box::new(|| avec_vie(Vie::session_changee)),
        vues_changees: Box::new(|| avec_vie(Vie::vues_changees)),
        pages_changees: Box::new(liaison::pages::pages_changees),
        reglages_changes: Box::new(liaison::reglages::reglages_changes),
        recents_changes: Box::new(liaison::recents::recents_changes),
        dire: Box::new(liaison::dire_ou_l_on_est),
        activee: Box::new(|numero| {
            depuis_windows::activee(numero);
            crate::win_e::suivre();
        }),
    });
}

/// Fait `action` sur la vie de l'appli. Si elle est occupée (un message né de ce qu'elle fait),
/// l'action attend le tour suivant de la boucle d'événements.
fn avec_vie(action: impl FnOnce(&mut Vie) + 'static) {
    VIE.with(|v| match v.try_borrow_mut() {
        Ok(mut vie) => {
            if let Some(vie) = vie.as_mut() {
                action(vie);
            }
        }
        Err(_) => slint::Timer::single_shot(Duration::ZERO, move || avec_vie(action)),
    });
}

/// Dit `texte` dans la dernière fenêtre utilisée, ou dans la prochaine montrée si aucune ne se voit. Au lancement, d'autres
/// ont pu parler : il vient à la suite.
pub fn dire_des_que_possible(texte: impl Into<String>) {
    dire_des_que_possible_puis(texte, || {});
}

/// De même, puis fait `remis` une fois l'avis donné à une fenêtre qui se voit : jamais, si Récif se ferme avant.
pub fn dire_des_que_possible_puis(texte: impl Into<String>, remis: impl FnOnce() + 'static) {
    let texte = texte.into();
    avec_vie(move |vie| match vie.derniere_utilisee() {
        Some(numero) => {
            liaison::dire_a_la_suite(numero, texte);
            remis();
        }
        None => {
            vie.dire_a_la_prochaine(&texte);
            vie.avis_remis.push(Box::new(remis));
        }
    });
}

/// L'aperçu ouvert ou fermé par la bascule ou Alt+P (R264) : retenu dans `etat.json`, les
/// fenêtres qui naîtront ou reserviront le prennent. Sans vie (le rendu hors écran), rien.
pub fn retenir_l_apercu(ouvert: bool) {
    avec_vie(move |vie| {
        vie.etat.apercu_ferme = !ouvert;
        vie.ecrire();
    });
}

/// Depuis combien de temps aucune fenêtre ne se voit ; `None` s'il y en a une, ou pendant que la vie de l'appli travaille.
pub fn cachees_depuis() -> Option<Duration> {
    VIE.with(|v| {
        let vie = v.try_borrow().ok()?;
        let vie = vie.as_ref()?;
        let une_se_voit = vie.fenetres.iter().any(|f| f.visible);
        (!une_se_voit).then(|| vie.cachees.elapsed())
    })
}

/// Arrête Récif comme `--quit` : ni une opération ni une fiche ne se coupe.
pub fn quitter() {
    avec_vie(Vie::quitter);
}

/// Vrai si la vie de l'appli n'est pas empruntée (voir `liaison::rien_d_emprunte`).
pub fn libre() -> bool {
    VIE.with(|v| v.try_borrow_mut().is_ok())
}

/// La fenêtre Windows de la fenêtre `numero`, une fois née : elle porte les boîtes de Windows
/// d'une opération qu'elle a lancée. `None` aussi pendant que la vie de l'appli travaille (rien
/// n'attend ici).
pub fn hwnd_de(numero: u64) -> Option<isize> {
    VIE.with(|v| {
        let vie = v.try_borrow().ok()?;
        vie.as_ref()?
            .fenetres
            .iter()
            .find(|f| f.numero == numero)?
            .hwnd()
    })
}

/// La fenêtre `numero` passe devant les autres, à la demande de l'utilisateur dans l'une d'elles.
pub fn mettre_devant(numero: u64) {
    avec_vie(move |vie| {
        let mut fenetres = vie.fenetres.iter();
        if let Some(fenetre) = fenetres.find(|f| f.numero == numero && f.visible) {
            vie.passer_devant(fenetre);
        }
    });
}

/// Le lecteur de vidéo de la fenêtre `numero` l'a quittée : elle peut se détruire. Au tour suivant de
/// la boucle : sa liaison, qui l'apprend, travaille encore.
pub fn fenetre_liberee(numero: u64) {
    slint::Timer::single_shot(Duration::ZERO, move || {
        avec_vie(move |vie| vie.finir_de_lacher(numero));
    });
}

/// La barre de titre maison de la fenêtre `numero` : son glisser sortant part par elle, hors de
/// tout rappel de winit (R222). `None` si elle n'existe plus, ou pendant que la vie de l'appli
/// travaille (rien n'attend ici).
pub fn barre_de(numero: u64) -> Option<Rc<BarreDeTitre>> {
    VIE.with(|v| {
        let vie = v.try_borrow().ok()?;
        let fenetre = vie.as_ref()?.fenetres.iter().find(|f| f.numero == numero)?;
        Some(Rc::clone(&fenetre.barre))
    })
}

/// Le chantier vient de se mettre au travail, ou au repos (`Suite::Occupation`) : la fin de la
/// session est retenue (R127) et `--quit` apprend qu'il attendra (R126). L'état se relit au
/// chantier quand la nouvelle s'applique : appliquée en retard (la vie était prise), elle ne
/// peut pas défaire une nouvelle plus récente.
pub fn suivre_le_chantier() {
    avec_vie(Vie::suivre_le_chantier);
}

/// Récif a renommé ou déplacé des éléments : ce qui n'est pas encore ouvert suit (voir
/// [`Vie::chemins_deplaces`]).
pub fn chemins_deplaces(suivis: Rc<Deplacements<'static>>) {
    avec_vie(move |vie| vie.chemins_deplaces(&suivis));
}

/// La session se ferme (`WM_ENDSESSION`) : le processus peut être tué dès que la procédure
/// rend la main, rien ne peut attendre le tour suivant de la boucle. Les fenêtres et leurs places
/// sont retenues sur-le-champ : une fenêtre agrandie par le bouton ou Win+↑ n'a eu ni déplacement
/// ni fermeture. Une opération en cours, que l'utilisateur a choisi de ne pas attendre sur l'écran
/// de fermeture (R127), est arrêtée, même au milieu d'un fichier,
/// et le journal dit lesquelles.
fn fin_de_session() {
    match arreter_les_operations() {
        Some(arretees) if !arretees.is_empty() => signaler(format_args!(
            "Fin de la session pendant des opérations, arrêtées (l'élément en cours peut rester \
             inachevé) : {}",
            arretees.join(", ")
        )),
        Some(_) => {}
        None => signaler(
            "Fin de la session pendant un traitement du chantier : opérations non arrêtées",
        ),
    }
    liaison::actions::appliquer_ce_qui_attend();
    let debut = Instant::now();
    VIE.with(|v| match v.try_borrow_mut() {
        Ok(mut vie) => {
            if let Some(vie) = vie.as_mut() {
                vie.retenir_avant_la_fin_de_session();
            }
        }
        Err(_) => signaler(
            "Fin de session pendant un traitement : fenêtres et places telles qu'écrites en dernier",
        ),
    });
    session::retenir_les_pages(debut);
    maj::finir();
}

/// Arrête chaque opération du chantier, une seule fois : la fin de la session passe par chaque
/// fenêtre, puis le filet de la fin de la boucle. Rend ce qui vient d'être arrêté (rien si
/// c'est déjà fait), `None` si le chantier est pris à l'instant (rien n'est fait, un prochain
/// appel le refera).
fn arreter_les_operations() -> Option<Vec<String>> {
    thread_local! {
        static FAIT: Cell<bool> = const { Cell::new(false) };
    }
    if FAIT.get() {
        return Some(Vec::new());
    }
    let arretees = avec_chantier(Chantier::tout_arreter)?;
    FAIT.set(true);
    Some(arretees)
}

struct Vie {
    etat: Etat,
    ecrivain: Ecrivain<Etat>,
    /// Vrai pour l'instance seule : les essais ne lisent ni n'écrivent la session.
    retient_la_session: bool,
    /// Les fenêtres à rouvrir quand Récif s'ouvrira sans chemin.
    session_en_attente: Session,
    /// Vrai si Récif s'était arrêté net en rouvrant cette session (voir [`Vie::ouvrir`]).
    session_suspecte: bool,
    /// Le temps de savoir si Récif survit à la session qu'il vient de rouvrir.
    epreuve: slint::Timer,
    /// Ce que dira la prochaine fenêtre montrée.
    avis_a_dire: Option<String>,
    /// Ce qui se fait quand elle l'a dit.
    avis_remis: Vec<Box<dyn FnOnce()>>,
    /// La prochaine écriture de la session (voir [`Vie::session_changee`]).
    minuterie_session: slint::Timer,
    /// La prochaine écriture des affichages retenus (voir [`Vie::vues_changees`]).
    minuterie_vues: slint::Timer,
    fenetres: Vec<Fenetre>,
    /// Celles qui, cachées, attendent que leur lecteur de vidéo les quitte (R295).
    partantes: Vec<Fenetre>,
    /// La règle des 5 minutes : arrêtée dès qu'une fenêtre se montre.
    minuterie: slint::Timer,
    /// La dernière fenêtre s'est cachée à ce moment, ou Récif est né en fond.
    cachees: Instant,
    /// Vrai si la règle a vidé les caches de la fenêtre cachée : le journal le dit à son
    /// prochain affichage.
    caches_vides: bool,
    /// Vrai si la règle a détruit la fenêtre cachée : le prochain affichage le dit (R33).
    detruite_par_la_regle: bool,
    /// Vrai une fois la fin de la session traitée.
    session_finie: bool,
    /// Vrai tant que le chantier a une opération (ou la lecture d'un collage) en cours : chaque
    /// fenêtre, même née ensuite, retient la fin de la session (R127).
    chantier_occupe: bool,
    /// Le battement de l'interface tant que le chantier travaille (voir [`Vie::battre`]).
    pouls: slint::Timer,
    /// La porte des demandes des autres lancements, fermée dès que l'arrêt est décidé ; aucune pour
    /// les essais.
    porte: Option<Porte>,
    /// Les demandes d'ouverture qui attendent la fin d'une naissance, dans l'ordre.
    en_attente: VecDeque<EnAttente>,
    /// Voir [`Vie::naissance_trop_longue`].
    garde_naissance: slint::Timer,
    /// La place des fenêtres d'essai (R325) : jamais mises au premier plan, et fermer la dernière
    /// arrête le processus, sauf `regle_d_essai`. Aucune pour l'instance.
    place_d_essai: Option<Rect>,
    /// Le délai de la règle des 5 minutes d'un essai qui la mesure (`--regle`).
    regle_d_essai: Option<Duration>,
    /// Les fenêtres se dessinent masquées par DWM : rien n'en paraît à l'écran.
    essai_masque: bool,
    ailleurs: Ailleurs,
    win_e: WinE,
}

impl Vie {
    /// Sans fenêtre encore ; `instance` pour l'instance unique, faux pour un essai. Les affichages
    /// retenus par l'état lu passent à [`crate::vues`], qui les tient seul.
    fn nouvelle(mut etat: Etat, ecrivain: Ecrivain<Etat>, instance: bool) -> Self {
        let session_en_attente = session::attente_de(&mut etat, instance);
        vues::avec_retenues(|vues| *vues = std::mem::take(&mut etat.vues));
        Self {
            session_suspecte: etat.reouverture,
            epreuve: slint::Timer::default(),
            avis_a_dire: None,
            avis_remis: Vec::new(),
            etat,
            ecrivain,
            retient_la_session: instance,
            session_en_attente,
            minuterie_session: slint::Timer::default(),
            minuterie_vues: slint::Timer::default(),
            fenetres: Vec::new(),
            partantes: Vec::new(),
            minuterie: slint::Timer::default(),
            cachees: Instant::now(),
            caches_vides: false,
            detruite_par_la_regle: false,
            session_finie: false,
            chantier_occupe: false,
            pouls: slint::Timer::default(),
            porte: None,
            en_attente: VecDeque::new(),
            garde_naissance: slint::Timer::default(),
            place_d_essai: None,
            regle_d_essai: None,
            essai_masque: false,
            ailleurs: Ailleurs::default(),
            win_e: WinE::default(),
        }
    }

    fn traiter(&mut self, demande: Demande, debut: Instant) {
        match demande {
            // Acceptée il y a trop longtemps (interface prise, ou démarrage lent), elle n'agit
            // pas : son lancement, s'il attend encore, a redemandé depuis ; parti, il a dit
            // Récif intact (R136).
            Demande::Quitter if debut.elapsed() > instance::FRAICHEUR_DEMANDE => {
                journal::info(format_args!(
                    "Arrêt demandé (--quit), accepté il y a {} s, traité trop tard : ignoré",
                    decimale(debut.elapsed().as_secs_f64(), 1)
                ));
            }
            Demande::Quitter => self.quitter(),
            Demande::DepuisWindows(demande) => self.montrer_depuis_windows(demande, debut),
            Demande::Choisir(choix) => self.choisir_d_ailleurs(&choix),
            Demande::Ouvrir { chemin } => {
                let chemin = chemin.map(|unites| instance::chemin_des_unites(&unites));
                self.ouvrir(chemin, debut);
            }
        }
    }

    /// Voir [`suivre_le_chantier`]. Le chantier pris (une action née de lui), au tour suivant.
    fn suivre_le_chantier(&mut self) {
        match avec_chantier(|chantier| chantier.occupe()) {
            Some(occupe) => self.poser_l_occupation(occupe),
            None => slint::Timer::single_shot(Duration::ZERO, suivre_le_chantier),
        }
    }

    /// Le chantier est au travail (`occupe`), ou au repos : la porte le sait, la fin de la
    /// session est retenue ou non. Pendant le travail, l'interface bat (voir [`Vie::battre`]).
    fn poser_l_occupation(&mut self, occupe: bool) {
        self.chantier_occupe = occupe;
        if let Some(porte) = &self.porte {
            porte.occupee(occupe);
        }
        if !occupe {
            self.pouls.stop();
        } else if self.porte.is_some() && !self.pouls.running() {
            self.pouls
                .start(slint::TimerMode::Repeated, POULS, || avec_vie(Vie::battre));
        }
        let raison = occupe.then_some(RAISON_RETENUE);
        for f in &self.fenetres {
            f.barre.retenir_la_fin_de_session(raison);
        }
    }

    /// L'interface vit (R133) : la porte l'apprend, et un `--quit` qui attend l'apprend à sa
    /// prochaine demande. Filet : le pouls ne bat que porte occupée ; si le chantier est au
    /// repos, la porte y est remise, et `--quit` n'attend pas sans fin une opération finie.
    fn battre(&mut self) {
        if avec_chantier(|chantier| chantier.occupe()) == Some(false) {
            journal::info("Chantier au repos, porte encore occupée : remise au repos");
            self.poser_l_occupation(false);
            return;
        }
        if let Some(porte) = &self.porte {
            porte.battre();
        }
    }

    /// `--quit` : pendant une opération, rien ne se fait ni ne se note (R126, R136) ; le
    /// lancement redemande, et l'arrêt part sur sa demande qui suit la dernière opération.
    /// D'ordinaire la porte le lui a déjà répondu ; si la nouvelle du chantier n'y était pas
    /// encore, elle se dit occupée ici, et sa demande suivante apprend qu'il attend. Sinon, les
    /// demandes qui arrivent sont refusées (le lancement qui transmet le sait), les fenêtres et
    /// leurs places sont retenues, les fenêtres cachées, puis la boucle s'arrête. Si elle ne peut
    /// pas s'arrêter, l'instance continue de vivre : sa porte se rouvre, et la session attend.
    fn quitter(&mut self) {
        match avec_chantier(|chantier| chantier.libelles_en_cours()) {
            Some(en_cours) if en_cours.is_empty() => {}
            Some(en_cours) => {
                self.poser_l_occupation(true);
                journal::info(format_args!(
                    "Arrêt demandé (--quit) pendant des opérations, non fait : il partira sur \
                     une demande après la dernière ({})",
                    en_cours.join(", ")
                ));
                return;
            }
            // Le chantier travaille à l'instant (un rappel né de lui) : au tour suivant.
            None => {
                slint::Timer::single_shot(Duration::ZERO, || avec_vie(Vie::quitter));
                return;
            }
        }
        // La fin d'un gros lot attend son tour : elle s'applique d'abord, hors de la vie, qu'elle change.
        if liaison::actions::suites_en_attente() {
            slint::Timer::single_shot(Duration::ZERO, || {
                liaison::actions::appliquer_ce_qui_attend();
                avec_vie(Vie::quitter);
            });
            return;
        }
        if une_fiche_s_ecrit() {
            slint::Timer::single_shot(ATTENTE_D_UNE_FICHE, || avec_vie(Vie::quitter));
            return;
        }
        journal::info("Arrêt demandé (--quit)");
        // Fermée avant l'arrêt : une demande remise après lui serait perdue.
        if let Some(porte) = &self.porte {
            porte.fermer();
        }
        self.retenir_les_places(|_| true);
        self.ranger_la_session();
        for f in &mut self.fenetres {
            let _ = f.ui.hide();
            f.visible = false;
        }
        self.minuterie.stop();
        self.pouls.stop();
        if let Err(e) = slint::quit_event_loop() {
            if let Some(porte) = &self.porte {
                porte.rouvrir();
            }
            signaler(format_args!(
                "Arrêt de la boucle impossible : {e} ; Récif continue et reprend les demandes"
            ));
        }
    }
}
