//! Ce que l'essai d'une page écrit au journal. Il ne reçoit que des nombres et des durées : aucun nom ni
//! chemin ne peut s'y glisser.

use std::time::Duration;

use recif_core::mesure::{Peinture, fluidite};

use crate::essai::texte_ms;
use crate::journal::mo;

/// Ce qu'une ouverture de la page a coûté, compté depuis le geste.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ouverture {
    /// Les fiches montrées, et celles dont le disque n'a pas répondu.
    pub fiches: usize,
    pub muettes: usize,
    /// Celles que la page plaçait déjà au retour du geste, donc dans sa première image.
    pub d_emblee: usize,
    /// Le geste lui-même, sur le fil de l'interface.
    pub appel: Duration,
    /// La fin de la première image, puis de celle où plus rien ne manque ; `None` : rien ne s'est dessiné.
    pub premiere: Option<Duration>,
    pub complete: Option<Duration>,
    /// Le plus long temps sans que le fil de l'interface revienne à sa boucle.
    pub pris: Duration,
}

fn image(duree: Option<Duration>) -> String {
    duree.map_or_else(|| "sans image".to_owned(), texte_ms)
}

/// La médiane et le pire de `durees` ; une seule absente se dit.
fn resume(durees: impl Iterator<Item = Option<Duration>>) -> String {
    let durees: Option<Vec<_>> = durees.collect();
    let Some(mut durees) = durees.filter(|durees| !durees.is_empty()) else {
        return "sans image".to_owned();
    };
    durees.sort_unstable();
    let mediane = durees[durees.len() / 2];
    let pire = durees[durees.len() - 1];
    format!("{} ({} au plus)", texte_ms(mediane), texte_ms(pire))
}

/// L'ouverture à froid ; `fabriquees` : les fiches de l'essai parmi elles.
pub fn a_froid(o: &Ouverture, fabriquees: usize) -> String {
    format!(
        "à froid : {} fiches, dont {fabriquees} fabriquées et {} au disque muet ; première image {} (avec {} \
         fiches), complète {} ; geste {}, fil de l'interface pris {} au plus",
        o.fiches,
        o.muettes,
        image(o.premiere),
        o.d_emblee,
        image(o.complete),
        texte_ms(o.appel),
        texte_ms(o.pris),
    )
}

/// Les ouvertures d'une page déjà connue.
pub fn retenue(ouvertures: &[Ouverture], fabriquees: usize) -> String {
    let au_moins = |lire: fn(&Ouverture) -> usize| ouvertures.iter().map(lire).min().unwrap_or(0);
    format!(
        "retenue, {} ouvertures : {} fiches, dont {fabriquees} fabriquées ; première image {} (avec {} fiches au \
         moins), complète {} ; geste {}, fil de l'interface pris {}",
        ouvertures.len(),
        au_moins(|o| o.fiches),
        resume(ouvertures.iter().map(|o| o.premiere)),
        au_moins(|o| o.d_emblee),
        resume(ouvertures.iter().map(|o| o.complete)),
        resume(ouvertures.iter().map(|o| Some(o.appel))),
        resume(ouvertures.iter().map(|o| Some(o.pris))),
    )
}

/// Le défilement de `course` pixels, en allers et retours.
pub fn defilement(peintures: &[Peinture], course: f32, memoire: Option<u64>) -> String {
    let images = fluidite(peintures).map_or_else(|| "aucune image".to_owned(), |f| f.to_string());
    format!(
        "défilement de {course:.0} px en allers et retours : {images} ; mémoire privée {}",
        mo(memoire)
    )
}

/// Le repos, page ouverte ; `images` : combien se sont dessinées pendant.
pub fn repos(
    duree: Duration,
    processeur: Option<Duration>,
    images: usize,
    [memoire, au_plus_haut]: [Option<u64>; 2],
) -> String {
    format!(
        "repos de {} s : {} de processeur, {images} images ; mémoire privée {}, {} au plus haut",
        duree.as_secs(),
        processeur.map_or_else(|| "?".to_owned(), texte_ms),
        mo(memoire),
        mo(au_plus_haut),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn plusieurs_ouvertures_se_resument_a_leur_mediane_et_a_la_pire() {
        let durees = |durees: &[u64]| resume(durees.iter().map(|&n| Some(ms(n))));
        assert_eq!(durees(&[30, 10, 90, 20, 40]), "30,0 ms (90,0 ms au plus)");
        // Une ouverture sans image ne se perd pas dans les autres.
        assert_eq!(resume([Some(ms(3)), None].into_iter()), "sans image");
        assert_eq!(durees(&[]), "sans image");
    }

    #[test]
    fn l_ouverture_a_froid_dit_ce_qu_elle_montre() {
        let ouverture = Ouverture {
            fiches: 22,
            muettes: 1,
            d_emblee: 0,
            appel: ms(2),
            premiere: Some(ms(9)),
            complete: Some(ms(310)),
            pris: ms(12),
        };
        assert_eq!(
            a_froid(&ouverture, 0),
            "à froid : 22 fiches, dont 0 fabriquées et 1 au disque muet ; première image 9,0 ms (avec 0 fiches), \
             complète 310,0 ms ; geste 2,0 ms, fil de l'interface pris 12,0 ms au plus"
        );
    }
}
