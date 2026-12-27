//! Les miniatures d'une liste distante : celles d'un téléphone, pour les seules lignes qui se voient, une fois le défilement
//! arrêté, et jamais pendant une copie. Un serveur n'en a pas : ses fichiers ne se lisent que sur un geste (R2217).

use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use recif_core::distant::LieuDistant;
use slint::{Timer, TimerMode};

use super::modele::Donnees;
use super::vignettes::Format;
use super::{Liste, ReponseListe};
use crate::ailleurs::est_occupe;
use crate::ailleurs::vignettes::{Vignettes, Voulue, en_a_une};

/// Rien n'a défilé depuis ce temps : les miniatures se demandent.
const APRES_LE_DEFILEMENT: Duration = Duration::from_millis(150);

/// Ce que la vue montre d'un téléphone.
#[derive(Clone, PartialEq)]
struct Montree {
    lieu: LieuDistant,
    rangs: Range<usize>,
    format: Format,
}

pub(super) struct VignettesDAilleurs {
    service: Vignettes,
    montree: Option<Montree>,
    generation: u64,
    /// La fenêtre de la liste se voit.
    visible: bool,
    /// La vue dont les miniatures se sont perdues et ont été redemandées, tant qu'aucune n'est venue.
    perdue: Option<Montree>,
    /// Armé depuis le dernier défilement.
    tir: Timer,
}

impl VignettesDAilleurs {
    pub fn nouvelles(service: Vignettes) -> Self {
        Self {
            service,
            montree: None,
            generation: 0,
            visible: true,
            perdue: None,
            tir: Timer::default(),
        }
    }

    /// La liste montre un autre lieu, défile, sa fenêtre se cache, ou le téléphone est pris.
    pub fn arreter(&mut self) {
        if self.montree.take().is_some() {
            self.tir.stop();
            self.service.arreter();
        }
    }
}

impl Liste {
    /// Ce que montre la vue, si elle se voit et que c'est un téléphone libre.
    fn montree_ailleurs(&self, d: &Donnees) -> Option<Montree> {
        if !self.d_ailleurs.visible {
            return None;
        }
        let lieu = d.lieu_distant()?;
        if !lieu.hote.est_un_telephone() || est_occupe(&lieu.hote) {
            return None;
        }
        Some(Montree {
            lieu: lieu.clone(),
            rangs: self.plage_large(d).0,
            format: d.format,
        })
    }

    /// Celles qui manquent aux lignes qui se voient, de haut en bas.
    fn vignettes_qui_manquent(&self, d: &mut Donnees, montree: &Montree) -> Vec<Voulue> {
        let source = d.source.clone();
        let source = source.borrow();
        let visibles = source.entrees().get(montree.rangs.clone());
        let mut manquent = Vec::new();
        for e in visibles.unwrap_or_default() {
            let Some(element) = e.ailleurs.as_deref().filter(|element| en_a_une(element)) else {
                continue;
            };
            if let Some(image) = d.image_a_demander(&source, e) {
                manquent.push(Voulue {
                    cle: image.cle,
                    lieu: montree.lieu.joindre(&element.nom),
                    taille: element.etat.taille,
                    modifie: element.etat.modifie,
                    cote_px: image.taille_px,
                });
            }
        }
        manquent
    }

    /// La vue, ou ce qu'elle montre, a pu changer.
    pub(super) fn suivre_les_vignettes_d_ailleurs(&mut self) {
        let modele = Rc::clone(&self.modele);
        let mut d = modele.donnees.borrow_mut();
        let Some(montree) = self.montree_ailleurs(&d) else {
            return self.arreter_les_vignettes_d_ailleurs();
        };
        let manquent = self.vignettes_qui_manquent(&mut d, &montree);
        let en_attente = &self.demandes.en_attente;
        let toutes_en_route = (manquent.iter()).all(|voulue| en_attente.contains(&voulue.cle));
        if self.d_ailleurs.montree.as_ref() == Some(&montree)
            && (self.d_ailleurs.tir.running() || toutes_en_route)
        {
            return;
        }
        self.arreter_les_vignettes_d_ailleurs();
        if manquent.is_empty() {
            return;
        }
        self.d_ailleurs.montree = Some(montree);
        let poste = self.poste.clone();
        (self.d_ailleurs.tir).start(TimerMode::SingleShot, APRES_LE_DEFILEMENT, move || {
            poste(ReponseListe::DefilementFini);
        });
    }

    /// Le défilement est arrêté : ce qui manque part.
    pub(super) fn demander_les_vignettes_d_ailleurs(&mut self) {
        let modele = Rc::clone(&self.modele);
        let mut d = modele.donnees.borrow_mut();
        let montree = self.montree_ailleurs(&d);
        if montree.is_none() || montree != self.d_ailleurs.montree {
            drop(d);
            return self.suivre_les_vignettes_d_ailleurs();
        }
        let manquent = montree.map(|montree| self.vignettes_qui_manquent(&mut d, &montree));
        let manquent = manquent.unwrap_or_default();
        self.demandes
            .en_attente
            .extend(manquent.iter().map(|v| v.cle));
        self.d_ailleurs.generation = self.d_ailleurs.service.demander(manquent);
    }

    /// Le téléphone n'est plus joint : elles se redemandent, une fois ; ensuite, la prochaine vue le fera.
    pub(super) fn perdre_les_vignettes_d_ailleurs(&mut self, generation: u64) {
        if self.d_ailleurs.generation != generation || self.d_ailleurs.montree.is_none() {
            return;
        }
        self.demandes.en_attente.clear();
        if self.d_ailleurs.perdue != self.d_ailleurs.montree {
            self.d_ailleurs.perdue = self.d_ailleurs.montree.clone();
            self.arreter_les_vignettes_d_ailleurs();
            self.suivre_les_vignettes_d_ailleurs();
        }
    }

    /// Une miniature est arrivée : le téléphone répond, et la prochaine coupure se reprendra aussi (R2730).
    pub(super) fn noter_une_miniature(&mut self) {
        self.d_ailleurs.perdue = None;
    }

    /// Sa fenêtre se voit, ou non : cachée, rien ne se lit pour elle.
    pub fn se_voit(&mut self, oui: bool) {
        self.d_ailleurs.visible = oui;
        self.suivre_les_vignettes_d_ailleurs();
    }

    pub(super) fn arreter_les_vignettes_d_ailleurs(&mut self) {
        if self.d_ailleurs.montree.is_some() {
            self.d_ailleurs.arreter();
            self.demandes.en_attente.clear();
        }
    }

    /// Une opération commence ou finit chez un hôte.
    pub fn suivre_les_hotes_occupes(&mut self) {
        self.suivre_les_vignettes_d_ailleurs();
    }
}
