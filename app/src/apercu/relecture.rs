//! La relecture du sujet montré quand il change sur le disque (R307, R314) : une lecture à la fois,
//! une seule retenue, sans rien effacer de ce qui est montré.

use std::path::Path;

use recif_core::apercu::{Genre, Sujet};

use super::Apercu;
use super::demandes::Sorte;

impl Apercu {
    /// Le sujet montré a changé sur le disque : son contenu se relit, une lecture à la fois.
    /// Si une lecture attend encore sa réponse, une seule relecture est retenue, quel que soit
    /// le nombre de changements, et part à cette réponse. Ce qui est montré reste jusqu'à la
    /// réponse de la relecture. Rien n'interrompt ce que le lecteur lit (R314) : une vidéo ne se relit
    /// pas, seules ses infos changent, mais celle qu'il n'a pas pu lire (sa copie n'est pas finie) se
    /// retente ; un son relit ses étiquettes et son onde. Une vidéo sans image en a peut-être une
    /// maintenant. La taille d'un dossier et l'onde d'un son sont de leur lecture.
    pub(super) fn relire(&mut self) {
        let lecture = &self.etat.lecture;
        let se_relit = self.etat.genre() != Some(Genre::Video) || lecture.echec().is_some();
        if !self.est_visible() || !se_relit {
            return;
        }
        if self.est_suspendu() {
            // À la fin de l'opération (R477).
            self.a_relire = true;
            return;
        }
        let attendues = [Sorte::Contenu, Sorte::Taille, Sorte::Onde];
        if attendues.into_iter().any(|s| self.voulues.attend(s)) {
            self.a_relire = true;
            return;
        }
        self.etat.sans_image &= self.etat.lecture.est_chargee();
        self.etat.lecture.retenter();
        self.revision += 1;
        self.demander();
    }

    /// « Fichiers cachés » a changé : un dossier montré compte autrement ses éléments.
    pub fn suivre_les_caches(&mut self) {
        if matches!(self.etat.sujet, Sujet::Dossier(_)) {
            self.relire();
        }
    }

    /// Une relecture retenue pendant une lecture part maintenant (R314).
    pub(super) fn relire_si_retenu(&mut self) {
        if std::mem::take(&mut self.a_relire) {
            self.relire();
        }
    }
}

/// Ce dont dépend la lecture d'un sujet : le chemin, dossier ou non, et le genre ; `None` sans
/// élément seul à lire. Deux sujets de même identité ne diffèrent que par ce que le disque peut changer
/// sous le même nom : la taille et la date (R307).
pub(super) fn identite(sujet: &Sujet) -> Option<(&Path, bool, Genre)> {
    match sujet {
        Sujet::Fichier { element, genre } => Some((&element.chemin, false, *genre)),
        Sujet::Dossier(element) => Some((&element.chemin, true, Genre::Autre)),
        Sujet::Rien | Sujet::Plusieurs(_) | Sujet::Absent { .. } => None,
    }
}
