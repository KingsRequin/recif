//! Lancer une commande chez le téléphone, et relire ce qu'elle a fait.

use std::time::{Duration, Instant};

use recif_core::apercu::Jeton;
use recif_core::distant::adb::{self, BLOC_MAX, flux};
use recif_core::distant::commande::Commande;
use recif_core::distant::{CheminDistant, Panne};

use super::SessionAdb;
use super::poste::{ECRITURE, appeler, chez};

/// Ce qu'un arrêt laisse encore à une commande partie pour dire si c'est fait.
pub(super) const GRACE: Duration = Duration::from_millis(400);

/// Ce qu'un arrêt laisse ensuite à la relecture, prises neuves comprises.
const RELECTURE: Duration = Duration::from_secs(1);

/// Fait, ou pourquoi non.
pub(super) type Verdict = Result<(), Panne>;

/// Comment une commande a fini.
pub(super) enum Fin {
    /// Bien, avec ce qu'elle a écrit.
    Bien(Vec<u8>),
    /// Mal, pour cette raison.
    Mal(Panne),
}

impl SessionAdb {
    /// Lance cette commande, et dit comment elle a fini. Une panne qui ne ferme pas la session : elle n'est pas partie. Avec une
    /// `grace`, elle change quelque chose : voir
    /// [`Prise::tenir`](super::prise::Prise::tenir).
    pub(super) fn lancer(
        &mut self,
        commande: &Commande,
        grace: Option<Duration>,
        jeton: &Jeton,
    ) -> Result<Fin, Panne> {
        if !self.sait_finir {
            return Err(Panne::NonPrisEnCharge);
        }
        let mut prise = chez(&*self.poste, &self.serie, self.fin, jeton)?;
        // Arrêté avant de partir : rien n'a changé.
        if jeton.perime() {
            return Err(Panne::Arretee);
        }
        if let Some(grace) = grace {
            prise.tenir(grace);
        }
        // Un disque lent finit bien par répondre.
        prise.patienter(prise.patience().max(ECRITURE));
        let service = adb::commander(commande);
        appeler(&mut prise, service, jeton)?.map_err(|_| Panne::ConnexionEchouee)?;
        let (mut sortie, mut erreurs) = (Vec::new(), Vec::new());
        loop {
            let [genre] = prise.fixe(jeton)?;
            let longueur = prise.nombre(jeton)?;
            let place = match genre {
                flux::FIN if longueur == 1 => {
                    return match prise.fixe(jeton)? {
                        [0] => Ok(Fin::Bien(sortie)),
                        [_] => Ok(Fin::Mal(adb::refus_d_un_geste(&erreurs))),
                    };
                }
                flux::SORTIE => &mut sortie,
                flux::ERREURS => &mut erreurs,
                _ => return Err(Panne::ReponseIllisible),
            };
            // Aucune de ces commandes n'en dit tant.
            if longueur > BLOC_MAX - place.len() {
                return Err(Panne::ReponseIllisible);
            }
            place.extend(prise.octets(longueur, jeton)?);
        }
    }

    /// Ce qu'écrit une commande qui ne change rien.
    pub(super) fn demander_un_texte(
        &mut self,
        commande: &Commande,
        jeton: &Jeton,
    ) -> Result<Vec<u8>, Panne> {
        match self.lancer(commande, None, jeton)? {
            Fin::Bien(texte) => Ok(texte),
            Fin::Mal(panne) => Err(panne),
        }
    }

    /// Lance une commande qui change quelque chose, puis juge de ce qui est là, même si elle dit avoir échoué : `juger` reçoit alors
    /// pourquoi. Il rend son verdict, ou la panne qui l'a empêché de voir : ce qui est parti sans pouvoir se relire est incertain.
    /// Une réponse perdue ne dit pas si c'est fait : seul ce jugement peut encore dire oui.
    pub(super) fn commander(
        &mut self,
        commande: &Commande,
        jeton: &Jeton,
        juger: impl Fn(&mut Self, Option<Panne>, &Jeton) -> Result<Verdict, Panne>,
    ) -> Verdict {
        let (refus, perdue) = match self.lancer(commande, Some(GRACE), jeton) {
            Ok(Fin::Bien(_)) => (None, None),
            Ok(Fin::Mal(panne)) => (Some(panne), None),
            Err(panne) if panne.ferme_la_session() => (None, Some(panne)),
            Err(panne) => return Err(panne),
        };
        let juge = self.relire(jeton, |s, jeton| juger(s, refus, jeton));
        match (juge, perdue) {
            (Ok(Ok(())), _) => Ok(()),
            (_, Some(panne)) => Err(panne),
            (Ok(refuse), None) => refuse,
            (Err(panne), None) if panne.ferme_la_session() => Err(panne),
            (Err(_), None) => Err(Panne::Incertaine),
        }
    }

    /// Fait `f` même après un arrêt, qui ne lui laisse alors que [`RELECTURE`].
    pub(super) fn relire<R>(
        &mut self,
        jeton: &Jeton,
        f: impl Fn(&mut Self, &Jeton) -> Result<R, Panne>,
    ) -> Result<R, Panne> {
        if !jeton.perime() {
            let rendu = f(self, jeton);
            if !matches!(rendu, Err(Panne::Arretee)) {
                return rendu;
            }
        }
        // Aucune prise bornée ne doit servir ensuite, ni aucune autre maintenant.
        self.prise = None;
        self.fin = Some(Instant::now() + RELECTURE);
        let rendu = f(self, &Jeton::new(Default::default(), 0));
        self.prise = None;
        self.fin = None;
        rendu
    }

    /// Le vrai chemin, tous les liens suivis.
    pub(super) fn demander_le_vrai(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<CheminDistant, Panne> {
        // `readlink` ne dit pas pourquoi il échoue.
        self.suivre(chemin, jeton)?;
        self.lire_le_vrai(chemin, jeton)
    }

    /// De même, pour ce qu'on vient de [suivre](Self::suivre).
    pub(super) fn lire_le_vrai(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<CheminDistant, Panne> {
        let vrai = self.demander_un_texte(&Commande::CheminReel(chemin), jeton)?;
        CheminDistant::new(vrai).ok_or(Panne::ReponseIllisible)
    }
}
