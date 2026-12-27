//! L'essai de Win+E, `recif.exe --essai-win-e` : pendant une minute, Win+E ouvre Récif, sans rien changer au registre ni
//! à l'état. L'utilisateur presse, l'essai mesure ; il ne presse rien lui-même. Une ligne au journal par Win+E, puis un
//! bilan par ordre des gestes (`recif_sys::win_e::Ordre`), chacun essayé la moitié du temps.
//!
//! Il écoute vraiment le clavier : à ne lancer qu'avec l'accord de l'utilisateur. Il finit seul.

use std::cell::RefCell;
use std::io;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use recif_sys::win_e::Ordre;
use recif_sys::{affichette, place, systeme};
use slint::Timer;

use super::fin_sure::{self, FinSure};
use super::{compte_a_rebours, echouer, finir, texte_ms};
use crate::incidents::sur_la_boucle;
use crate::win_e::{self, Demande, Guet, Moyens};
use crate::{journal, vie};

const DUREE: Duration = Duration::from_secs(60);
/// Au-delà, le processus finit quoi qu'il arrive, et Windows retire le crochet avec lui.
const GARDE_FOU: Duration = Duration::from_secs(75);
/// Le temps que Windows décide qui est devant.
const PREMIER_PLAN: Duration = Duration::from_millis(200);
/// Puis la fenêtre se ferme : la suivante sera, comme elle, une fenêtre gardée prête.
const MONTREE: Duration = Duration::from_millis(1500);

const ORDRES: [Ordre; 2] = [Ordre::NeutrePuisDemande, Ordre::DemandePuisNeutre];

struct Mesure {
    ordre: Ordre,
    /// Du Win+E à la fenêtre peinte.
    duree: Duration,
    devant: bool,
}

thread_local! {
    /// Pour l'utilisateur ; vide si l'essai n'est pas allé au bout.
    static BILAN: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Les Win+E restés sans fenêtre au bout d'une seconde, par ordre.
type SansFenetre = [AtomicUsize; 2];

fn nom(ordre: Ordre) -> &'static str {
    match ordre {
        Ordre::NeutrePuisDemande => "touche neutre puis demande",
        Ordre::DemandePuisNeutre => "demande puis touche neutre",
    }
}

fn rang(ordre: Ordre) -> usize {
    usize::from(ordre == Ordre::DemandePuisNeutre)
}

/// À appeler avant toute fenêtre ; en erreur, l'essai ne commence pas.
pub fn assurer_la_fin() -> io::Result<FinSure> {
    let dire = || {
        journal::noter_sur_le_disque("ESSAI Win+E : rien n'a fini en 75 s, processus arrêté");
    };
    fin_sure::armer(GARDE_FOU, dire, || systeme::arreter_ce_processus(1))
}

/// Le bilan, une fois l'écoute retirée, et aussi longtemps que l'utilisateur le lit. Encore posée, `fin` finit le
/// processus à son heure, et rien ne s'affiche.
pub fn annoncer_la_fin(fin: FinSure) {
    compte_a_rebours::retirer();
    if recif_sys::win_e::deja_posee() {
        journal::erreur("ESSAI Win+E : l'écoute ne s'est pas retirée");
        loop {
            std::thread::park();
        }
    }
    fin.desarmer();
    let bilan = BILAN.take();
    let bilan = bilan.as_deref().unwrap_or("L'essai n'a pas pu se faire.");
    let texte = format!("{bilan}\n\nC'est fini : Win+E ouvre de nouveau l'Explorateur.");
    affichette::annoncer("Essai de Win+E", &texte);
}

/// Commence à écouter. Rend ce que la vie de l'appli appelle à chaque fenêtre ouverte par Win+E.
pub fn lancer() -> vie::win_e::Temoin {
    let mesures = Rc::<RefCell<Vec<Mesure>>>::default();
    let sans_fenetre = Arc::<SansFenetre>::default();
    let seconde_moitie = Arc::<AtomicBool>::default();
    // Rien ne s'écoute sans que l'utilisateur le voie.
    let commence = compte_a_rebours::montrer(DUREE)
        .and_then(|()| win_e::demarrer_avec(moyens(&sans_fenetre, &seconde_moitie)));
    if let Err(e) = commence {
        echouer(format_args!("Win+E ne s'écoute pas : {e}"));
    }
    journal::info(format_args!(
        "ESSAI Win+E : {} s ; {} d'abord",
        DUREE.as_secs(),
        nom(ORDRES[0])
    ));
    Timer::single_shot(DUREE / 2, move || {
        seconde_moitie.store(true, Ordering::Relaxed);
        win_e::recommencer();
        journal::info(format_args!("ESSAI Win+E : {} maintenant", nom(ORDRES[1])));
    });
    let faites = Rc::clone(&mesures);
    Timer::single_shot(DUREE, move || {
        let sans_fenetre = [0, 1].map(|i| sans_fenetre[i].load(Ordering::Relaxed));
        for ligne in bilan(&faites.borrow(), sans_fenetre) {
            journal::info(ligne);
        }
        BILAN.set(Some(en_clair(&faites.borrow(), sans_fenetre)));
        finir();
    });
    Rc::new(move |fenetre, demandes| montree(fenetre, demandes, &mesures))
}

fn moyens(sans_fenetre: &Arc<SansFenetre>, seconde_moitie: &Arc<AtomicBool>) -> Moyens {
    let (sans_fenetre, seconde_moitie) = (Arc::clone(sans_fenetre), Arc::clone(seconde_moitie));
    Moyens {
        allume: Box::new(|| Ok(true)),
        ordre: Box::new(move || ORDRES[usize::from(seconde_moitie.load(Ordering::Relaxed))]),
        // L'Explorateur n'est que compté : ouvert, il fausserait la mesure du Win+E suivant.
        poser: win_e::poser_avec(move |ordre| {
            sans_fenetre[rang(ordre)].fetch_add(1, Ordering::Relaxed);
            journal::info(format_args!(
                "ESSAI Win+E : aucune fenêtre en 1 s, l'Explorateur se serait ouvert ({})",
                nom(ordre)
            ));
        }),
        guetter: Box::new(|_| Ok(Box::new(SansGuet))),
        remettre: Arc::new(win_e::a_l_interface),
        renoncer: Box::new(|raison| {
            let Some(raison) = raison else {
                return;
            };
            let texte = format!("Win+E ne s'écoute pas : {raison}");
            sur_la_boucle(|| "l'échec de l'essai", move || echouer(texte));
        }),
    }
}

/// Une minute n'attend aucun réveil du PC.
struct SansGuet;

impl Guet for SansGuet {
    fn completer(&self) {}
}

/// La fenêtre `fenetre` se voit, pour ces Win+E.
fn montree(fenetre: u64, demandes: &[Demande], mesures: &Rc<RefCell<Vec<Mesure>>>) {
    let maintenant = Instant::now();
    let nouvelles: Vec<_> = demandes
        .iter()
        .map(|d| (d.ordre(), maintenant.duration_since(d.quand())))
        .collect();
    let mesures = Rc::clone(mesures);
    Timer::single_shot(PREMIER_PLAN, move || {
        let devant = vie::hwnd_de(fenetre).is_some_and(place::au_premier_plan);
        for (ordre, duree) in nouvelles {
            let mesure = Mesure {
                ordre,
                duree,
                devant,
            };
            journal::info(ligne(&mesure));
            mesures.borrow_mut().push(mesure);
        }
    });
    Timer::single_shot(MONTREE, move || vie::win_e::refermer(fenetre));
}

fn ligne(mesure: &Mesure) -> String {
    let devant = if mesure.devant {
        "au premier plan"
    } else {
        "PAS au premier plan"
    };
    let (duree, ordre) = (texte_ms(mesure.duree), nom(mesure.ordre));
    format!("ESSAI Win+E : fenêtre en {duree}, {devant} ({ordre})")
}

/// Pour l'utilisateur, à la fin.
fn en_clair(mesures: &[Mesure], sans_fenetre: [usize; 2]) -> String {
    let ouvertes = mesures.len();
    let vus = ouvertes + sans_fenetre.iter().sum::<usize>();
    if vus == 0 {
        return "Aucun Win+E n'a été vu pendant l'essai.".into();
    }
    let devant = mesures.iter().filter(|m| m.devant).count();
    format!(
        "Récif s'est ouvert {ouvertes} fois sur {vus}, et {devant} fois devant les autres fenêtres."
    )
}

/// Une ligne par ordre.
fn bilan(mesures: &[Mesure], sans_fenetre: [usize; 2]) -> [String; 2] {
    ORDRES.map(|ordre| {
        let siennes = || mesures.iter().filter(|m| m.ordre == ordre);
        let mut durees: Vec<_> = siennes().map(|m| m.duree).collect();
        durees.sort();
        let debut = format!("ESSAI Win+E, bilan, {} :", nom(ordre));
        let rates = sans_fenetre[rang(ordre)];
        let Some(pire) = durees.last() else {
            return format!("{debut} aucune fenêtre ; {rates} Win+E sans fenêtre en 1 s");
        };
        format!(
            "{debut} {} fenêtre(s), médiane {}, pire {} ; au premier plan {} fois sur {} ; {rates} Win+E sans fenêtre en 1 s",
            durees.len(),
            texte_ms(durees[durees.len() / 2]),
            texte_ms(*pire),
            siennes().filter(|m| m.devant).count(),
            durees.len()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesure(ordre: Ordre, ms: u64, devant: bool) -> Mesure {
        Mesure {
            ordre,
            duree: Duration::from_millis(ms),
            devant,
        }
    }

    #[test]
    fn une_ligne_par_win_e() {
        assert_eq!(
            ligne(&mesure(Ordre::NeutrePuisDemande, 42, true)),
            "ESSAI Win+E : fenêtre en 42,0 ms, au premier plan (touche neutre puis demande)"
        );
        assert_eq!(
            ligne(&mesure(Ordre::DemandePuisNeutre, 50, false)),
            "ESSAI Win+E : fenêtre en 50,0 ms, PAS au premier plan (demande puis touche neutre)"
        );
    }

    #[test]
    fn le_bilan_se_dit_en_clair() {
        let devant = || mesure(Ordre::NeutrePuisDemande, 90, true);
        let derriere = || mesure(Ordre::DemandePuisNeutre, 90, false);
        assert_eq!(
            en_clair(&[devant(), devant()], [0, 0]),
            "Récif s'est ouvert 2 fois sur 2, et 2 fois devant les autres fenêtres."
        );
        assert_eq!(
            en_clair(&[devant(), derriere()], [1, 2]),
            "Récif s'est ouvert 2 fois sur 5, et 1 fois devant les autres fenêtres."
        );
        assert_eq!(
            en_clair(&[], [0, 0]),
            "Aucun Win+E n'a été vu pendant l'essai."
        );
    }

    #[test]
    fn le_bilan_separe_les_deux_ordres() {
        let mesures = [
            mesure(Ordre::NeutrePuisDemande, 90, true),
            mesure(Ordre::NeutrePuisDemande, 30, false),
            mesure(Ordre::NeutrePuisDemande, 40, true),
        ];
        assert_eq!(
            bilan(&mesures, [0, 2]),
            [
                "ESSAI Win+E, bilan, touche neutre puis demande : 3 fenêtre(s), médiane 40,0 ms, pire 90,0 ms ; au premier plan 2 fois sur 3 ; 0 Win+E sans fenêtre en 1 s",
                "ESSAI Win+E, bilan, demande puis touche neutre : aucune fenêtre ; 2 Win+E sans fenêtre en 1 s",
            ]
        );
    }
}
