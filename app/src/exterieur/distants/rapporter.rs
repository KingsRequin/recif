//! Copier sur ce PC des éléments d'un hôte distant. Tout s'écrit dans un dossier provisoire, à côté de l'arrivée, et ne prend
//! son nom qu'une fois entier et vérifié (R2213, R2214) : coupée ou arrêtée avant, la copie ne laisse rien.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use recif_core::annulation::{ALaCorbeille, Faite, Inverse};
use recif_core::chemin::{CleDeChemin, chemin_exact};
use recif_core::citation::citer;
use recif_core::distant::{
    BilanDistant, Defaut, LieuDistant, NomDistant, Original, Panne, Rapporte, SiPris, Venu,
};
use recif_core::extraction::Bornes;
use recif_distant::Annuaire;
use recif_sys::operations::{Bilan, Demande, Empreinte, Patience, Provisoire, eprouver};

use super::super::archives::suivi::{Arret, Moyens, PLUS_DE_DOSSIER, Suivi};
use super::arbre::{Arbre, DEJA_PRIS, Element, Quoi};
use super::ecriture::{Copie, Echec, RETIRE};
use super::forcage::{Forcer, forcer_le_dossier};
use super::listeur::Listeur;
use super::nom_libre::{Libre, est_pris};

const ARRETEE: &str = "La copie a été arrêtée avant lui.";
const PAS_POSE: &str =
    "Windows a refusé de le mettre à sa place : sa copie n'est pas gardée, réessaie ailleurs.";

/// Ce qu'il faut copier, et où.
pub(super) struct Rapport {
    pub de: LieuDistant,
    pub noms: Vec<NomDistant>,
    pub dossier: PathBuf,
    pub si_pris: SiPris,
    /// Voir `DemandeDistante::Rapporter`.
    pub cites: HashSet<CleDeChemin>,
    pub liste_incomplete: bool,
    pub pour_deplacer: bool,
}

pub(super) struct Travail<'a> {
    pub lieux: &'a dyn Annuaire,
    pub corbeille: &'a dyn Fn(Demande) -> Bilan,
    pub moyens: Moyens<'a>,
    /// Celle de toute la copie.
    pub patience: &'a Patience,
    pub forcer: Forcer<'a>,
}

/// Ce qui a pris sa place.
#[derive(Default)]
pub(super) struct Arrivees {
    /// Les éléments de premier niveau qui sont là, par leur rang, et où.
    rangs: BTreeMap<usize, PathBuf>,
    places: Vec<PathBuf>,
    /// Les mêmes, à chercher : aucun n'est « l'ancien » d'un autre.
    pub poses: HashSet<CleDeChemin>,
    empreintes: Vec<(PathBuf, Option<Empreinte>)>,
    ignores: usize,
    remplaces: usize,
    non_remplaces: usize,
    pub egares: usize,
    /// Les anciens que Windows a effacés pour de bon.
    pub effaces: Vec<PathBuf>,
}

impl Travail<'_> {
    pub fn rapporter(&self, rapport: &Rapport) -> Result<Bilan, Arret> {
        self.moyens.verifier_l_arret()?;
        let dossier = &*rapport.dossier;
        let libre = (self.moyens.place)(dossier).unwrap_or(u64::MAX);
        let bornes = Bornes::pour(libre);
        let mut suivi = Suivi::nouveau(self.moyens, dossier, (libre - bornes.place) / 2);
        let jeton = self.moyens.annulation.jeton();
        let mut lointain =
            (self.lieux.ouvrir(&rapport.de.hote, &jeton)).map_err(|panne| match panne {
                Panne::Arretee => suivi.arret(),
                panne => Arret::Echec(panne.phrase().to_owned()),
            })?;
        let listeur = Listeur::nouveau(&mut *lointain, &jeton, &mut suivi, bornes);
        let ignorer = |nom: &OsStr| rapport.si_pris == SiPris::Ignorer && est_pris(dossier, nom);
        let (arbre, ignores) = listeur.lister(&rapport.de.chemin, &rapport.noms, ignorer)?;
        let mut copie = Copie {
            de: &rapport.de.chemin,
            lointain: &mut *lointain,
            jeton,
            suivi,
            arbre,
            vus: Vec::new(),
            sans_date: Vec::new(),
            restes: Vec::new(),
            forces: Arc::default(),
        };
        let mut arrivees = Arrivees {
            ignores,
            ..Arrivees::default()
        };
        let mut arret = None;
        if (copie.arbre.elements.iter()).any(|element| element.quoi != Quoi::Rate) {
            self.eprouver(dossier, &copie.arbre)?;
            let provisoire = self.moyens.provisoire(dossier)?;
            copie.tout_ecrire(provisoire.contenu(), self.forcer)?;
            arret = self.mettre_en_place(rapport, &provisoire, &mut copie, &mut arrivees);
        }
        let sans_date = copie
            .dire_les_sans_date(|arbre, rang| arrivees.rangs.contains_key(&arbre.racine(rang)));
        let Copie { arbre, vus, .. } = copie;
        let mut bilan = bilan(rapport, arbre, vus, arrivees, arret);
        bilan.distant.get_or_insert_default().sans_date = sans_date;
        Ok(bilan)
    }

    /// Un dossier qui prend un dossier neuf refuse peut-être un fichier : le dire maintenant, pas une fois tout copié.
    fn eprouver(&self, dossier: &Path, arbre: &Arbre) -> Result<(), Arret> {
        self.moyens.verifier_l_arret()?;
        let un_fichier = |e: &Element| e.parent.is_none() && matches!(e.quoi, Quoi::Fichier { .. });
        if !arbre.elements.iter().any(un_fichier) {
            return Ok(());
        }
        match eprouver(dossier) {
            Err(e) if Arret::est_un_refus(&e) => Err(Arret::en_ecrivant(&e)),
            // Le reste se dira en écrivant.
            _ => Ok(()),
        }
    }

    /// Donne leur nom aux éléments de premier niveau, l'un après l'autre ; rend ce qui l'a arrêté. Celui qui n'a pas pu avoir le
    /// sien se compte, et n'empêche pas les suivants.
    fn mettre_en_place(
        &self,
        rapport: &Rapport,
        provisoire: &Provisoire,
        copie: &mut Copie,
        arrivees: &mut Arrivees,
    ) -> Option<Arret> {
        let groupes = copie.arbre.par_racine();
        let mut arret = None;
        for (rang, rangs) in groupes.iter().enumerate() {
            if copie.arbre.elements[rang].quoi == Quoi::Rate {
                continue;
            }
            if arret.is_none() {
                match self.placer(rapport, provisoire, copie, rangs, arrivees) {
                    Ok(()) => continue,
                    Err(Echec::DeLui(pourquoi)) => {
                        copie.arbre.abandonner(rang, pourquoi);
                        continue;
                    }
                    Err(Echec::DeTout(tout)) => arret = Some(tout),
                }
            }
            // Tout s'est arrêté : lui et les suivants restent.
            match &arret {
                Some(Arret::Echec(phrase)) => copie.arbre.abandonner(rang, phrase.clone()),
                _ if !arrivees.places.is_empty() => copie.arbre.abandonner(rang, ARRETEE),
                _ => {}
            }
        }
        // Leurs noms aussi, avant de les dire arrivés. Au mieux : tous les disques ne savent pas le faire d'un dossier.
        let _ = forcer_le_dossier(&rapport.dossier);
        arret
    }

    /// Trois refus de suite accusent `dossier`, et l'épreuve tranche : vrai s'il est devenu interdit en route. S'il accepte, des fichiers
    /// étaient tenus par un autre programme, et l'attente reprend.
    fn refuse_toujours(&self, dossier: &Path) -> bool {
        self.patience.dossier_refuse()
            && match eprouver(dossier) {
                Ok(()) => {
                    self.patience.innocenter_le_dossier();
                    false
                }
                Err(e) => Arret::est_un_refus(&e),
            }
    }

    /// Donne son nom à un élément de premier niveau : `rangs`, lui en tête, dit ce qu'il porte.
    fn placer(
        &self,
        rapport: &Rapport,
        provisoire: &Provisoire,
        copie: &mut Copie,
        rangs: &[usize],
        arrivees: &mut Arrivees,
    ) -> Result<(), Echec> {
        let rang = rangs[0];
        let arrete = |copie: &Copie| Echec::DeTout(copie.suivi.arret());
        self.moyens.verifier_l_arret().map_err(|_| arrete(copie))?;
        if self.refuse_toujours(&rapport.dossier)
            && !copie.arbre.elements[rang].quoi.est_un_dossier()
        {
            // Aucun autre ancien ne quitte sa place pour rien.
            return Err(Echec::DeLui(PAS_POSE));
        }
        let attente = self.patience.pour_un();
        copie.relire(provisoire.contenu(), rangs, &attente)?;
        let quoi = copie.arbre.elements[rang].quoi;
        if quoi == Quoi::Rate {
            return Ok(());
        }
        let nom = copie.arbre.nom_ici(rang);
        let ecrit = provisoire.contenu().join(&nom);
        let libre = self.nom_libre(rapport, nom, quoi.est_un_dossier(), arrivees);
        let Some(Libre { nom, ancien, reste }) = libre else {
            arrivees.ignores += 1;
            (copie.arbre).signaler(rang, Defaut::Ignore, DEJA_PRIS);
            return Ok(());
        };
        let place = match self.moyens.poser(provisoire, &ecrit, &nom, &attente) {
            Ok((place, empreinte)) => {
                arrivees.empreintes.push((place.clone(), empreinte));
                place
            }
            Err(e) => {
                self.rendre(ancien, arrivees);
                return Err(if self.moyens.annulation.est_levee() {
                    arrete(copie)
                } else if Arret::est_plein(&e) {
                    Echec::DeTout(Arret::en_ecrivant(&e))
                } else if !rapport.dossier.is_dir() {
                    Echec::DeTout(Arret::Echec(PLUS_DE_DOSSIER.to_owned()))
                } else if e.kind() == io::ErrorKind::NotFound {
                    Echec::DeLui(RETIRE)
                } else {
                    Echec::DeLui(PAS_POSE)
                });
            }
        };
        arrivees.remplaces += ancien.len();
        if let Some(reste) = reste {
            arrivees.non_remplaces += 1;
            let sous = place.file_name().unwrap_or_default().to_string_lossy();
            let raison = format!("Copié sous le nom {} : {reste}", citer(&sous));
            let raison = raison.trim_end().to_owned();
            (copie.arbre).signaler(rang, Defaut::NonRemplace, raison);
        }
        arrivees.rangs.insert(rang, place.clone());
        arrivees.poses.insert(CleDeChemin::de(&place));
        arrivees.places.push(place);
        Ok(())
    }

    /// Le nouveau n'est pas venu : l'ancien reprend sa place. Resté à la corbeille, il y est dit.
    fn rendre(&self, ancien: Vec<ALaCorbeille>, arrivees: &mut Arrivees) {
        if ancien.is_empty() {
            return;
        }
        (self.corbeille)(Demande::Inverse(Inverse::Restaurer(ancien.clone())));
        let y_est =
            |e: &&ALaCorbeille| fs::symlink_metadata(chemin_exact(&e.dans_la_corbeille)).is_ok();
        arrivees.remplaces += ancien.iter().filter(y_est).count();
    }
}

/// Ce qui est arrivé, et ce qui manque. Rien n'y parle d'un élément de premier niveau resté dans le provisoire : ses originaux
/// ne sont pas à effacer.
fn bilan(
    rapport: &Rapport,
    arbre: Arbre,
    vus: Vec<(usize, Original)>,
    arrivees: Arrivees,
    arret: Option<Arret>,
) -> Bilan {
    let est_la = |rang: usize| arrivees.rangs.contains_key(&arbre.racine(rang));
    let corriges = (0..arbre.elements.len())
        .filter(|&rang| arbre.est_corrige(rang) && arbre.elements[rang].quoi != Quoi::Rate)
        .filter(|&rang| est_la(rang));
    let corriges = corriges.count();
    let incomplets = (arbre.incomplets.iter())
        .filter(|&&rang| est_la(rang) && arbre.elements[rang].quoi != Quoi::Rate);
    let incomplets = incomplets.count();
    let vus = (vus.into_iter())
        .filter(|(rang, _)| est_la(*rang) && arbre.elements[*rang].quoi != Quoi::Rate);
    let vus: Vec<(usize, Original)> = vus.collect();
    let rapporte = |(rang, original): &(usize, Original)| {
        let sous: PathBuf = arbre.ici(*rang).components().skip(1).collect();
        let place = &arrivees.rangs[&arbre.racine(*rang)];
        let copie = match sous.as_os_str().is_empty() {
            true => place.clone(),
            false => place.join(sous),
        };
        let original = original.clone();
        Rapporte { original, copie }
    };
    let (originaux, dossiers) = match rapport.pour_deplacer {
        true => {
            let dossiers = (0..arbre.elements.len())
                .filter(|&rang| arbre.elements[rang].quoi.est_un_dossier() && est_la(rang));
            let de = &rapport.de.chemin;
            (
                vus.iter().map(rapporte).collect(),
                dossiers.map(|rang| arbre.la_bas(de, rang)).collect(),
            )
        }
        false => Default::default(),
    };
    let venus = arrivees.rangs.iter().map(|(&rang, place)| Venu {
        de: rapport.de.joindre(&arbre.elements[rang].nom),
        copie: place.clone(),
    });
    let venus = venus.collect();
    let vus = vus.into_iter().map(|(_, original)| original).collect();
    let places = arrivees.places;
    Bilan {
        faite: (!places.is_empty()).then(|| Faite::Copie {
            copies: places.clone(),
        }),
        annulee: arret == Some(Arret::Demande),
        erreurs: arbre.erreurs,
        effaces: arrivees.effaces,
        avance: !places.is_empty(),
        crees: places,
        empreintes: arrivees.empreintes,
        distant: Some(BilanDistant {
            corriges,
            ignores: arrivees.ignores,
            liens: arbre.liens,
            speciaux: arbre.speciaux,
            incomplets,
            rates: arbre.rates,
            dossiers_rates: arbre.dossiers_rates,
            remplaces: arrivees.remplaces,
            non_remplaces: arrivees.non_remplaces,
            egares: arrivees.egares,
            manquants: arbre.manquants.into(),
            manquants_tus: arbre.manquants_tus,
            originaux,
            dossiers,
            venus,
            vus,
            ..BilanDistant::default()
        }),
        ..Bilan::default()
    }
}
