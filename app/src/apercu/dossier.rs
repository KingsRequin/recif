//! La fiche d'un dossier (R283), lue en deux temps (R395) : ses enfants directs et ses premières
//! images d'abord, montrés en quelques millisecondes, puis la taille de son arbre, qui peut
//! prendre une seconde. Une relecture garde la taille connue en attendant la nouvelle. Quand la liste sait
//! déjà la taille, d'Everything, elle se montre et l'arbre ne se parcourt pas.

use std::path::Path;

use recif_apercu::Echec;
use recif_apercu::dossier::{BORNE_DOSSIER, FicheDossier, enfants, parcourir};
use recif_core::apercu::{Info, Jeton, Sujet, dossiers_et_fichiers, taille_d_un_dossier};
use recif_core::format::taille_lisible;

use super::demandes::Sorte;
use super::{Apercu, Lu, Quoi, ReponseApercu};

/// La ligne Taille tant que l'arbre se parcourt ; elle garde sa place.
pub(super) const TAILLE_EN_CALCUL: &str = "Calcul en cours…";
/// La même quand l'arbre n'a pas pu se parcourir.
const TAILLE_INCONNUE: &str = "Inconnue";

/// Les enfants directs du dossier `chemin`.
pub(super) fn lire_les_enfants(
    chemin: &Path,
    voir_caches: bool,
    jeton: &Jeton,
) -> Result<Lu, Echec> {
    enfants(chemin, voir_caches, jeton).map(Lu::Dossier)
}

/// Le dossier `chemin`, avec la taille de son arbre.
pub(super) fn lire_l_arbre(chemin: &Path, voir_caches: bool, jeton: &Jeton) -> Result<Lu, Echec> {
    parcourir(chemin, voir_caches, BORNE_DOSSIER, jeton).map(Lu::Dossier)
}

impl Apercu {
    /// Les enfants du dossier montré viennent d'être lus : sa fiche, et la taille se demande.
    pub(super) fn suivre_le_dossier(&mut self) {
        if self.refaire_la_fiche() && self.taille_de_la_liste().is_none() {
            self.compter_la_taille();
        }
    }

    /// La liste vient d'apprendre la taille du dossier montré, ou de la perdre : elle se compte alors, si
    /// elle ne l'a pas encore été.
    pub(super) fn suivre_la_taille_du_dossier(&mut self) {
        let comptee = self.taille_du_dossier.is_some() || self.voulues.attend(Sorte::Taille);
        if self.refaire_la_fiche() && self.taille_de_la_liste().is_none() && !comptee {
            self.compter_la_taille();
        }
    }

    fn compter_la_taille(&mut self) {
        if let Some(demande) = self.demande(Quoi::Taille) {
            self.voulues.vouloir(demande);
            self.faire_lire();
        }
    }

    /// La taille du dossier montré, si la liste la connaît.
    fn taille_de_la_liste(&self) -> Option<String> {
        match &self.etat.sujet {
            Sujet::Dossier(element) if element.taille > 0 => Some(taille_lisible(element.taille)),
            _ => None,
        }
    }

    /// Refait la fiche du dossier montré ; faux s'il n'est pas lu.
    fn refaire_la_fiche(&mut self) -> bool {
        let Some(Ok(Lu::Dossier(fiche))) = &self.etat.lu else {
            return false;
        };
        let de_la_liste = self.taille_de_la_liste();
        let taille = de_la_liste.as_deref().or(self.taille_du_dossier.as_deref());
        self.lues = infos_du_dossier(fiche, taille);
        self.refaire_les_infos();
        true
    }

    /// L'arbre est parcouru : la fiche entière remplace la première. En échec (le dossier est
    /// parti entre-temps), la taille est inconnue. Une relecture retenue part maintenant (R314).
    pub(super) fn recevoir_la_taille(&mut self, reponse: ReponseApercu) -> bool {
        let entiere = match reponse.lu {
            Ok(Lu::Dossier(fiche)) => Some(fiche),
            _ => None,
        };
        self.taille_du_dossier = Some(entiere.as_ref().map_or_else(
            || TAILLE_INCONNUE.to_owned(),
            |f| taille_d_un_dossier(f.taille, f.partielle, BORNE_DOSSIER),
        ));
        if let (Some(Ok(Lu::Dossier(fiche))), Some(entiere)) = (&mut self.etat.lu, entiere) {
            *fiche = entiere;
        }
        self.refaire_la_fiche();
        self.suivre_les_illustrations();
        self.relire_si_retenu();
        true
    }
}

fn infos_du_dossier(fiche: &FicheDossier, taille: Option<&str>) -> Vec<Info> {
    vec![
        Info::new(
            "Contenu",
            dossiers_et_fichiers(fiche.dossiers, fiche.fichiers),
        ),
        Info::new("Taille", taille.unwrap_or(TAILLE_EN_CALCUL).to_owned()),
    ]
}
