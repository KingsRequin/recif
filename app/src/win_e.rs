//! Win+E ouvre Récif (`recif_sys::win_e`), dans l'instance installée seulement. L'écoute du clavier suit le réglage
//! « Win+E ouvre Récif », et lui seul : éteint, aucune touche n'est écoutée.
//!
//! Tout ce qui touche à l'écoute se fait sur un fil à part ([`veilleur`]), dans l'ordre demandé : la poser et la lâcher
//! attendent le clavier ou l'Explorateur, ce que le fil de l'interface ne fait jamais. Il dort entre deux ordres. Ce que
//! l'interface fait d'un Win+E : `vie::win_e`.

mod demande;
#[cfg(test)]
pub mod faux;
#[cfg(test)]
mod tests;
mod veilleur;

use std::cell::RefCell;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use recif_lien::choix::WIN_E_PAR_CROCHET;
use recif_lien::registre::RegistreDeWindows;
use recif_lien::reglages::Reglages;
use recif_sys::win_e::{self, Ordre as OrdreDesGestes};
use recif_sys::{explorateur, reveil};

#[cfg(test)]
pub use demande::TROP_TARD;
pub use demande::{Demande, FRAICHEUR};
pub use veilleur::{Ecoute, Guet, Moyens};

use crate::incidents::{signaler, sur_la_boucle};
use crate::liaison::a_chaque_fenetre;
use crate::ouvriers::lancer;
use crate::{lien, vie};
use veilleur::{Ordre, Veilleur};

/// L'ordre à garder se lit au bilan de `--essai-win-e`.
const ORDRE: OrdreDesGestes = OrdreDesGestes::NeutrePuisDemande;

/// Le temps laissé au fil de l'écoute pour finir : celui qu'il laisse à l'Explorateur, et un peu plus.
const FIN: Duration = win_e::BORNE.saturating_add(Duration::from_secs(1));

/// Voir [`en_panne`].
static EN_PANNE: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Celle de l'instance, sur le fil de l'interface.
    static GARDE: RefCell<Option<Garde>> = const { RefCell::new(None) };
}

/// Écoute Win+E tant que le réglage est allumé, si ce Récif est l'installé. Avant la boucle de l'interface.
pub fn demarrer() {
    if !doit_ecouter(lien::permis(), WIN_E_PAR_CROCHET) {
        return;
    }
    if let Err(e) = demarrer_avec(de_windows()) {
        EN_PANNE.store(true, Ordering::Relaxed);
        signaler(format_args!("Win+E reste à Windows : {e}"));
    }
}

/// Vrai si Windows refuse l'écoute que le réglage demande.
pub fn en_panne() -> bool {
    EN_PANNE.load(Ordering::Relaxed)
}

/// Avec ces moyens : ceux de Windows, ou de `--essai-win-e`.
pub fn demarrer_avec(moyens: Moyens) -> io::Result<()> {
    let garde = Garde::poster(moyens)?;
    garde.suivre();
    GARDE.set(Some(garde));
    Ok(())
}

/// `installee` : ni une instance nommée, ni un essai.
fn doit_ecouter(installee: bool, voulu: bool) -> bool {
    installee && voulu
}

/// Le réglage a pu changer, ou Windows retirer l'écoute sans le dire : elle se relit et se repose.
pub fn suivre() {
    GARDE.with_borrow(|garde| {
        if let Some(garde) = garde {
            garde.suivre();
        }
    });
}

/// L'écoute se retire et se repose, dans l'ordre que [`Moyens::ordre`] dit alors.
pub fn recommencer() {
    GARDE.with_borrow(|garde| {
        if let Some(garde) = garde {
            let _ = garde.ordres.send(Ordre::Recommencer);
        }
    });
}

/// Récif s'arrête, sa boucle finie : une demande sans fenêtre va à l'Explorateur.
pub fn arreter() {
    if let Some(garde) = GARDE.take() {
        garde.finir();
    }
}

/// Le fil de l'écoute.
pub struct Garde {
    ordres: Sender<Ordre>,
    fini: Receiver<()>,
}

impl Garde {
    /// Rien n'est posé avant [`Self::suivre`].
    pub fn poster(moyens: Moyens) -> io::Result<Self> {
        let (ordres, recus) = mpsc::channel();
        let (envoi, fini) = mpsc::channel();
        let mut veilleur = Veilleur::nouveau(moyens, ordres.clone());
        lancer("recif-win-e-garde", move || {
            // Lâché une fois tout fini, il réveille `finir`.
            let _envoi = envoi;
            while let Ok(ordre) = recus.recv() {
                if !veilleur.traiter_les_arrives(ordre, &recus) {
                    return;
                }
            }
        })?;
        Ok(Self { ordres, fini })
    }

    pub fn suivre(&self) {
        let _ = self.ordres.send(Ordre::Suivre);
    }

    /// Attend l'écoute retirée, [`FIN`] au plus.
    pub fn finir(self) {
        let _ = self.ordres.send(Ordre::Finir);
        if self.fini.recv_timeout(FIN) == Err(mpsc::RecvTimeoutError::Timeout) {
            signaler("L'écoute de Win+E ne finit pas : Récif ne l'attend plus");
        }
    }
}

/// Le vrai clavier, le vrai réglage.
fn de_windows() -> Moyens {
    Moyens {
        allume: Box::new(|| Ok(Reglages(&RegistreDeWindows::a_nous()).lire()?.win_e)),
        ordre: Box::new(|| ORDRE),
        poser: poser_avec(|_| {
            if let Err(e) = explorateur::ouvrir() {
                signaler(format_args!(
                    "Win+E : ni Récif ni l'Explorateur ne s'ouvre : {e}"
                ));
            }
        }),
        guetter: Box::new(|rappel| Ok(Box::new(reveil::guetter(rappel)?) as Box<dyn Guet>)),
        remettre: Arc::new(a_l_interface),
        renoncer: Box::new(|raison| {
            if let Some(raison) = raison {
                signaler(format_args!("Win+E reste à Windows : {raison}"));
            }
            let en_panne = raison.is_some();
            if EN_PANNE.swap(en_panne, Ordering::Relaxed) != en_panne {
                sur_la_boucle(
                    || "l'état de Win+E",
                    || a_chaque_fenetre(|liaison| liaison.poser_les_reglages()),
                );
            }
        }),
    }
}

/// La vraie écoute ; `explorateur` tient lieu de Récif quand sa fenêtre ne vient pas.
pub fn poser_avec(
    explorateur: impl Fn(OrdreDesGestes) + Clone + Send + Sync + 'static,
) -> veilleur::Poser {
    Box::new(move |ordre, demander| {
        let explorateur = explorateur.clone();
        let ecoute = win_e::poser(ordre, demander, move || explorateur(ordre))?;
        Ok(Box::new(ecoute) as Box<dyn Ecoute>)
    })
}

/// Sur le fil du crochet, que tout le clavier attend : poster, et rien d'autre.
pub fn a_l_interface(demande: Demande) {
    sur_la_boucle(|| "un Win+E", move || vie::win_e::demander(demande));
}
