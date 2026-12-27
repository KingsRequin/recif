//! La liste de la boîte : les groupes, dans l'ordre où ils se montrent, et une ligne faite quand elle se voit. Cet
//! ordre suit celui des gains, sauf pendant que l'utilisateur tient la liste : ce qui arrive va alors à la fin, et
//! rien ne bouge sous son pointeur.

use std::cell::{Ref, RefCell};
use std::ops::Range;
use std::path::{Path, PathBuf};

use recif_core::citation::couper_le_nom;
use recif_core::doublons::{Garder, Groupe, Groupes};
use recif_core::format::{date_courte, heure_courte, taille_lisible};
use recif_ui::{GenreDeLigne, LigneDeDoublon};
use slint::{Model, ModelNotify, ModelTracker};

use super::textes::fichiers;
use crate::navigation::nom_du_dossier;

/// Pourquoi une case ne se coche pas, et ce que vaut de la cocher.
const LE_DERNIER: &str = "Le dernier : il reste";
const NE_LIBERE_RIEN: &str = "Ne libère rien";
const MEME_FICHIER: &str = "Même fichier, autre nom";

/// Un nom d'un fichier d'un groupe : ce qu'un clic vise, où que la ligne soit passée depuis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vise {
    pub groupe: usize,
    pub rang: usize,
    pub nom: usize,
}

impl Vise {
    /// Ce que dit la ligne que Slint montrait.
    pub fn de(ligne: &LigneDeDoublon) -> Option<Self> {
        Some(Self {
            groupe: usize::try_from(ligne.groupe).ok()?,
            rang: usize::try_from(ligne.rang).ok()?,
            nom: usize::try_from(ligne.nom).ok()?,
        })
    }
}

/// Ce qu'a fait un clic sur une case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bascule {
    Faite,
    /// Coché, mais un autre nom, hors de la recherche, garde ce fichier : le jeter ne rend aucune place.
    SansGain,
    /// Le dernier de son groupe : il reste.
    Refusee,
}

/// Ce que tient la liste. Une copie va à un ouvrier : en retirer des dizaines de milliers de groupes prend du temps.
#[derive(Clone, Default)]
pub struct Contenu {
    groupes: Groupes,
    /// Les numéros des groupes, dans l'ordre montré.
    montres: Vec<usize>,
    /// Combien de lignes jusqu'à la fin de chacun.
    fins: Vec<usize>,
}

pub struct ModeleDesDoublons {
    /// Le dossier de la recherche, et son nom.
    dossier: PathBuf,
    nom: String,
    contenu: RefCell<Contenu>,
    notify: ModelNotify,
}

impl ModeleDesDoublons {
    pub fn sur(dossier: PathBuf) -> Self {
        Self {
            nom: nom_du_dossier(&dossier),
            dossier,
            contenu: RefCell::default(),
            notify: ModelNotify::default(),
        }
    }

    pub fn dossier(&self) -> &Path {
        &self.dossier
    }

    pub fn nom(&self) -> &str {
        &self.nom
    }

    pub fn groupes(&self) -> Ref<'_, Groupes> {
        Ref::map(self.contenu.borrow(), |contenu| &contenu.groupes)
    }

    /// Ce nom d'un fichier, s'il est encore là.
    pub fn chemin(&self, vise: Vise) -> Option<PathBuf> {
        let groupes = self.groupes();
        let exemplaire = groupes.groupe(vise.groupe)?.exemplaires().get(vise.rang)?;
        exemplaire.chemins.get(vise.nom).cloned()
    }

    /// Des groupes arrivent. `tenue` : la liste ne bouge pas, ils vont à la fin.
    pub fn ajouter(&self, groupes: Vec<Groupe>, tenue: bool) {
        let avant = self.row_count();
        {
            let contenu = &mut *self.contenu.borrow_mut();
            for groupe in groupes {
                let fin = contenu.lignes() + 1 + groupe.noms();
                let numero = contenu.groupes.ajouter(groupe);
                contenu.montres.push(numero);
                contenu.fins.push(fin);
            }
        }
        // Triée, elle se refait en entier.
        if tenue || !self.trier() {
            self.notify.row_added(avant, self.row_count() - avant);
        }
    }

    /// Range les groupes du plus gros gain au plus petit ; faux s'ils l'étaient déjà.
    pub fn trier(&self) -> bool {
        let change = self.contenu.borrow_mut().trier();
        if change {
            self.notify.reset();
        }
        change
    }

    /// Coche ou décoche un fichier.
    pub fn basculer(&self, vise: Vise) -> Bascule {
        let mut fait = Bascule::Faite;
        let lignes = {
            let contenu = &mut *self.contenu.borrow_mut();
            if contenu.groupes.est_coche(vise.groupe, vise.rang) {
                contenu.groupes.decocher(vise.groupe, vise.rang);
            } else if !contenu.groupes.cocher(vise.groupe, vise.rang) {
                return Bascule::Refusee;
            } else if (contenu.groupes.groupe(vise.groupe))
                .is_some_and(|groupe| !groupe.exemplaires()[vise.rang].se_libere())
            {
                fait = Bascule::SansGain;
            }
            contenu.lignes_de(vise.groupe)
        };
        // Un autre a pu devenir le dernier, ou cesser de l'être.
        for ligne in lignes {
            self.notify.row_changed(ligne);
        }
        fait
    }

    /// Coche tout sauf un dans chaque groupe, ou décoche tout.
    pub fn regler(&self, garder: Option<Garder>) {
        {
            let groupes = &mut self.contenu.borrow_mut().groupes;
            match garder {
                Some(garder) => groupes.cocher_sauf(garder),
                None => groupes.tout_decocher(),
            }
        }
        self.notify.reset();
    }

    pub fn copie(&self) -> Contenu {
        self.contenu.borrow().clone()
    }

    /// Montre `contenu`, et rend ce que la liste tenait : le lâcher peut prendre du temps.
    pub fn remplacer(&self, contenu: Contenu) -> Contenu {
        let avant = self.contenu.replace(contenu);
        self.notify.reset();
        avant
    }
}

impl Contenu {
    /// Ces groupes s'en vont, et ces fichiers quittent leur groupe (voir [`Groupes::oter`]) ; ce qui reste garde son
    /// ordre jusqu'à [`Self::trier`].
    pub fn retirer(&mut self, groupes: &[usize], fichiers: &[(usize, Vec<usize>)]) {
        self.groupes.retirer_tous(groupes);
        self.groupes.oter(fichiers);
        let restants = &self.groupes;
        (self.montres).retain(|&numero| restants.groupe(numero).is_some());
        self.compter();
    }

    /// Range les groupes du plus gros gain au plus petit ; faux s'ils l'étaient déjà.
    pub fn trier(&mut self) -> bool {
        if self.montres == self.groupes.ordre() {
            return false;
        }
        self.montres.clear();
        self.montres.extend_from_slice(self.groupes.ordre());
        self.compter();
        true
    }
    /// Recompte les lignes. Un groupe : son titre, puis chaque nom de chaque fichier.
    fn compter(&mut self) {
        self.fins.clear();
        let mut lignes = 0;
        for &numero in &self.montres {
            lignes += 1 + self.groupes.groupe(numero).map_or(0, Groupe::noms);
            self.fins.push(lignes);
        }
    }

    fn lignes(&self) -> usize {
        self.fins.last().copied().unwrap_or(0)
    }

    /// La première ligne du groupe montré à cette place.
    fn debut(&self, place: usize) -> usize {
        place.checked_sub(1).map_or(0, |avant| self.fins[avant])
    }

    /// Celles du groupe `numero`.
    fn lignes_de(&self, numero: usize) -> Range<usize> {
        let place = self.montres.iter().position(|&montre| montre == numero);
        place.map_or(0..0, |place| self.debut(place)..self.fins[place])
    }

    /// Le groupe de cette ligne, et ce qu'elle en montre : rien pour son titre.
    fn vise(&self, ligne: usize) -> Option<(usize, Option<Vise>)> {
        let place = self.fins.partition_point(|&fin| fin <= ligne);
        let groupe = *self.montres.get(place)?;
        let Some(mut reste) = (ligne - self.debut(place)).checked_sub(1) else {
            return Some((groupe, None));
        };
        for (rang, exemplaire) in (self.groupes.groupe(groupe)?.exemplaires().iter()).enumerate() {
            if reste < exemplaire.chemins.len() {
                let nom = reste;
                return Some((groupe, Some(Vise { groupe, rang, nom })));
            }
            reste -= exemplaire.chemins.len();
        }
        None
    }
}

/// « 3 fichiers de 2,4 Mo », et ce qu'il y a à gagner.
fn titre(numero: usize, groupe: &Groupe) -> LigneDeDoublon {
    let combien = fichiers(groupe.exemplaires().len(), groupe.noms());
    let titre = format!("{combien} de {}", taille_lisible(groupe.taille()));
    LigneDeDoublon {
        genre: GenreDeLigne::Groupe,
        debut_du_nom: titre.as_str().into(),
        nom_du_fichier: titre.into(),
        note: format!("{} à gagner", taille_lisible(groupe.gain())).into(),
        groupe: entier(numero),
        ..LigneDeDoublon::default()
    }
}

fn entier(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

impl ModeleDesDoublons {
    fn ligne(&self, contenu: &Contenu, vise: Vise) -> Option<LigneDeDoublon> {
        let groupes = &contenu.groupes;
        let exemplaire = &groupes.groupe(vise.groupe)?.exemplaires()[vise.rang];
        let chemin = &exemplaire.chemins[vise.nom];
        let dedans = (chemin.parent()).and_then(|parent| parent.strip_prefix(&self.dossier).ok());
        let dedans = dedans.unwrap_or(Path::new("")).to_string_lossy();
        let premier = vise.nom == 0;
        let dernier = groupes.est_le_dernier(vise.groupe, vise.rang);
        let note = match (premier, dernier, exemplaire.se_libere()) {
            (false, ..) => MEME_FICHIER,
            (true, true, _) => LE_DERNIER,
            (true, false, false) => NE_LIBERE_RIEN,
            (true, false, true) => "",
        };
        let nom = chemin.file_name()?.to_string_lossy();
        let (debut_du_nom, fin_du_nom) = couper_le_nom(&nom);
        let dossier = match &*dedans {
            "" => self.nom.clone(),
            dedans => format!(r"{}\{dedans}", self.nom),
        };
        let (debut_du_dossier, fin_du_dossier) = couper_le_nom(&dossier);
        Some(LigneDeDoublon {
            genre: match premier {
                true => GenreDeLigne::Fichier,
                false => GenreDeLigne::AutreNom,
            },
            debut_du_nom: debut_du_nom.into(),
            fin_du_nom: fin_du_nom.into(),
            nom_du_fichier: nom.as_ref().into(),
            debut_du_dossier: debut_du_dossier.into(),
            fin_du_dossier: fin_du_dossier.into(),
            dossier: dossier.as_str().into(),
            chemin: chemin.to_string_lossy().as_ref().into(),
            date: match premier {
                true => {
                    let date = &exemplaire.date;
                    format!("{} {}", date_courte(date), heure_courte(date)).into()
                }
                false => Default::default(),
            },
            note: note.into(),
            coche: groupes.est_coche(vise.groupe, vise.rang),
            dernier,
            groupe: entier(vise.groupe),
            rang: entier(vise.rang),
            nom: entier(vise.nom),
        })
    }
}

impl Model for ModeleDesDoublons {
    type Data = LigneDeDoublon;

    fn row_count(&self) -> usize {
        self.contenu.borrow().lignes()
    }

    fn row_data(&self, ligne: usize) -> Option<LigneDeDoublon> {
        let contenu = self.contenu.borrow();
        match contenu.vise(ligne)? {
            (groupe, None) => Some(titre(groupe, contenu.groupes.groupe(groupe)?)),
            (_, Some(vise)) => self.ligne(&contenu, vise),
        }
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

#[cfg(test)]
mod tests;
