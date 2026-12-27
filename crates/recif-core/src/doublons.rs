//! Les fichiers de même contenu : les grouper, et choisir lesquels partent (R1723 à R1725). Logique pure.
//!
//! Un disque entier en compte des centaines de milliers. Ce que fait l'interface (ajouter un groupe, cocher, tout
//! cocher sauf un, lire les totaux) ne parcourt donc jamais tous les fichiers : « tout sauf le plus récent » est une
//! règle, et seuls les fichiers cochés ou décochés à la main se retiennent un à un.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::ops::{AddAssign, SubAssign};
use std::path::PathBuf;
use std::sync::Arc;

use crate::entree::DateLocale;
use crate::etiquettes::Identite;

/// Lequel garder d'un groupe, quand on coche tous les autres.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Garder {
    Recent,
    Ancien,
}

/// Ce qui est coché dans un groupe qui arrive : rien (choix 4 du plan 9).
pub const COCHES_AU_DEPART: Option<Garder> = None;

/// Un fichier, sous tous les noms qu'on lui a trouvés.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exemplaire {
    /// Plusieurs : des liens physiques, un seul fichier (R1724). Ils se montrent, se cochent et partent ensemble.
    pub chemins: Vec<PathBuf>,
    pub identite: Identite,
    /// Combien de noms il a sur son disque, ceux qu'on n'a pas trouvés compris.
    pub liens: u32,
    /// La place qu'il prend sur son disque : moins que sa taille s'il est creux ou compressé.
    pub place: u64,
    /// Sa dernière modification et le dernier changement que son disque lui connaît, en `FILETIME` : de quoi le
    /// reconnaître juste avant de le jeter (R1725).
    pub modifie: u64,
    pub change: u64,
    /// La première, en heure locale.
    pub date: DateLocale,
}

impl Exemplaire {
    /// Le jeter le fait partir ; faux si un autre nom, ailleurs, le garde.
    pub fn se_libere(&self) -> bool {
        usize::try_from(self.liens).is_ok_and(|liens| liens == self.chemins.len())
    }

    /// La place que rend le jeter.
    fn rend(&self) -> u64 {
        if self.se_libere() { self.place } else { 0 }
    }
}

/// Des fichiers de même contenu : deux au moins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Groupe {
    taille: u64,
    exemplaires: Vec<Exemplaire>,
    recent: usize,
    ancien: usize,
    /// Combien de ses fichiers rendent leur place, et combien de noms ils ont.
    liberes: usize,
    noms_liberes: usize,
    /// La place que rendraient tous ses fichiers.
    total: u64,
    gain: u64,
}

impl Groupe {
    /// `None` s'il y a moins de deux fichiers. `taille` est celle de chacun.
    pub fn nouveau(taille: u64, exemplaires: Vec<Exemplaire>) -> Option<Self> {
        if exemplaires.len() < 2 {
            return None;
        }
        // À dates égales, le premier trouvé reste, dans les deux sens.
        let rangs = || 0..exemplaires.len();
        let recent = rangs().min_by_key(|&rang| Reverse(exemplaires[rang].modifie))?;
        let ancien = rangs().min_by_key(|&rang| exemplaires[rang].modifie)?;
        let rendus = || exemplaires.iter().map(Exemplaire::rend);
        let total = rendus().fold(0, u64::saturating_add);
        // Celui qui reste est celui qui rendrait le moins.
        let gain = total - rendus().min()?;
        let liberes = || exemplaires.iter().filter(|e| e.se_libere());
        Some(Self {
            liberes: liberes().count(),
            noms_liberes: liberes().map(|e| e.chemins.len()).sum(),
            taille,
            exemplaires,
            recent,
            ancien,
            total,
            gain,
        })
    }

    pub fn taille(&self) -> u64 {
        self.taille
    }

    /// Dans l'ordre où la recherche les a trouvés.
    pub fn exemplaires(&self) -> &[Exemplaire] {
        &self.exemplaires
    }

    /// Combien de noms ont tous ses fichiers.
    pub fn noms(&self) -> usize {
        self.exemplaires.iter().map(|e| e.chemins.len()).sum()
    }

    /// La place que rend le groupe quand il n'en reste qu'un, bien choisi.
    pub fn gain(&self) -> u64 {
        self.gain
    }

    fn reste(&self, garder: Garder) -> usize {
        match garder {
            Garder::Recent => self.recent,
            Garder::Ancien => self.ancien,
        }
    }

    /// `garder` coche ce fichier : ce n'est pas celui qu'il fait rester, et le jeter rend sa place.
    fn suit(&self, garder: Garder, rang: usize) -> bool {
        self.reste(garder) != rang && self.exemplaires[rang].se_libere()
    }

    /// Tout ce que `garder` coche.
    fn sauf(&self, garder: Garder) -> Somme {
        let reste = &self.exemplaires[self.reste(garder)];
        let (un, ses_noms) = match reste.se_libere() {
            true => (1, reste.chemins.len()),
            false => (0, 0),
        };
        Somme {
            fichiers: self.liberes - un,
            noms: self.noms_liberes - ses_noms,
            octets: self.total - reste.rend(),
        }
    }

    /// Ce que rend un seul de ses fichiers.
    pub fn un_seul(&self, rang: usize) -> Somme {
        Somme {
            fichiers: 1,
            noms: self.exemplaires[rang].chemins.len(),
            octets: self.exemplaires[rang].rend(),
        }
    }
}

/// Des fichiers, et la place qu'ils rendraient.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Somme {
    pub fichiers: usize,
    /// Tous leurs noms : plus que de fichiers s'il y a des liens physiques.
    pub noms: usize,
    pub octets: u64,
}

impl AddAssign for Somme {
    fn add_assign(&mut self, autre: Self) {
        self.fichiers += autre.fichiers;
        self.noms += autre.noms;
        self.octets = self.octets.saturating_add(autre.octets);
    }
}

impl SubAssign for Somme {
    fn sub_assign(&mut self, autre: Self) {
        self.fichiers -= autre.fichiers;
        self.noms -= autre.noms;
        self.octets = self.octets.saturating_sub(autre.octets);
    }
}

/// Ce que l'utilisateur a changé de sa main dans un groupe.
#[derive(Debug, Clone, Default)]
struct Retouche {
    /// Les fichiers mis au contraire de la règle.
    rangs: HashSet<usize>,
    /// Combien de fichiers du groupe sont cochés.
    coches: usize,
}

/// Les groupes trouvés, et ce qui y est coché. Un groupe garde son numéro, celui de son arrivée ; sa place dans
/// l'ordre change. Une copie ne recopie aucun fichier : la donner à un ouvrier ne retient pas l'interface.
#[derive(Debug, Clone, Default)]
pub struct Groupes {
    groupes: Vec<Option<Arc<Groupe>>>,
    /// Leurs numéros, du plus gros gain au plus petit ; à gain égal, dans l'ordre d'arrivée.
    ordre: Vec<usize>,
    /// Ce que le dernier [`Groupes::cocher_sauf`] a coché, dans les groupes d'avant `jusqu_a` ; ceux d'après n'étaient
    /// pas là.
    regle: Option<Garder>,
    jusqu_a: usize,
    retouches: HashMap<usize, Retouche>,
    coches: Somme,
    /// Le gain de tous les groupes.
    a_gagner: u64,
    /// Ce que cocherait chaque règle, dans tous les groupes.
    sauf_recents: Somme,
    sauf_anciens: Somme,
}

impl Groupes {
    /// Ajoute un groupe, et rend son numéro.
    pub fn ajouter(&mut self, groupe: Groupe) -> usize {
        let numero = self.groupes.len();
        let gain = groupe.gain;
        self.groupes.push(None);
        self.poser(numero, groupe);
        let place = self.place(gain, numero);
        self.ordre.insert(place, numero);
        numero
    }

    /// Met un groupe à ce numéro, où il n'y en a pas : la règle y coche ce qu'elle coche. L'ordre ne le sait pas encore.
    fn poser(&mut self, numero: usize, groupe: Groupe) {
        self.sauf_recents += groupe.sauf(Garder::Recent);
        self.sauf_anciens += groupe.sauf(Garder::Ancien);
        if let Some(garder) = self.regle_de(numero) {
            self.coches += groupe.sauf(garder);
        }
        self.a_gagner = self.a_gagner.saturating_add(groupe.gain);
        self.groupes[numero] = Some(Arc::new(groupe));
    }

    /// Où est, ou irait, dans l'ordre, le groupe `numero` de ce gain.
    fn place(&self, gain: u64, numero: usize) -> usize {
        let cle = |numero: usize| (Reverse(self.groupe(numero).map_or(0, Groupe::gain)), numero);
        (self.ordre).partition_point(|&autre| cle(autre) < (Reverse(gain), numero))
    }

    /// `None` s'il n'existe pas, ou plus.
    pub fn groupe(&self, numero: usize) -> Option<&Groupe> {
        self.groupes.get(numero)?.as_deref()
    }

    /// Combien de groupes sont arrivés, partis compris.
    pub fn arrives(&self) -> usize {
        self.groupes.len()
    }

    /// Les numéros des groupes, du plus gros gain au plus petit.
    pub fn ordre(&self) -> &[usize] {
        &self.ordre
    }

    fn regle_de(&self, groupe: usize) -> Option<Garder> {
        if groupe < self.jusqu_a {
            self.regle
        } else {
            COCHES_AU_DEPART
        }
    }

    pub fn est_coche(&self, groupe: usize, rang: usize) -> bool {
        let Some(lui) = self.groupe(groupe).filter(|g| rang < g.exemplaires.len()) else {
            return false;
        };
        let retouche = self.retouches.get(&groupe);
        let retouche = retouche.is_some_and(|retouche| retouche.rangs.contains(&rang));
        retouche != (self.regle_de(groupe)).is_some_and(|garder| lui.suit(garder, rang))
    }

    /// Combien de fichiers la règle coche dans un groupe.
    fn d_office(&self, groupe: usize) -> usize {
        let lui = self.groupe(groupe).zip(self.regle_de(groupe));
        lui.map_or(0, |(lui, garder)| lui.sauf(garder).fichiers)
    }

    /// Combien de fichiers du groupe restent, tels qu'ils sont cochés.
    fn restent(&self, groupe: usize) -> usize {
        let retouche = self.retouches.get(&groupe);
        let coches = retouche.map_or_else(|| self.d_office(groupe), |retouche| retouche.coches);
        (self.groupe(groupe)).map_or(0, |lui| lui.exemplaires.len() - coches)
    }

    /// Ce fichier est le seul de son groupe à rester : il ne se coche pas.
    pub fn est_le_dernier(&self, groupe: usize, rang: usize) -> bool {
        let existe = (self.groupe(groupe)).is_some_and(|lui| rang < lui.exemplaires.len());
        existe && !self.est_coche(groupe, rang) && self.restent(groupe) == 1
    }

    /// Coche un fichier ; faux si c'est le dernier de son groupe à rester, ou s'il n'existe pas. Déjà coché : vrai.
    pub fn cocher(&mut self, groupe: usize, rang: usize) -> bool {
        if self.est_coche(groupe, rang) {
            return true;
        }
        let existe = (self.groupe(groupe)).is_some_and(|g| rang < g.exemplaires.len());
        if !existe || self.restent(groupe) < 2 {
            return false;
        }
        self.retoucher(groupe, rang);
        true
    }

    pub fn decocher(&mut self, groupe: usize, rang: usize) {
        if self.est_coche(groupe, rang) {
            self.retoucher(groupe, rang);
        }
    }

    /// Met un fichier qui existe à l'état contraire du sien.
    fn retoucher(&mut self, groupe: usize, rang: usize) {
        let coche = self.est_coche(groupe, rang);
        let Some(un) = self.groupe(groupe).map(|g| g.un_seul(rang)) else {
            return;
        };
        if coche {
            self.coches -= un;
        } else {
            self.coches += un;
        }
        let d_office = self.d_office(groupe);
        let retouche = self.retouches.entry(groupe).or_insert_with(|| Retouche {
            coches: d_office,
            ..Retouche::default()
        });
        retouche.coches = match coche {
            true => retouche.coches - 1,
            false => retouche.coches + 1,
        };
        if !retouche.rangs.remove(&rang) {
            retouche.rangs.insert(rang);
        }
    }

    pub fn tout_decocher(&mut self) {
        self.regle = None;
        self.jusqu_a = self.groupes.len();
        self.retouches.clear();
        self.coches = Somme::default();
    }

    /// Dans chaque groupe trouvé jusqu'ici, coche tout sauf un, quoi qu'il y ait eu de coché. Un fichier dont un autre
    /// nom reste ailleurs ne se coche pas : le jeter ne rendrait rien.
    pub fn cocher_sauf(&mut self, garder: Garder) {
        self.regle = Some(garder);
        self.jusqu_a = self.groupes.len();
        self.retouches.clear();
        self.coches = match garder {
            Garder::Recent => self.sauf_recents,
            Garder::Ancien => self.sauf_anciens,
        };
    }

    /// Oublie un groupe, et ce qui y était coché : ses fichiers ne sont plus sûrs d'être pareils, ou sont partis.
    pub fn retirer(&mut self, groupe: usize) {
        self.retirer_tous(&[groupe]);
    }

    /// Oublie ces groupes : l'ordre ne se parcourt qu'une fois.
    pub fn retirer_tous(&mut self, groupes: &[usize]) {
        for &groupe in groupes {
            self.oublier(groupe);
        }
        let restent = &self.groupes;
        self.ordre.retain(|&numero| restent[numero].is_some());
    }

    /// Ces fichiers ne sont plus là : de chaque groupe, les rangs de ceux qui sont partis. Un groupe à qui il en reste
    /// deux garde son numéro, et eux ce qu'ils avaient de coché ; un autre s'oublie.
    pub fn oter(&mut self, partis: &[(usize, Vec<usize>)]) {
        for (groupe, rangs) in partis.iter().filter(|(_, rangs)| !rangs.is_empty()) {
            self.reduire(*groupe, rangs);
        }
        let gain = |numero: usize| self.groupes[numero].as_deref().map(Groupe::gain);
        self.ordre.retain(|&numero| gain(numero).is_some());
        // Déjà presque rangé : le tri ne le parcourt guère qu'une fois.
        self.ordre
            .sort_by_key(|&numero| (Reverse(gain(numero)), numero));
    }

    fn reduire(&mut self, groupe: usize, partis: &[usize]) {
        let Some(lui) = self.groupe(groupe) else {
            return;
        };
        let mut restent = vec![true; lui.exemplaires.len()];
        for &rang in partis {
            if let Some(reste) = restent.get_mut(rang) {
                *reste = false;
            }
        }
        let rangs = (0..restent.len()).filter(|&rang| restent[rang]);
        let mut coches: Vec<bool> = rangs.map(|rang| self.est_coche(groupe, rang)).collect();
        // Il en reste toujours un, même si celui qui restait est parti d'ailleurs.
        if coches.iter().all(|&coche| coche)
            && let Some(premier) = coches.first_mut()
        {
            *premier = false;
        }
        let Some(lui) = self.oublier(groupe) else {
            return;
        };
        let Groupe {
            taille,
            exemplaires,
            ..
        } = Arc::unwrap_or_clone(lui);
        let exemplaires = exemplaires.into_iter().zip(restent);
        let exemplaires = exemplaires.filter_map(|(exemplaire, reste)| reste.then_some(exemplaire));
        let Some(reduit) = Groupe::nouveau(taille, exemplaires.collect()) else {
            return;
        };
        self.poser(groupe, reduit);
        for (rang, coche) in coches.into_iter().enumerate() {
            if self.est_coche(groupe, rang) != coche {
                self.retoucher(groupe, rang);
            }
        }
    }

    /// Oublie un groupe et ce qui y était coché, et le rend ; l'ordre le garde encore.
    fn oublier(&mut self, groupe: usize) -> Option<Arc<Groupe>> {
        let lui = self.groupes.get(groupe).cloned().flatten()?;
        let retouche = self.retouches.get(&groupe).cloned().unwrap_or_default();
        for rang in retouche.rangs {
            self.retoucher(groupe, rang);
        }
        self.retouches.remove(&groupe);
        if let Some(garder) = self.regle_de(groupe) {
            self.coches -= lui.sauf(garder);
        }
        self.sauf_recents -= lui.sauf(Garder::Recent);
        self.sauf_anciens -= lui.sauf(Garder::Ancien);
        self.a_gagner = self.a_gagner.saturating_sub(lui.gain);
        self.groupes[groupe].take()
    }

    /// La place que rendraient tous les groupes, réduits chacun à un fichier.
    pub fn a_gagner(&self) -> u64 {
        self.a_gagner
    }

    /// Les fichiers cochés. Un fichier à plusieurs noms compte pour un.
    pub fn coches(&self) -> Somme {
        self.coches
    }

    /// La place que rendent les fichiers cochés : rien pour celui qui garde un autre nom ailleurs.
    pub fn place_a_gagner(&self) -> u64 {
        self.coches.octets
    }

    /// Chaque groupe où un fichier est coché, avec les rangs de ceux-là ; il en reste toujours un autre. Regarde tous
    /// les fichiers : sur un ouvrier, avec une copie.
    pub fn a_jeter(&self) -> impl Iterator<Item = (usize, &Groupe, Vec<usize>)> {
        let groupes = self.groupes.iter().enumerate();
        groupes.filter_map(|(numero, groupe)| {
            let groupe = groupe.as_deref()?;
            let rangs = 0..groupe.exemplaires.len();
            let coches: Vec<_> = rangs.filter(|&rang| self.est_coche(numero, rang)).collect();
            (!coches.is_empty()).then_some((numero, groupe, coches))
        })
    }
}

#[cfg(test)]
mod tests;
