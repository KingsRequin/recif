//! Combien de temps une recherche attend ses disques.

use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use super::voies::{EnCours, Fait, Suivant};

pub(super) struct Delais {
    /// Pas finie après ce temps, la recherche montre déjà ce que les disques ont dit.
    pub(super) premier: Duration,
    /// Sans réponse depuis ce temps, les disques qu'on attend sont muets.
    pub(super) silence: Duration,
    /// Une recherche ne dure pas plus, même si des disques très lents répondent encore.
    pub(super) total: Duration,
}

/// Un disque endormi met jusqu'à dix secondes à repartir.
pub(super) const DELAIS: Delais = Delais {
    premier: Duration::from_secs(1),
    silence: Duration::from_secs(10),
    total: Duration::from_secs(30),
};

impl Delais {
    /// Combien attendre encore, et si la recherche continue ensuite : elle ne montre qu'une fois ce qu'elle a
    /// (`montre`). `ecoule` part de son début, `silence` de la dernière réponse.
    fn reste(&self, ecoule: Duration, silence: Duration, montre: bool) -> (Duration, bool) {
        let avant_la_fin = self.total.saturating_sub(ecoule);
        let avant_l_abandon = self.silence.saturating_sub(silence).min(avant_la_fin);
        let avant_de_montrer = self.premier.saturating_sub(ecoule);
        if montre || avant_de_montrer > avant_l_abandon {
            (avant_l_abandon, false)
        } else {
            (avant_de_montrer, true)
        }
    }

    /// Vrai s'il reste de quoi demander encore un dossier : abandonné avant la fin d'un silence entier, un disque
    /// sain passerait pour muet.
    pub(super) fn permet_de_revoir(&self, ecoule: Duration) -> bool {
        ecoule + self.silence <= self.total
    }
}

/// L'attente d'une vraie recherche, qui commence maintenant.
pub(super) fn patience<C, P>(
    delais: Delais,
) -> impl FnMut(&Receiver<Fait<C>>, &EnCours<P>) -> Suivant<C> {
    let debut = Instant::now();
    let mut derniere = debut;
    let mut montre = false;
    move |faits, _| {
        let (reste, continue_) = delais.reste(debut.elapsed(), derniere.elapsed(), montre);
        if let Ok(fait) = faits.recv_timeout(reste) {
            derniere = Instant::now();
            return Suivant::Fait(fait);
        }
        if continue_ {
            montre = true;
            return Suivant::Tarde;
        }
        // Ce qui se demande ensuite, à d'autres disques, a son propre silence.
        derniere = Instant::now();
        Suivant::Abandon
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    const COURTS: Delais = Delais {
        premier: Duration::from_secs(1),
        silence: Duration::from_secs(10),
        total: Duration::from_secs(30),
    };

    fn reste(ecoule: u64, silence: u64, montre: bool) -> (u64, bool) {
        let (reste, ensuite) = COURTS.reste(
            Duration::from_millis(ecoule),
            Duration::from_millis(silence),
            montre,
        );
        (reste.as_millis() as u64, ensuite)
    }

    #[test]
    fn un_court_silence_montre_puis_un_long_abandonne() {
        assert_eq!(reste(0, 0, false), (1000, true));
        assert_eq!(reste(400, 100, false), (600, true));
        assert_eq!(reste(6000, 1000, true), (9000, false));
        assert_eq!(reste(15_000, 10_000, true), (0, false));
        // Un fil pris ailleurs revient tard : ce qu'on a se montre, puis plus rien n'est à attendre.
        assert_eq!(reste(12_000, 12_000, false), (0, true));
        assert_eq!(reste(12_000, 12_000, true), (0, false));
    }

    /// Un disque qui répond au goutte-à-goutte ne repousse pas ce que les autres ont déjà dit.
    #[test]
    fn la_premiere_reponse_se_compte_du_debut() {
        assert_eq!(reste(900, 0, false), (100, true));
        assert_eq!(reste(1000, 0, false), (0, true));
        assert_eq!(reste(5400, 400, false), (0, true));
    }

    /// Revoir un dossier demande de quoi reconnaître un disque muet : sinon, un disque sain passerait pour tel.
    #[test]
    fn rien_ne_se_revoit_sans_le_temps_d_un_silence() {
        let permet = |ecoule| COURTS.permet_de_revoir(Duration::from_secs(ecoule));
        assert!(permet(0) && permet(20));
        assert!(!permet(21) && !permet(30) && !permet(31));
    }

    /// Un disque très lent répond toujours avant la fin du silence : la recherche finit quand même.
    #[test]
    fn une_recherche_ne_dure_pas_toujours() {
        assert_eq!(reste(25_000, 0, true), (5000, false));
        assert_eq!(reste(31_000, 0, true), (0, false));
        assert_eq!(reste(29_500, 0, true), (500, false));
    }

    /// Sans attendre pour de bon : tout silence est déjà trop long.
    #[test]
    fn la_vraie_attente_montre_une_fois_et_rend_les_reponses_arrivees() {
        let mut attendre = patience::<(), ()>(Delais {
            premier: Duration::ZERO,
            silence: Duration::ZERO,
            total: Duration::from_secs(3600),
        });
        let (envoi, faits) = mpsc::channel();
        let en_cours = EnCours::new();
        let repondre = || envoi.send(Fait::Panique(1)).unwrap();
        repondre();
        assert!(matches!(attendre(&faits, &en_cours), Suivant::Fait(_)));
        assert!(matches!(attendre(&faits, &en_cours), Suivant::Tarde));
        repondre();
        assert!(matches!(attendre(&faits, &en_cours), Suivant::Fait(_)));
        assert!(matches!(attendre(&faits, &en_cours), Suivant::Abandon));
    }
}
