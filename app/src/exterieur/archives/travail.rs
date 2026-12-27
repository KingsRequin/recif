//! Le travail d'une archive, sur son ouvrier, et son bilan.

use std::borrow::Cow;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use recif_apercu::archives::enfant::lire_par_un_enfant;
use recif_apercu::archives::{
    self, ACompresser, Avance, Cree, EchecDExtraction, EchecDeCreation, Ecrivain, Extrait, Nommes,
    veut_un_enfant,
};
use recif_apercu::processus::Lancer;
use recif_core::annulation::Faite;
use recif_core::chemin::chemin_exact;
use recif_core::citation::citer;
use recif_core::extraction::{Arrivee, Borne, Bornes, arrivee, place_gardee, volumes};
use recif_sys::operations::{
    Bilan, BilanDArchive, Cites, Demande, Manque, Patience, Provisoire, est_un_provisoire,
};

use super::Accords;
use super::entete::est_un_rar_entier;
use super::suivi::{Arret, ECHEC_INTERNE, Moyens, PLUS_DE_DOSSIER, Suivi, mener};
use crate::incidents::signaler;

const PLUS_D_ARCHIVE: &str = "Cette archive n'est plus là.";
const RIEN_A_EXTRAIRE: &str = "Cette archive ne contient rien à extraire.";

pub(super) struct Travail<'a> {
    pub accords: &'a Accords,
    pub lecteur: &'a Lancer,
    pub moyens: Moyens<'a>,
}

impl Travail<'_> {
    pub fn mener(&self, demande: &Demande) -> Bilan {
        mener(|| match demande {
            Demande::Compresser { sources, archive } => self.compresser(sources, archive),
            Demande::Extraire { archive, dossier } => self.extraire(archive, dossier),
            _ => Err(Arret::Echec(ECHEC_INTERNE.to_owned())),
        })
    }

    fn compresser(&self, sources: &[PathBuf], archive: &Path) -> Result<Bilan, Arret> {
        let (Some(dossier), Some(nom)) = (archive.parent(), archive.file_name()) else {
            return Err(Arret::Echec(PLUS_DE_DOSSIER.to_owned()));
        };
        let provisoire = self.moyens.provisoire(dossier)?;
        let ecrite = provisoire.contenu().join("archive");
        let libre = (self.moyens.place)(dossier).unwrap_or(u64::MAX);
        let gardee = place_gardee(libre);
        let quoi = ACompresser {
            sources,
            sauf: est_un_provisoire,
            place: libre - gardee,
            nuage_accepte: self.accords.nuage,
        };
        let mut suivi = Suivi::nouveau(self.moyens, dossier, gardee / 2);
        let jeton = self.moyens.annulation.jeton();
        let creee = archives::creer(&quoi, &ecrite, &jeton, &mut |a| passer(&mut suivi, a));
        let cree = creee.map_err(|echec| match echec {
            EchecDeCreation::Arrete => suivi.arret(),
            EchecDeCreation::DansLeNuage(nuage) => Arret::Manque(Manque::Nuage {
                fichiers: nuage.fichiers,
                octets: nuage.octets,
            }),
            autre => Arret::Echec(autre.to_string()),
        })?;
        let arrivant = (&*ecrite, nom);
        self.arriver(&provisoire, arrivant, bilan_de_la_creation(cree), &suivi)
    }

    fn extraire(&self, choisie: &Path, dossier: &Path) -> Result<Bilan, Arret> {
        let archive = &*premier_volume(choisie)?;
        let provisoire = self.moyens.provisoire(dossier)?;
        let libre = (self.moyens.place)(dossier).unwrap_or(u64::MAX);
        let mut bornes = Bornes::pour(libre);
        let gardee = libre - bornes.place;
        if self.accords.sans_taux {
            bornes = bornes.sans_taux();
        }
        let mut suivi = Suivi::nouveau(self.moyens, dossier, gardee / 2);
        let lue = self.lire(
            &chemin_exact(archive),
            provisoire.contenu(),
            &bornes,
            &mut suivi,
        );
        let extrait = lue.map_err(|echec| match echec {
            EchecDExtraction::Arrete => suivi.arret(),
            EchecDExtraction::MotDePasse(mot) => Arret::Manque(Manque::MotDePasse(mot)),
            EchecDExtraction::TropGros(Borne::Taux) => Arret::Manque(Manque::Taux),
            EchecDExtraction::Disque(_) if n_est_plus_la(archive) => {
                Arret::Echec(PLUS_D_ARCHIVE.to_owned())
            }
            autre => Arret::Echec(autre.to_string()),
        })?;
        if extrait.racines.is_empty() {
            return Err(Arret::Echec(RIEN_A_EXTRAIRE.to_owned()));
        }
        let nom = archive.file_name().unwrap_or_default().to_string_lossy();
        let (element, nom) = match arrivee(&nom, &extrait.racines) {
            Arrivee::Telle => {
                let racine = extrait.racines[0].clone();
                (provisoire.contenu().join(&racine), racine)
            }
            Arrivee::Dossier(nom) => (provisoire.contenu().to_owned(), nom),
        };
        let bilan = bilan_de_l_extraction(&extrait);
        self.arriver(&provisoire, (&element, OsStr::new(&nom)), bilan, &suivi)
    }

    /// Les paquets d'archives lisent des octets hostiles : leur panique dit que l'archive est abîmée, rien de plus.
    fn lire(
        &self,
        archive: &Path,
        contenu: &Path,
        bornes: &Bornes,
        suivi: &mut Suivi,
    ) -> Result<Extrait, EchecDExtraction> {
        let jeton = self.moyens.annulation.jeton();
        let secret = &self.accords.secret;
        let mut avancee = |a| passer(suivi, a);
        let lire = || {
            if !veut_un_enfant(archive, &jeton)? {
                return archives::extraire(archive, contenu, bornes, secret, &jeton, &mut avancee);
            }
            let mut ecrivain = Ecrivain::new(archive, contenu, bornes, &jeton, &mut avancee)?;
            let memoire = bornes.memoire_kio;
            lire_par_un_enfant(
                self.lecteur,
                archive,
                secret,
                memoire,
                &jeton,
                &mut ecrivain,
            )?;
            ecrivain.finir()
        };
        catch_unwind(AssertUnwindSafe(lire)).unwrap_or_else(|_| {
            signaler("Une archive a fait tomber son lecteur : elle est dite abîmée");
            Err(EchecDExtraction::Abime)
        })
    }

    /// `element`, entier dans le provisoire, prend sa place sous `nom`, ou un nom voisin s'il est pris.
    pub(super) fn arriver(
        &self,
        provisoire: &Provisoire,
        (element, nom): (&Path, &OsStr),
        archive: BilanDArchive,
        suivi: &Suivi,
    ) -> Result<Bilan, Arret> {
        // Il a pu tomber pendant que les derniers octets gagnaient le disque.
        (self.moyens.verifier_l_arret()).map_err(|_| suivi.arret())?;
        let pose = self
            .moyens
            .poser(provisoire, element, nom, &Patience::default().pour_un());
        let (place, empreinte) = pose.map_err(|e| match self.moyens.annulation.est_levee() {
            true => suivi.arret(),
            false => Arret::en_ecrivant(&e),
        })?;
        Ok(Bilan {
            faite: Some(Faite::Copie {
                copies: vec![place.clone()],
            }),
            avance: true,
            empreintes: vec![(place.clone(), empreinte)],
            crees: vec![place],
            archive: Some(archive),
            ..Bilan::default()
        })
    }
}

fn n_est_plus_la(chemin: &Path) -> bool {
    fs::symlink_metadata(chemin_exact(chemin)).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

/// Le premier volume de l'archive dont `choisie` en est un autre ; elle-même, sinon. Une archive entière n'est ni l'un ni
/// l'autre, quel que soit son nom.
fn premier_volume(choisie: &Path) -> Result<Cow<'_, Path>, Arret> {
    let premiers = volumes::premiers(choisie);
    let Some(probable) = premiers.first().filter(|_| !est_un_rar_entier(choisie)) else {
        return Ok(choisie.into());
    };
    let est_la =
        |p: &&PathBuf| fs::symlink_metadata(chemin_exact(p)).is_ok() && !est_un_rar_entier(p);
    premiers
        .iter()
        .find(est_la)
        .map(|premier| premier.clone().into())
        .ok_or_else(|| {
            let nom = probable.file_name().unwrap_or_default().to_string_lossy();
            let nom = citer(&nom);
            Arret::Echec(format!(
                "Il manque le premier morceau de cette archive : {nom}."
            ))
        })
}

fn bilan_de_la_creation(cree: Cree) -> BilanDArchive {
    let cites = |Nommes { nombre, premiers }| Cites { nombre, premiers };
    BilanDArchive {
        fichiers: cree.fichiers,
        liens_sautes: cree.liens_sautes,
        noms_corriges: cree.noms_corriges,
        illisibles: cites(cree.illisibles),
        refuses: cites(cree.refuses),
        changes: cites(cree.changes),
        trop_grande: cree.trop_grande,
        ..BilanDArchive::default()
    }
}

fn bilan_de_l_extraction(extrait: &Extrait) -> BilanDArchive {
    BilanDArchive {
        fichiers: extrait.fichiers,
        liens_sautes: extrait.liens_sautes,
        copies_manquantes: extrait.copies_manquantes,
        noms_corriges: extrait.noms_corriges,
        marques_perdues: extrait.marques_perdues,
        fin_incertaine: extrait.fin_incertaine,
        ..BilanDArchive::default()
    }
}

/// Le total que l'archive annonce peut mentir.
fn passer(suivi: &mut Suivi, avance: Avance) {
    suivi.passer(avance.octets, avance.annonces);
}
