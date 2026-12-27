//! Les arrêts du fil de l'interface : ce qu'il faisait chaque fois qu'il n'est pas revenu à sa boucle
//! d'événements pendant plus de [`SEUIL`].
//!
//! Un battement ([`Veille`]) mesure l'écart entre deux retours à la boucle. Les travaux qu'elle distribue
//! se nomment par [`pendant`] ; sans veille, il ne fait qu'appeler le travail. Pendant un arrêt se disent aussi
//! les messages de Windows que le fil traitait ([`messages`]) et, de temps en temps, ses appels en cours
//! ([`guetteur`]) : c'est ce qui dit ce qu'il fait hors des travaux nommés, même hors de tout message.

mod guetteur;
mod messages;

use std::cell::RefCell;
use std::fmt::Display;
use std::panic::Location;
use std::path::Path;
use std::time::{Duration, Instant};

use recif_sys::systeme::temps_du_fil;
use recif_sys::veille;
use slint::{Timer, TimerMode};

use self::guetteur::Guetteur;
use self::messages::Messages;
use super::texte_ms;
use crate::journal;

/// Un arrêt plus long se dit.
pub const SEUIL: Duration = Duration::from_millis(50);
/// Le battement : ce qu'il ajoute au plus à la mesure d'un arrêt.
const BATTEMENT: Duration = Duration::from_millis(5);
/// Un travail plus court ne se nomme pas.
const COURT: Duration = Duration::from_millis(5);

/// Un travail du fil de l'interface, et combien d'autres le contenaient.
#[derive(Debug, Clone, PartialEq)]
struct Travail {
    nom: String,
    dans: usize,
    debut: Instant,
    fin: Option<Instant>,
}

/// Ce que la veille retient depuis le dernier battement.
struct Releve {
    debut: Instant,
    /// Le dernier battement, et le processeur que le fil avait alors pris.
    battement: Instant,
    processeur: Option<Duration>,
    travaux: Vec<Travail>,
    ouverts: usize,
    messages: Messages,
    pire: Duration,
}

thread_local! {
    static RELEVE: RefCell<Option<Releve>> = const { RefCell::new(None) };
}

/// Fait `travail`, nommé `nom` (calculé pendant une veille seulement) s'il tombe dans un arrêt.
pub fn pendant<Q: Display, R>(nom: impl FnOnce() -> Q, travail: impl FnOnce() -> R) -> R {
    let rang = RELEVE.with_borrow_mut(|releve| {
        let releve = releve.as_mut()?;
        releve.travaux.push(Travail {
            nom: nom().to_string(),
            dans: releve.ouverts,
            debut: Instant::now(),
            fin: None,
        });
        releve.ouverts += 1;
        Some(releve.travaux.len() - 1)
    });
    let rendu = travail();
    if let Some(rang) = rang {
        RELEVE.with_borrow_mut(|releve| {
            if let Some(releve) = releve {
                releve.ouverts = releve.ouverts.saturating_sub(1);
                if let Some(travail) = releve.travaux.get_mut(rang) {
                    travail.fin = Some(Instant::now());
                }
            }
        });
    }
    rendu
}

/// L'endroit du code qui a demandé un travail : son nom, à défaut d'un meilleur.
pub fn lieu(appelant: &Location) -> String {
    let fichier = Path::new(appelant.file()).file_name().unwrap_or_default();
    format!("{}:{}", fichier.display(), appelant.line())
}

/// Un travail déjà fait, de `debut` à `fin` (une peinture, que la procédure de la fenêtre chronomètre).
pub fn noter(nom: &str, debut: Instant, fin: Instant) {
    RELEVE.with_borrow_mut(|releve| {
        if let Some(releve) = releve {
            releve.travaux.push(Travail {
                nom: nom.to_owned(),
                dans: releve.ouverts,
                debut,
                fin: Some(fin),
            });
        }
    });
}

/// La veille du fil de l'interface, jusqu'à [`Veille::finir`].
pub struct Veille {
    battement: Timer,
    _messages: Option<veille::Ecoute>,
}

impl Veille {
    /// Commence à veiller. Chaque arrêt s'écrit au journal, daté depuis cet instant et précédé de `quoi`.
    pub fn commencer(quoi: &'static str) -> Self {
        let debut = Instant::now();
        RELEVE.set(Some(Releve {
            debut,
            battement: debut,
            processeur: temps_du_fil(),
            travaux: Vec::new(),
            ouverts: 0,
            messages: Messages::default(),
            pire: Duration::ZERO,
        }));
        let ecoute = veille::ecouter(|moment| {
            RELEVE.with_borrow_mut(|releve| {
                if let Some(releve) = releve {
                    releve.messages.noter(moment, Instant::now());
                }
            });
        });
        let guetteur = Guetteur::commencer();
        let moins = |e: &dyn Display| {
            journal::avertissement(format_args!("ESSAI : les arrêts en diront moins ({e})"));
        };
        let _ = ecoute.as_ref().inspect_err(|e| moins(e));
        let _ = guetteur.as_ref().inspect_err(|e| moins(e));
        let guetteur = guetteur.ok();
        let battement = Timer::default();
        battement.start(TimerMode::Repeated, BATTEMENT, move || {
            battre(quoi, guetteur.as_ref());
        });
        Self {
            battement,
            _messages: ecoute.ok(),
        }
    }

    /// Cesse de veiller, et rend le plus long arrêt, même sous le seuil.
    pub fn finir(self) -> Duration {
        self.battement.stop();
        RELEVE.take().map_or(Duration::ZERO, |releve| releve.pire)
    }
}

fn battre(quoi: &str, guetteur: Option<&Guetteur>) {
    let maintenant = Instant::now();
    let piles = guetteur.map_or_else(Vec::new, Guetteur::battre);
    let dit = RELEVE.with_borrow_mut(|releve| {
        let releve = releve.as_mut()?;
        let avant = std::mem::replace(&mut releve.battement, maintenant);
        let travaux = std::mem::take(&mut releve.travaux);
        let messages = releve.messages.prendre();
        let arret = maintenant - avant;
        releve.pire = releve.pire.max(arret);
        let pris = temps_du_fil();
        let pris_avant = std::mem::replace(&mut releve.processeur, pris);
        (arret > SEUIL).then(|| {
            let processeur = pris.zip(pris_avant).map(|(apres, avant)| apres - avant);
            format!(
                "ESSAI arrêt pendant {quoi}, à {} s : {} ({} de processeur) : {}{}{}",
                journal::decimale((avant - releve.debut).as_secs_f64(), 2),
                texte_ms(arret),
                processeur.map_or_else(|| "?".to_owned(), texte_ms),
                decrire(&travaux, avant, maintenant),
                messages::decrire(&messages, avant, maintenant),
                guetteur::decrire(&piles)
            )
        })
    });
    if let Some(dit) = dit {
        journal::info(dit);
    }
}

/// Ce qui s'est fait de `debut` à `fin` : les travaux qui comptent, chacun avec ceux qu'il contient, puis ce
/// qui n'est à aucun (Slint, winit, un message de Windows, ou le fil qui n'a pas eu la main).
fn decrire(travaux: &[Travail], debut: Instant, fin: Instant) -> String {
    let duree = |t: &Travail| t.fin.unwrap_or(fin).min(fin) - t.debut.max(debut);
    let nommes: Duration = travaux.iter().filter(|t| t.dans == 0).map(duree).sum();
    let mut dits: Vec<String> = (travaux.iter().filter(|t| duree(t) >= COURT))
        .map(|t| format!("{}{} {}", "> ".repeat(t.dans), t.nom, texte_ms(duree(t))))
        .collect();
    let courts = travaux.iter().filter(|t| t.dans == 0 && duree(t) < COURT);
    let courts: Vec<Duration> = courts.map(duree).collect();
    if !courts.is_empty() {
        let total = courts.iter().sum();
        dits.push(format!(
            "{} travaux courts {}",
            courts.len(),
            texte_ms(total)
        ));
    }
    let reste = (fin - debut).saturating_sub(nommes);
    dits.push(format!("hors des travaux nommés {}", texte_ms(reste)));
    dits.join(" ; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_arret_dit_ses_travaux_et_ce_qui_n_est_a_aucun() {
        let zero = Instant::now();
        let ms = |n| zero + Duration::from_millis(n);
        let travail = |nom: &str, dans, debut, fin| Travail {
            nom: nom.to_owned(),
            dans,
            debut: ms(debut),
            fin: Some(ms(fin)),
        };
        let travaux = [
            travail("la fin", 0, 10, 90),
            travail("les onglets", 1, 20, 80),
            travail("une avancée", 0, 90, 92),
            travail("le dessin", 0, 100, 130),
        ];
        assert_eq!(
            decrire(&travaux, zero, ms(200)),
            "la fin 80,0 ms ; > les onglets 60,0 ms ; le dessin 30,0 ms ; 1 travaux courts 2,0 ms ; hors des \
             travaux nommés 88,0 ms"
        );
    }

    #[test]
    fn sans_veille_un_travail_se_fait_sans_nom() {
        let rendu = pendant(|| -> String { panic!("le nom ne se calcule pas") }, || 3);
        assert_eq!(rendu, 3);
    }

    #[test]
    fn un_travail_garde_ceux_qu_il_contient() {
        let zero = Instant::now();
        RELEVE.set(Some(Releve {
            debut: zero,
            battement: zero,
            processeur: None,
            travaux: Vec::new(),
            ouverts: 0,
            messages: Messages::default(),
            pire: Duration::ZERO,
        }));
        pendant(|| "a", || pendant(|| "b", || ()));
        pendant(|| "c", || ());
        let releve = RELEVE.take().unwrap();
        let vus: Vec<_> = (releve.travaux.iter())
            .map(|t| (t.nom.as_str(), t.dans, t.fin.is_some()))
            .collect();
        assert_eq!(vus, [("a", 0, true), ("b", 1, true), ("c", 0, true)]);
    }
}
