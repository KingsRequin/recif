//! Ce qu'il faut savoir avant de demander à l'utilisateur s'il change un hôte distant : ce qui se téléchargerait du nuage, les
//! noms déjà pris là-bas, combien d'éléments partiraient. Rien n'y change rien.

#[cfg(test)]
mod tests;

use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::Arc;

use recif_core::apercu::Jeton;
use recif_core::distant::{CheminDistant, Genre, LieuDistant, NomDistant, Panne, Recense};
use recif_core::entree::attr::dans_le_nuage;
use recif_distant::Lointain;
use recif_sys::patience::dit_introuvable;

use super::distant::{Reponse, en_insistant};
use super::{Retour, lancer};
use crate::ailleurs::noms_portes::NomsPortes;
use crate::ailleurs::recensement::{Partie, recenser_les};
use crate::ailleurs::regarder;
use crate::exterieur::{self, Exterieur};

/// Ce qu'il y a dans un envoi : les fichiers encore en ligne, qu'il téléchargerait.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EnLigne {
    pub fichiers: u64,
    pub octets: u64,
    /// Tout n'a pas pu se lire : il y en a peut-être d'autres.
    pub doute: bool,
    /// L'une des sources est un dossier.
    pub un_dossier: bool,
}

/// Compte ce qui est encore en ligne dans `sources`, sans suivre de lien ni rien ouvrir. Une source qui n'est plus là ne
/// compte pas : l'envoi le dira.
pub fn chercher_dans_le_nuage(sources: Vec<PathBuf>, jeton: Jeton, retour: Retour<EnLigne>) {
    let dans_le_doute = EnLigne {
        doute: true,
        ..EnLigne::default()
    };
    let reponse = Reponse::ou(retour, dans_le_doute);
    let _ = lancer("recif-nuage", move || {
        let est_un_dossier =
            |source: &PathBuf| fs::symlink_metadata(source).is_ok_and(|vu| vu.is_dir());
        let mut trouve = EnLigne {
            un_dossier: sources.iter().any(est_un_dossier),
            ..EnLigne::default()
        };
        let mut a_lire = sources;
        while let Some(chemin) = a_lire.pop() {
            if jeton.perime() {
                return;
            }
            let vu = match fs::symlink_metadata(&chemin) {
                Ok(vu) => vu,
                Err(e) => {
                    // Un partage qui ne répond pas ne dit pas que l'élément est parti.
                    trouve.doute |= !dit_introuvable(&e);
                    continue;
                }
            };
            if vu.is_symlink() {
                continue;
            }
            if !vu.is_dir() {
                if dans_le_nuage(vu.file_attributes()) {
                    trouve.fichiers += 1;
                    trouve.octets = trouve.octets.saturating_add(vu.len());
                }
                continue;
            }
            let Ok(entrees) = fs::read_dir(&chemin) else {
                trouve.doute = true;
                continue;
            };
            for entree in entrees {
                match entree {
                    Ok(entree) => a_lire.push(entree.path()),
                    Err(_) => trouve.doute = true,
                }
            }
        }
        reponse.rendre(trouve);
    });
}

/// Ce que l'hôte dit d'éléments que le presse-papiers annonce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verifies {
    /// Leur dossier est la racine de l'hôte, même par un lien.
    pub a_la_racine: bool,
    /// Dans leur ordre ; [`Genre::Illisible`] de celui que l'hôte ne montre pas : la copie dira pourquoi.
    pub genres: Vec<Genre>,
}

/// Demande à l'hôte ce que sont vraiment ces éléments de `de`.
pub fn verifier_les_genres(
    de: LieuDistant,
    noms: Vec<NomDistant>,
    jeton: Jeton,
    retour: Retour<Result<Verifies, Panne>>,
) {
    let reponse = Reponse::ou(retour, Err(Panne::Interne));
    let hote = de.hote.clone();
    let _ = regarder(&hote, move |session| {
        let verifier = |lointain: &mut dyn Lointain| {
            let reel = survivre(lointain.chemin_reel(&de.chemin, &jeton))?;
            let genres = noms.iter().map(|nom| {
                let etat = survivre(lointain.etat(&de.chemin.joindre(nom), &jeton))?;
                Ok(etat.map_or(Genre::Illisible, |etat| etat.genre))
            });
            Ok(Verifies {
                a_la_racine: reel.unwrap_or_else(|| de.chemin.clone()) == CheminDistant::racine(),
                genres: genres.collect::<Result<_, Panne>>()?,
            })
        };
        reponse.rendre(en_insistant(session, &jeton, || true, verifier));
    });
}

/// `None` d'un refus après lequel l'hôte répond encore.
fn survivre<T>(rendu: Result<T, Panne>) -> Result<Option<T>, Panne> {
    match rendu {
        Ok(rendu) => Ok(Some(rendu)),
        Err(panne) if panne == Panne::Arretee || panne.ferme_la_session() => Err(panne),
        Err(_) => Ok(None),
    }
}

/// Un nom que quelque chose porte déjà chez l'hôte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DejaLa {
    pub nom: NomDistant,
    /// Vrai d'un fichier là où un fichier arrive.
    pub remplacable: bool,
}

/// Cherche lesquels de ces noms (et s'ils sont des dossiers) sont pris dans `vers`.
pub fn chercher_les_noms_pris(
    vers: LieuDistant,
    arrivants: Vec<(NomDistant, bool)>,
    jeton: Jeton,
    retour: Retour<Result<Vec<DejaLa>, Panne>>,
) {
    let reponse = Reponse::ou(retour, Err(Panne::Interne));
    let hote = vers.hote.clone();
    let _ = regarder(&hote, move |session| {
        let pris = en_insistant(
            session,
            &jeton,
            || true,
            |lointain| noms_pris(lointain, &vers, &arrivants, &jeton),
        );
        reponse.rendre(pris);
    });
}

/// Ceux de ces noms que quelque chose porte dans `vers`. Chez un téléphone, la liste le confirme : lue une fois, et seulement si
/// un nom répond (R2600).
fn noms_pris(
    lointain: &mut dyn Lointain,
    vers: &LieuDistant,
    arrivants: &[(NomDistant, bool)],
    jeton: &Jeton,
) -> Result<Vec<DejaLa>, Panne> {
    let mut pris = Vec::new();
    // Un dossier d'arrivée parti se dit tout de suite, pas après une question.
    lointain.etat(&vers.chemin, jeton)?;
    for (nom, est_dossier) in arrivants {
        let genre = match lointain.etat(&vers.chemin.joindre(nom), jeton) {
            Ok(etat) => etat.genre,
            Err(Panne::Introuvable) => continue,
            Err(panne) => return Err(panne),
        };
        let remplacable = !est_dossier && matches!(genre, Genre::Fichier | Genre::Lien);
        let nom = nom.clone();
        pris.push(DejaLa { nom, remplacable });
    }
    if vers.hote.est_un_telephone() && !pris.is_empty() {
        let portes = NomsPortes::lire(lointain, &vers.chemin, jeton)?;
        pris.retain(|pris| portes.a(&pris.nom));
    }
    Ok(pris)
}

/// Recense ce qu'un effacement de ces éléments de `de` prendrait, contenu des dossiers compris. Dans une session à lui : un
/// gros dossier est long, et l'onglet peut se relire pendant ce temps.
pub fn compter_ce_qui_partirait(
    de: LieuDistant,
    noms: Vec<NomDistant>,
    jeton: Jeton,
    retour: Retour<Result<Arc<[Recense]>, Panne>>,
) {
    let reponse = Reponse::ou(retour, Err(Panne::Interne));
    let lieux = exterieur::avec(Exterieur::lieux);
    let _ = lancer("recif-compte", move || {
        let compter = || {
            let mut lointain = lieux.ouvrir(&de.hote, &jeton)?;
            let parties = recenser_les(&mut *lointain, &de.chemin, &noms, &jeton);
            let parties = parties.map_err(|(_, panne)| panne)?;
            Ok(parties.iter().flat_map(Partie::elements).collect())
        };
        reponse.rendre(compter());
    });
}
