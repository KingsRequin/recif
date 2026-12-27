//! L'hôte des documents Office de chaque fenêtre, côté réel : un fil « recif-office », né au premier
//! document et lâché à la libération. Les ordres partent du fil de l'interface, qui n'attend jamais, sauf
//! à l'arrêt de Récif.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::time::{Duration, Instant};

use recif_apercu::office::{EvenementOffice, HoteOffice};

use crate::exterieur::OrdreOffice;
use crate::incidents::{self, signaler};
use crate::{journal, liaison};

/// Le temps laissé à l'arrêt de Récif pour que les documents s'en aillent (R295) ; ils y mettent
/// d'ordinaire moins de 0,1 s.
const ATTENTE_A_L_ARRET: Duration = Duration::from_secs(5);

thread_local! {
    /// L'hôte de chaque fenêtre, sur le fil de l'interface.
    static HOTES: RefCell<HashMap<u64, Hote>> = RefCell::default();
}

struct Hote {
    office: HoteOffice,
    attente: Attente,
}

/// Les libérations demandées à un hôte : seule la dernière compte, si rien ne l'a suivie.
#[derive(Debug, Default)]
struct Attente {
    /// Celles qui n'ont pas encore leur `Libere`.
    demandees: u32,
    /// Un document a été demandé après la dernière.
    reprise: bool,
}

impl Attente {
    fn liberer(&mut self) {
        self.demandees += 1;
        self.reprise = false;
    }

    fn montrer(&mut self) {
        self.reprise = true;
    }

    /// Un `Libere` arrive ; vrai s'il ne reste vraiment rien.
    fn libere(&mut self) -> bool {
        self.demandees = self.demandees.saturating_sub(1);
        self.demandees == 0 && !self.reprise
    }
}

/// Donne `ordre` à l'hôte de la fenêtre `numero`.
pub fn ordonner(numero: u64, ordre: OrdreOffice) {
    if journal::detaille() {
        // Sans le nom du fichier.
        let quoi = match &ordre {
            OrdreOffice::Montrer { rect, .. } => format!("Montrer ({rect:?})"),
            autre => format!("{autre:?}"),
        };
        journal::debug(format_args!("aperçu : ordre à Office, {quoi}"));
    }
    let montre = matches!(ordre, OrdreOffice::Montrer { .. });
    let reponse = HOTES.with(|hotes| {
        let mut hotes = hotes.borrow_mut();
        if montre && !hotes.contains_key(&numero) {
            match naitre(numero) {
                Ok(office) => {
                    let attente = Attente::default();
                    hotes.insert(numero, Hote { office, attente });
                }
                Err(e) => signaler(format_args!("Aperçu d'Office impossible à démarrer : {e}")),
            }
        }
        match hotes.get_mut(&numero) {
            Some(hote) => {
                hote.suivre(ordre);
                None
            }
            None if montre => Some(EvenementOffice::Echec),
            None => match ordre {
                OrdreOffice::Retirer => Some(EvenementOffice::Retire),
                OrdreOffice::Liberer => Some(EvenementOffice::Libere),
                _ => None,
            },
        }
    });
    if let Some(reponse) = reponse {
        liaison::nouvelle_d_office(numero, reponse);
    }
}

impl Hote {
    fn suivre(&mut self, ordre: OrdreOffice) {
        match ordre {
            OrdreOffice::Montrer {
                chemin,
                hwnd,
                rect,
                teintes,
            } => {
                let Some(hwnd) = hwnd else {
                    return;
                };
                self.attente.montrer();
                self.office.montrer(&chemin, hwnd, rect, teintes);
            }
            OrdreOffice::Deplacer(rect) => self.office.deplacer(rect),
            OrdreOffice::Teindre(teintes) => self.office.teindre(teintes),
            OrdreOffice::Defiler(defilement) => self.office.defiler(defilement),
            OrdreOffice::Retirer => self.office.retirer(),
            OrdreOffice::Liberer => {
                self.attente.liberer();
                self.office.liberer();
            }
        }
    }
}

fn naitre(numero: u64) -> io::Result<HoteOffice> {
    HoteOffice::demarrer(Box::new(move |evenement| {
        incidents::sur_la_boucle(
            || format!("une nouvelle de l'aperçu Office de la fenêtre {numero}"),
            move || recevoir(numero, evenement),
        );
    }))
}

/// Une nouvelle de l'hôte de la fenêtre `numero`, sur le fil de l'interface. Libéré, il s'en va.
fn recevoir(numero: u64, evenement: EvenementOffice) {
    if evenement == EvenementOffice::Libere {
        let fini = HOTES.with(|hotes| {
            let mut hotes = hotes.borrow_mut();
            let libere = hotes.get_mut(&numero).is_some_and(|h| h.attente.libere());
            if libere { hotes.remove(&numero) } else { None }
        });
        if fini.is_none() {
            return;
        }
    }
    liaison::nouvelle_d_office(numero, evenement);
}

/// Lâche les documents de toutes les fenêtres, qui vont se détruire (l'arrêt de Récif), et attend
/// qu'ils soient partis.
pub fn lacher() {
    let hotes = HOTES.with(|hotes| std::mem::take(&mut *hotes.borrow_mut()));
    for hote in hotes.values() {
        hote.office.liberer();
    }
    let debut = Instant::now();
    for hote in hotes.into_values() {
        let reste = ATTENTE_A_L_ARRET.saturating_sub(debut.elapsed());
        if !hote.office.finir(reste) {
            signaler(format_args!(
                "L'aperçu d'Office n'a pas lâché son document au bout de {} s",
                ATTENTE_A_L_ARRET.as_secs()
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seule_la_derniere_liberation_compte() {
        let mut attente = Attente::default();
        attente.montrer();
        attente.liberer();
        assert!(attente.libere());
        // Un document demandé avant qu'elle n'arrive : l'hôte reste.
        attente.liberer();
        attente.montrer();
        assert!(!attente.libere());
        // Deux de suite autour d'un document : la première ne dit rien de la seconde.
        attente.liberer();
        attente.montrer();
        attente.liberer();
        assert!(!attente.libere());
        assert!(attente.libere());
    }
}
