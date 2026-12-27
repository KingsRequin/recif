//! Un dossier tel qu'il est, pour le comparer à un autre (R619) : rien n'y est tu, ni ce qui ne se montre jamais, ni ce
//! qui manque.

use std::ops::ControlFlow;
use std::path::Path;

use recif_core::comparaison::profonde::{Lecture, Raison, Vu};

use super::{est_un_lien, parcourir_tout, vers_entree};
use crate::contenu::{Saut, sans_lien};

/// `suite` se relit après ce nombre d'éléments.
const ENTRE_DEUX_REGARDS: usize = 256;

/// Tous les éléments du dossier `sous`, un chemin depuis `racine`, éléments protégés compris. Un dossier qui se lit mal,
/// ou auquel on n'arrive que par un lien, dit pourquoi il en manque. `None` dès que `suite` rend faux. Le disque de
/// `racine` peut se réveiller : à appeler depuis un ouvrier.
pub fn lister_tout(racine: &Path, sous: &Path, suite: &dyn Fn() -> bool) -> Option<Lecture> {
    let mut lecture = Lecture::default();
    if !suite() {
        return None;
    }
    let dossier = match sous.as_os_str().is_empty() {
        true => racine.to_path_buf(),
        false => racine.join(sous),
    };
    // Lui aussi a pu devenir une jonction depuis que son parent a été lu.
    if let Err(saut) = sans_lien(racine, &dossier.join("_")) {
        lecture.manque = Some(match saut {
            Saut::Lien => Raison::Lien,
            _ => Raison::Illisible,
        });
        return Some(lecture);
    }
    let mut arretee = false;
    let lue = parcourir_tout(&dossier, &mut |trouve| {
        lecture.elements.push(Vu {
            entree: vers_entree(trouve),
            lien: est_un_lien(trouve),
        });
        arretee = lecture.elements.len().is_multiple_of(ENTRE_DEUX_REGARDS) && !suite();
        match arretee {
            true => ControlFlow::Break(()),
            false => ControlFlow::Continue(()),
        }
    });
    if arretee {
        return None;
    }
    lecture.manque = lue.err().map(|_| Raison::Illisible);
    Some(lecture)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;

    use recif_core::entree::attr;

    use super::*;
    use crate::liste::chemin_etendu;

    #[test]
    fn rien_n_est_tu() {
        let t = tempfile::tempdir().unwrap();
        let ailleurs = tempfile::tempdir().unwrap();
        fs::write(ailleurs.path().join("loin.txt"), "loin").unwrap();
        crate::essais::jonction(&t.path().join("lien"), ailleurs.path());
        fs::write(chemin_etendu(&t.path().join("a.")), "").unwrap();
        fs::write(t.path().join("desktop.ini"), "abc").unwrap();
        crate::attributs::poser(&t.path().join("desktop.ini"), attr::CACHE | attr::SYSTEME)
            .unwrap();
        let lue = lister_tout(t.path(), Path::new(""), &|| true).unwrap();
        assert_eq!(lue.manque, None);
        let mut vus: Vec<_> = (lue.elements.iter())
            .map(|vu| (vu.entree.nom.to_str().unwrap(), vu.lien))
            .collect();
        vus.sort_unstable();
        assert_eq!(vus, [("a.", false), ("desktop.ini", false), ("lien", true)]);
        // Rien ne se lit à travers une jonction, même à deux dossiers de là.
        fs::create_dir(ailleurs.path().join("sous")).unwrap();
        for sous in ["lien", r"lien\sous"] {
            let lue = lister_tout(t.path(), Path::new(sous), &|| true).unwrap();
            assert_eq!((lue.elements.len(), lue.manque), (0, Some(Raison::Lien)));
        }
    }

    #[test]
    fn ce_qui_ne_se_lit_pas_le_dit() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("fichier"), "").unwrap();
        for sous in ["absent", "fichier"] {
            let lue = lister_tout(t.path(), Path::new(sous), &|| true).unwrap();
            assert_eq!(lue.manque, Some(Raison::Illisible), "{sous}");
        }
    }

    #[test]
    fn elle_s_arrete_au_milieu_d_un_dossier() {
        let t = tempfile::tempdir().unwrap();
        for i in 0..600 {
            fs::write(t.path().join(i.to_string()), "").unwrap();
        }
        let regards = Cell::new(0);
        let suite = || regards.replace(regards.get() + 1) < 1;
        assert!(lister_tout(t.path(), Path::new(""), &suite).is_none());
        assert_eq!(regards.get(), 2, "au premier regard d'après");
    }
}
