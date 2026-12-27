//! Au départ de Récif, avant tout le reste : ce qu'une coupure a laissé se finit ou se défait (R3008), et une version qui
//! tombe sans cesse rend la place (R3006).
//!
//! `pose.json` dit ce qu'on faisait ; l'empreinte de `recif.exe`, qui ne change que d'un seul appel, dit où l'on en est.

use crate::disque;
use crate::epreuve::{self, CHUTES, Epreuve, Fenetre};
use crate::lieux::Lieux;
use crate::manifeste::Version;
use crate::processus::Processus;
use crate::veilleur::{self, Pose};
use crate::verrou::Verrou;

/// Ce que doit faire le Récif qui démarre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reprise {
    /// Démarrer : il n'y a rien, ou un veilleur s'en occupe.
    Rien,
    /// Démarrer : l'échange coupé est fini, cette version est installée et commence son épreuve.
    Finie(Version),
    /// Démarrer : l'échange coupé vers cette version est défait.
    Defaite(Version),
    /// Laisser la place : lancer la version d'avant en veilleur ([`veilleur::revenir`]), et sortir. Si elle ne peut pas
    /// l'être, [`rester`], puis démarrer.
    Revenir,
    /// Sortir : un veilleur est en train de remettre la version d'avant, et la lancera.
    Sortir,
}

/// Vrai si [`reprendre`] a de quoi faire : rien qu'un regard.
pub fn a_faire(lieux: &Lieux) -> bool {
    let traces = [lieux.journal(), lieux.epreuve(), lieux.neuf()];
    traces.iter().any(|fichier| disque::present(fichier))
}

/// À appeler par le `recif.exe` installé, et lui seul, avant qu'il lise son état.
pub fn reprendre(lieux: &Lieux) -> Reprise {
    if !a_faire(lieux) {
        return Reprise::Rien;
    }
    let Some(_verrou) = Verrou::prendre(lieux) else {
        let retour =
            Pose::lire(lieux).is_ok_and(|pose| pose.is_some_and(|pose| pose.retour.is_some()));
        return if retour {
            Reprise::Sortir
        } else {
            Reprise::Rien
        };
    };
    match Pose::lire(lieux) {
        // Tenu par un autre programme : au prochain départ.
        Err(_) => Reprise::Rien,
        Ok(Some(pose)) => finir_ou_defaire(lieux, &pose),
        Ok(None) => {
            let _ = disque::effacer(&lieux.neuf());
            // Abîmé, il ne dirait rien, et reviendrait à chaque départ.
            let _ = disque::effacer(&lieux.journal());
            compter_les_chutes(lieux)
        }
    }
}

fn finir_ou_defaire(lieux: &Lieux, pose: &Pose) -> Reprise {
    // Un refus de lecture ne dit rien de la version en place. Conserver les preuves pour le prochain départ.
    let Ok(installee) = disque::empreinte(&lieux.exe()) else {
        return Reprise::Rien;
    };
    if installee == pose.neuve {
        if pose.retour.is_some() {
            return Reprise::Revenir;
        }
        let _ = disque::effacer(&lieux.neuf());
        let moi = Some(Processus::courant());
        return match veilleur::commencer_l_epreuve(lieux, pose, moi) {
            Ok(()) => Reprise::Finie(pose.version),
            Err(_) => Reprise::Rien,
        };
    }
    // Au retour, l'état est rendu avant que celle d'avant prenne la place : il ne reste qu'à dire le sort de la neuve.
    if veilleur::noter_le_sort(lieux, pose).is_err() {
        return Reprise::Rien;
    }
    let _ = disque::effacer(&lieux.neuf());
    if pose.retour.is_some() {
        veilleur::oublier_l_echange(lieux);
        return Reprise::Defaite(pose.version);
    }
    veilleur::defaire_l_echange(lieux);
    match compter_les_chutes(lieux) {
        Reprise::Revenir => Reprise::Revenir,
        _ => Reprise::Defaite(pose.version),
    }
}

fn compter_les_chutes(lieux: &Lieux) -> Reprise {
    let Some(epreuve) = epreuve::lire(lieux) else {
        return Reprise::Rien;
    };
    if epreuve.ouverte.is_some_and(Processus::vit) {
        return Reprise::Rien;
    }
    // Une session fermée, ou un courant coupé, n'est la faute de personne.
    let tombee = (epreuve.ouverte).is_some_and(Processus::est_de_cette_session);
    let a_sa_fenetre = tombee && epreuve.fenetre == Fenetre::SeMontre;
    // Vécue, il ne lui reste que sa première fenêtre à montrer.
    let chutes = epreuve
        .chutes
        .saturating_add(u8::from(tombee && !epreuve.vecue));
    let ouverte = Some(Processus::courant());
    let fenetre = match epreuve.fenetre {
        Fenetre::SeMontre => Fenetre::Jamais,
        autre => autre,
    };
    if (a_sa_fenetre || chutes >= CHUTES) && disque::present(&lieux.precedent()) {
        return Reprise::Revenir;
    }
    let _ = epreuve::ecrire(
        lieux,
        &Epreuve {
            chutes,
            ouverte,
            fenetre,
            ..epreuve
        },
    );
    Reprise::Rien
}

/// La version d'avant ne sait pas reprendre la place : celle-ci reste, et n'essaie plus de la rendre.
pub fn rester(lieux: &Lieux) {
    let _ = disque::effacer(&lieux.neuf());
    veilleur::oublier_l_echange(lieux);
}

#[cfg(test)]
mod tests;
