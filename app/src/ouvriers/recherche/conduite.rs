//! Le fil de l'ouvrier : mener une demande chez Everything, étage par étage, et passer la main à ceux qui
//! lisent le dossier.

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use recif_core::chemin::{lettre_du_chemin, rebaser};
use recif_core::entree::{Entree, attr};
use recif_core::requete::{Endroit, Etage, etages};
use recif_core::texte::Motif;
use recif_core::tri::{Colonne, Tri, trier};
use recif_sys::everything::{Client, Erreur, TriIpc, Trouve};

use super::file::{Attente, Reel};
use super::pannes::Panne;
use super::{DemandeRecherche, Echec, LIMITE, Partage, Prise, Sans, Trouvailles, tailles};
use crate::ouvriers::Retour;
use crate::ouvriers::parcours::{BORNES, parcourir};

/// Ce qu'une demande veut voir.
pub(in crate::ouvriers) struct Filtre<'a> {
    motif: Motif,
    demande: &'a DemandeRecherche,
}

impl<'a> Filtre<'a> {
    pub(in crate::ouvriers) fn de(demande: &'a DemandeRecherche) -> Self {
        Self {
            motif: Motif::new(&demande.recherche.texte),
            demande,
        }
    }

    fn est_vide(&self) -> bool {
        self.motif.est_vide() && self.demande.recherche.filtres.est_vide()
    }

    pub(in crate::ouvriers) fn montre(&self, entree: &Entree) -> bool {
        attr::est_montre(entree.attributs, self.demande.voir_caches)
            && (self.motif).trouve_dans(&entree.nom_affiche(), &entree.nom.to_string_lossy())
            && self.demande.recherche.filtres.montre(entree)
    }
}

/// Un Everything resté muet n'est pas redemandé avant ce temps, sauf si l'onglet insiste : ses délais
/// retiendraient chaque frappe, et tous les onglets.
const MEMOIRE_DU_SILENCE: Duration = Duration::from_secs(10);

/// Ce que le fil de l'ouvrier garde d'une demande à l'autre.
#[derive(Default)]
pub(super) struct Everything {
    client: Option<Client>,
    /// La fin de la dernière attente vaine d'une recherche.
    muet_depuis: Option<Instant>,
    /// Celle d'une demande de tailles, ou d'un client qui ne s'est pas ouvert pour elle : la recherche,
    /// elle, continue de l'interroger.
    muet_aux_tailles_depuis: Option<Instant>,
}

impl Everything {
    pub(super) fn client(&mut self, partage: &Partage) -> io::Result<&Client> {
        match &mut self.client {
            Some(client) => Ok(client),
            vide => {
                let ouvert = (partage.acces.ouvrir)();
                let client = partage.noter(Panne::Client, Path::new(""), ouvert)?;
                Ok(vide.insert(client))
            }
        }
    }

    /// Il s'est tu il y a peu, à une recherche ou à une demande de tailles.
    pub(super) fn tait_les_tailles(&self, maintenant: Instant) -> bool {
        [self.muet_depuis, self.muet_aux_tailles_depuis]
            .into_iter()
            .any(|depuis| se_tait_encore(depuis, maintenant))
    }

    pub(super) fn noter_le_silence_des_tailles(&mut self, depuis: Option<Instant>) {
        self.muet_aux_tailles_depuis = depuis;
    }
}

fn se_tait_encore(depuis: Option<Instant>, maintenant: Instant) -> bool {
    depuis.is_some_and(|depuis| maintenant.duration_since(depuis) < MEMOIRE_DU_SILENCE)
}

/// Pourquoi une demande ne se mène pas chez Everything.
enum Refus {
    /// Il ne tourne pas. Savoir s'il est installé lit le disque : un autre fil le dira.
    Arrete,
    Autre(Sans),
}

/// Le fil de l'ouvrier. Il ne parle qu'à Everything : ce qui touche au disque, le chemin réel du dossier
/// cherché, le parcours de ses sous-dossiers ou l'installation d'Everything, part sur un autre fil
/// ([`Partage::confier`]).
pub(super) fn servir(partage: &Arc<Partage>) {
    let mut everything = Everything::default();
    while let Some(prise) = partage.prendre() {
        let attente = match prise {
            Prise::Recherche(attente) => attente,
            Prise::Tailles(attente) => {
                tailles::servir(partage, &mut everything, attente);
                continue;
            }
        };
        let Attente {
            demande,
            retour,
            reel,
            ..
        } = attente;
        if matches!(reel, Reel::ALire) && demande.ici() && !Filtre::de(&demande).est_vide() {
            lire_le_chemin_reel(partage, demande, retour);
            continue;
        }
        let mut refus = None;
        partage.repondre(&demande, &retour, |a_jour, rendre| {
            let rendu = mener(&demande, &reel, &mut everything, partage, a_jour, rendre)?;
            refus = rendu.filter(|_| a_jour());
            Ok(())
        });
        match refus {
            None => {}
            Some(Refus::Autre(sans)) => {
                se_passer_d_everything(partage, demande, retour, reel, sans)
            }
            // Le registre n'est sur aucun disque du dossier : un partage coupé ne le retient pas.
            Some(Refus::Arrete) => {
                partage.confier(
                    Path::new(""),
                    demande,
                    retour,
                    |partage, demande, retour| {
                        let installe = (partage.acces.installe)();
                        let sans = Sans::Arrete { installe };
                        se_passer_d_everything(partage, demande, retour, reel, sans);
                    },
                );
            }
        }
    }
}

/// Dit pourquoi Everything ne répond pas à `demande` ; « Ici », le parcours suit.
fn se_passer_d_everything(
    partage: &Arc<Partage>,
    demande: DemandeRecherche,
    retour: Retour<Trouvailles>,
    reel: Reel,
    sans: Sans,
) {
    let mut suite = false;
    partage.repondre(&demande, &retour, |a_jour, rendre| {
        if a_jour() {
            rendre(Trouvailles::Sans {
                onglet: demande.onglet,
                generation: demande.generation,
                sans,
            });
            suite = demande.ici();
        }
        Ok(())
    });
    if suite {
        parcourir_le_dossier(partage, demande, retour, reel);
    }
}

/// Lit le chemin réel du dossier de `demande`, qui reprend ensuite sa place chez l'ouvrier.
fn lire_le_chemin_reel(
    partage: &Arc<Partage>,
    demande: DemandeRecherche,
    retour: Retour<Trouvailles>,
) {
    let dossier = demande.dossier().to_path_buf();
    partage.confier(&dossier, demande, retour, |partage, demande, retour| {
        if !partage.a_jour(&demande) {
            return;
        }
        let lu = (partage.acces.chemin_reel)(demande.dossier());
        let lu = partage.noter(Panne::CheminReel, demande.dossier(), lu);
        let reel = lu.map_or(Reel::Inconnu, Reel::Lu);
        let mut etat = partage.etat();
        // Dépassée pendant cette lecture, elle prendrait la place de la suivante.
        if !etat.a_jour(&demande) {
            return;
        }
        (etat.file).reprendre(demande, retour, reel, (partage.acces.maintenant)());
        drop(etat);
        partage.reveil.notify_all();
    });
}

fn parcourir_le_dossier(
    partage: &Arc<Partage>,
    demande: DemandeRecherche,
    retour: Retour<Trouvailles>,
    reel: Reel,
) {
    let dossier = demande.dossier().to_path_buf();
    // Tenu jusqu'à ce que le parcours soit confié : dépassé, il prendrait, derrière le même fil, la place de
    // la demande qui le remplace.
    let etat = partage.etat();
    if !etat.a_jour(&demande) {
        return;
    }
    partage.confier(
        &dossier,
        demande,
        retour,
        move |partage, demande, retour| {
            let reel = match &reel {
                Reel::Lu(chemin) => Some(chemin.as_path()),
                Reel::ALire | Reel::Inconnu => None,
            };
            partage.repondre(&demande, &retour, |a_jour, rendre| {
                let parcouru = parcourir(&demande, reel, BORNES, a_jour, rendre);
                if parcouru.is_ok() && !a_jour() {
                    // Abandonné, il a pu ne rien lire.
                    return Ok(());
                }
                let parcouru = partage.noter(Panne::Dossier, demande.dossier(), parcouru);
                parcouru.map_err(|_| Echec::Dossier)
            });
        },
    );
}

/// Mène une recherche chez Everything. Rend pourquoi il ne peut pas la mener, s'il ne le peut pas.
fn mener(
    demande: &DemandeRecherche,
    reel: &Reel,
    everything: &mut Everything,
    partage: &Partage,
    a_jour: &dyn Fn() -> bool,
    rendre: &dyn Fn(Trouvailles),
) -> Result<Option<Refus>, Echec> {
    // Périmée avant d'être prise : ni disque, ni Everything.
    if !a_jour() {
        return Ok(None);
    }
    let recherche = &demande.recherche;
    if Filtre::de(demande).est_vide() {
        let endroit = match demande.ici() {
            true => Endroit::Dossier,
            false => Endroit::Courant,
        };
        rendre(demande.etage(endroit, 0, Vec::new(), true));
        return Ok(None);
    }

    // Everything ne connaît un dossier que sous son chemin réel, sans jonction ni nom court.
    let base = match reel {
        Reel::Lu(chemin) => Some(chemin.as_path()),
        Reel::ALire | Reel::Inconnu => None,
    };
    let mut etages = etages(
        recherche,
        base.unwrap_or(Path::new("")),
        demande.voir_caches,
    );
    etages.retain(|etage| etage.endroit != Endroit::Dossier);
    if etages.is_empty() {
        return Ok(Some(Refus::Autre(Sans::DossierInconnu)));
    }

    let maintenant = &partage.acces.maintenant;
    let muet_depuis = everything.muet_depuis;
    let Ok(client) = everything.client(partage) else {
        return match demande.ici() {
            true => Ok(Some(Refus::Autre(Sans::Muet))),
            false => Err(Echec::Interne),
        };
    };
    let se_taisait = se_tait_encore(muet_depuis, maintenant());
    if se_taisait && !demande.insister && client.tourne() {
        return Ok(Some(Refus::Autre(Sans::Muet)));
    }
    let refus = match interroger(client, demande, base, etages, a_jour, rendre) {
        // Il n'a eu le temps ni de répondre, ni de se taire.
        Err(Erreur::Annule) => return Ok(None),
        Err(Erreur::Muet) => {
            everything.muet_depuis = Some(maintenant());
            return Ok(Some(Refus::Autre(Sans::Muet)));
        }
        Ok(sans) => sans.map(Refus::Autre),
        Err(Erreur::Absent) => Some(Refus::Arrete),
        Err(Erreur::EnChargement) => Some(Refus::Autre(Sans::EnChargement)),
        Err(Erreur::Refuse | Erreur::Abime) => Some(Refus::Autre(Sans::Muet)),
    };
    everything.muet_depuis = None;
    Ok(refus)
}

/// Demande `etages` à Everything, et rend chacun dès qu'il répond. Rend pourquoi il ne le peut pas, si le
/// disque de `base` n'est pas dans son index.
pub(super) fn interroger(
    client: &Client,
    demande: &DemandeRecherche,
    base: Option<&Path>,
    etages: Vec<Etage>,
    a_jour: &dyn Fn() -> bool,
    rendre: &dyn Fn(Trouvailles),
) -> Result<Option<Sans>, Erreur> {
    if let Some(base) = base {
        let lettre = lettre_du_chemin(base);
        if !lettre.map_or(Ok(false), |lettre| client.indexe(lettre))? {
            return Ok(Some(Sans::HorsIndex));
        }
    }
    let filtre = Filtre::de(demande);
    let nombre = etages.len();
    for (rang, un) in etages.into_iter().enumerate() {
        let reponse = client.chercher(&un.requete, tri_ipc(&demande.tri), LIMITE, a_jour)?;
        let recus = reponse.trouves.len();
        let entrees = reponse.trouves.into_iter();
        let entrees = entrees.filter_map(|trouve| entree(trouve, base, un.endroit));
        let mut entrees: Vec<_> = entrees.filter(|e| filtre.montre(e)).collect();
        trier(&mut entrees, &demande.tri);
        let total = reponse.total - (recus - entrees.len()) as u32;
        if !a_jour() {
            return Err(Erreur::Annule);
        }
        rendre(demande.etage(un.endroit, total, entrees, rang + 1 == nombre));
    }
    Ok(None)
}

/// Un résultat, nommé depuis `base` s'il y en a une ; `None` s'il n'est pas dessous.
pub(super) fn entree(trouve: Trouve, base: Option<&Path>, endroit: Endroit) -> Option<Entree> {
    let nom = match base {
        Some(base) => rebaser(&trouve.chemin, base, Path::new(""))
            .filter(|nom| !nom.as_os_str().is_empty())?,
        None => trouve.chemin,
    };
    Some(Entree {
        nom: nom.into(),
        est_dossier: trouve.est_dossier,
        taille: trouve.taille.unwrap_or_default(),
        modifie_ms: trouve.modifie_ms,
        modifie: trouve.modifie,
        attributs: trouve.attributs,
        endroit,
        jete: None,
        recent: None,
        ailleurs: None,
    })
}

/// L'ordre où Everything choisit les [`LIMITE`] premiers résultats. Par type, il serait trop lent ; il ne
/// connaît pas les colonnes de la corbeille ni des Récents, qui ne se cherchent pas par lui.
pub(super) fn tri_ipc(tri: &Tri) -> TriIpc {
    match (tri.colonne, tri.croissant) {
        (Colonne::Nom, true)
        | (Colonne::Type | Colonne::Origine | Colonne::Supprime | Colonne::Ouvert, _) => {
            TriIpc::Nom
        }
        (Colonne::Nom, false) => TriIpc::NomDecroissant,
        (Colonne::Modifie, true) => TriIpc::Date,
        (Colonne::Modifie, false) => TriIpc::DateDecroissante,
        (Colonne::Taille, true) => TriIpc::Taille,
        (Colonne::Taille, false) => TriIpc::TailleDecroissante,
    }
}
