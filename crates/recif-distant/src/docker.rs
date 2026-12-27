//! Le Docker d'un serveur : lancer la commande, juger sa réponse, et essayer `sudo` une seule fois (R2566 à R2568).

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use recif_core::apercu::Jeton;
use recif_core::distant::commande::{Cibles, CommandeDocker};
use recif_core::distant::docker::{
    ActionDocker, Constat, PanneDocker, Parc, Reglages, lire, lire_les_reglages,
};
use recif_core::distant::{Alias, Panne};

use crate::ssh::commande::{Attente, Echec, commander};

/// Voir et conduire les conteneurs des serveurs. Bloquant, une connexion par appel ; c'est à l'appelant de n'en faire qu'un à
/// la fois par serveur pour lire (R2566), et par conteneur pour agir (R2571).
pub trait Docker: Send + Sync {
    /// Tous les conteneurs d'un serveur. Un `jeton` périmé rend la main sans tarder, par [`Panne::Arretee`].
    ///
    /// Si Docker refuse ce compte, `sudo -n` s'essaie, une fois par serveur ; s'il convient, toutes les lectures y passent ensuite,
    /// et [`Parc::avec_sudo`] le dit. S'il refuse, il ne se retente qu'après [`Self::reessayer`].
    fn parc(&self, alias: &Alias, jeton: &Jeton) -> Result<Parc, PanneDocker>;

    /// De même, avec les réglages de chacun : ce qu'il faut savoir avant de demander s'il faut arrêter ou redémarrer (R2670).
    /// Rien ne se rend à moitié.
    fn parc_et_reglages(
        &self,
        alias: &Alias,
        jeton: &Jeton,
    ) -> Result<(Parc, Reglages), PanneDocker>;

    /// L'utilisateur demande à réessayer : un refus de `sudo` s'oublie, et la lecture suivante l'essaiera de nouveau. À appeler sur
    /// ce geste seulement : chaque essai raté s'inscrit au journal du serveur. Ne joint personne.
    fn reessayer(&self, alias: &Alias);

    /// Fait une action, telle que la question l'a montrée : ses conteneurs, et par `sudo` ou non. Relit la liste juste avant, et ne
    /// part pas si elle a changé ; suit l'ordre des dépendances d'un projet (R2660) ; attend sa fin, deux minutes au plus ; puis
    /// relit, qu'elle ait réussi ou non : le [`Constat`] dit ce qui est là, et pourquoi (R2661).
    ///
    /// Un `jeton` périmé avant qu'elle ne parte l'empêche ; après, il n'y change rien (R2572). En erreur, il n'y a pas de liste relue :
    /// une [`PanneDocker::Lieu`] n'a rien fait partir ; toute autre peut suivre une action déjà faite.
    fn agir(
        &self,
        alias: &Alias,
        action: &ActionDocker,
        jeton: &Jeton,
    ) -> Result<Constat, PanneDocker>;
}

/// Relire, vérifier, agir, relire. Les trois fermetures joignent Docker comme `action` le veut.
pub(crate) fn conduire(
    action: &ActionDocker,
    jeton: &Jeton,
    lire: impl Fn(&Jeton) -> Result<Parc, PanneDocker>,
    reglages: impl FnOnce(&CommandeDocker) -> Result<Reglages, PanneDocker>,
    faire: impl FnOnce(&CommandeDocker) -> Result<(), PanneDocker>,
) -> Result<Constat, PanneDocker> {
    let avant = lire(jeton)?;
    if let Err(cause) = action.verifier(&avant) {
        return Ok(action.rien_n_est_parti(avant, cause));
    }
    let reglages = match action.a_lire_avant().map(|commande| reglages(&commande)) {
        // Seul, il n'a pas d'ordre à suivre ; éclairée, elle sait le sien.
        None => Some(Reglages::new()),
        Some(Ok(reglages)) => Some(reglages),
        Some(Err(PanneDocker::Lieu(panne))) => return Err(panne.into()),
        // Un des conteneurs vient de partir.
        Some(Err(PanneDocker::Disparu)) => {
            return Ok(action.rien_n_est_parti(avant, PanneDocker::AChange));
        }
        Some(Err(_)) => None,
    };
    if jeton.perime() {
        return Err(Panne::Arretee.into());
    }
    let (commande, ordre_sur) = action.commande(reglages.as_ref());
    let cause = match faire(&commande) {
        Ok(()) => None,
        Err(PanneDocker::Lieu(panne)) => return Err(panne.into()),
        Err(cause) => Some(cause),
    };
    // Partie, elle ne s'arrête plus, et sa relecture non plus.
    match (lire(&Jeton::new(Arc::default(), 0)), cause) {
        (Ok(parc), cause) => Ok(action.constater(parc, cause, ordre_sur)),
        // Seul, ce que Docker en a dit suffit ; d'un projet, une partie a pu se faire.
        (Err(_), Some(cause)) if !action.entier() => Err(cause),
        (Err(_), _) => Err(PanneDocker::Incertaine),
    }
}

/// Les réglages de ceux que Docker a trouvés.
pub(crate) struct ReglagesLus {
    pub lus: Reglages,
    /// Il a dit qu'un autre, au moins, n'est plus là.
    pub partis: bool,
}

/// La liste, puis les réglages de tous ses conteneurs, lus par `sudo` si elle l'a été. Un conteneur parti entre les deux n'est pas
/// dans ce qui se rend, et n'en prive pas les autres.
pub(crate) fn tout_relire(
    lire: impl Fn() -> Result<Parc, PanneDocker>,
    reglages: impl Fn(&CommandeDocker, bool) -> Result<ReglagesLus, PanneDocker>,
) -> Result<(Parc, Reglages), PanneDocker> {
    let une_fois = || {
        let parc = lire()?;
        let ids: Vec<_> = parc.conteneurs().map(|c| c.id.clone()).collect();
        let (mut lus, mut partis) = (Reglages::new(), false);
        for lot in Cibles::par_lots(ids.clone()) {
            let lot = reglages(&CommandeDocker::Reglages(lot), parc.avec_sudo)?;
            lus.extend(lot.lus);
            partis |= lot.partis;
        }
        match partis || ids.iter().all(|id| lus.contains_key(id)) {
            true => Ok((parc, lus, partis)),
            false => Err(PanneDocker::Illisible),
        }
    };
    let (mut parc, mut lus, partis) = une_fois()?;
    if partis {
        // Recréé, il est revenu sous un autre identifiant. Un serveur qui en change sans arrêt, lui, ne s'attend pas.
        (parc, lus, _) = une_fois()?;
        parc.garder(|id| lus.contains_key(id));
    }
    Ok((parc, lus))
}

/// La plus longue réponse qui se lise.
const REPONSE_MAX: usize = 4 << 20;

/// Sans un octet pendant ce temps, le serveur ne répond plus.
const SILENCE: Duration = Duration::from_secs(30);

/// Docker laisse d'office 10 s à un conteneur pour finir, parfois plus.
const PATIENCE: Duration = Duration::from_secs(120);

/// Ce que l'on sait des droits du compte sur le Docker d'un serveur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Droit {
    /// Une lecture essaie `sudo` : les autres attendent ce qu'elle en saura.
    EnEssai,
    ParSudo,
    /// `sudo` a refusé ainsi, et ne se retente pas avant un geste.
    SansSudo(PanneDocker),
}

/// Ce qui lance une commande, par `sudo` ou non, et rend sa réponse ; le jeton est celui d'une lecture.
type Lanceur<'a> = &'a dyn Fn(&CommandeDocker, bool, &Jeton) -> Result<Vec<u8>, Echec>;

/// Le souvenir des droits, un par serveur.
#[derive(Default)]
pub(crate) struct Moteur {
    droits: Mutex<HashMap<Alias, Droit>>,
    change: Condvar,
}

/// L'essai de `sudo` en cours. Lâché sans réponse sûre, il s'oublie : la lecture suivante essaiera.
struct Essai<'a> {
    moteur: &'a Moteur,
    alias: &'a Alias,
    appris: Option<Droit>,
}

impl Drop for Essai<'_> {
    fn drop(&mut self) {
        let mut droits = self.moteur.droits();
        match self.appris {
            Some(droit) => droits.insert(self.alias.clone(), droit),
            None => droits.remove(self.alias),
        };
        self.moteur.change.notify_all();
    }
}

impl Moteur {
    fn droits(&self) -> MutexGuard<'_, HashMap<Alias, Droit>> {
        self.droits.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ce que l'on sait, une fois fini l'essai d'un autre.
    fn droit(&self, alias: &Alias, jeton: &Jeton) -> Result<Option<Droit>, PanneDocker> {
        let mut droits = self.droits();
        loop {
            if jeton.perime() {
                return Err(Panne::Arretee.into());
            }
            match droits.get(alias).copied() {
                Some(Droit::EnEssai) => {}
                su => return Ok(su),
            }
            // Rien ne réveille un jeton périmé : on le regarde.
            let attente = self.change.wait_timeout(droits, Duration::from_millis(50));
            droits = attente.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Prend l'essai de `sudo` ; `None` si un autre l'a pris ou fini depuis.
    fn essayer<'a>(&'a self, alias: &'a Alias) -> Option<Essai<'a>> {
        let mut droits = self.droits();
        if droits.contains_key(alias) {
            return None;
        }
        droits.insert(alias.clone(), Droit::EnEssai);
        Some(Essai {
            moteur: self,
            alias,
            appris: None,
        })
    }

    pub fn parc(&self, alias: &Alias, jeton: &Jeton, lancer: Lanceur) -> Result<Parc, PanneDocker> {
        let lister = |sudo| lister(lancer, sudo, jeton);
        if self.droit(alias, jeton)? == Some(Droit::ParSudo) {
            let lu = lister(true);
            if let Err(panne @ (PanneDocker::Refuse | PanneDocker::SudoRefuse)) = lu {
                self.droits().insert(alias.clone(), Droit::SansSudo(panne));
            }
            return lu;
        }
        // Même après un `sudo` refusé : le compte a pu recevoir le droit entre-temps.
        let lu = lister(false);
        if lu != Err(PanneDocker::Refuse) {
            return lu;
        }
        let Some(mut essai) = self.essayer(alias) else {
            return match self.droit(alias, jeton)? {
                Some(Droit::ParSudo) => lister(true),
                Some(Droit::SansSudo(panne)) => Err(panne),
                Some(Droit::EnEssai) | None => lu,
            };
        };
        if jeton.perime() {
            return Err(Panne::Arretee.into());
        }
        let lu = lister(true);
        essai.appris = match &lu {
            // Une connexion ratée n'apprend rien ; tout autre échec vient de Docker, que `sudo` a donc laissé joindre.
            Err(PanneDocker::Lieu(_)) => None,
            Err(panne @ (PanneDocker::Refuse | PanneDocker::SudoRefuse)) => {
                Some(Droit::SansSudo(*panne))
            }
            _ => Some(Droit::ParSudo),
        };
        lu
    }

    pub fn parc_et_reglages(
        &self,
        alias: &Alias,
        jeton: &Jeton,
        lancer: Lanceur,
    ) -> Result<(Parc, Reglages), PanneDocker> {
        tout_relire(
            || self.parc(alias, jeton, lancer),
            |commande, sudo| ceux_qui_sont_la(lancer(commande, sudo, jeton)),
        )
    }

    /// Oublie un refus de `sudo` ; un essai en cours continue, un accord reste.
    pub fn reessayer(&self, alias: &Alias) {
        let mut droits = self.droits();
        if let Some(Droit::SansSudo(_)) = droits.get(alias) {
            droits.remove(alias);
        }
    }
}

fn lister(lancer: Lanceur, sudo: bool, jeton: &Jeton) -> Result<Parc, PanneDocker> {
    let reponse = juger(lancer(&CommandeDocker::Lister, sudo, jeton))?;
    Ok(Parc::ranger(lire(&reponse)?, sudo))
}

/// `sudo` est celui de la question, quoi qu'une autre fenêtre ait appris depuis (R2591).
pub(crate) fn agir(
    action: &ActionDocker,
    jeton: &Jeton,
    lancer: Lanceur,
) -> Result<Constat, PanneDocker> {
    if jeton.perime() {
        return Err(Panne::Arretee.into());
    }
    let sudo = action.avec_sudo();
    conduire(
        action,
        jeton,
        |jeton| lister(lancer, sudo, jeton),
        |commande| lire_les_reglages(&juger(lancer(commande, sudo, jeton))?),
        |commande| juger(lancer(commande, sudo, jeton)).map(drop),
    )
}

/// `inspect` écrit les réglages de ceux qu'il trouve, puis échoue s'il en manque.
fn ceux_qui_sont_la(rendu: Result<Vec<u8>, Echec>) -> Result<ReglagesLus, PanneDocker> {
    let (reponse, partis) = match rendu {
        Err(Echec::Commande {
            code,
            plaintes,
            ecrit,
        }) if PanneDocker::d_une_commande(code, &plaintes) == PanneDocker::Disparu => (ecrit, true),
        rendu => (juger(rendu)?, false),
    };
    let lus = lire_les_reglages(&reponse)?;
    Ok(ReglagesLus { lus, partis })
}

fn juger(rendu: Result<Vec<u8>, Echec>) -> Result<Vec<u8>, PanneDocker> {
    rendu.map_err(|echec| match echec {
        Echec::Lieu(panne) => panne.into(),
        Echec::Commande { code, plaintes, .. } => PanneDocker::d_une_commande(code, &plaintes),
        Echec::TropGrand => PanneDocker::Illisible,
        Echec::TropLong => PanneDocker::TropLong,
        Echec::Incertain => PanneDocker::Incertaine,
    })
}

/// Lance pour de bon, chez `alias`.
pub(crate) fn chez(
    alias: &Alias,
    commande: &CommandeDocker,
    sudo: bool,
    jeton: &Jeton,
) -> Result<Vec<u8>, Echec> {
    let attente = match commande {
        CommandeDocker::Lister | CommandeDocker::Reglages(_) => Attente::Lecture(jeton, SILENCE),
        CommandeDocker::Demarrer(_)
        | CommandeDocker::Arreter(_)
        | CommandeDocker::Redemarrer(_) => Attente::Changement(PATIENCE),
    };
    commander(alias, &commande.ligne(sudo), REPONSE_MAX, attente)
}

#[cfg(test)]
mod tests;
