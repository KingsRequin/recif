//! Le pont entre les deux panneaux : copier et déplacer en face (F7, F8, R616), ouvrir un dossier en
//! face (R621), échanger les deux (R618). La comparaison est dans `comparaison.rs`.

use std::path::Path;

use recif_core::depot::EffetsDepot;
use recif_sys::operations::Demande;
use recif_ui::Panneaux;
use slint::ComponentHandle;

use super::actions::possibles::{a_la_racine, est_muette, lecture_seule, montre_de};
use super::{Liaison, outils};
use crate::actions::chantier::{Depot, agir_au_chantier};
use crate::actions::{Action, Contexte, Montre, ligne};
use crate::{noms_jetes, recents};

impl Liaison {
    /// Vrai si l'autre panneau peut recevoir : il se voit, sur un autre dossier, lu sans erreur
    /// (R617), même s'il se relit.
    pub(super) fn en_face_pret(&self) -> bool {
        self.face_visible()
            .is_some_and(|face| self.nav.panneau().peut_envoyer_a(face))
    }

    /// Vrai si les deux panneaux qui se voient sont chez le même hôte distant.
    pub(super) fn meme_hote_en_face(&self) -> bool {
        let en_face = self.face_visible().and_then(|face| face.lieu_distant());
        let ici = self.nav.panneau().lieu_distant();
        ici.zip(en_face).is_some_and(|(a, b)| a.hote == b.hote)
    }

    /// Le pont suit les deux panneaux : ce qu'il peut envoyer, où, et la comparaison en cours.
    pub(super) fn suivre_le_pont(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            let face = self.face_visible();
            let en_face = face.map(montre_de).unwrap_or_default();
            let contexte = Contexte {
                choisis: self.nav.panneau().contenu().selection.bilan().0,
                dossiers_choisis: self.nav.panneau().contenu().selection.dossiers_choisis(),
                racine_en_face: face.is_some_and(a_la_racine),
                premier_niveau: self.premier_niveau_choisi(),
                en_face: self.en_face_pret(),
                montre: montre_de(self.nav.panneau()),
                montre_en_face: en_face,
                meme_hote: self.meme_hote_en_face(),
                lecture_seule: lecture_seule(self.nav.panneau()),
                lecture_seule_en_face: face.is_some_and(lecture_seule),
                muette: est_muette(Some(self.nav.panneau())),
                muette_en_face: est_muette(face),
                ..Contexte::default()
            };
            let nom = face.map(|face| match en_face {
                Montre::Partout => "Partout".to_owned(),
                Montre::Dossier
                | Montre::Page
                | Montre::Corbeille
                | Montre::Recents
                | Montre::Ailleurs
                | Montre::Docker => face.titre(),
            });
            let copie = ligne(Action::CopierEnFace, &contexte);
            let deplacement = ligne(Action::DeplacerEnFace, &contexte);
            let panneaux = ui.global::<Panneaux>();
            panneaux.set_peut_copier(copie.active);
            panneaux.set_refus_de_copier(copie.pourquoi.into());
            panneaux.set_peut_deplacer(deplacement.active);
            panneaux.set_refus_de_deplacer(deplacement.pourquoi.into());
            panneaux.set_refus_de_comparer(self.refus_de_comparer().into());
            panneaux.set_dossier_en_face(nom.unwrap_or_default().into());
        }
        self.suivre_la_comparaison();
        outils::profondeur::suivre_le_pont(self);
    }

    /// Copie ou déplace les éléments choisis dans le dossier d'en face, comme un dépôt. Tout se
    /// fige ici : ce qui change ensuite dans la fenêtre ne change rien à ce qui est parti.
    pub(super) fn envoyer_en_face(&mut self, effet: EffetsDepot) {
        let Some(face) = self.face_visible() else {
            return;
        };
        let deplacer = effet == EffetsDepot::DEPLACEMENT;
        if let Some(vers) = face.lieu_distant().cloned() {
            return match self.distants_choisis() {
                Some(distants) if deplacer => self.deplacer_la_bas(distants, vers),
                Some(_) => {}
                // F8 n'y est jamais allumé : rien ne quitte ce PC pour un lieu sans corbeille.
                None if deplacer => {}
                None => self.envoyer(self.chemins_des_cibles(), vers, self.origine()),
            };
        }
        let Some(dossier) = face.dossier().map(Path::to_path_buf) else {
            return;
        };
        if self.nav.panneau().ailleurs().is_some() {
            if let Some(distants) = self.distants_choisis() {
                match deplacer {
                    true => self.rapporter_pour_deplacer(distants, dossier),
                    false => self.rapporter(distants, dossier),
                }
            }
            return;
        }
        let (sources, panneau) = (self.chemins_des_cibles(), self.nav.panneau());
        let noms: Vec<_> = panneau.cibles().into_iter().map(|e| e.nom).collect();
        if let Some(refus) = panneau.refus_vers(&noms, face, effet) {
            self.dire(refus.to_string());
            return;
        }
        noms_jetes::retenir(&sources, &panneau.noms_perdus(&sources));
        if self.parmi_des_resultats() {
            self.agir_sur_des_resultats(match effet {
                EffetsDepot::DEPLACEMENT => Demande::Deplacer { sources, dossier },
                _ => Demande::Copier { sources, dossier },
            });
            return;
        }
        let depot = Depot {
            origine: self.origine(),
            sources,
            dossier,
            effet,
            fin: None,
            apres_le_glisse: false,
            d_ailleurs: false,
        };
        recents::noter_un_dossier(&depot.dossier);
        agir_au_chantier(move |c| c.deposer(depot));
    }

    /// « Ouvrir dans l'autre panneau » : le dossier choisi s'ouvre en face, le second panneau
    /// s'ouvrant s'il le faut. L'actif le reste, sauf si la fenêtre n'a la place que d'un : celui
    /// qui vient de s'ouvrir se montre alors (R671).
    pub(super) fn ouvrir_en_face(&mut self) {
        let Some(lieu) = self.lieu_choisi() else {
            return;
        };
        if !self.nav.double() {
            self.basculer_le_double();
        }
        let face = self.nav.actif().autre();
        let Some(rangee) = self.nav.rangee_mut(face) else {
            return;
        };
        rangee.aller_a(lieu);
        self.montrer_les_panneaux();
        if !self.se_montre(face) {
            self.activer_cote(face);
        }
    }

    /// « Échanger » : chaque panneau prend la place de l'autre avec tous ses onglets, et l'actif
    /// suit son dossier. Rien si le nom en cours est refusé (R150).
    pub(super) fn echanger(&mut self) {
        if self.face_visible().is_none() || !self.quitter_le_renommage() {
            return;
        }
        self.fermer_les_menus();
        self.nav.echanger();
        if let [Some(un), Some(deux)] = &self.vues {
            un.liste.echanger_la_memoire(&deux.liste);
        }
        self.echanger_la_comparaison();
        self.echanger_les_etiquettes();
        self.montrer_les_panneaux();
        if let Some(ui) = self.ui.upgrade() {
            ui.invoke_rendre_le_clavier();
        }
    }
}
