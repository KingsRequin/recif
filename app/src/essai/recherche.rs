//! L'essai de recherche, `recif.exe --essai-recherche <dossier> <texte>` : tape le texte lettre par lettre,
//! une toutes les 12 ms, dans « Ici » puis dans « Partout », et écrit au journal ce que coûte chaque
//! lettre, et le temps de la dernière frappe au premier étage montré, puis à tous les résultats. Il
//! interroge le vrai Everything, en lecture seule : à lancer à la main, jamais par un test.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use recif_core::requete::{Portee, Recherche};
use recif_sys::chrome::BarreDeTitre;
use recif_sys::systeme;
use slint::{Timer, TimerMode};

use super::{
    CALME, DELAI_OUVERTURE, Images, REPIT, SONDAGE, echouer, finir, image_apres, texte_ms,
};
use crate::journal::{self, mo};
use crate::liaison;
use crate::liaison::recherche::{Avancement, chercher, montree};
use crate::panneau::Etat;

/// La frappe la plus rapide qu'une recherche doit suivre.
const ENTRE_DEUX_LETTRES: Duration = Duration::from_millis(12);
/// Le pas du sondage, une fois tout tapé.
const PAS: Duration = Duration::from_millis(1);
/// Laissé à l'image qui montre les derniers résultats.
const DERNIERE_IMAGE: Duration = Duration::from_millis(300);
const PORTEES: [Portee; 2] = [Portee::Ici, Portee::Partout];

/// Lance l'essai sur la fenêtre `numero`, une fois son dossier lu et montré.
pub fn lancer(numero: u64, barre: Rc<BarreDeTitre>, texte: String) {
    let debut = Instant::now();
    let calme = Cell::new(debut);
    let minuteur = Rc::new(Timer::default());
    let arret = minuteur.clone();
    minuteur.start(TimerMode::Repeated, SONDAGE, move || {
        if !liaison::au_repos(numero) {
            calme.set(Instant::now());
        }
        if debut.elapsed() > DELAI_OUVERTURE {
            arret.stop();
            echouer("le dossier n'a pas fini de se montrer");
        } else if calme.get().elapsed() >= CALME {
            arret.stop();
            taper(numero, barre.clone(), texte.clone(), 0);
        }
    });
}

/// Le texte tel qu'il est après chaque frappe.
fn frappes(texte: &str) -> Vec<String> {
    let fins = texte.char_indices().map(|(i, c)| i + c.len_utf8());
    fins.map(|fin| texte[..fin].to_owned()).collect()
}

/// Tape `texte` dans la portée de ce rang de [`PORTEES`], puis attend ses résultats.
fn taper(numero: u64, barre: Rc<BarreDeTitre>, texte: String, rang: usize) {
    let Some(&portee) = PORTEES.get(rang) else {
        finir();
        return;
    };
    let images = Images::default();
    barre.chronometrer_les_peintures(Box::new({
        let images = images.clone();
        move |debut, fin| images.borrow_mut().push((debut, fin))
    }));
    let mut frappes = frappes(&texte).into_iter().peekable();
    let mut appels = Vec::new();
    let minuteur = Rc::new(Timer::default());
    let arret = minuteur.clone();
    minuteur.start(TimerMode::Repeated, ENTRE_DEUX_LETTRES, move || {
        let Some(frappe) = frappes.next() else {
            return;
        };
        let debut = Instant::now();
        chercher(
            numero,
            Recherche {
                texte: frappe,
                portee,
                ..Recherche::default()
            },
        );
        appels.push(debut.elapsed());
        if frappes.peek().is_none() {
            arret.stop();
            let frappe = Frappe {
                portee,
                texte: texte.clone(),
                derniere: debut,
                appels: std::mem::take(&mut appels),
            };
            attendre(numero, barre.clone(), frappe, images.clone(), rang);
        }
    });
}

/// Ce qui a été tapé, et ce que chaque lettre a pris au fil de l'interface.
struct Frappe {
    portee: Portee,
    texte: String,
    derniere: Instant,
    appels: Vec<Duration>,
}

/// Attend la fin de la recherche et son image, écrit la mesure, puis passe à la portée suivante.
fn attendre(numero: u64, barre: Rc<BarreDeTitre>, frappe: Frappe, images: Images, rang: usize) {
    let minuteur = Rc::new(Timer::default());
    let arret = minuteur.clone();
    let mut tour = Instant::now();
    let mut pris = Duration::ZERO;
    // Le tour d'avant celui qui a vu le premier étage, ou la fin : ils sont arrivés depuis.
    let mut premier: Option<Instant> = None;
    let mut finie: Option<Instant> = None;
    minuteur.start(TimerMode::Repeated, PAS, move || {
        let avant = std::mem::replace(&mut tour, Instant::now());
        let Some(Avancement {
            etat,
            a_repondu,
            nombre,
        }) = montree(numero)
        else {
            arret.stop();
            echouer("la fenêtre a disparu pendant la recherche");
            return;
        };
        if finie.is_none() {
            pris = pris.max(tour - avant);
            if a_repondu {
                premier.get_or_insert(avant);
            }
            if matches!(etat, Etat::Finie | Etat::Echouee(_)) {
                finie = Some(avant);
            }
            return;
        }
        let image_de = |arrivee: Option<Instant>| image_apres(&images.borrow(), arrivee?);
        let montres = image_de(finie);
        if montres.is_none() && finie.is_some_and(|f| f.elapsed() < DERNIERE_IMAGE) {
            return;
        }
        arret.stop();
        barre.ne_plus_chronometrer();
        let premiere = image_apres(&images.borrow(), frappe.derniere);
        let depuis = |image: Option<Instant>| {
            image.map_or_else(
                || "sans image".to_owned(),
                |image| texte_ms(image.saturating_duration_since(frappe.derniere)),
            )
        };
        let lettres = u32::try_from(frappe.appels.len()).unwrap_or(u32::MAX).max(1);
        journal::info(format_args!(
            "ESSAI recherche {:?} de « {} » : {lettres} lettres, une toutes les {} ms, {} dans l'appel ({} au \
             plus) ; de la dernière à l'image suivante {}, au premier étage montré {}, à tous les résultats {} ({nombre} \
             éléments, {etat:?}) ; fil de l'interface pris {} au plus, mémoire privée {}",
            frappe.portee,
            frappe.texte,
            ENTRE_DEUX_LETTRES.as_millis(),
            texte_ms(frappe.appels.iter().sum::<Duration>() / lettres),
            texte_ms(frappe.appels.iter().max().copied().unwrap_or_default()),
            depuis(premiere),
            depuis(image_de(premier)),
            depuis(montres),
            texte_ms(pris),
            mo(systeme::memoire_privee()),
        ));
        if matches!(etat, Etat::Echouee(_)) {
            echouer("Everything n'a pas répondu jusqu'au bout");
            return;
        }
        let (barre, texte) = (barre.clone(), frappe.texte.clone());
        Timer::single_shot(REPIT, move || taper(numero, barre, texte, rang + 1));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_frappe_par_lettre() {
        assert_eq!(frappes("été"), ["é", "ét", "été"]);
        assert_eq!(frappes(""), [""; 0]);
    }
}
