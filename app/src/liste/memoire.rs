//! Une mémoire plafonnée pour ce que la liste reçoit (images, comptes), conception 6.5 : au-delà
//! de son plafond, en octets estimés, elle oublie d'abord ce qui a servi le moins récemment
//! (LRU), sauf ce que la vue montre encore.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

/// Ce que coûte une entrée en plus de sa valeur (clé, rangement).
pub const SURCOUT: usize = 48;

pub struct Memoire<V> {
    valeurs: BTreeMap<u64, Place<V>>,
    /// Les clés par dernier usage, du plus ancien au plus récent.
    usages: BTreeMap<u64, u64>,
    /// Le dernier usage donné : chaque rangement ou service prend le suivant.
    horloge: u64,
    poids: usize,
    plafond: usize,
}

struct Place<V> {
    valeur: V,
    poids: usize,
    usage: u64,
}

impl<V> Memoire<V> {
    /// Une mémoire vide qui tient en `plafond` octets.
    pub fn new(plafond: usize) -> Self {
        Self {
            valeurs: BTreeMap::new(),
            usages: BTreeMap::new(),
            horloge: 0,
            poids: 0,
            plafond,
        }
    }

    pub fn get(&self, cle: u64) -> Option<&V> {
        self.valeurs.get(&cle).map(|place| &place.valeur)
    }

    /// Ce qui est gardé sous les clés de `cles`, dans leur ordre.
    pub fn entre(&self, cles: RangeInclusive<u64>) -> impl Iterator<Item = (u64, &V)> {
        let gardees = self.valeurs.range(cles);
        gardees.map(|(&cle, place)| (cle, &place.valeur))
    }

    /// Vrai si une valeur de `poids` octets de plus passerait le plafond.
    pub fn debordera(&self, poids: usize) -> bool {
        self.poids + poids > self.plafond
    }

    /// Sans compter comme un service, à la différence de [`Memoire::toucher`].
    #[cfg(test)]
    pub fn contient(&self, cle: u64) -> bool {
        self.valeurs.contains_key(&cle)
    }

    /// La valeur de `cle` sert (sa ligne se voit) : elle partira la dernière. Faux si elle
    /// n'est pas gardée.
    pub fn toucher(&mut self, cle: u64) -> bool {
        let Some(place) = self.valeurs.get_mut(&cle) else {
            return false;
        };
        self.usages.remove(&place.usage);
        self.horloge += 1;
        place.usage = self.horloge;
        self.usages.insert(self.horloge, cle);
        true
    }

    /// Oublie tout, et rend la place prise par les tables.
    pub fn vider(&mut self) {
        self.valeurs = BTreeMap::new();
        self.usages = BTreeMap::new();
        self.poids = 0;
    }

    /// Le poids de ce qui est gardé, en octets.
    #[cfg(test)]
    pub fn poids(&self) -> usize {
        self.poids
    }

    /// Range `valeur` sous `cle`, servie à l'instant ; elle pèse `poids` octets. Au-delà du
    /// plafond, les moins récemment servies s'en vont, sauf celles que `garder` désigne.
    pub fn ranger(&mut self, cle: u64, valeur: V, poids: usize, garder: impl Fn(u64) -> bool) {
        self.horloge += 1;
        let usage = self.horloge;
        let place = Place {
            valeur,
            poids,
            usage,
        };
        if let Some(ancienne) = self.valeurs.insert(cle, place) {
            self.poids -= ancienne.poids;
            self.usages.remove(&ancienne.usage);
        }
        self.usages.insert(usage, cle);
        self.poids += poids;
        // Chaque clé est vue une fois au plus : celles que la vue garde passent pour servies.
        let mut a_voir = self.usages.len();
        while self.poids > self.plafond && a_voir > 0 {
            a_voir -= 1;
            let Some((_, vieille)) = self.usages.pop_first() else {
                break;
            };
            if garder(vieille) {
                self.horloge += 1;
                self.usages.insert(self.horloge, vieille);
                if let Some(place) = self.valeurs.get_mut(&vieille) {
                    place.usage = self.horloge;
                }
            } else if let Some(place) = self.valeurs.remove(&vieille) {
                self.poids -= place.poids;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aucune(_: u64) -> bool {
        false
    }

    #[test]
    fn oublie_les_plus_anciennes_au_dela_du_plafond() {
        let mut m = Memoire::new(100);
        for cle in 1..=3 {
            m.ranger(cle, cle, 30, aucune);
        }
        assert_eq!(m.poids(), 90);
        m.ranger(4, 4, 30, aucune);
        assert!(!m.contient(1));
        assert!((2..=4).all(|c| m.contient(c)));
        m.ranger(5, 5, 30, aucune);
        assert!(!m.contient(2));
        assert_eq!(m.get(5), Some(&5));
        assert_eq!(m.poids(), 90);
    }

    #[test]
    fn garde_ce_que_la_vue_montre() {
        let mut m = Memoire::new(100);
        for cle in 1..=3 {
            m.ranger(cle, cle, 30, aucune);
        }
        m.ranger(4, 4, 30, |c| c == 1);
        assert!(m.contient(1), "la vue la montre encore");
        assert!(!m.contient(2));
        // Gardée, elle compte comme vue récemment : la suivante à partir est la 3.
        m.ranger(5, 5, 30, aucune);
        assert!(!m.contient(3));
        assert!(m.contient(1) && m.contient(4) && m.contient(5));
    }

    #[test]
    fn ranger_une_cle_connue_remplace_sa_valeur_et_son_poids() {
        let mut m = Memoire::new(100);
        m.ranger(1, "a", 30, aucune);
        m.ranger(1, "b", 50, aucune);
        assert_eq!(m.get(1), Some(&"b"));
        assert_eq!(m.poids(), 50);
        // Elle ne compte qu'une fois dans l'ordre : une seule place à libérer.
        m.ranger(2, "c", 40, aucune);
        m.ranger(3, "d", 40, aucune);
        assert!(!m.contient(1));
        assert!(m.contient(2) && m.contient(3));
    }

    #[test]
    fn la_moins_recemment_servie_part_d_abord() {
        let mut m = Memoire::new(100);
        for cle in 1..=3 {
            m.ranger(cle, cle, 30, aucune);
        }
        // La 1, entrée la première, vient d'être servie : la 2 part à sa place.
        assert!(m.toucher(1));
        m.ranger(4, 4, 30, aucune);
        assert!(m.contient(1), "servie à l'instant");
        assert!(!m.contient(2));
        assert!(m.contient(3) && m.contient(4));
        assert!(!m.toucher(2), "une clé partie ne se sert plus");
        // Rangée de nouveau, une valeur compte comme servie.
        m.ranger(3, 33, 30, aucune);
        m.ranger(5, 5, 30, aucune);
        assert!(!m.contient(1));
        assert_eq!(m.get(3), Some(&33));
        assert_eq!(m.poids(), 90);
    }

    #[test]
    fn vider_oublie_tout_et_la_memoire_resert() {
        let mut m = Memoire::new(100);
        m.ranger(1, 1, 30, aucune);
        m.ranger(2, 2, 30, aucune);
        m.vider();
        assert!(!m.contient(1) && !m.contient(2));
        assert_eq!(m.poids(), 0);
        m.ranger(3, 3, 30, aucune);
        assert_eq!(m.get(3), Some(&3));
        assert_eq!(m.poids(), 30);
    }

    #[test]
    fn tout_garder_ne_boucle_pas() {
        let mut m = Memoire::new(10);
        m.ranger(1, 1, 30, |_| true);
        m.ranger(2, 2, 30, |_| true);
        assert!(m.contient(1) && m.contient(2));
        assert_eq!(m.poids(), 60);
    }
}
