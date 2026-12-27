//! Ce que la liste demande à ses ouvriers pour les lignes qui se voient : images, comptes et types.

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use recif_core::famille::nom_de_type;
use recif_core::vues::GenreVue;
use recif_sys::images::DemandeImage;
use slint::{ComponentHandle, TimerMode};

use super::calcul::{cle_du_compte, extension};
use super::vignettes::Format;
use super::{DemandeCompte, Liste, ReponseListe};
use crate::caches;
use crate::journal;
use crate::ouvriers::nouvelle_generation;

/// La taille des miniatures ne change plus depuis ce temps : leurs images se redemandent (R816).
const APRES_LE_DERNIER_CRAN: Duration = Duration::from_millis(150);

/// Ce que couvre une génération de demandes : la plage large, le dossier, et ce que la vue veut de ses
/// images.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Voulue {
    rangs: Range<usize>,
    dossier: Option<PathBuf>,
    format: Format,
}

/// Les images demandées pour la vue. Une génération par plage de lignes demandée : les
/// demandes des lignes sorties de la vue sont oubliées avant d'être faites.
#[derive(Debug, Default)]
pub(super) struct Demandes {
    generation: u64,
    voulue: Option<Voulue>,
    /// Les images demandées dans la génération en cours, pas encore arrivées.
    pub en_attente: HashSet<u64>,
}

impl Demandes {
    /// Ouvre une génération pour `voulue` (`None` : aucune, tout est oublié), sans image en
    /// attente ; rend son numéro, avant lequel les demandes pas encore faites sont à oublier.
    fn recommencer(&mut self, voulue: Option<Voulue>) -> u64 {
        self.generation = nouvelle_generation();
        self.voulue = voulue;
        self.en_attente.clear();
        self.generation
    }
}

impl Liste {
    /// La vue a demandé ses images depuis la dernière vidange.
    pub(super) fn a_demande(&self) -> bool {
        self.demandes.voulue.is_some()
    }

    /// Oublie les images demandées qui ne sont pas commencées.
    pub(super) fn oublier_les_demandes(&mut self) {
        let generation = self.demandes.recommencer(None);
        self.images.oublier_avant(generation);
    }

    /// Les miniatures changent de taille : leurs images attendent que celle-ci ne bouge plus. D'ici là,
    /// la mémoire montre celles d'une autre taille.
    pub(super) fn attendre_la_taille(&mut self) {
        self.oublier_les_demandes();
        let poste = self.poste.clone();
        self.tir
            .start(TimerMode::SingleShot, APRES_LE_DERNIER_CRAN, move || {
                poste(ReponseListe::TailleStable)
            });
    }

    /// L'échelle mesurée est celle de la fenêtre. Née à 1, celle-ci apprend l'échelle de son écran avant
    /// que la vue ne la dise ([`Liste::vue_changee`]) : une image demandée entre les deux serait à refaire.
    fn a_l_echelle_de_l_ecran(&self) -> bool {
        let echelle = self.ui.upgrade().map(|ui| ui.window().scale_factor());
        echelle.is_none_or(|echelle| (echelle - self.echelle).abs() < 0.001)
    }

    /// Demande ce qui manque aux lignes visibles et à leurs marges : images et, en Détails, comptes des
    /// dossiers et types inconnus de la table (R803), que les fiches écrivent aussi. Ailleurs, le type des
    /// seuls éléments choisis : l'aperçu l'écrit. Une autre plage ouvre une génération d'images : celles des
    /// lignes sorties de la vue, pas encore commencées, sont oubliées. Les files des comptes et des types
    /// sont remplacées par ce qui manque maintenant.
    pub(super) fn demander(&mut self) {
        let mut donnees = self.modele.donnees.borrow_mut();
        let d = &mut *donnees;
        let source = d.source.clone();
        let source = source.borrow();
        let entrees = source.entrees();
        let (vue, large) = self.plage_large(d);
        let en_details = self.vue.genre == GenreVue::Details;
        let types_montres = en_details || self.vue.genre == GenreVue::Fiches;
        let images_voulues = !self.tir.running() && self.a_l_echelle_de_l_ecran();
        let dossier = d.dossier().map(Path::to_path_buf);
        let voulue = Voulue {
            rangs: large.clone(),
            dossier: dossier.clone(),
            format: d.format,
        };
        if images_voulues && self.demandes.voulue.as_ref() != Some(&voulue) {
            let generation = self.demandes.recommencer(Some(voulue));
            self.images.oublier_avant(generation);
        }
        // Les files servent la dernière demande d'abord : la marge du dessus part la première, puis
        // celle du dessous, et la vue de bas en haut, pour que le haut de la vue arrive le premier.
        let ordre = (large.start..vue.start)
            .chain((vue.end..large.end).rev())
            .chain(vue.clone().rev());
        let mut comptes = Vec::new();
        let mut extensions = Vec::new();
        let mut vues = HashSet::new();
        let mut demandees = 0;
        for i in ordre {
            // La navigation change les entrées avant que `montrer` ne recalcule leurs places.
            let Some(e) = entrees.get(i) else {
                continue;
            };
            let chemin = || Some(dossier.as_ref()?.join(&e.nom));
            if images_voulues
                && let Some(image) = d.image_a_demander(&source, e)
                && let Some(chemin) = image.fichier.or_else(chemin)
                && self.demandes.en_attente.insert(image.cle)
            {
                demandees += 1;
                self.images.demander(DemandeImage {
                    generation: self.demandes.generation,
                    cle: image.cle,
                    chemin,
                    genre: image.genre,
                    taille_px: image.taille_px,
                });
            }
            // Rien d'autre ne se demande au disque pour l'élément d'une page qu'il n'a pas dit présent.
            if !source.est_present(&e.nom) {
                continue;
            }
            if e.est_dossier {
                let c = cle_du_compte(d.empreinte, e);
                // Un compte gardé qui se voit sert : il partira le dernier (LRU). Une taille connue prend sa
                // place.
                if en_details
                    && !d.comptes.toucher(c)
                    && e.taille_connue().is_none()
                    && let Some(chemin) = chemin()
                {
                    comptes.push(DemandeCompte {
                        cle: c,
                        chemin,
                        voir_caches: caches::montres(),
                    });
                }
                continue;
            }
            if (types_montres || source.selection.est_choisi(&e.nom))
                && nom_de_type(&e.nom_affiche(), false).is_none()
                && let Some(ext) = extension(e.nom_seul())
                && !d.types.contains_key(&ext)
                && vues.insert(ext.clone())
            {
                extensions.push(ext);
            }
        }
        if journal::detaille() && (demandees > 0 || !comptes.is_empty() || !extensions.is_empty()) {
            journal::debug(format_args!(
                "La liste demande {demandees} images, {} comptes, {} types",
                comptes.len(),
                extensions.len()
            ));
        }
        self.comptes.remplacer(comptes);
        self.types.remplacer(extensions);
        drop(source);
        drop(donnees);
        self.suivre_les_vignettes_d_ailleurs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recommencer_oublie_la_plage_et_les_attentes() {
        let voulue = |rangs| Voulue {
            rangs,
            dossier: Some(PathBuf::from(r"D:\Photos")),
            format: Format::default(),
        };
        let mut d = Demandes::default();
        let premiere = d.recommencer(Some(voulue(0..40)));
        d.en_attente.extend([1, 2, 3]);
        // Une autre plage : nouvelle génération, plus rien en attente.
        let seconde = d.recommencer(Some(voulue(20..60)));
        assert!(seconde > premiere);
        assert_eq!(d.voulue, Some(voulue(20..60)));
        assert!(d.en_attente.is_empty());
        // La vidange des 5 minutes : aucune plage ; la prochaine vue redemande tout.
        d.en_attente.insert(4);
        let vidange = d.recommencer(None);
        assert!(vidange > seconde);
        assert_eq!(d.generation, vidange);
        assert_eq!(d.voulue, None);
        assert!(d.en_attente.is_empty());
    }
}
