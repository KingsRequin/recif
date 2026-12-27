//! Les bandes d'un dossier dont un élément sur vingt est étiqueté, puis tous. Les étiquettes ne vivent ici qu'en mémoire.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use recif_core::etiquettes::Couleur;
use recif_sys::etiquettes::cible_de;
use recif_sys::liste::lister;

use super::{Atelier, Rendu, chronometrer, passes, remplir};
use crate::etiquettes::{chercher, poser, rapprocher};

pub fn mesurer(atelier: &Atelier) -> Rendu {
    let nombre = atelier.nombre;
    let dossier = atelier.dossier("etiquettes")?;
    remplir(&dossier, nombre, false, |_| Vec::new())?;
    let durees = passes(|_| Ok(chronometrer(|| lire(&dossier)).0))?;
    atelier.dire(format_args!(
        "la liste de {nombre} fichiers se lit en {durees}"
    ));
    let durees = passes(|_| {
        let (duree, recherche) = chronometrer(|| chercher(&dossier));
        match recherche {
            None => Ok(duree),
            Some(_) => Err("une lecture sans aucune étiquette".into()),
        }
    })?;
    atelier.dire(format_args!("sans étiquette, rien à lire : {durees}"));
    for etiquetes in [nombre / 20, nombre] {
        etiqueter(&dossier, etiquetes)?;
        montrer(atelier, &dossier, etiquetes)?;
    }
    Ok(())
}

fn lire(dossier: &Path) {
    let _ = lister(dossier, false, 500, &mut |_| ControlFlow::Continue(()));
}

fn etiqueter(dossier: &Path, combien: usize) -> Rendu {
    let chemin = |rang| -> PathBuf { dossier.join(format!("element-{rang:06}.txt")) };
    let cibles = (0..combien).map(|rang| cible_de(&chemin(rang)));
    let cibles = cibles.collect::<Result<Vec<_>, _>>()?;
    poser(&cibles, Some(Couleur::Rouge)).map_err(|_| "les étiquettes ne se posent pas")?;
    Ok(())
}

/// Ce que prend la suite de la liste lue : sur le fil de l'interface, sur l'ouvrier, puis sur le fil de l'interface.
fn montrer(atelier: &Atelier, dossier: &Path, etiquetes: usize) -> Rendu {
    let (mut demander, mut lire) = (Vec::new(), Vec::new());
    let rapprochements = passes(|_| {
        let (duree, recherche) = chronometrer(|| chercher(dossier));
        demander.push(duree);
        let recherche = recherche.ok_or("rien à lire")?;
        let (duree, releve) = chronometrer(|| recherche.lire());
        lire.push(duree);
        let releve = releve.ok_or("aucune étiquette lue")?;
        let (duree, couleurs) = chronometrer(|| rapprocher(&releve));
        match couleurs {
            Ok(couleurs) if couleurs.len() == etiquetes => Ok(duree),
            _ => Err("toutes les couleurs ne sont pas là".into()),
        }
    })?;
    let [demander, lire] = [demander, lire].map(|durees| {
        let mut durees = durees.into_iter();
        passes(|_| Ok(durees.next().unwrap_or_default()))
    });
    atelier.dire(format_args!(
        "{etiquetes} étiquetés parmi {} : demander {}, lire sur l'ouvrier {}, rapprocher {rapprochements}",
        atelier.nombre, demander?, lire?
    ));
    Ok(())
}
