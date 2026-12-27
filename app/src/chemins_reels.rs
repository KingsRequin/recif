//! Les dossiers montrés qui ont un autre nom : une jonction, un lecteur réseau, `subst`. La surveillance a
//! lu leur chemin réel (R672) ; il est retenu ici, sur le fil de l'interface, pour reconnaître le même
//! élément sous ses deux noms sans lire aucun disque. Un dossier jamais montré n'y est pas. Ce qu'un dossier
//! retenu dit déjà de ceux qu'il contient ne se retient pas : un lecteur réseau tient en une place.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use recif_core::chemin::{CleDeChemin, memes_composants, rebaser};

/// Au-delà, celui qui n'a pas servi depuis le plus longtemps s'oublie.
const RETENUS: usize = 64;

thread_local! {
    /// Le chemin montré et le chemin réel, quand ils diffèrent.
    static AUTRES_NOMS: RefCell<VecDeque<(PathBuf, PathBuf)>> = const { RefCell::new(VecDeque::new()) };
}

/// La surveillance de `montre` a lu son chemin réel.
pub fn retenir(montre: &Path, reel: &Path) {
    AUTRES_NOMS.with_borrow_mut(|noms| {
        let dit_par = |(connu, sien): &(PathBuf, PathBuf), montre: &Path, reel: &Path| {
            rebaser(montre, connu, sien).is_some_and(|dit| memes_composants(&dit, reel))
        };
        if let Some(rang) = noms.iter().position(|nom| dit_par(nom, montre, reel)) {
            // Il sert encore : il passe parmi les derniers.
            let nom = noms.remove(rang);
            noms.extend(nom);
            return;
        }
        noms.retain(|(connu, _)| !memes_composants(connu, montre));
        if !memes_composants(montre, reel) {
            let nouveau = (montre.to_owned(), reel.to_owned());
            noms.retain(|(connu, sien)| !dit_par(&nouveau, connu, sien));
            noms.push_back(nouveau);
            if noms.len() > RETENUS {
                noms.pop_front();
            }
        }
    });
}

/// `chemins`, suivis des chemins réels connus de ceux qui sont dans un dossier retenu. Une sélection peut
/// compter des milliers d'éléments d'un même dossier : les noms retenus ne se comparent qu'une fois à lui.
pub fn avec_les_reels(chemins: &[PathBuf]) -> Vec<PathBuf> {
    AUTRES_NOMS.with_borrow(|noms| {
        let mut tous = chemins.to_vec();
        if noms.is_empty() {
            return tous;
        }
        let eux_memes: HashMap<_, _> = (noms.iter())
            .map(|(montre, reel)| (CleDeChemin::des_composants(montre), reel))
            .collect();
        let mut dossiers: HashMap<&Path, Vec<PathBuf>> = HashMap::new();
        for chemin in chemins {
            let lui_meme = eux_memes.get(&CleDeChemin::des_composants(chemin));
            tous.extend(lui_meme.map(|&reel| reel.clone()));
            if let (Some(dossier), Some(nom)) = (chemin.parent(), chemin.file_name()) {
                let reels = dossiers.entry(dossier).or_insert_with(|| {
                    (noms.iter())
                        .filter_map(|(montre, reel)| rebaser(dossier, montre, reel))
                        .collect()
                });
                tous.extend(reels.iter().map(|reel| reel.join(nom)));
            }
        }
        tous
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn retenus() -> usize {
        AUTRES_NOMS.with_borrow(VecDeque::len)
    }

    fn noms_de(chemin: &str) -> Vec<PathBuf> {
        avec_les_reels(&[PathBuf::from(chemin)])
    }

    fn retenir_les_sous_dossiers(combien: usize) {
        for i in 0..combien {
            let sous = format!(r"d{i}\e");
            retenir(
                &Path::new(r"Z:\").join(&sous),
                &Path::new(r"\\serveur\partage").join(&sous),
            );
        }
    }

    #[test]
    fn un_lecteur_ne_s_oublie_pas_pour_ses_sous_dossiers() {
        retenir(Path::new(r"C:\lien"), Path::new(r"D:\a"));
        retenir(Path::new(r"Z:\"), Path::new(r"\\serveur\partage"));
        retenir_les_sous_dossiers(2 * RETENUS);
        assert_eq!(retenus(), 2);
        let deux_noms = [r"Z:\f\x", r"\\serveur\partage\f\x"].map(PathBuf::from);
        assert_eq!(noms_de(r"Z:\f\x"), deux_noms);
        assert_eq!(noms_de(r"c:\LIEN").len(), 2, "le lien lui-même");
        assert_eq!(noms_de(r"C:\lien2\x").len(), 1);
    }

    #[test]
    fn le_lecteur_montre_apres_remplace_ses_sous_dossiers() {
        retenir_les_sous_dossiers(10);
        // Une jonction dans le partage ne se déduit pas de lui.
        retenir(Path::new(r"Z:\jonction"), Path::new(r"\\autre\p"));
        retenir(Path::new(r"Z:\"), Path::new(r"\\serveur\partage"));
        assert_eq!(retenus(), 2);
        assert_eq!(noms_de(r"Z:\d1\e\x").len(), 2);
        assert_eq!(noms_de(r"Z:\jonction\x").len(), 3);
    }

    #[test]
    fn celui_qui_sert_reste_quand_la_place_manque() {
        retenir(Path::new(r"Z:\"), Path::new(r"\\serveur\partage"));
        for i in 0..2 * RETENUS {
            let (montre, reel) = (format!(r"C:\lien{i}"), format!(r"D:\{i}"));
            retenir(Path::new(&montre), Path::new(&reel));
            retenir_les_sous_dossiers(1);
        }
        assert_eq!(retenus(), RETENUS);
        assert_eq!(noms_de(r"Z:\x").len(), 2);
    }
}
