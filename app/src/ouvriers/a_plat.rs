//! La lecture d'un dossier à plat, sur l'ouvrier de sa lecture : ses fichiers et ceux de ses
//! sous-dossiers (R841).

use std::cell::Cell;
use std::ops::ControlFlow;

use recif_sys::liste::{BilanAPlat, ErreurListe, lister_a_plat};

use super::envoi::Envoi;
use super::lecture::{DemandeLecture, LOT};

/// Une vue à plat ne lit pas plus de fichiers (R842), ni un dossier distant plus d'éléments.
const LIMITE: usize = 100_000;

thread_local! {
    static LIMITE_EN_COURS: Cell<usize> = const { Cell::new(LIMITE) };
}

/// Combien de fichiers lit une vue à plat, au plus, et combien d'éléments un dossier distant.
pub fn limite() -> usize {
    LIMITE_EN_COURS.get()
}

/// Une limite plus basse, pour un essai ou un rendu ; sur ce fil seulement.
pub fn abaisser_la_limite(limite: usize) {
    LIMITE_EN_COURS.set(limite.min(LIMITE));
}

/// Lit le dossier demandé, à plat ; `a_jour` faux, la lecture s'arrête avant le dossier suivant.
pub(super) fn lire_a_plat(
    demande: &DemandeLecture,
    a_jour: &dyn Fn() -> bool,
    envoi: &Envoi,
) -> Result<BilanAPlat, ErreurListe> {
    let suite = || {
        // Un arbre pauvre en fichiers : ceux déjà lus n'attendent pas les suivants.
        let a_jour = a_jour();
        if a_jour {
            envoi.a_l_heure();
        }
        a_jour
    };
    lister_a_plat(
        &demande.chemin,
        demande.voir_caches,
        LOT,
        demande.limite,
        &suite,
        &mut |lot| {
            if !a_jour() {
                return ControlFlow::Break(());
            }
            envoi.ajouter(lot);
            ControlFlow::Continue(())
        },
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use recif_core::entree::Entree;
    use recif_core::tri::Tri;

    use super::*;
    use crate::ouvriers::Lecture;

    fn demande(chemin: PathBuf) -> DemandeLecture {
        DemandeLecture {
            chemin,
            voir_caches: false,
            tri: Tri::default(),
            generation: 1,
            surveiller: false,
            a_plat: true,
            limite: LIMITE,
            d_un_bloc: false,
        }
    }

    #[test]
    fn perimee_la_lecture_s_arrete_avant_le_dossier_suivant() {
        let tmp = tempfile::tempdir().unwrap();
        for i in 0..50 {
            let dossier = tmp.path().join(i.to_string());
            std::fs::create_dir(&dossier).unwrap();
            std::fs::write(dossier.join("f.txt"), b"x").unwrap();
        }
        let recus = Mutex::new(Vec::new());
        let retour = |lecture: Lecture| {
            if let Lecture::Lot { entrees, .. } = lecture {
                recus.lock().unwrap().extend(entrees);
            }
        };
        let demande = demande(tmp.path().to_path_buf());
        // À jour jusqu'au premier fichier montré, comme un onglet qu'on quitte alors.
        let regards_apres = Cell::new(0);
        let a_jour = || {
            let a_jour = recus.lock().unwrap().is_empty();
            regards_apres.set(regards_apres.get() + usize::from(!a_jour));
            a_jour
        };
        let envoi = Envoi::nouveau(&demande, &retour, &a_jour);
        lire_a_plat(&demande, &a_jour, &envoi).unwrap();
        assert_eq!(recus.lock().unwrap().len(), 1);
        assert_eq!(
            regards_apres.get(),
            1,
            "le premier regard arrête la lecture"
        );
    }

    #[test]
    fn un_grand_lot_part_en_morceaux_tries() {
        let recus = Mutex::new(Vec::new());
        let retour = |lecture: Lecture| {
            if let Lecture::Lot { entrees, .. } = lecture {
                recus.lock().unwrap().push(entrees);
            }
        };
        let lot = || -> Vec<Entree> {
            let nom = |i: usize| format!("{}.txt", (i * 7) % 25_000).into();
            let entree = |i| Entree {
                nom: nom(i),
                ..Entree::default()
            };
            (0..25_000).map(entree).collect()
        };
        let mut demande = demande(PathBuf::new());
        Envoi::nouveau(&demande, &retour, &|| true).ajouter(lot());
        let tailles = |lots: &[Vec<Entree>]| lots.iter().map(Vec::len).collect::<Vec<_>>();
        let lots = std::mem::take(&mut *recus.lock().unwrap());
        assert_eq!(tailles(&lots), [10_000, 10_000, 5_000]);
        let noms: Vec<_> = lots.concat().into_iter().map(|e| e.nom).collect();
        assert_eq!(noms[9_999..10_001], ["9999.txt", "10000.txt"]);

        // L'onglet parti ailleurs, la suite ne part pas : ni après un morceau, ni pendant le tri.
        let un_seul = || recus.lock().unwrap().is_empty();
        Envoi::nouveau(&demande, &retour, &un_seul).ajouter(lot());
        let envoyes = std::mem::take(&mut *recus.lock().unwrap());
        assert_eq!(tailles(&envoyes), [10_000]);
        let regards = Cell::new(0);
        let pendant_le_tri = || regards.replace(regards.get() + 1) == 0;
        Envoi::nouveau(&demande, &retour, &pendant_le_tri).ajouter(lot());
        assert_eq!(regards.get(), 2);
        assert!(recus.lock().unwrap().is_empty());

        // Une relecture remplace la liste d'un coup.
        demande.d_un_bloc = true;
        let envoi = Envoi::nouveau(&demande, &retour, &|| true);
        envoi.ajouter(lot());
        assert!(recus.lock().unwrap().is_empty(), "à la fin seulement");
        envoi.tout_envoyer();
        assert_eq!(tailles(&recus.lock().unwrap()), [25_000]);
    }
}
