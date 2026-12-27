//! Historique de navigation (précédent / suivant), borné à 100 pas.

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;

use crate::chemin::meme_chemin;
use crate::distant::Ailleurs;
use crate::noms_suivis::Deplacements;
use crate::pages::IdPage;
use crate::requete::{Portee, Recherche};

const MAX_PAS: usize = 100;

/// Un pas de l'historique d'un onglet : un dossier, une page ou un lieu distant, et ce qu'on y voyait en le quittant.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Lieu {
    /// La page qui s'y montre ; `chemin` est alors vide (R1203).
    pub page: Option<IdPage>,
    /// Le lieu distant qui s'y montre ; `page` est alors `None`, et `chemin` vide (R2200).
    pub ailleurs: Option<Ailleurs>,
    pub chemin: PathBuf,
    /// La recherche dont les résultats se montraient ; `None` pour le dossier lui-même.
    pub recherche: Option<Recherche>,
    /// Les éléments qui y étaient choisis.
    pub choix: Vec<OsString>,
}

/// D'un lieu distant, ni le choix ni la recherche : ils en nomment les éléments.
impl fmt::Debug for Lieu {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if let Some(ailleurs) = &self.ailleurs {
            return write!(f, "Lieu({ailleurs:?})");
        }
        f.debug_struct("Lieu")
            .field("page", &self.page)
            .field("chemin", &self.chemin)
            .field("recherche", &self.recherche)
            .field("choix", &self.choix)
            .finish()
    }
}

impl Lieu {
    /// Le dossier lui-même, sans recherche ni choix.
    pub fn sur(chemin: PathBuf) -> Self {
        Self {
            chemin,
            ..Self::default()
        }
    }

    /// La page elle-même, sans recherche ni choix.
    pub fn page(id: IdPage) -> Self {
        Self {
            page: Some(id),
            ..Self::default()
        }
    }

    /// Le lieu distant lui-même, sans choix.
    pub fn ailleurs(lieu: impl Into<Ailleurs>) -> Self {
        Self {
            ailleurs: Some(lieu.into()),
            ..Self::default()
        }
    }

    /// Vrai pour la même page, ou le même dossier même autrement écrit, quoi qu'on y cherche ou choisisse.
    pub fn meme_endroit(&self, autre: &Self) -> bool {
        self.page == autre.page
            && self.ailleurs == autre.ailleurs
            && meme_chemin(&self.chemin, &autre.chemin)
    }

    /// Ce lieu après des déplacements : son dossier suit, et ses éléments choisis aussi, sauf ceux que
    /// « Ici » ne montrerait plus. `None` si rien n'en change : toujours pour un lieu distant, dont les noms choisis ne sont
    /// pas des chemins.
    pub fn deplace(&self, suivis: &Deplacements) -> Option<Self> {
        if self.ailleurs.is_some() {
            return None;
        }
        let dossier = self.page.is_none().then_some(self.chemin.as_path());
        let chemin = dossier.and_then(|dossier| suivis.suivre_d_un_bloc(dossier));
        let partout = (self.recherche.as_ref()).is_some_and(|r| r.portee == Portee::Partout);
        let mut choix = self.choix.clone();
        // En « Partout » et sur une page, les noms sont des chemins entiers.
        let dossier = dossier.filter(|_| !partout);
        let suivis = suivis.dans(dossier).suivre_tous(&mut choix);
        (suivis || chemin.is_some()).then(|| Self {
            page: self.page.clone(),
            ailleurs: None,
            chemin: chemin.unwrap_or_else(|| self.chemin.clone()),
            recherche: self.recherche.clone(),
            choix,
        })
    }
}

/// Pile de navigation : on peut reculer, avancer, et un nouveau pas efface l'avenir.
#[derive(Debug, Clone)]
pub struct Historique<T> {
    pas: Vec<T>,
    position: usize,
}

impl<T> Default for Historique<T> {
    fn default() -> Self {
        Self {
            pas: Vec::new(),
            position: 0,
        }
    }
}

impl<T: Clone> Historique<T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// L'historique décrit par [`Self::pas`] : les pas, et la position, ramenée dans leurs bornes.
    /// Au-delà de 100 pas, les plus anciens sont oubliés, sauf ceux d'après la position.
    pub fn depuis(mut pas: Vec<T>, position: usize) -> Self {
        let position = position.min(pas.len().saturating_sub(1));
        let oublies = pas.len().saturating_sub(MAX_PAS).min(position);
        pas.drain(..oublies);
        pas.truncate(MAX_PAS);
        Self {
            pas,
            position: position - oublies,
        }
    }

    /// Tous les pas, et le rang du pas actuel ; `None` sans aucun pas.
    pub fn pas(&self) -> (&[T], Option<usize>) {
        (&self.pas, self.actuel().map(|_| self.position))
    }

    /// Enregistre un nouveau pas ; ce qui était « suivant » est oublié.
    pub fn aller(&mut self, e: T) {
        if !self.pas.is_empty() {
            self.pas.truncate(self.position + 1);
        }
        self.pas.push(e);
        if self.pas.len() > MAX_PAS {
            self.pas.remove(0);
        }
        self.position = self.pas.len() - 1;
    }

    pub fn precedent(&mut self) -> Option<T> {
        if !self.peut_reculer() {
            return None;
        }
        self.position -= 1;
        self.actuel().cloned()
    }

    pub fn suivant(&mut self) -> Option<T> {
        if !self.peut_avancer() {
            return None;
        }
        self.position += 1;
        self.actuel().cloned()
    }

    pub fn peut_reculer(&self) -> bool {
        self.position > 0
    }

    pub fn peut_avancer(&self) -> bool {
        self.position + 1 < self.pas.len()
    }

    pub fn actuel(&self) -> Option<&T> {
        self.pas.get(self.position)
    }

    /// Remplace le pas actuel sans toucher à ceux d'avant ni d'après (le même dossier, mieux
    /// écrit) ; sans aucun pas, en pose un.
    pub fn remplacer_actuel(&mut self, e: T) {
        match self.pas.get_mut(self.position) {
            Some(actuel) => *actuel = e,
            None => self.aller(e),
        }
    }

    /// Remplace chaque pas pour lequel `f` rend un autre pas (un dossier renommé ou déplacé),
    /// sans toucher à la position ; vrai si l'un d'eux a changé.
    pub fn remplacer_les_pas(&mut self, mut f: impl FnMut(&T) -> Option<T>) -> bool {
        let mut change = false;
        for pas in &mut self.pas {
            if let Some(autre) = f(pas) {
                *pas = autre;
                change = true;
            }
        }
        change
    }

    /// Oublie chaque pas que `parti` désigne ; le pas actuel, s'il en est, devient `a_la_place`. Deux pas
    /// que cela rapproche et que `memes` confond n'en font qu'un, l'actuel d'abord : reculer mène toujours
    /// ailleurs. Vrai si un pas est parti.
    pub fn oublier_les_pas(
        &mut self,
        parti: impl Fn(&T) -> bool,
        a_la_place: &T,
        memes: impl Fn(&T, &T) -> bool,
    ) -> bool {
        if !self.pas.iter().any(&parti) {
            return false;
        }
        let montre = self.position;
        let mut rapproches = false;
        for (rang, mut pas) in std::mem::take(&mut self.pas).into_iter().enumerate() {
            let (actuel, part) = (rang == montre, parti(&pas));
            if part && !actuel {
                rapproches = true;
                continue;
            }
            if part {
                pas = a_la_place.clone();
            }
            match self.pas.last_mut() {
                Some(avant) if (rapproches || part) && memes(avant, &pas) => {
                    if actuel {
                        *avant = pas;
                    }
                }
                _ => self.pas.push(pas),
            }
            if actuel {
                self.position = self.pas.len() - 1;
            }
            rapproches = part;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chemin::REPLIS;
    use crate::distant::{Alias, CheminDistant, Hote, LieuDistant};
    use crate::noms_suivis::EXAMINES;

    #[test]
    fn un_lieu_suit_ce_qui_se_deplace() {
        let lieu = |chemin: &str, portee: Portee, choix: &[&str]| Lieu {
            recherche: Some(Recherche {
                portee,
                ..Recherche::default()
            }),
            choix: choix.iter().map(|&nom| nom.into()).collect(),
            ..Lieu::sur(chemin.into())
        };
        let suit = |lieu: &Lieu, ancien: &str, nouveau: &str| {
            lieu.deplace(&Deplacements::de(&[(ancien.into(), nouveau.into())]))
        };
        let ici = lieu(r"D:\a", Portee::Ici, &[r"S\f.txt", "g.txt"]);
        // Le dossier lui-même, ou un de ceux qui le contiennent : les noms en partent.
        assert_eq!(
            suit(&ici, r"d:\A", r"D:\z"),
            Some(lieu(r"D:\z", Portee::Ici, &[r"S\f.txt", "g.txt"]))
        );
        assert_eq!(
            suit(&ici, r"D:\a\s", r"D:\a\t\u"),
            Some(lieu(r"D:\a", Portee::Ici, &[r"t\u\f.txt", "g.txt"]))
        );
        assert_eq!(
            suit(&ici, r"D:\a\s", r"E:\s"),
            Some(lieu(r"D:\a", Portee::Ici, &["g.txt"])),
            "sorti du dossier"
        );
        assert_eq!(suit(&ici, r"D:\ab", r"D:\z"), None);
        let partout = lieu(r"D:\a", Portee::Partout, &[r"D:\a\f.txt", r"C:\g.txt"]);
        assert_eq!(
            suit(&partout, r"D:\a", r"E:\a"),
            Some(lieu(
                r"E:\a",
                Portee::Partout,
                &[r"E:\a\f.txt", r"C:\g.txt"]
            ))
        );
        assert_eq!(
            suit(&partout, r"C:\g.txt", r"C:\h.txt"),
            Some(lieu(
                r"D:\a",
                Portee::Partout,
                &[r"D:\a\f.txt", r"C:\h.txt"]
            ))
        );
    }

    /// Une page n'est dans aucun dossier : ses éléments choisis suivent où qu'ils aillent, et elle reste.
    #[test]
    fn le_lieu_d_une_page_ne_suit_que_son_choix() {
        let page = |choix: &str| Lieu {
            choix: vec![choix.into()],
            ..Lieu::page(IdPage::jeux())
        };
        let suivis = Deplacements::de(vec![(r"D:\a".into(), r"E:\b".into())]);
        assert_eq!(page(r"D:\a\f").deplace(&suivis), Some(page(r"E:\b\f")));
        assert_eq!(page(r"D:\c").deplace(&suivis), None);
        assert!(page(r"D:\a").meme_endroit(&Lieu::page(IdPage::jeux())));
        assert!(!page(r"D:\a").meme_endroit(&Lieu::page(IdPage::projets())));
        assert!(!page(r"D:\a").meme_endroit(&Lieu::default()));
    }

    /// Rien de ce qui se déplace sur ce PC ne touche un lieu distant, dont les noms ne sont pas des chemins ; et deux
    /// lieux distants ne se confondent ni entre eux, ni avec l'absence de dossier.
    #[test]
    fn un_lieu_distant_ne_suit_aucun_chemin_du_pc() {
        let distant = |alias: &str, chemin: &str| LieuDistant {
            hote: Hote::Serveur(Alias::new(alias).unwrap()),
            chemin: CheminDistant::new(chemin).unwrap(),
        };
        let lieu = Lieu {
            choix: vec!["a.txt".into()],
            ..Lieu::ailleurs(distant("alpha", "/srv"))
        };
        for ancien in ["a.txt", "", r"\srv", r"C:\"] {
            let suivis = Deplacements::de(vec![(ancien.into(), r"E:\b".into())]);
            assert_eq!(lieu.deplace(&suivis), None, "{ancien:?}");
        }
        assert!(lieu.meme_endroit(&Lieu::ailleurs(distant("alpha", "/srv"))));
        for autre in [
            Lieu::ailleurs(distant("alpha", "/SRV")),
            Lieu::ailleurs(distant("beta", "/srv")),
            Lieu::ailleurs(Ailleurs::Depart(distant("alpha", "/srv").hote)),
            Lieu::ailleurs(Ailleurs::Docker(Alias::new("alpha").unwrap())),
            Lieu::ailleurs(Ailleurs::QuelTelephone),
            Lieu::default(),
            Lieu::page(IdPage::jeux()),
        ] {
            assert!(!lieu.meme_endroit(&autre) && !autre.meme_endroit(&lieu));
        }
    }

    #[test]
    fn les_pas_oublies_se_sautent() {
        let refait = |pas: &[&'static str], position: usize| {
            let mut h = Historique::depuis(pas.to_vec(), position);
            let change = h.oublier_les_pas(|p| p.starts_with('p'), &"M", |a, b| a == b);
            let (pas, position) = h.pas();
            (change, pas.concat(), position.unwrap())
        };
        assert_eq!(refait(&["A", "B"], 1), (false, "AB".into(), 1));
        assert_eq!(
            refait(&["A", "p", "B", "p", "C"], 2),
            (true, "ABC".into(), 1)
        );
        assert_eq!(refait(&["A", "p", "B"], 1), (true, "AMB".into(), 1));
        // Les voisins d'un pas oublié se confondent, pas les autres.
        assert_eq!(
            refait(&["A", "A", "p", "A", "B"], 4),
            (true, "AAB".into(), 2)
        );
        assert_eq!(refait(&["A", "p", "A"], 0), (true, "A".into(), 0));
        assert_eq!(refait(&["A", "p", "A"], 2), (true, "A".into(), 0));
        // Celui qui prend la place de l'actuel aussi.
        assert_eq!(refait(&["M", "p", "M", "B"], 1), (true, "MB".into(), 0));
        assert_eq!(refait(&["p", "p", "p"], 1), (true, "M".into(), 0));
    }

    /// Mille éléments choisis, mille déplacements : chaque nom s'examine une fois, et aucun dans un lieu
    /// que rien n'a touché.
    #[test]
    fn un_lieu_suit_un_lot_d_un_seul_passage() {
        let noms: Vec<OsString> = (0..1000).map(|i| format!("{i}.txt").into()).collect();
        let vers = |dossier: &str, nom: &OsString| PathBuf::from(dossier).join(nom);
        let paires: Vec<_> = (noms.iter())
            .map(|nom| (vers(r"D:\a", nom), vers(r"D:\b", nom)))
            .collect();
        let replis = REPLIS.get();
        let suivis = Deplacements::de(&paires);
        let lieu = |chemin: &str| Lieu {
            choix: noms.clone(),
            ..Lieu::sur(chemin.into())
        };
        EXAMINES.set(0);
        assert_eq!(
            lieu(r"D:\a").deplace(&suivis),
            Some(Lieu::sur(r"D:\a".into()))
        );
        assert_eq!(EXAMINES.get(), 1000);
        // Une clé par déplacement ; par nom, une avant et une après, et une comparaison où ils se séparent.
        let replis = REPLIS.get() - replis;
        assert!(replis <= 4 * 1000 + 10, "{replis} chemins repliés");
        for ailleurs in [r"D:\c", r"D:\b", r"E:\"] {
            assert_eq!(lieu(ailleurs).deplace(&suivis), None);
        }
        assert_eq!(EXAMINES.get(), 1000, "rien à examiner ailleurs");
    }

    fn abc() -> Historique<&'static str> {
        let mut h = Historique::new();
        h.aller("A");
        h.aller("B");
        h.aller("C");
        h
    }

    #[test]
    fn remplacer_le_pas_actuel_garde_avant_et_apres() {
        let mut h = abc();
        h.precedent();
        h.remplacer_actuel("b");
        assert_eq!(h.actuel(), Some(&"b"));
        assert_eq!(h.suivant(), Some("C"));
        assert_eq!(h.precedent(), Some("b"));
        assert_eq!(h.precedent(), Some("A"));
        let mut vide: Historique<&str> = Historique::new();
        vide.remplacer_actuel("X");
        assert_eq!(vide.actuel(), Some(&"X"), "sans pas, le premier est posé");
    }

    #[test]
    fn remplacer_les_pas_garde_la_position() {
        let mut h = abc();
        h.precedent();
        let renomme = |pas: &&'static str| (*pas != "B").then_some("x");
        assert!(h.remplacer_les_pas(renomme));
        assert_eq!(h.actuel(), Some(&"B"));
        assert_eq!(h.precedent(), Some("x"));
        assert_eq!(h.suivant(), Some("B"));
        assert_eq!(h.suivant(), Some("x"));
        assert!(!h.remplacer_les_pas(|_| None), "rien à remplacer");
    }

    #[test]
    fn vide_ne_va_nulle_part() {
        let mut h: Historique<&str> = Historique::new();
        assert_eq!(h.actuel(), None);
        assert!(!h.peut_reculer() && !h.peut_avancer());
        assert_eq!(h.precedent(), None);
        assert_eq!(h.suivant(), None);
    }

    #[test]
    fn recule_puis_avance() {
        let mut h = abc();
        assert_eq!(h.actuel(), Some(&"C"));
        assert_eq!(h.precedent(), Some("B"));
        assert_eq!(h.precedent(), Some("A"));
        assert_eq!(h.precedent(), None);
        assert!(!h.peut_reculer());
        assert!(h.peut_avancer());
        assert_eq!(h.suivant(), Some("B"));
        assert_eq!(h.suivant(), Some("C"));
        assert_eq!(h.suivant(), None);
        assert!(!h.peut_avancer());
    }

    #[test]
    fn un_nouveau_pas_efface_le_suivant() {
        let mut h = abc();
        h.precedent();
        h.precedent();
        h.aller("D");
        assert!(!h.peut_avancer());
        assert_eq!(h.actuel(), Some(&"D"));
        assert_eq!(h.precedent(), Some("A"));
    }

    #[test]
    fn garde_au_plus_cent_pas() {
        let mut h = Historique::new();
        for i in 0..101 {
            h.aller(i);
        }
        let mut recules = 0;
        while h.precedent().is_some() {
            recules += 1;
        }
        assert_eq!(recules, 99);
        assert_eq!(h.actuel(), Some(&1), "le pas 0 a été oublié");
    }

    #[test]
    fn historique_refait_a_l_identique() {
        let mut h = abc();
        h.precedent();
        let (pas, position) = h.pas();
        assert_eq!((pas, position), (&["A", "B", "C"][..], Some(1)));
        let mut refait = Historique::depuis(pas.to_vec(), 1);
        assert_eq!(refait.actuel(), Some(&"B"));
        assert_eq!(refait.suivant(), Some("C"));
        assert_eq!(refait.precedent(), Some("B"));
        assert_eq!(refait.precedent(), Some("A"));
        // Une position hors des bornes y est ramenée ; sans pas, aucune.
        assert_eq!(Historique::depuis(vec!["A", "B"], 9).actuel(), Some(&"B"));
        let vide: Historique<&str> = Historique::depuis(Vec::new(), 3);
        assert_eq!(vide.pas(), (&[][..], None));
        assert!(!vide.peut_reculer() && !vide.peut_avancer());
        // Trop de pas : les plus proches du bout restent, et la position suit le sien.
        let long = Historique::depuis((0..150).collect(), 120);
        assert_eq!(long.pas().0.len(), 100);
        assert_eq!(long.actuel(), Some(&120));
        // Le pas montré n'est jamais de ceux qu'on oublie.
        assert_eq!(
            Historique::depuis((0..150).collect(), 10).actuel(),
            Some(&10)
        );
    }
}
