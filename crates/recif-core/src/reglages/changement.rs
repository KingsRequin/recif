//! Un changement des réglages, et ce qu'il fait d'eux.

use std::env;
use std::mem;
use std::path::{Path, PathBuf};

use crate::chemin::{memes_composants, normaliser_saisie, rebaser, segments};
use crate::groupes::{Groupement, Jour};
use crate::noms_suivis::Deplacements;
use crate::pages::Couleur;
use crate::tri::{Colonne, Tri};
use crate::vues::{Affichage, GenreVue, Vue, borner_la_mini};

use super::{ChoixDuTheme, Favori, Reglages};

/// Un geste. Rejoué sur le fichier relu, il n'y change que ce qu'il vise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Changement {
    Theme(ChoixDuTheme),
    /// Le dossier au démarrage ; vide, celui d'origine.
    Depart(String),
    /// Un seul champ de la vue par défaut : les autres ont pu changer à la main (R2843).
    Vue(ChampDeVue),
    Caches(bool),
    /// Un dossier suivi emmène aussi celui du démarrage (R2950).
    Favoris(GesteDeFavori),
    /// Le rôle d'un disque ; `None`, celui d'origine ; vide, aucun.
    Role(char, Option<String>),
    /// `None` : celle de son rôle.
    CouleurDuDisque(char, Option<Couleur>),
    /// Vrai : la barre ne montre plus ce serveur.
    Hote(String, bool),
    /// Les touches d'une commande, telles qu'elles s'écrivent ; `None`, celles d'origine ; vide, aucune.
    Raccourci(String, Option<String>),
}

/// Un champ de la vue par défaut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChampDeVue {
    Genre(GenreVue),
    /// La taille des miniatures.
    Mini(u16),
    Colonne(Colonne),
    Croissant(bool),
    Groupe(Groupement),
    DossiersDAbord(bool),
}

impl ChampDeVue {
    fn dans(self, mut vue: Affichage) -> Affichage {
        match self {
            Self::Genre(genre) => vue.vue.genre = genre,
            Self::Mini(mini) => vue.vue.mini = mini,
            Self::Colonne(colonne) => vue.tri.colonne = colonne,
            Self::Croissant(oui) => vue.tri.croissant = oui,
            Self::Groupe(groupe) => vue.tri.groupe = groupe,
            Self::DossiersDAbord(oui) => vue.tri.dossiers_d_abord = oui,
        }
        vue
    }
}

/// Le favori d'un geste : son chemin, jamais son rang, que la main a pu changer entre-temps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FavoriVise {
    /// Tel que les réglages l'écrivent.
    pub chemin: String,
    /// Son rang parmi ceux qui mènent au même dossier, si la liste en a plusieurs : seule la main en écrit (R2918).
    pub parmi: Option<usize>,
}

impl From<String> for FavoriVise {
    fn from(chemin: String) -> Self {
        Self {
            chemin,
            parmi: None,
        }
    }
}

impl From<&str> for FavoriVise {
    fn from(chemin: &str) -> Self {
        chemin.to_owned().into()
    }
}

impl FavoriVise {
    /// Celui de ce rang.
    pub fn de(favoris: &[Favori], rang: usize) -> Option<Self> {
        let chemin = &favoris.get(rang)?.chemin;
        let double = combien(favoris, chemin) > 1;
        Some(Self {
            chemin: chemin.clone(),
            parmi: double.then(|| combien(&favoris[..rang], chemin)),
        })
    }

    /// Son rang dans la liste ; `None` s'il n'y est plus.
    pub fn rang(&self, favoris: &[Favori]) -> Option<usize> {
        let est_un_sien = |rang: &usize| meme_favori(&favoris[*rang].chemin, &self.chemin);
        let mut siens = (0..favoris.len()).filter(est_un_sien);
        siens.nth(self.parmi.unwrap_or_default())
    }

    /// Son dossier a suivi `geste`, qui a donné ces favoris.
    pub fn suivre(&mut self, geste: &GesteDeFavori, favoris: &[Favori]) {
        if let Some(chemin) = geste.ou_mene().and_then(|ou| suivi(&self.chemin, ou)) {
            self.chemin = chemin;
        }
        // Réuni à l'autre.
        if self.rang(favoris).is_none() {
            self.parmi = None;
        }
    }
}

/// Un favori retiré, et de quoi le remettre où il était.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FavoriRetire {
    pub favori: Favori,
    rang: usize,
    /// Combien d'autres menaient au même dossier. S'il y en a davantage, il est déjà revenu.
    jumeaux: usize,
}

impl FavoriRetire {
    /// Celui que `vise` désigne, encore dans la liste.
    pub fn de(favoris: &[Favori], vise: &FavoriVise) -> Option<Self> {
        let rang = vise.rang(favoris)?;
        Some(Self {
            favori: favoris[rang].clone(),
            rang,
            jumeaux: combien(favoris, &vise.chemin) - 1,
        })
    }

    /// Où il se remet ; `None` s'il y est déjà.
    pub fn place(&self, favoris: &[Favori]) -> Option<usize> {
        let revenu = combien(favoris, &self.favori.chemin) > self.jumeaux;
        (!revenu).then(|| self.rang.min(favoris.len()))
    }

    /// Son dossier a suivi `geste`.
    pub fn suivre(&mut self, geste: &GesteDeFavori) {
        let ou_mene = geste.ou_mene();
        if let Some(chemin) = ou_mene.and_then(|ou| suivi(&self.favori.chemin, ou)) {
            self.favori.chemin = chemin;
        }
    }

    /// `autre` vient d'être retiré lui aussi, ou remis s'il est `revenu` : s'il menait au même dossier, il ne compte plus
    /// parmi ses doubles, ou compte de nouveau.
    pub fn compter(&mut self, autre: &Favori, revenu: bool) {
        if meme_favori(&self.favori.chemin, &autre.chemin) {
            self.jumeaux = match revenu {
                true => self.jumeaux + 1,
                false => self.jumeaux.saturating_sub(1),
            };
        }
    }
}

/// Un geste sur les favoris.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GesteDeFavori {
    /// À la fin ; rien s'il y est déjà.
    Ajouter(Favori),
    Retirer(FavoriVise),
    /// À son rang, avec son nom ; rien s'il est déjà revenu.
    Remettre(FavoriRetire),
    /// Son nouveau nom ; rien s'il est vide.
    Nommer(FavoriVise, String),
    /// De tant de places vers le bas, ou vers le haut si c'est négatif.
    Avancer(FavoriVise, isize),
    /// Une opération a déplacé chaque `(ancien, nouveau)`, tous ensemble : deux dossiers peuvent échanger leurs noms.
    Suivre(Vec<(PathBuf, PathBuf)>),
    /// La surveillance les a vus l'un après l'autre.
    SuivreDeVue(Vec<(PathBuf, PathBuf)>),
}

impl Changement {
    /// Fait ce changement ; vrai si les réglages ne sont plus les mêmes.
    pub fn appliquer(&self, a: &mut Reglages) -> bool {
        match self {
            Self::Theme(theme) => poser(&mut a.theme, *theme),
            Self::Depart(dossier) => {
                let dossier = match dossier.trim() {
                    "" => Reglages::default().dossier_demarrage,
                    dossier => dossier.to_owned(),
                };
                poser(&mut a.dossier_demarrage, dossier)
            }
            Self::Vue(champ) => {
                let vue = champ.dans(a.vue_par_defaut);
                poser(&mut a.vue_par_defaut, par_defaut_possible(vue))
            }
            Self::Caches(voir) => poser(&mut a.voir_caches, *voir),
            Self::Favoris(geste) => {
                let depart = (geste.ou_mene()).and_then(|ou| suivi(&a.dossier_demarrage, ou));
                let depart = depart.is_some_and(|depart| poser(&mut a.dossier_demarrage, depart));
                geste.appliquer(&mut a.favoris) || depart
            }
            Self::Role(lettre, role) => {
                let lettre = lettre.to_ascii_uppercase();
                let voulu = role.as_deref().map(str::trim).filter(|r| !r.is_empty());
                let voulu = voulu.map(str::to_owned);
                let avant = match &voulu {
                    Some(role) => a.roles_disques.insert(lettre, role.clone()),
                    None => a.roles_disques.remove(&lettre),
                };
                avant != voulu
            }
            Self::CouleurDuDisque(lettre, couleur) => {
                let lettre = lettre.to_ascii_uppercase();
                let avant = match couleur {
                    Some(couleur) => a.couleurs_disques.insert(lettre, *couleur),
                    None => a.couleurs_disques.remove(&lettre),
                };
                avant != *couleur
            }
            Self::Hote(hote, true) => a.hotes_caches.insert(hote.clone()),
            Self::Hote(hote, false) => a.hotes_caches.remove(hote),
            Self::Raccourci(commande, touches) => {
                let avant = match touches {
                    Some(touches) => a.raccourcis.insert(commande.clone(), touches.clone()),
                    None => a.raccourcis.remove(commande),
                };
                avant != *touches
            }
        }
    }

    /// Vrai si `ancien`, qui attend encore d'être écrit, n'a plus lieu d'être une fois ce geste fait (R2842) ; `refuse` : le
    /// fichier n'en a pas voulu. `entre` : les changements faits entre les deux, dans l'ordre.
    pub fn remplace<'a>(
        &self,
        ancien: &Self,
        refuse: bool,
        entre: impl IntoIterator<Item = &'a Self>,
    ) -> bool {
        match (self, ancien) {
            (Self::Favoris(neuf), Self::Favoris(ancien)) => {
                let entre = entre.into_iter().filter_map(|c| match c {
                    Self::Favoris(geste) => Some(geste),
                    _ => None,
                });
                neuf.remplace(ancien, refuse, entre)
            }
            (Self::Hote(neuf, _), Self::Hote(ancien, _)) => neuf == ancien,
            (Self::Favoris(_), _) | (_, Self::Favoris(_)) => false,
            _ => self.adresse() == ancien.adresse(),
        }
    }
}

/// Vrai si `valeur` n'y était pas déjà.
fn poser<T: PartialEq>(place: &mut T, valeur: T) -> bool {
    let avant = mem::replace(place, valeur);
    avant != *place
}

/// `vue`, sans ce qu'un dossier jamais réglé ne peut pas avoir : la vue d'une page, la colonne d'un lieu, un jour.
fn par_defaut_possible(vue: Affichage) -> Affichage {
    let Affichage { vue, tri } = vue.vu_de(Jour::default());
    Affichage {
        vue: Vue {
            genre: match vue.genre {
                GenreVue::Fiches | GenreVue::Jeux => GenreVue::default(),
                genre => genre,
            },
            mini: borner_la_mini(vue.mini),
        },
        tri: Tri {
            par_endroit: false,
            colonne: match tri.colonne.est_d_un_lieu() {
                true => Colonne::default(),
                false => tri.colonne,
            },
            ..tri
        },
    }
}

impl GesteDeFavori {
    /// Le favori que ce geste vise ; aucun en particulier s'il en fait suivre.
    pub(super) fn vise(&self) -> Option<FavoriVise> {
        match self {
            Self::Ajouter(favori) => Some(favori.chemin.clone().into()),
            Self::Remettre(retire) => Some(FavoriVise {
                chemin: retire.favori.chemin.clone(),
                parmi: (retire.jumeaux > 0).then_some(retire.jumeaux),
            }),
            Self::Retirer(vise) | Self::Nommer(vise, _) | Self::Avancer(vise, _) => {
                Some(vise.clone())
            }
            Self::Suivre(_) | Self::SuivreDeVue(_) => None,
        }
    }

    /// Où mènent les favoris que ce geste fait suivre ; `None` s'il n'en fait suivre aucun.
    fn ou_mene(&self) -> Option<impl Fn(&Path) -> Option<PathBuf>> {
        let (paires, d_un_bloc) = match self {
            Self::Suivre(paires) => (paires, true),
            Self::SuivreDeVue(paires) => (paires, false),
            _ => return None,
        };
        let deplacements = Deplacements::de(&paires[..]);
        Some(move |chemin: &Path| match d_un_bloc {
            true => deplacements.suivre_d_un_bloc(chemin),
            false => deplacements.suivre_chemin(chemin),
        })
    }

    /// `entre` : les gestes faits entre les deux ; le favori qu'`ancien` visait a pu y suivre son dossier.
    fn remplace<'a>(
        &self,
        ancien: &Self,
        refuse: bool,
        entre: impl Iterator<Item = &'a Self>,
    ) -> bool {
        let (Some(vise), Some(ancienne)) = (self.vise(), ancien.vise()) else {
            return false;
        };
        // De deux qui mènent au même dossier, rien ne dit lequel visait l'autre geste : chacun se rejoue.
        if vise.parmi.is_some() || ancienne.parmi.is_some() {
            return false;
        }
        let le_defait = match (self, ancien) {
            (Self::Retirer(_), _) | (Self::Nommer(..), Self::Nommer(..)) => true,
            // Ajouté de nouveau, il va au bout de la liste : son retrait, s'il attend, se fait d'abord.
            (Self::Ajouter(_) | Self::Remettre(_), _) | (Self::Avancer(..), Self::Avancer(..)) => {
                refuse
            }
            _ => false,
        };
        if !le_defait {
            return false;
        }
        let mut ancienne = ancienne.chemin;
        for ou_mene in entre.filter_map(Self::ou_mene) {
            if let Some(chemin) = suivi(&ancienne, ou_mene) {
                ancienne = chemin;
            }
        }
        meme_favori(&vise.chemin, &ancienne)
    }

    /// Ces favoris une fois qu'ils ont suivi leur dossier, chacun au rang de celui dont il tient la place. Deux qui s'y
    /// rejoignent n'en font plus qu'un, à la place du premier : celui dont le nom est choisi à la main, un déplacé d'abord,
    /// sinon celui qui portait déjà le nom du dossier (R2918).
    pub(super) fn suivis(&self, favoris: &[Favori]) -> Vec<(usize, Favori)> {
        let mut suivis = favoris.to_vec();
        let mut bouges = Vec::new();
        if let Some(ou_mene) = self.ou_mene() {
            for (rang, favori) in suivis.iter_mut().enumerate() {
                if let Some(chemin) = suivi(&favori.chemin, &ou_mene)
                    && poser(&mut favori.chemin, chemin)
                {
                    bouges.push(rang);
                }
            }
        }
        let mut restent: Vec<_> = suivis.iter().cloned().map(Some).collect();
        for bouge in &bouges {
            let ensemble = |favoris: &[Favori]| -> Vec<usize> {
                let est_la =
                    |rang: &usize| meme_favori(&favoris[*rang].chemin, &favoris[*bouge].chemin);
                (0..favoris.len()).filter(est_la).collect()
            };
            let reunis = ensemble(&suivis);
            // Écrits deux fois à la main, ils le restent.
            if restent[*bouge].is_none() || reunis == ensemble(favoris) {
                continue;
            }
            let choisi = |rang: &&usize| nom_choisi(&favoris[**rang]);
            let deplace = |rang: &&usize| bouges.contains(rang);
            let garde = (reunis.iter().filter(deplace).find(choisi))
                .or_else(|| reunis.iter().find(choisi))
                .or_else(|| reunis.iter().find(|rang| !deplace(rang)));
            let garde = suivis[*garde.unwrap_or(&reunis[0])].clone();
            for rang in &reunis {
                restent[*rang] = None;
            }
            restent[reunis[0]] = Some(garde);
        }
        let restent = restent.into_iter().enumerate();
        restent.filter_map(|(rang, f)| Some((rang, f?))).collect()
    }

    pub(super) fn appliquer(&self, favoris: &mut Vec<Favori>) -> bool {
        match self {
            Self::Ajouter(favori) => {
                let neuf = combien(favoris, &favori.chemin) == 0;
                if neuf {
                    favoris.push(favori.clone());
                }
                neuf
            }
            Self::Retirer(vise) => {
                let rang = vise.rang(favoris);
                rang.map(|rang| favoris.remove(rang)).is_some()
            }
            Self::Remettre(retire) => {
                let place = retire.place(favoris);
                (place.map(|rang| favoris.insert(rang, retire.favori.clone()))).is_some()
            }
            Self::Nommer(vise, nom) => (vise.rang(favoris))
                .filter(|_| !nom.trim().is_empty())
                .is_some_and(|rang| poser(&mut favoris[rang].nom, nom.trim().to_owned())),
            Self::Avancer(vise, places) => {
                let Some((de, vers)) = trajet(favoris, vise, *places) else {
                    return false;
                };
                let favori = favoris.remove(de);
                favoris.insert(vers, favori);
                true
            }
            Self::Suivre(_) | Self::SuivreDeVue(_) => {
                let suivis = self.suivis(favoris).into_iter();
                poser(favoris, suivis.map(|(_, favori)| favori).collect())
            }
        }
    }
}

fn developpe(ecrit: &str) -> PathBuf {
    normaliser_saisie(ecrit, &|nom| env::var(nom).ok()).into()
}

/// Vrai si ces deux chemins, tels qu'écrits, mènent au même dossier.
fn meme_favori(a: &str, b: &str) -> bool {
    a == b || memes_composants(&developpe(a), &developpe(b))
}

/// Combien mènent à ce dossier.
fn combien(favoris: &[Favori], chemin: &str) -> usize {
    let siens = favoris.iter().filter(|f| meme_favori(&f.chemin, chemin));
    siens.count()
}

/// Vrai si son nom n'est pas celui que son dossier lui a donné.
fn nom_choisi(favori: &Favori) -> bool {
    let dossier = segments(&developpe(&favori.chemin)).pop();
    dossier.is_none_or(|dossier| dossier.nom != favori.nom)
}

/// D'où part ce favori et où il arrive ; `None` s'il ne bouge pas.
pub(super) fn trajet(
    favoris: &[Favori],
    vise: &FavoriVise,
    places: isize,
) -> Option<(usize, usize)> {
    let de = vise.rang(favoris)?;
    let vers = de.saturating_add_signed(places).min(favoris.len() - 1);
    (de != vers).then_some((de, vers))
}

/// Ce que devient le chemin écrit d'un favori. Sa variable reste si le nouveau chemin y est encore (R2816).
fn suivi(ecrit: &str, ou_mene: impl Fn(&Path) -> Option<PathBuf>) -> Option<String> {
    let nouveau = ou_mene(&developpe(ecrit))?;
    let avec_sa_variable = || {
        let reste = ecrit.trim().strip_prefix('%')?;
        let variable = &ecrit.trim()[..reste.find('%')? + 2];
        let reste = rebaser(&nouveau, &developpe(variable), Path::new(""))?;
        Some(match reste.to_str()? {
            "" => variable.to_owned(),
            reste => format!(r"{variable}\{reste}"),
        })
    };
    // Un chemin qui n'est pas de l'Unicode ne s'écrit pas : le favori garde l'ancien.
    avec_sa_variable().or_else(|| nouveau.to_str().map(str::to_owned))
}

#[cfg(test)]
mod tests;
