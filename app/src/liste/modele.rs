//! Le modèle des cellules, branché sur la liste de Slint : il garde les entrées du dossier, ce qui
//! est arrivé pour elles et leur place, et ne construit une ligne que pour les cellules, c'est-à-dire
//! pour les entrées qui se voient.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use recif_core::citation::{couper_le_chemin, sans_barre_finale};
use recif_core::distant::LieuDistant;
use recif_core::entree::{Entree, attr};
use recif_core::famille::{Famille as FamilleCore, famille_de, nom_de_type, picto_de};
use recif_core::format::{
    contenu_lisible, date_a_comparer, date_courte, date_d_ouverture, heure_courte, taille_lisible,
};
use recif_core::grille::Grille;
use recif_core::projet::Sorte;
use recif_core::requete::FAMILLES;
use recif_ui::{CelluleUi, EtatDesAssistants, Famille, FicheUi, JeuUi, LigneUi};
use slint::{Model, ModelNotify, ModelTracker, SharedString};

use super::calcul::{cle_de_l_autre_compte, cle_du_compte, empreinte_du_dossier, extension};
use super::carte_jeu::carte_du_jeu;
use super::largeurs::dossier_ajuste;
use super::memoire::Memoire;
use super::reserve::Reserve;
use super::survol::Survol;
use super::vignettes::Format;
use super::{Differences, Etiquettes};
use crate::actions::chantier::avec_chantier;
use crate::contenu::{Contenu, EtatDeFiche, Fiche};
use crate::exterieur;
use crate::jour;

/// Ce que gardent les images reçues, toutes lignes confondues (R817) : 48 Mio, soit environ 2 900
/// images de 66 px (les Détails à 150 %) ou 390 de 180 px (les miniatures de départ). Celles que la vue
/// montre, et ses marges, restent.
pub(super) const PLAFOND_IMAGES: usize = 48 << 20;
/// Ce que gardent les comptes des dossiers : 2 Mio, environ 40 000 dossiers.
pub(super) const PLAFOND_COMPTES: usize = 2 << 20;

/// Ce qu'une fiche garde autour de ses textes : `MesuresFiches.x-nom`, et `bord` à droite.
const AUTOUR_DES_TEXTES: f32 = 64.0 + 12.0;

/// La famille de l'interface qui correspond à celle du cœur.
pub fn famille_ui(famille: FamilleCore) -> Famille {
    match famille {
        FamilleCore::Dossier => Famille::Dossier,
        FamilleCore::Image => Famille::Image,
        FamilleCore::Video => Famille::Video,
        FamilleCore::Son => Famille::Son,
        FamilleCore::Document => Famille::Document,
        FamilleCore::Code => Famille::Code,
        FamilleCore::Archive => Famille::Archive,
        FamilleCore::Executable => Famille::Executable,
        FamilleCore::Jeu => Famille::Jeu,
        FamilleCore::Modele3d => Famille::Modele3d,
        FamilleCore::Autre => Famille::Autre,
    }
}

/// La famille du cœur que Slint nomme, parmi celles qui se filtrent.
pub fn famille_filtree(famille: Famille) -> Option<FamilleCore> {
    FAMILLES.into_iter().find(|&f| famille_ui(f) == famille)
}

/// Le dossier de l'élément, quand son nom en porte un.
fn dossier_montre(e: &Entree) -> Option<Cow<'_, str>> {
    let dossier = Path::new(e.sous_dossier()?);
    let entier = |dossier: &str| sans_barre_finale(dossier).to_owned().into();
    Some(match exterieur::avec(|e| e.chemin_montre(dossier)) {
        Cow::Borrowed(dossier) => match dossier.to_string_lossy() {
            Cow::Borrowed(dossier) => sans_barre_finale(dossier).into(),
            Cow::Owned(dossier) => entier(&dossier),
        },
        Cow::Owned(dossier) => entier(&dossier.to_string_lossy()),
    })
}

/// La branche que montre cette fiche ; `None` si elle dit autre chose à sa place.
fn branche_montree(fiche: &Fiche) -> Option<String> {
    let tete = fiche.projet.as_ref()?.tete.as_ref()?;
    tete.a_dire().filter(|_| fiche.etat.dit().is_empty())
}

/// Ce que le modèle sait du dossier montré : de quoi construire chaque ligne à la demande.
pub(super) struct Donnees {
    dossier: Option<PathBuf>,
    /// Le dossier distant montré.
    ailleurs: Option<LieuDistant>,
    /// L'empreinte de l'un ou de l'autre, pour les clés des lignes.
    pub empreinte: u64,
    /// Les entrées et la sélection de l'onglet montré, partagées avec son panneau.
    pub source: Rc<RefCell<Contenu>>,
    /// Par clé : l'image arrivée, ou `None` quand Windows n'en a pas (la ligne garde son
    /// pictogramme, R17).
    pub images: Memoire<Option<slint::Image>>,
    /// Les clés de celles à relire, gardées d'ici là : F5, pour les images d'un jeu, dont la clé ne dit pas la version.
    pub a_revoir: HashSet<u64>,
    /// Par clé de dossier : son nombre d'éléments, ou `None` s'il est illisible.
    pub comptes: Memoire<Option<u64>>,
    /// Par extension : le nom du type selon Windows, ou `None` s'il n'en donne pas.
    pub types: HashMap<String, Option<String>>,
    /// Les pictogrammes des familles, et les mêmes au trait fin, pour les miniatures.
    pub pictos: HashMap<&'static str, slint::Image>,
    pub fins: HashMap<&'static str, slint::Image>,
    /// Ce que la vue veut de ses images.
    pub format: Format,
    /// Ce qui diffère du dossier d'en face, pendant une comparaison (R620).
    pub differences: Differences,
    pub etiquettes: Etiquettes,
    /// La place des éléments, quelle cellule montre lequel, et celui sous le pointeur.
    pub grille: Rc<Grille>,
    pub reserve: Reserve,
    pub survol: Survol,
}

impl Donnees {
    pub fn new(
        pictos: HashMap<&'static str, slint::Image>,
        fins: HashMap<&'static str, slint::Image>,
    ) -> Self {
        Self {
            dossier: None,
            ailleurs: None,
            empreinte: empreinte_du_dossier(Path::new("")),
            source: Rc::default(),
            images: Memoire::new(PLAFOND_IMAGES),
            a_revoir: HashSet::new(),
            comptes: Memoire::new(PLAFOND_COMPTES),
            types: HashMap::new(),
            pictos,
            fins,
            format: Format::default(),
            differences: Differences::default(),
            etiquettes: Etiquettes::new(),
            grille: Rc::default(),
            reserve: Reserve::default(),
            survol: Survol::default(),
        }
    }

    /// Ce qui précède les noms montrés ([`Panneau::base_des_noms`](crate::panneau::Panneau::base_des_noms)), ou le dossier
    /// distant qui les porte, et son empreinte : deux lieux ne partagent ni miniature ni compte.
    pub fn poser_dossier(&mut self, dossier: Option<&Path>, ailleurs: Option<&LieuDistant>) {
        if self.dossier.as_deref() != dossier || self.ailleurs.as_ref() != ailleurs {
            self.dossier = dossier.map(Path::to_path_buf);
            self.ailleurs = ailleurs.cloned();
            self.empreinte = match ailleurs {
                Some(lieu) => empreinte_du_dossier(lieu),
                None => empreinte_du_dossier(dossier.unwrap_or(Path::new(""))),
            };
        }
    }

    /// Le dossier distant montré.
    pub fn lieu_distant(&self) -> Option<&LieuDistant> {
        self.ailleurs.as_ref()
    }

    /// Le dossier montré ; `None` si les noms montrés ne font pas de chemins.
    pub fn dossier(&self) -> Option<&Path> {
        self.dossier.as_deref()
    }

    /// Le chemin de cet élément.
    pub fn chemin_de(&self, e: &Entree) -> Option<PathBuf> {
        Some(self.dossier()?.join(&e.nom))
    }

    /// Oublie les images, comptes et types gardés (voir [`super::Liste::vider`]).
    pub fn vider(&mut self) {
        self.images.vider();
        self.a_revoir = HashSet::new();
        self.comptes.vider();
        self.types = HashMap::new();
    }

    /// La cellule de cet emplacement : son élément à sa place, ou cachée sans lui.
    fn cellule(&self, emplacement: usize) -> Option<CelluleUi> {
        if emplacement >= self.reserve.taille() {
            return None;
        }
        let rang = self.reserve.rang(emplacement);
        let montree = rang.and_then(|rang| {
            let place = self.format.poser(self.grille.place(rang));
            let ligne = self.ligne(rang)?;
            let (image_l, image_h) = self.format.taille_posee(&ligne.image);
            Some(CelluleUi {
                ligne,
                rang: i32::try_from(rang).ok()?,
                x: place.x,
                y: place.y,
                largeur: place.largeur,
                hauteur: place.hauteur,
                image_l,
                image_h,
                montree: true,
                survolee: self.survol.est_sur(rang),
                fondu: self.survol.est_en_fondu(rang),
                fiche: self.fiche(rang, place.largeur),
                jeu: self.jeu(rang).unwrap_or_default(),
            })
        });
        Some(montree.unwrap_or_else(|| CelluleUi {
            rang: -1,
            ..CelluleUi::default()
        }))
    }

    /// Ce que dit de plus la fiche de cet élément, large de `largeur` ; rien hors d'une page.
    fn fiche(&self, rang: usize, largeur: f32) -> FicheUi {
        let source = self.source.borrow();
        let Some((entree, fiche)) = (source.entrees().get(rang))
            .and_then(|entree| Some((entree, source.fiche(&entree.nom)?)))
        else {
            return FicheUi::default();
        };
        let dossier = dossier_montre(entree).unwrap_or_default();
        let projet = fiche.projet.as_ref();
        let sorte = projet.and_then(|projet| projet.sorte);
        FicheUi {
            projet: projet.is_some(),
            dossier: dossier_ajuste(&dossier, largeur - AUTOUR_DES_TEXTES).into(),
            sorte: sorte.map_or("", Sorte::nom).into(),
            branche: branche_montree(fiche).unwrap_or_default().into(),
            assistants: match fiche.etat {
                _ if projet.is_none() => EtatDesAssistants::Aucun,
                EtatDeFiche::Introuvable | EtatDeFiche::Refusee => EtatDesAssistants::Aucun,
                EtatDeFiche::Demande | EtatDeFiche::EnAttente | EtatDeFiche::TelQuel => {
                    EtatDesAssistants::Eteint
                }
                EtatDeFiche::Presente => EtatDesAssistants::Allume,
            },
        }
    }

    /// Ce que dit de plus la carte de ce jeu ; `None` hors de la page Jeux.
    fn jeu(&self, rang: usize) -> Option<JeuUi> {
        let source = self.source.borrow();
        carte_du_jeu(source.fiche(&source.entrees().get(rang)?.nom)?)
    }

    /// Ce que dit l'infobulle de cet élément : son vrai nom, son dossier quand il n'est pas celui de la liste,
    /// et la branche que montre sa fiche, qui peut s'y abréger. Dans les Récents, quand il a servi, et si son
    /// disque n'a rien dit de lui : un partage, un disque endormi. D'un jeu, le nom montré, et où il est. De tous, le
    /// nom de l'étiquette. Pendant une comparaison en profondeur, ce qu'on sait de lui, et comment.
    pub fn infobulle(&self, rang: usize) -> Option<String> {
        let source = self.source.borrow();
        let entree = source.entrees().get(rang)?;
        let mut texte = self.infobulle_sans_etiquette(&source, entree);
        if let Some(couleur) = self.etiquettes.get(&entree.nom) {
            texte.push_str("\nÉtiquette : ");
            texte.push_str(couleur.libelle());
        }
        let phrase = self.differences.de(&entree.nom).phrase();
        if !phrase.is_empty() {
            texte.push('\n');
            texte.push_str(&phrase);
        }
        Some(texte)
    }

    fn infobulle_sans_etiquette(&self, source: &Contenu, entree: &Entree) -> String {
        if let Some(jeu) = source
            .fiche(&entree.nom)
            .and_then(|fiche| fiche.jeu.as_ref())
        {
            return format!("{}\n{}", jeu.nom, jeu.chemin.display());
        }
        let mut texte = entree.nom_affiche().into_owned();
        // À plat, le sous-dossier n'a pas sa place après le nom (R845). À la corbeille et dans les Récents, une
        // liste étroite ne dit plus où il est, ou était.
        let origine = entree.emplacement().map(|d| d.to_string_lossy());
        if let Some(dossier) = origine.or_else(|| dossier_montre(entree)) {
            texte.push('\n');
            texte.push_str(&dossier);
        }
        if let Some(branche) = source.fiche(&entree.nom).and_then(branche_montree) {
            texte.push_str("\nBranche : ");
            texte.push_str(&branche);
        }
        if let Some(recent) = &entree.recent {
            let (jour, heure) = (date_courte(&recent.ouvert), heure_courte(&recent.ouvert));
            texte.push_str(&format!("\nOuvert le {jour} à {heure}"));
            let etat = source.fiche(&entree.nom).map(|fiche| fiche.etat);
            if etat == Some(EtatDeFiche::TelQuel) {
                texte.push_str("\nNon vérifié");
            }
        }
        texte
    }

    /// Les comptes que montrent les dossiers de cette plage : la mémoire ne les oublie pas.
    pub fn comptes_a_garder(&self, plage: Range<usize>) -> HashSet<u64> {
        let source = self.source.borrow();
        let entrees = source.entrees();
        (plage.filter_map(|i| entrees.get(i)))
            .map(|e| self.compte_montre(e).0)
            .collect()
    }

    /// Le compte qui se montre pour ce dossier, avec sa clé : le sien ; tant qu'il n'est pas arrivé, celui
    /// d'avant la bascule des cachés (R899).
    fn compte_montre(&self, e: &Entree) -> (u64, Option<u64>) {
        let voulue = cle_du_compte(self.empreinte, e);
        let autre = cle_de_l_autre_compte(voulue);
        let garde = |cle| self.comptes.get(cle).map(|&compte| (cle, compte));
        garde(voulue)
            .or_else(|| garde(autre))
            .unwrap_or((voulue, None))
    }

    /// La ligne de ce rang dans les entrées.
    pub fn ligne(&self, i: usize) -> Option<LigneUi> {
        let source = self.source.borrow();
        let e = source.entrees().get(i)?;
        let image = self.image_de(&source, e).cloned();
        let pictos = if self.format.miniatures {
            &self.fins
        } else {
            &self.pictos
        };
        let etiquette = self.etiquettes.get(&e.nom);
        let difference = self.differences.de(&e.nom);
        // Le texte de l'interface : le nom réel n'est jamais celui-ci.
        let nom = e.nom_affiche();
        let fiche = source.fiche(&e.nom);
        let etat = fiche.map(|fiche| fiche.etat).unwrap_or_default();
        // Dans les Récents, une colonne le dit.
        let dossier = dossier_montre(e).filter(|_| e.recent.is_none());
        let (sous_dossier, dernier_dossier) = match &dossier {
            Some(d) if Path::new(&e.nom).is_absolute() => couper_le_chemin(d).unwrap_or(("", d)),
            Some(d) => (&**d, ""),
            None => ("", ""),
        };
        Some(LigneUi {
            nom: fiche.map_or(nom.as_ref(), |fiche| &fiche.nom).into(),
            etat: etat.dit().into(),
            absente: etat == EtatDeFiche::Introuvable,
            sous_dossier: sous_dossier.into(),
            dernier_dossier: dernier_dossier.into(),
            famille: famille_ui(famille_de(&nom, e.est_dossier)),
            picto: pictos
                .get(picto_de(&nom, e.est_dossier))
                .cloned()
                .unwrap_or_default(),
            a_image: image.is_some(),
            image: image.unwrap_or_default(),
            origine: (e.emplacement())
                .map_or_else(SharedString::new, |d| d.to_string_lossy().as_ref().into()),
            modifie: match (&e.jete, &e.recent) {
                (Some(jete), _) => date_courte(&jete.supprime).into(),
                (None, Some(recent)) => {
                    date_d_ouverture(&recent.ouvert, jour::aujourd_hui()).into()
                }
                (None, None) => {
                    date_a_comparer(&e.modifie, e.modifie_ms, difference.precision()).into()
                }
            },
            r#type: self.type_de(e.nom_seul(), e.est_dossier).into(),
            taille: self.taille_de(e).into(),
            choisie: source.selection.est_choisi(&e.nom),
            curseur: source.selection.est_curseur(&e.nom),
            difference: difference.numero(),
            note: difference.note().into(),
            etiquette: etiquette.map_or(0, |couleur| couleur.numero()),
            nom_etiquette: etiquette.map_or("", |couleur| couleur.libelle()).into(),
            // Le chantier n'est jamais pris quand Slint demande une ligne (il ne dessine rien en
            // travaillant) ; s'il l'était, la ligne se montrerait non coupée, jusqu'au
            // `Suite::Coupes` qui la redessine.
            coupee: self.est_coupe(e),
            cachee: attr::est_cache(e.attributs),
        })
    }

    fn est_coupe(&self, e: &Entree) -> bool {
        let coupe = match (&self.ailleurs, &e.ailleurs) {
            (Some(dossier), Some(la)) => avec_chantier(|c| c.est_coupe_la_bas(dossier, &la.nom)),
            _ => (self.chemin_de(e)).and_then(|chemin| avec_chantier(|c| c.est_coupe(&chemin))),
        };
        coupe.unwrap_or_default()
    }

    /// Le type de l'élément `nom` : celui de la table, sinon celui de Windows (vide tant qu'il
    /// est lu).
    pub fn type_de(&self, nom: &OsStr, est_dossier: bool) -> String {
        if let Some(type_connu) = nom_de_type(&nom.to_string_lossy(), est_dossier) {
            return type_connu.to_owned();
        }
        let Some(ext) = extension(nom) else {
            return "Fichier".to_owned();
        };
        match self.types.get(&ext) {
            Some(Some(nom)) => nom.clone(),
            Some(None) => format!("Fichier {}", ext.to_uppercase()),
            None => String::new(),
        }
    }

    /// La taille ; pour un dossier dont elle n'est pas connue, le nombre de ses éléments, une fois compté.
    fn taille_de(&self, e: &Entree) -> String {
        match e.taille_connue() {
            Some(taille) => taille_lisible(taille),
            None => (self.compte_montre(e).1).map_or_else(String::new, contenu_lisible),
        }
    }
}

/// Le modèle des cellules : il construit la ligne d'une cellule quand Slint la demande.
pub(super) struct ModeleListe {
    pub donnees: RefCell<Donnees>,
    pub notify: ModelNotify,
}

impl Model for ModeleListe {
    type Data = CelluleUi;

    fn row_count(&self) -> usize {
        self.donnees.borrow().reserve.taille()
    }

    fn row_data(&self, i: usize) -> Option<CelluleUi> {
        self.donnees.borrow().cellule(i)
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

#[cfg(test)]
mod tests;
