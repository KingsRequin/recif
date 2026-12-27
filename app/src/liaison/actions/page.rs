//! Les gestes sur les fiches d'une page (R1201) : ils ne changent que la page, jamais le disque. Les pages les
//! font, puis le journal du chantier les retient pour Ctrl+Z, à leur place parmi les opérations.

use std::path::{Path, PathBuf};

use recif_core::disposition::Cote;
use recif_core::format::{accorder, elements};
use recif_core::grille::Sens;
use recif_core::magasins::releve::Releve;
use recif_core::pages::{Defait, GesteDePage, IdPage, Pages, Pas};

use super::rafraichir_les_actions;
use crate::actions::Action;
use crate::actions::chantier::{Suite, agir_au_chantier};
use crate::contenu::EtatDeFiche;
use crate::exterieur::Programme;
use crate::liaison::avis::GesteDit;
use crate::liaison::depot::Rangement;
use crate::liaison::recents::rendre_aux_recents;
use crate::liaison::{Liaison, a_chaque_fenetre};
use crate::maj;
use crate::pages::{self, PAS_ENCORE_LUES, PasEncoreLues};
use crate::reglages::cibles::Retire;

const PAGE_PARTIE: &str = "Cette page n'existe plus : rien à y annuler.";
const AJOUTS_PARTIS: &str =
    "Rien à retirer : ce qui avait été ajouté a quitté la page, ou a changé de place.";
const PAGE_REMPLIE: &str = "La page créée réunit maintenant d'autres éléments : elle reste. \
     Un clic droit sur elle, à gauche, permet de la supprimer.";
const FICHE_PARTIE: &str = "Son nom d'avant ne peut pas revenir : la fiche a quitté la page, \
     ou son élément a changé de place.";
const JEU_PARTI: &str = "Rien à annuler : le jeu a quitté la page entre-temps.";
const DEJA_FAIT: &str = "Rien à annuler : la page est déjà comme avant ce geste.";

/// Ctrl+Z, ou « Annuler » dans l'avis, défait `geste`. Tant que les pages ne se changent pas, il revient au
/// journal, à son `rang` ; s'il n'en reste rien à défaire, l'avis le dit.
pub(super) fn defaire(fenetre: u64, rang: u64, geste: GesteDePage) {
    if let GesteDePage::Recents(retrait) = &geste {
        // L'historique n'est pas une page : il se change même quand elles ne se lisent pas.
        rendre_aux_recents(fenetre, retrait.clone());
        a_chaque_fenetre(move |liaison| liaison.oublier_l_avis_de(&geste));
        return rafraichir_les_actions();
    }
    let d_un_jeu = matches!(geste, GesteDePage::Jeux(_));
    let defait = pages::changer(|pages| pages.defaire(geste.clone()));
    if defait.is_ok() {
        let geste = geste.clone();
        a_chaque_fenetre(move |liaison| liaison.oublier_l_avis_de(&geste));
    }
    let avis = match defait {
        Ok(Defait::Fait) => pages::non_retenu(),
        Ok(Defait::PagePartie) => Some(PAGE_PARTIE),
        Ok(Defait::FichePartie) if d_un_jeu => Some(JEU_PARTI),
        Ok(Defait::FichePartie) => Some(FICHE_PARTIE),
        Ok(Defait::AjoutsPartis) => Some(AJOUTS_PARTIS),
        Ok(Defait::PageRemplie) => Some(PAGE_REMPLIE),
        Ok(Defait::DejaFait) => Some(DEJA_FAIT),
        Err(PasEncoreLues) => {
            agir_au_chantier(move |c| {
                c.rendre_a_la_page(rang, geste);
                Vec::new()
            });
            Some(PAS_ENCORE_LUES)
        }
    };
    if let Some(texte) = avis {
        let texte = texte.to_owned();
        agir_au_chantier(move |_| vec![Suite::Avis { fenetre, texte }]);
    }
    rafraichir_les_actions();
}

/// Ce qu'un geste a changé aux pages, et l'avis à en dire. Changé, l'avis a son « Annuler ».
pub(in crate::liaison) struct Change {
    pub geste: Option<GesteDePage>,
    pub avis: Option<String>,
}

impl Change {
    /// Rien n'a changé, et `avis` dit pourquoi.
    pub fn rien(avis: impl Into<String>) -> Self {
        Self {
            geste: None,
            avis: Some(avis.into()),
        }
    }

    /// `avis` dit `geste` ; si rien n'a changé, rien ne se dit.
    pub fn dit(geste: Option<GesteDePage>, avis: String) -> Self {
        Self {
            avis: geste.is_some().then_some(avis),
            geste,
        }
    }

    /// Un geste qui se voit : sans avis.
    pub fn sans_avis(geste: Option<GesteDePage>) -> Self {
        Self { geste, avis: None }
    }
}

/// Le pas que fait une flèche. Dans une seule colonne, ← et → ne mènent nulle part, comme sans Alt+Maj (R812).
fn pas_de(sens: Sens, colonnes: usize) -> Option<Pas> {
    match sens {
        Sens::Haut => Some(Pas::RangeeAvant),
        Sens::Bas => Some(Pas::RangeeApres),
        Sens::Gauche | Sens::Droite if colonnes <= 1 => None,
        Sens::Gauche => Some(Pas::Avant),
        Sens::Droite => Some(Pas::Apres),
    }
}

/// Les chemins des fiches de `page`, dans l'ordre où elle les montre, jeux masqués compris.
pub(in crate::liaison) fn ordre_montre(
    pages: &Pages,
    page: &IdPage,
    releve: &Releve,
) -> Vec<PathBuf> {
    if *page == IdPage::jeux() {
        return (pages.jeux(releve).into_iter())
            .map(|jeu| jeu.chemin)
            .collect();
    }
    let elements = pages.page(page).map(|page| page.elements.as_slice());
    let elements = elements.unwrap_or_default().iter();
    elements.map(|element| element.chemin.clone()).collect()
}

/// `tenue` : au clavier, vrai si la touche l'était depuis le pas d'avant, et les deux se défont ensemble.
fn ranger(
    pages: &mut Pages,
    releve: &Releve,
    rangement: &Rangement,
    tenue: Option<bool>,
) -> Option<GesteDePage> {
    let Rangement {
        page,
        fiches,
        devant,
    } = rangement;
    if *page == IdPage::jeux() {
        let ordre = pages.ranger_les_jeux(releve, fiches, devant.as_deref(), tenue);
        return ordre.map(GesteDePage::Jeux);
    }
    let elements = &pages.page(page)?.elements;
    let vers = match devant {
        Some(devant) => elements.iter().position(|e| e.chemin == *devant)?,
        None => elements.len(),
    };
    let ordre = match tenue {
        Some(tenue) => pages.avancer(page, fiches, vers, tenue),
        None => pages.deplacer(page, fiches, vers),
    };
    ordre.map(GesteDePage::Ordre)
}

impl Liaison {
    /// Suppr et Maj+Suppr : les fiches choisies quittent la page, sans boîte de confirmation ; l'avis offre
    /// de les rendre.
    pub(in crate::liaison) fn retirer_de_la_page(&mut self) {
        if self.nav.panneau().montre_les_jeux() {
            return self.ecarter_les_jeux();
        }
        let Some(page) = self.nav.panneau().page_de_la_liste().cloned() else {
            return;
        };
        let chemins = self.chemins_choisis();
        let combien = chemins.len();
        let retires = accorder(combien as u64, "retiré", "retirés");
        let avis = format!("{} {retires} de la page.", elements(combien));
        self.changer_la_page(move |pages| {
            let retrait = pages.retirer(&page, &chemins);
            Change::dit(retrait.map(GesteDePage::Retrait), avis)
        });
    }

    /// Des fiches lâchées sur leur propre page y prennent leur nouvelle place.
    pub(in crate::liaison) fn ranger_la_page(&mut self, rangement: &Rangement) {
        let releve = self.nav.panneau().releve_des_jeux();
        self.changer_la_page(|pages| Change::sans_avis(ranger(pages, &releve, rangement, None)));
    }

    /// Alt+Maj et une flèche : les fiches choisies passent leur voisine, ou une rangée, et restent en vue. Les pas
    /// d'une touche `tenue` se défont ensemble.
    pub(in crate::liaison) fn ranger_au_clavier(&mut self, sens: Sens, tenue: bool) {
        let (grille, _) = self.rangees();
        let (Some(page), Some(pas)) = (
            self.nav.panneau().page_de_la_liste().cloned(),
            pas_de(sens, grille.colonnes()),
        ) else {
            return;
        };
        // La liste peut être filtrée : la voisine est celle que l'on voit, à son vrai rang dans la page.
        let montrees: Vec<PathBuf> = {
            let contenu = self.nav.panneau().contenu();
            let noms = contenu.entrees().iter().map(|e| &e.nom);
            noms.map(PathBuf::from).collect()
        };
        let chemins = self.chemins_choisis();
        let choisies: Vec<usize> = (0..montrees.len())
            .filter(|&rang| chemins.contains(&montrees[rang]))
            .collect();
        let Some(vers) = pas.vers(&choisies, montrees.len(), grille.colonnes()) else {
            return;
        };
        let releve = self.nav.panneau().releve_des_jeux();
        self.changer_la_page(|pages| {
            // Après la dernière que l'on voit, il peut en rester d'autres.
            let devant = montrees.get(vers).cloned().or_else(|| {
                let ordre = ordre_montre(pages, &page, &releve);
                let derniere = ordre.iter().position(|c| Some(c) == montrees.last())?;
                ordre.get(derniere + 1).cloned()
            });
            let rangement = Rangement {
                page,
                fiches: chemins,
                devant,
            };
            Change::sans_avis(ranger(pages, &releve, &rangement, Some(tenue)))
        });
        let curseur = {
            let contenu = self.nav.panneau().contenu();
            contenu.selection.curseur(contenu.entrees())
        };
        if let (Some(rang), Some(ui)) = (curseur, self.ui.upgrade()) {
            self.montrer_la_ligne(&ui, self.nav.actif(), rang);
        }
    }

    /// Le nom affiché de la fiche de `chemin` change ; vide, le vrai revient.
    pub(in crate::liaison) fn nommer_la_fiche(&mut self, page: &IdPage, chemin: &Path, nom: &str) {
        let releve = self.nav.panneau().releve_des_jeux();
        self.changer_la_page(|pages| {
            Change::sans_avis(if *page == IdPage::jeux() {
                let nom = pages.nommer_un_jeu(&releve, chemin, nom);
                nom.map(GesteDePage::Jeux)
            } else {
                pages.nommer(page, chemin, nom).map(GesteDePage::Nom)
            })
        });
    }

    /// Fait `changer`, que Ctrl+Z défera, et dit son avis. Refusé, il le dit à chaque fois ; ce qui l'empêche
    /// seulement de durer se dit une fois.
    pub(in crate::liaison) fn changer_la_page(
        &mut self,
        changer: impl FnOnce(&mut Pages) -> Change,
    ) {
        let Ok(Change { geste, avis }) = pages::changer(changer) else {
            return self.dire(PAS_ENCORE_LUES.to_owned());
        };
        let Some(geste) = geste else {
            if let Some(avis) = avis {
                self.dire(avis);
            }
            return;
        };
        let note = geste.clone();
        agir_au_chantier(move |c| {
            c.noter_sur_la_page(note);
            Vec::new()
        });
        // Sans attendre le tour où toutes les fenêtres suivront : l'avis part quand le choix change.
        if self.nav.pages_changees() {
            self.montrer_les_panneaux();
        }
        let textes: Vec<&str> = (avis.as_deref().into_iter())
            .chain(pages::non_retenu())
            .collect();
        if !textes.is_empty() {
            self.dire(textes.join(" "));
        }
        if avis.is_some() {
            self.offrir_un_bouton(GesteDit::Page(geste));
        }
        rafraichir_les_actions();
    }

    /// Le bouton de l'avis. « Annuler » : le geste qu'il dit se défait, même si d'autres l'ont suivi.
    pub(in crate::liaison) fn agir_sur_l_avis(&mut self) {
        let geste = self.avis.as_ref().and_then(|avis| avis.geste.clone());
        let numero = self.numero;
        match geste {
            Some(GesteDit::Page(geste)) => {
                agir_au_chantier(move |c| c.annuler_sur_la_page(numero, geste));
            }
            Some(GesteDit::Etiquettes(retrait)) => {
                agir_au_chantier(move |c| c.annuler_sur_les_etiquettes(numero, retrait));
            }
            Some(GesteDit::Operation(rang)) => {
                agir_au_chantier(move |c| c.annuler_l_operation(numero, rang));
            }
            Some(GesteDit::Favoris(retires)) => {
                self.oublier_l_avis();
                retires.iter().rev().for_each(Retire::remettre);
            }
            Some(GesteDit::Journaux(journaux)) => self.lancer_programme(journaux),
            Some(GesteDit::Question) => self.annuler_la_question(),
            Some(GesteDit::Nouveautes(version)) => {
                self.lancer_programme(Programme::Adresse(maj::nouveautes(version)));
            }
            None => {}
        }
    }

    /// Vrai si `action` irait vers l'élément choisi, qui n'est pas là : rien ne part, et l'avis dit pourquoi.
    pub(super) fn vise_un_absent(&mut self, action: Action) -> bool {
        let vers_l_element = match action {
            Action::OuvrirNouvelOnglet
            | Action::OuvrirEnFace
            | Action::OuvrirAvec
            | Action::OuvrirEmplacement
            | Action::ClaudeCode
            | Action::Codex
            | Action::Terminal
            | Action::VsCode
            | Action::Proprietes
            | Action::Compresser
            | Action::ExtraireIci
            | Action::Etiqueter
            | Action::TrouverLesDoublons
            | Action::EpinglerAuxFavoris
            | Action::AjouterALaSoundboard => true,
            // `ouvrir_element` et `plus_d_options` y veillent, pour la souris aussi.
            Action::Ouvrir
            | Action::PlusDOptions
            | Action::Couper
            | Action::Copier
            | Action::CopierEnFace
            | Action::DeplacerEnFace
            | Action::Coller
            | Action::Renommer
            | Action::RenommerEnLot
            | Action::ComparerEnProfondeur
            | Action::ToutLire
            | Action::Supprimer
            | Action::SupprimerDefinitivement
            | Action::NouveauDossier
            | Action::NouveauFichier
            | Action::Annuler
            | Action::Restaurer
            | Action::ViderLaCorbeille
            | Action::EffacerLesRecents
            | Action::Remontrer
            | Action::MontrerLesMasques
            | Action::TrierLesJeux
            | Action::AjouterUnJeu
            // `lancer_le_jeu` y veille, pour la souris aussi. Les réglages d'un jeu ne le lisent pas.
            | Action::LancerLeJeu
            | Action::OuvrirLesSauvegardes
            | Action::ChoisirLeProgramme
            | Action::ChoisirLesSauvegardes
            | Action::ChoisirUneImage
            // Une fiche introuvable va aussi bien sur une autre page.
            | Action::AjouterAUnePage
            | Action::RetirerDesFavoris
            | Action::CopierChemin => false,
        };
        vers_l_element && self.dire_l_absent_choisi()
    }

    /// Le dossier de la fiche `rang` de ce côté, si un assistant peut s'y ouvrir : elle est là.
    pub(in crate::liaison) fn dossier_de_la_fiche(
        &self,
        cote: Cote,
        rang: usize,
    ) -> Option<PathBuf> {
        let contenu = self.nav.rangee(cote)?.panneau().contenu();
        let entree = contenu.entrees().get(rang).filter(|e| e.est_dossier)?;
        let fiche = contenu.fiche(&entree.nom)?;
        (fiche.etat == EtatDeFiche::Presente).then(|| PathBuf::from(&entree.nom))
    }

    /// Vrai, et l'avis dit pourquoi, si l'élément choisi seul n'est pas là.
    pub(in crate::liaison) fn dire_l_absent_choisi(&mut self) -> bool {
        let choisi = {
            let contenu = self.nav.panneau().contenu();
            contenu.selection.seul_choisi(contenu.entrees())
        };
        choisi.is_some_and(|i| self.dire_l_absent(i))
    }

    /// Vrai, et l'avis dit pourquoi, si l'élément `i` d'une page n'est pas là, ou que son disque ne l'a pas
    /// encore dit : l'onglet ne part pas vers un dossier mort, ni un programme vers un disque muet.
    pub(in crate::liaison) fn dire_l_absent(&mut self, i: usize) -> bool {
        let absent = {
            let contenu = self.nav.panneau().contenu();
            let entree = contenu.entrees().get(i);
            entree.and_then(|entree| contenu.pourquoi_absent(&entree.nom))
        };
        let est_absent = absent.is_some();
        if let Some(texte) = absent {
            self.dire(texte);
        }
        est_absent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dans_une_colonne_les_fleches_de_cote_ne_rangent_pas() {
        for (sens, une, deux) in [
            (Sens::Haut, Some(Pas::RangeeAvant), Some(Pas::RangeeAvant)),
            (Sens::Bas, Some(Pas::RangeeApres), Some(Pas::RangeeApres)),
            (Sens::Gauche, None, Some(Pas::Avant)),
            (Sens::Droite, None, Some(Pas::Apres)),
        ] {
            assert_eq!((pas_de(sens, 1), pas_de(sens, 2)), (une, deux));
        }
    }
}
