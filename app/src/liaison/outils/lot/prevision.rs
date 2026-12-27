//! Ce que la boîte du renommage en lot montre : la règle que disent ses champs, les noms qu'elle donne, ce qui les
//! refuse et ce que le bouton en dit. Sans interface ni disque : un ouvrier peut le faire.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;

use recif_core::chemin::{CleDeChemin, meme_chemin};
use recif_core::citation::couper_le_nom;
use recif_core::format::{accorder, nombre};
use recif_core::lot::{AVoir, Base, Casse, Etat, Paire, Prevu, Regle, Remplacement, prevoir};
use recif_core::noms::ErreurNom;
use recif_ui::LigneDuLot;

/// Ce que l'utilisateur a mis dans la boîte.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saisie {
    pub modele: String,
    pub depart: String,
    pub cherche: String,
    pub par: String,
    /// Le rang du choix, dans l'ordre de la boîte.
    pub casse: i32,
}

impl Saisie {
    /// Le départ s'écrit comme les numéros se verront : « 01 » en donne deux chiffres. Vide, il vaut 1.
    pub fn regle(&self) -> Regle {
        let base = match self.modele.is_empty() {
            true => Base::Garder,
            false => Base::Modele {
                texte: self.modele.clone(),
                // Des chiffres seuls : illisibles, ils sont trop nombreux.
                depart: match self.depart.as_str() {
                    "" => 1,
                    chiffres => chiffres.parse().unwrap_or(u64::MAX),
                },
                chiffres: u8::try_from(self.depart.len()).unwrap_or(u8::MAX),
            },
        };
        let remplacer = (!self.cherche.is_empty()).then(|| Remplacement {
            cherche: self.cherche.clone(),
            par: self.par.clone(),
        });
        let casse = match self.casse {
            1 => Casse::Minuscules,
            2 => Casse::Majuscules,
            3 => Casse::Phrase,
            _ => Casse::Garder,
        };
        Regle {
            base,
            remplacer,
            casse,
        }
    }
}

/// Le départ proposé pour tant d'éléments : 1, avec assez de zéros pour que tous les numéros aient la même largeur.
pub fn depart_pour(combien: usize) -> String {
    format!("{:0>largeur$}", 1, largeur = combien.to_string().len())
}

/// Ce que le disque dit d'un dossier.
#[derive(Debug, Default, PartialEq)]
pub struct Dossier {
    /// Tous ses noms, même ceux que la liste ne montre pas.
    pub pris: Vec<OsString>,
    /// Ceux qu'elle ne montre pas.
    pub caches: HashSet<CleDeChemin>,
    /// Le plus long nom que Windows y accepte, en unités UTF-16 : le chemin entier a sa limite.
    pub place: usize,
}

impl Dossier {
    fn est_trop_long(&self, nom: &OsStr) -> bool {
        nom.encode_wide().count() > self.place
    }
}

/// Les éléments à renommer, dans l'ordre de leurs numéros, et leur dossier.
#[derive(Debug, Default, PartialEq)]
pub struct Lot {
    pub elements: Vec<AVoir>,
    pub dossier: Dossier,
}

impl Lot {
    /// Le nombre de noms à regarder.
    pub fn poids(&self) -> usize {
        self.elements.len() + self.dossier.pris.len()
    }

    /// Ce qui reste du lot quand son dossier est devenu celui-là.
    pub fn dans(&self, dossier: Dossier) -> Self {
        let restants: HashSet<&OsString> = dossier.pris.iter().collect();
        let elements = (self.elements.iter()).filter(|e| restants.contains(&e.nom));
        Self {
            elements: elements.cloned().collect(),
            dossier,
        }
    }

    /// Les extensions du lot, chacune une fois : les deux premières, et s'il y en a d'autres.
    pub fn extensions(&self) -> String {
        let mut vues: Vec<String> = Vec::new();
        for element in &self.elements {
            let nom = element.nom.to_string_lossy();
            let extension = extension(&nom, element.est_dossier);
            if extension.is_empty() || vues.iter().any(|vue| meme_chemin(vue, extension)) {
                continue;
            }
            if vues.len() == 2 {
                return format!("{} …", vues.join(" "));
            }
            vues.push(extension.to_owned());
        }
        vues.join(" ")
    }
}

/// Ce que la règle laisse au bout de ce nom, point compris (R1780).
fn extension(nom: &str, est_dossier: bool) -> &str {
    let point = nom.rfind('.').filter(|&point| point > 0 && !est_dossier);
    point.map_or("", |point| &nom[point..])
}

/// Le lot, sous une règle.
#[derive(Debug, Default)]
pub struct Prevision {
    pub lot: Arc<Lot>,
    pub regle: Regle,
    /// Un par élément du lot, dans le même ordre.
    noms: Vec<Prevu>,
    /// Le rang de ceux qu'on ne peut pas donner.
    pub refuses: Vec<usize>,
    /// Combien de fichiers, puis de dossiers, changent de nom.
    changent: [usize; 2],
}

impl Prevision {
    pub fn de(lot: Arc<Lot>, regle: Regle) -> Self {
        let mut noms = prevoir(&lot.elements, &regle, &lot.dossier.pris);
        let trop_long = |nom: &OsString| lot.dossier.est_trop_long(nom);
        for prevu in &mut noms {
            let tentant = matches!(prevu.etat, Etat::Bon | Etat::DejaPris | Etat::Double);
            if tentant && (trop_long(&prevu.apres) || trop_long(&prevu.avant)) {
                prevu.etat = Etat::Refuse(ErreurNom::TropLong);
            }
        }
        let (mut refuses, mut changent) = (Vec::new(), [0, 0]);
        for (rang, (prevu, element)) in noms.iter().zip(&lot.elements).enumerate() {
            match prevu.etat {
                Etat::Pareil => {}
                Etat::Bon => changent[usize::from(element.est_dossier)] += 1,
                Etat::Refuse(_) | Etat::DejaPris | Etat::Double => refuses.push(rang),
            }
        }
        Self {
            lot,
            regle,
            noms,
            refuses,
            changent,
        }
    }

    /// Vrai si les deux donnent les mêmes noms, avec les mêmes refus.
    pub fn montre_comme(&self, autre: &Self) -> bool {
        self.noms == autre.noms
    }

    pub fn combien(&self) -> usize {
        self.noms.len()
    }

    /// Vrai s'il y a quelque chose à renommer, et rien qui s'y oppose.
    pub fn peut_partir(&self) -> bool {
        self.refuses.is_empty() && self.changent != [0, 0]
    }

    /// Les renommages, dans `dossier` : ceux que la liste montre ; aucun si un seul est refusé.
    pub fn paires(&self, dossier: &Path) -> Vec<Paire> {
        if !self.peut_partir() {
            return Vec::new();
        }
        let changent = self.noms.iter().filter(|p| p.etat == Etat::Bon);
        changent
            .map(|p| (dossier.join(&p.avant), dossier.join(&p.apres)))
            .collect()
    }

    pub fn ligne(&self, rang: usize) -> Option<LigneDuLot> {
        let (prevu, element) = self.noms.get(rang).zip(self.lot.elements.get(rang))?;
        let avant = prevu.avant.to_string_lossy();
        let (debut_avant, fin_avant) = couper_le_nom(&avant);
        let inchangee = LigneDuLot {
            avant: debut_avant.into(),
            fin_avant: fin_avant.into(),
            ..LigneDuLot::default()
        };
        if prevu.etat == Etat::Pareil {
            return Some(inchangee);
        }
        let apres = prevu.apres.to_string_lossy();
        let extension = extension(&avant, element.est_dossier);
        let (nom, fin_nom) = couper_le_nom(apres.strip_suffix(extension).unwrap_or(&apres));
        Some(LigneDuLot {
            nom: nom.into(),
            fin_nom: fin_nom.into(),
            extension: extension.into(),
            change: true,
            refus: match self.est_cache(prevu) {
                true => "Fichier caché",
                false => refus_court(&prevu.etat),
            }
            .into(),
            ..inchangee
        })
    }

    /// Vrai si ce nom est pris par un élément que la liste ne montre pas.
    fn est_cache(&self, prevu: &Prevu) -> bool {
        let caches = &self.lot.dossier.caches;
        prevu.etat == Etat::DejaPris && caches.contains(&CleDeChemin::de(&prevu.apres))
    }

    /// Ce que dit le bouton : combien changeront vraiment.
    pub fn bouton(&self) -> String {
        let [fichiers, dossiers] = self.changent.map(|n| n as u64);
        let combien = fichiers + dossiers;
        if !self.peut_partir() {
            return "Renommer".to_owned();
        }
        let quoi = match (fichiers, dossiers) {
            (_, 0) => accorder(combien, "fichier", "fichiers"),
            (0, _) => accorder(combien, "dossier", "dossiers"),
            _ => accorder(combien, "élément", "éléments"),
        };
        format!("Renommer {} {quoi}", nombre(combien))
    }

    /// Pourquoi rien ne peut partir ; vide si tout peut. Le premier refus se dit, avec le nombre de tous.
    pub fn phrase(&self) -> String {
        let Some(premier) = self.refuses.first().and_then(|&rang| self.noms.get(rang)) else {
            return match self.peut_partir() {
                true => String::new(),
                false => "Aucun nom ne change.".to_owned(),
            };
        };
        let sans_numero =
            matches!(&self.regle.base, Base::Modele { texte, .. } if !texte.contains('#'));
        let dite = match &premier.etat {
            Etat::Double if sans_numero => "En double : ajoute # au nouveau nom.".to_owned(),
            Etat::Refuse(ErreurNom::Vide) => {
                format!("Il ne reste rien du nom : {}", premier.avant.display())
            }
            _ if self.est_cache(premier) => {
                format!("Pris par un fichier caché : {}", premier.apres.display())
            }
            etat => {
                // Un chemin déjà trop long l'est par son ancien nom.
                let ancien = *etat == Etat::Refuse(ErreurNom::TropLong)
                    && self.lot.dossier.est_trop_long(&premier.avant);
                let nom = if ancien {
                    &premier.avant
                } else {
                    &premier.apres
                };
                format!("{} : {}", refus_entier(etat), nom.display())
            }
        };
        match self.refuses.len() {
            1 => dite,
            n => format!("{} noms à corriger. {dite}", nombre(n as u64)),
        }
    }
}

/// Le refus, au bout de sa ligne.
fn refus_court(etat: &Etat) -> &'static str {
    match etat {
        Etat::Pareil | Etat::Bon => "",
        Etat::DejaPris => "Déjà pris",
        Etat::Double => "En double",
        Etat::Refuse(erreur) => match erreur {
            ErreurNom::Vide => "Vide",
            ErreurNom::Reserve(_) => "Réservé",
            ErreurNom::CaracteresInterdits => "Signe interdit",
            ErreurNom::Points => "Que des points",
            ErreurNom::TropLong => "Trop long",
            ErreurNom::FinInvalide => "Fin interdite",
        },
    }
}

/// Le refus, devant le nom qu'il vise.
fn refus_entier(etat: &Etat) -> &'static str {
    match etat {
        Etat::DejaPris => "Déjà dans le dossier",
        Etat::Refuse(ErreurNom::Reserve(_)) => "Nom réservé par Windows",
        Etat::Refuse(ErreurNom::CaracteresInterdits) => "Signe interdit ( \\ / : * ? \" < > | )",
        Etat::Refuse(ErreurNom::Points) => "Rien que des points",
        Etat::Refuse(ErreurNom::TropLong) => "Trop long pour Windows",
        Etat::Refuse(ErreurNom::FinInvalide) => "Finit par un point ou une espace",
        autre => refus_court(autre),
    }
}

#[cfg(test)]
mod tests;
