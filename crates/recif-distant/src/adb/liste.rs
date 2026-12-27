//! Lister un dossier, et dire où mènent ses liens.

use std::ops::ControlFlow;

use recif_core::apercu::Jeton;
use recif_core::distant::adb::{self, Geste, marque};
use recif_core::distant::{CheminDistant, EntreeDistante, Etat, Genre, NomDistant, Panne};

use super::prise::Prise;
use super::{SessionAdb, lire_un_etat};

/// Le plus d'éléments par lot.
pub const LOT: usize = 200;

/// Le plus d'états demandés d'avance.
const EN_VOL_MAX: usize = 32;

/// Le plus d'éléments qu'un dossier puisse dire, `.` et `..` compris : au-delà, ce n'est plus un dossier.
pub const ELEMENTS_MAX: usize = 1_000_000;

/// La place de tout ce qu'un lien fait retenir : un dossier d'autant d'éléments y tient, avec des noms ordinaires.
pub const RETENUS_MAX: usize = 128 << 20;

impl SessionAdb {
    /// Remet ce que dit le téléphone d'un dossier ; rend vrai s'il en a dit quelque chose, ne serait-ce que `.`.
    ///
    /// Une liste arrive d'un trait : la cible d'un lien ne se demande qu'après, et ce qui suit le premier lien l'attend.
    pub(super) fn lire_un_dossier(
        &mut self,
        dossier: &CheminDistant,
        jeton: &Jeton,
        remettre: &mut dyn FnMut(Vec<EntreeDistante>) -> Result<(), Panne>,
    ) -> Result<bool, Panne> {
        let demande = adb::demande(Geste::Lister, dossier)?;
        let mut prise = self.prendre_la_prise(jeton)?;
        prise.envoyer(demande)?;
        let (mut dits, mut un_lien, mut retenus) = (0, false, 0);
        let mut lot = Vec::new();
        while let Some((nom, etat)) = lire_un_element(&mut prise, jeton)? {
            dits += 1;
            if dits > self.elements_max {
                return Err(Panne::ReponseIllisible);
            }
            if matches!(&nom[..], b"." | b"..") {
                continue;
            }
            // Un élément dont le téléphone ne sait rien dire n'arrête pas les autres.
            let etat = etat.unwrap_or(Etat {
                genre: Genre::Illisible,
                ..Etat::default()
            });
            un_lien |= etat.genre == Genre::Lien;
            if un_lien {
                retenus += size_of::<EntreeDistante>() + nom.len();
            }
            if retenus > self.retenus_max {
                return Err(Panne::ReponseIllisible);
            }
            lot.push(EntreeDistante {
                nom: NomDistant::new(nom).ok_or(Panne::NomImpossible)?,
                etat,
                cible: None,
            });
            if !un_lien && lot.len() == LOT {
                remettre(std::mem::take(&mut lot))?;
            }
        }
        self.prise = Some(prise);
        self.suivre_les_liens(dossier, &mut lot, jeton)?;
        while !lot.is_empty() {
            let suite = lot.split_off(lot.len().min(LOT));
            remettre(std::mem::replace(&mut lot, suite))?;
        }
        Ok(dits > 0)
    }

    /// Dit de chaque lien le genre de sa cible, en rafale. Une cible qui ne se dit pas laisse le lien cassé.
    fn suivre_les_liens(
        &mut self,
        dossier: &CheminDistant,
        entrees: &mut [EntreeDistante],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let liens = (entrees.iter_mut()).filter(|entree| entree.etat.genre == Genre::Lien);
        // Un chemin trop long ne se demande pas.
        let mut demandes = liens.filter_map(|lien| {
            let demande = adb::demande(Geste::EtatSuivi, &dossier.joindre(&lien.nom));
            Some((demande.ok()?, lien))
        });
        loop {
            let rafale = demandes.by_ref().take(EN_VOL_MAX);
            let (octets, liens): (Vec<_>, Vec<_>) = rafale.unzip();
            if liens.is_empty() {
                return Ok(());
            }
            let mut prise = self.prendre_la_prise(jeton)?;
            prise.envoyer(octets.concat())?;
            for lien in liens {
                let etat = lire_un_etat(&mut prise, Geste::EtatSuivi, jeton)?;
                lien.cible = etat.ok().map(|vu| vu.etat.genre);
            }
            self.prise = Some(prise);
        }
    }

    /// Un dossier dont rien n'est venu, pas même `.` : le protocole ne dit pas qu'il ne s'est pas ouvert. L'ouvrir comme un
    /// fichier, sans rien en lire, donne la cause.
    pub(super) fn pourquoi_rien(
        &mut self,
        dossier: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        if self.suivre(dossier, jeton)?.etat.genre != Genre::Dossier {
            return Err(Panne::PasUnDossier);
        }
        match self.lire_le_contenu(dossier, 0, jeton, &mut |_| ControlFlow::Break(())) {
            // « C'est un dossier » : il s'est ouvert, et il est donc vide.
            Ok(_) | Err(Panne::PasUnFichier) => Ok(()),
            Err(panne) => Err(panne),
        }
    }
}

/// Le nom d'un élément, et ce que le téléphone dit de lui.
type Element = (Vec<u8>, Result<Etat, Panne>);

/// L'élément suivant d'une liste ; aucun à la fin.
fn lire_un_element(prise: &mut Prise, jeton: &Jeton) -> Result<Option<Element>, Panne> {
    let marque = prise.fixe(jeton)?;
    if marque != marque::ELEMENT && marque != marque::FIN {
        return Err(Panne::ReponseIllisible);
    }
    let etat = adb::etat(&prise.fixe(jeton)?);
    let longueur = prise.nombre(jeton)?;
    if marque == marque::FIN {
        return Ok(None);
    }
    if longueur > adb::NOM_MAX {
        return Err(Panne::ReponseIllisible);
    }
    Ok(Some((prise.octets(longueur, jeton)?, etat)))
}
