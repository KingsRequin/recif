//! Un lien du Markdown cliqué (R387, R393) et « Aller à la cible » d'un raccourci (R399), suivis
//! par le même chemin : un ouvrier regarde où ils mènent, puis la fenêtre y va.

use std::path::{Path, PathBuf};
use std::time::Instant;

use recif_core::apercu::Sujet;
use recif_core::chemin::meme_chemin;
use recif_core::citation::citer;
use recif_core::entree::attr;

use super::{Liaison, agir};
use crate::apercu::Lu;
use crate::apercu::lien::{
    SuiteDuLien, suite_de_la_cible, suite_du_lien, suite_du_lien_d_ailleurs,
};
use crate::caches;
use crate::incidents::{signaler, sur_la_boucle};
use crate::ouvriers::{self, nouvelle_generation};

/// Un lien cliqué, le temps de chercher sa cible sur le disque.
pub(super) struct LienSuivi {
    generation: u64,
    /// Le Markdown où il est écrit, ou le raccourci : un autre sujet entre-temps, et le lien est
    /// laissé.
    document: PathBuf,
    /// Le moment du clic : un choix fait depuis dans la liste l'emporte.
    clic: Instant,
}

impl Liaison {
    /// Un lien du Markdown montré est cliqué.
    pub(super) fn suivre_le_lien(&mut self, lien: String) {
        let sujet = &self.apercu.etat().sujet;
        let d_ailleurs =
            matches!(sujet, Sujet::Fichier { element, .. } if element.ailleurs.is_some());
        self.chercher_la_suite(move |document| match d_ailleurs {
            true => suite_du_lien_d_ailleurs(document, &lien),
            false => suite_du_lien(document, &lien),
        });
    }

    /// « Aller à la cible » du raccourci montré (R399).
    pub(super) fn aller_a_la_cible(&mut self) {
        if let Some(Ok(Lu::Raccourci(raccourci))) = &self.apercu.etat().lu {
            let raccourci = raccourci.clone();
            self.chercher_la_suite(move |_| suite_de_la_cible(&raccourci));
        }
    }

    /// Un ouvrier fait `chercher`, à qui est donné le fichier montré, pour savoir où mène son
    /// lien : le disque peut être lent, ou absent ([`Self::finir_le_lien`]).
    fn chercher_la_suite(
        &mut self,
        chercher: impl FnOnce(&Path) -> Option<SuiteDuLien> + Send + 'static,
    ) {
        let Sujet::Fichier { element, .. } = &self.apercu.etat().sujet else {
            return;
        };
        let (numero, generation) = (self.numero, nouvelle_generation());
        let document = element.chemin.clone();
        self.panneau_apercu.lien = Some(LienSuivi {
            generation,
            document: document.clone(),
            clic: Instant::now(),
        });
        let lancement = ouvriers::lancer("lien", move || {
            let suite = chercher(&document);
            sur_la_boucle(
                || "la suite d'un lien",
                move || {
                    agir(numero, move |liaison| {
                        liaison.finir_le_lien(generation, suite)
                    })
                },
            );
        });
        if let Err(e) = lancement {
            self.panneau_apercu.lien = None;
            signaler(format_args!("Le fil d'un lien n'a pas pu naître : {e}"));
        }
    }

    /// La cible du lien est connue : une adresse web ou un document s'ouvre par l'extérieur ;
    /// tout autre fichier se montre dans la liste, jamais lancé ; un lien cassé le dit sans
    /// changer de dossier (R387, R393).
    fn finir_le_lien(&mut self, generation: u64, suite: Option<SuiteDuLien>) {
        let Some(suivi) = self
            .panneau_apercu
            .lien
            .take_if(|lien| lien.generation == generation)
        else {
            return;
        };
        let Sujet::Fichier { element, .. } = &self.apercu.etat().sujet else {
            return;
        };
        if !meme_chemin(&element.chemin, &suivi.document) {
            return;
        }
        match suite {
            Some(SuiteDuLien::Lancer(programme)) => self.lancer_programme(programme),
            Some(SuiteDuLien::Montrer { chemin, attributs }) => {
                self.montrer_dans_la_liste(&chemin, attributs, suivi.clic);
            }
            Some(SuiteDuLien::Dire(avis)) => self.dire(avis),
            None => {}
        }
    }

    /// Choisit `chemin` dans la liste, dans son dossier ; la vue en grand, qui la couvre, se
    /// ferme. Un choix fait dans la liste depuis `clic` l'emporte. Une racine (`D:\`), qu'aucune
    /// liste ne contient, s'ouvre. Un élément que la liste ne montre pas (ses `attributs`) ne peut pas se
    /// choisir : un avis le dit, dans son dossier.
    fn montrer_dans_la_liste(&mut self, chemin: &Path, attributs: u32, clic: Instant) {
        self.fermer_en_grand();
        let Some(dossier) = chemin.parent() else {
            self.faire(|nav| nav.aller(chemin));
            return;
        };
        let montre = self.nav.panneau().dossier();
        if !montre.is_some_and(|montre| meme_chemin(dossier, montre)) {
            self.faire(|nav| nav.aller(dossier));
        }
        if !attr::est_montre(attributs, caches::montres()) {
            let nom = chemin.file_name().unwrap_or(chemin.as_os_str());
            let nom = citer(&nom.to_string_lossy());
            self.dire(format!("{nom} est caché : la liste ne le montre pas."));
            return;
        }
        self.choisir_a_l_arrivee(&[chemin.to_path_buf()], false, clic);
    }
}
