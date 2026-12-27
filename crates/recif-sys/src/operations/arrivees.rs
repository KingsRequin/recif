//! Les éléments demandés qui sont déjà dans le dossier où ils vont : Windows refuse de les y copier
//! sous leur nom (« Les noms des fichiers source et destination sont identiques »). Comme
//! l'explorateur, Récif leur donne celui d'une copie.
//!
//! `FOF_RENAMEONCOLLISION` le ferait, mais pour toute l'opération (`SetOperationFlags`) : un élément
//! venu d'ailleurs changerait de nom sans question. Le nouveau nom de `CopyItem`, lui, vaut pour un
//! seul élément. Un déplacement, lui, les laisse où ils sont.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use recif_core::chemin::{CleDeChemin, memes_composants};
use recif_core::noms::nom_de_copie;

use super::mise_en_file::est_dossier_du_shell;
use super::recolte::Trace;
use super::trace::trace;
use crate::liste::chemin_etendu;
use crate::surveillance::{Identite, identite_de};

/// Ce qui arrive dans `dossier` en une opération.
pub(super) struct Arrivees<'a> {
    dossier: &'a Path,
    /// L'identité de `dossier`, lue au premier besoin.
    identite: Option<Option<Identite>>,
    /// Pour chaque dossier d'où viennent des sources : est-ce `dossier` ?
    departs: HashMap<&'a Path, bool>,
    /// Les noms que cette opération prend déjà : ceux des sources, puis ceux des copies.
    pris: HashSet<CleDeChemin>,
}

impl<'a> Arrivees<'a> {
    pub(super) fn dans(dossier: &'a Path, sources: &[PathBuf]) -> Self {
        let noms = sources.iter().filter_map(|source| source.file_name());
        Self {
            dossier,
            identite: None,
            departs: HashMap::new(),
            pris: noms.map(CleDeChemin::de).collect(),
        }
    }

    /// Le nom à donner à la copie de `source` si elle est déjà dans le dossier ; `None` si elle vient
    /// d'ailleurs, et garde son nom.
    pub(super) fn nom_de_copie(&mut self, source: &'a Path) -> Option<OsString> {
        let nom = source.file_name()?;
        // Dans son dossier, son nom est pris, par elle : sinon, rien à renommer.
        let present = trace(&self.dossier.join(nom))?;
        if !self.est_deja_la(source) {
            return None;
        }
        // Un nom illisible passe pour libre : s'il ne l'est pas, Windows le dira, et un partage qui
        // ne répond plus ne fait pas chercher sans fin.
        let copie = nom_de_copie(nom, est_dossier(present, source), |nom| {
            self.pris.contains(&CleDeChemin::de(nom))
                || !matches!(
                    trace(&self.dossier.join(nom)),
                    None | Some(Trace::Illisible)
                )
        });
        self.pris.insert(CleDeChemin::de(&copie));
        Some(copie)
    }

    /// Vrai si `source` est sûrement sur le disque du dossier : Windows l'y déplace d'un bloc. Un dossier disparu sera
    /// recréé dans le premier qui existe au-dessus de lui.
    pub(super) fn meme_disque(&self, source: &Path) -> bool {
        let present = self.dossier.ancestors().find(|d| trace(d).is_some());
        let ici = present.and_then(identite_reelle);
        let la = identite_de(source);
        matches!((ici, la), (Some((ici, _)), Some((la, _))) if ici == la)
    }

    /// Vrai si `source` est dans le dossier, même écrit autrement (casse, `\\?\`, barre finale) ou
    /// atteint par une jonction ou un partage, comme pour deux panneaux (R672).
    pub(super) fn est_deja_la(&mut self, source: &'a Path) -> bool {
        let Some(depart) = source.parent() else {
            return false;
        };
        if let Some(&connu) = self.departs.get(depart) {
            return connu;
        }
        let deja_la = memes_composants(depart, self.dossier) || {
            let ici = *(self.identite).get_or_insert_with(|| identite_reelle(self.dossier));
            ici.is_some() && identite_reelle(depart) == ici
        };
        self.departs.insert(depart, deja_la);
        deja_la
    }
}

/// Vrai si `chemin`, dont le disque a rendu cette trace, est un dossier ; illisible, le shell le dit.
pub(super) fn est_dossier(trace: Trace, chemin: &Path) -> bool {
    match trace {
        Trace::Dossier => true,
        Trace::Illisible => est_dossier_du_shell(chemin),
        Trace::Fichier(..) | Trace::Lien => false,
    }
}

/// L'identité du dossier où mène `chemin`, liens suivis.
fn identite_reelle(chemin: &Path) -> Option<Identite> {
    identite_de(&fs::canonicalize(chemin_etendu(chemin)).unwrap_or_else(|_| chemin.to_path_buf()))
}
