//! Lister ce qui part de ce PC, en entier, avant le premier octet.

use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use recif_core::chemin::chemin_exact;
use recif_core::citation::citer;
use recif_core::distant::noms::d_un_nom_du_pc;
use recif_core::distant::regles::le_telephone_refuse;
use recif_core::distant::{Defaut, NomDistant, Original, Panne};
use recif_core::entree::attr::dans_le_nuage;
use recif_core::extraction::PROFONDEUR_MAX;
use recif_sys::operations::Annulation;
use recif_sys::patience::dit_introuvable;

use super::super::archives::suivi::Arret;
use super::arbre::{Arbre, Element, Quoi};
use super::listeur::{TROP_D_ELEMENTS, TROP_PROFOND, UN_LIEN};

const ELEMENTS_MAX: usize = 1_000_000;
const NOM_INTRADUISIBLE: &str = "Son nom n'est pas du texte valide : il ne peut pas partir.";
const ILLISIBLE: &str = "Le dossier de ce PC ne se lit pas.";
const PARTI: &str = "Il n'est plus là.";

/// Ce qui part : l'arbre, dont le premier niveau est en tête, et le chemin de chacun de ces premiers.
pub(super) struct AEnvoyer {
    pub arbre: Arbre,
    pub sources: Vec<PathBuf>,
    /// L'original que chacun renvoie, s'il en a un.
    pub attendus: Vec<Option<Original>>,
}

impl AEnvoyer {
    /// Où est cet élément sur ce PC.
    pub fn ici(&self, rang: usize) -> PathBuf {
        let mut lignee: Vec<_> = self.arbre.lignee(rang).collect();
        let premier = lignee.pop().unwrap_or(rang);
        let noms = lignee.iter().rev().map(|&rang| self.arbre.nom_ici(rang));
        let relatif: PathBuf = noms.collect();
        match relatif.as_os_str().is_empty() {
            true => self.sources[premier].clone(),
            false => self.sources[premier].join(relatif),
        }
    }
}

/// En secondes Unix, comme un hôte la prend.
pub(super) fn date(vu: &fs::Metadata) -> Option<i64> {
    let depuis = vu.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(depuis.as_secs()).ok()
}

/// Ce que l'envoi accepte de prendre.
#[derive(Clone, Copy)]
pub(super) struct Permis {
    pub vers_un_telephone: bool,
    /// Voir `DemandeDistante::Envoyer`.
    pub nuage: bool,
}

/// Vrai si l'ouvrir le téléchargerait.
pub(super) fn est_en_ligne(vu: &fs::Metadata) -> bool {
    !vu.is_dir() && dans_le_nuage(vu.file_attributes())
}

/// Un seul fichier encore en ligne sans que l'utilisateur l'ait accepté, et rien ne part. `attendus` : un par source, qui part
/// alors sous son nom ; ou aucun.
pub(super) fn lister(
    sources: &[PathBuf],
    attendus: &[Original],
    permis: Permis,
    annulation: &Annulation,
) -> Result<AEnvoyer, Arret> {
    let mut a_envoyer = AEnvoyer {
        arbre: Arbre::default(),
        sources: Vec::with_capacity(sources.len()),
        attendus: Vec::with_capacity(sources.len()),
    };
    for (i, source) in sources.iter().enumerate() {
        let Some(nom) = source.file_name() else {
            return Err(Arret::Echec("Un disque entier ne s'envoie pas.".to_owned()));
        };
        let arbre = &mut a_envoyer.arbre;
        // Ceux qui échouent n'ont pas de place dans l'arbre : ses premiers rangs suivent `sources`.
        let attendu = attendus.get(i);
        let nom = match attendu {
            // Celui de ce PC a pu être corrigé.
            Some(attendu) => attendu.chemin.nom(),
            None => nommer(arbre, None, nom, permis),
        };
        if let Some(nom) = nom
            && ajouter(arbre, None, nom, source, permis)?
        {
            a_envoyer.sources.push(chemin_exact(source));
            a_envoyer.attendus.push(attendu.cloned());
        }
    }
    let mut rang = 0;
    while rang < a_envoyer.arbre.elements.len() {
        if annulation.est_levee() {
            return Err(Arret::Demande);
        }
        if a_envoyer.arbre.elements[rang].quoi.est_un_dossier() {
            let ici = a_envoyer.ici(rang);
            let arbre = &mut a_envoyer.arbre;
            if arbre.lignee(rang).count() >= PROFONDEUR_MAX {
                return Err(Arret::Echec(TROP_PROFOND.to_owned()));
            }
            lire(arbre, rang, &ici, permis)?;
            if arbre.elements.len() > ELEMENTS_MAX {
                return Err(Arret::Echec(TROP_D_ELEMENTS.to_owned()));
            }
        }
        rang += 1;
    }
    Ok(a_envoyer)
}

fn lire(arbre: &mut Arbre, rang: usize, ici: &Path, permis: Permis) -> Result<(), Arret> {
    let Ok(entrees) = fs::read_dir(ici) else {
        arbre.abandonner(rang, ILLISIBLE);
        return Ok(());
    };
    let mut entrees = entrees.map(|entree| entree.map(|entree| entree.file_name()));
    let mut noms = Vec::new();
    let coupee = loop {
        match entrees.next() {
            None => break false,
            Some(Ok(nom)) if noms.len() <= ELEMENTS_MAX => noms.push(nom),
            Some(Ok(_)) => break false,
            Some(Err(_)) => break true,
        }
    };
    noms.sort();
    for nom in noms {
        if let Some(distant) = nommer(arbre, Some(rang), &nom, permis) {
            ajouter(arbre, Some(rang), distant, &ici.join(&nom), permis)?;
        }
    }
    if coupee {
        arbre.incomplets.insert(rang);
        arbre.signaler(rang, Defaut::Incomplet, ILLISIBLE);
    }
    Ok(())
}

/// Le nom qu'il aura là-bas ; sans lui, son échec est compté.
fn nommer(
    arbre: &mut Arbre,
    parent: Option<usize>,
    nom: &std::ffi::OsStr,
    permis: Permis,
) -> Option<NomDistant> {
    let Some(distant) = d_un_nom_du_pc(nom) else {
        // Pour le dire seulement.
        let montre = NomDistant::new(nom.to_string_lossy().into_owned())?;
        arbre.rater(parent, &montre, NOM_INTRADUISIBLE.into());
        return None;
    };
    if permis.vers_un_telephone && le_telephone_refuse(&distant) {
        arbre.rater(parent, &distant, Panne::NomRefuse.phrase().into());
        return None;
    }
    Some(distant)
}

/// Un partage qui ne répond pas ne dit pas que l'élément est parti.
fn pourquoi_absent(e: &std::io::Error) -> &'static str {
    match dit_introuvable(e) {
        true => PARTI,
        false => Panne::SourceIllisible.phrase(),
    }
}

/// Vrai s'il est entré dans l'arbre.
fn ajouter(
    arbre: &mut Arbre,
    parent: Option<usize>,
    nom: NomDistant,
    ici: &Path,
    permis: Permis,
) -> Result<bool, Arret> {
    let vu = match fs::symlink_metadata(ici) {
        Ok(vu) => vu,
        Err(e) => {
            arbre.rater(parent, &nom, pourquoi_absent(&e).into());
            return Ok(false);
        }
    };
    // Une jonction aussi en est un, pour Rust. Un fichier du nuage, non.
    if vu.is_symlink() {
        arbre.liens += 1;
        arbre.incomplets.extend(parent);
        arbre.manquer(parent, &nom, Defaut::Lien, UN_LIEN.into());
        return Ok(false);
    }
    if est_en_ligne(&vu) && !permis.nuage {
        return Err(Arret::Echec(format!(
            "Rien n'a été copié : {} n'est encore qu'en ligne, et se téléchargerait sur ce PC.",
            citer(&nom.affiche())
        )));
    }
    let quoi = match vu.is_dir() {
        true => Quoi::Dossier { modifie: None },
        false => Quoi::Fichier {
            taille: vu.len(),
            modifie: date(&vu),
        },
    };
    if let Quoi::Fichier { taille, .. } = quoi {
        arbre.octets = arbre.octets.saturating_add(taille);
    }
    arbre.elements.push(Element {
        parent,
        nom,
        corrige: None,
        quoi,
    });
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// std range l'un et l'autre sous « introuvable ».
    #[test]
    fn un_partage_muet_ne_dit_pas_l_element_parti() {
        let pourquoi = |code| pourquoi_absent(&std::io::Error::from_raw_os_error(code));
        assert_eq!([2, 3].map(pourquoi), [PARTI; 2]);
        let illisible = Panne::SourceIllisible.phrase();
        assert_eq!([53, 67].map(pourquoi), [illisible; 2]);
    }
}
