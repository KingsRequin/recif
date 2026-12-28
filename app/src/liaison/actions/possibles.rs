//! Ce que visent les actions dans l'onglet montré, et si elles peuvent se faire.

use std::path::PathBuf;

use recif_core::distant::CheminDistant;
use recif_core::historique::Lieu;
use recif_sys::disques::est_a_ce_pc;

use crate::actions::chantier::{Origine, avec_chantier};
use crate::actions::soundboard::SurUnSon;
use crate::actions::{Action, Contexte, Montre, ligne};
use crate::choix;
use crate::exterieur;
use crate::liaison::ailleurs::terminal::{assistants_de, refus_du_terminal};
use crate::liaison::{Liaison, corbeille, outils};
use crate::panneau::{GenreDEndroit, Panneau};
use crate::{pages, recents};

/// Ce que montre la liste de `panneau`.
pub(in crate::liaison) fn montre_de(panneau: &Panneau) -> Montre {
    if panneau.en_partout() {
        return Montre::Partout;
    }
    match panneau.genre() {
        GenreDEndroit::Dossier => Montre::Dossier,
        GenreDEndroit::Page => Montre::Page,
        GenreDEndroit::Corbeille => Montre::Corbeille,
        GenreDEndroit::Recents => Montre::Recents,
        GenreDEndroit::Ailleurs if panneau.docker().is_some() => Montre::Docker,
        GenreDEndroit::Ailleurs => Montre::Ailleurs,
    }
}

/// Vrai si `panneau` montre la racine d'un lieu distant.
pub(in crate::liaison) fn a_la_racine(panneau: &Panneau) -> bool {
    (panneau.lieu_distant()).is_some_and(|lieu| lieu.chemin == CheminDistant::racine())
}

/// Un serveur multimédia reste en lecture seule, y compris pendant sa connexion.
pub(in crate::liaison) fn lecture_seule(panneau: &Panneau) -> bool {
    panneau
        .ailleurs()
        .and_then(|a| a.hote())
        .is_some_and(|h| h.est_multimedia())
}

/// Vrai si ce panneau montre une liste d'avant le silence de son partage.
pub(in crate::liaison) fn est_muette(panneau: Option<&Panneau>) -> bool {
    panneau.is_some_and(|panneau| panneau.gardee().is_some())
}

impl Liaison {
    /// Vrai si le choix compte un dossier de la racine d'un lieu distant.
    pub(in crate::liaison) fn premier_niveau_choisi(&self) -> bool {
        a_la_racine(self.nav.panneau())
            && (self.distants_choisis()).is_some_and(|distants| distants.tiennent_a_la_racine())
    }

    /// Vrai si `action` peut se faire maintenant : pas de boîte ouverte, le
    /// renommage en cours validé (refusé, rien ne se fait : R150), et l'action active ici. Éteinte pour
    /// une raison qui ne se comprend pas seule, elle la dit.
    pub(in crate::liaison) fn peut_agir(&mut self, action: Action) -> bool {
        if self.boite.is_some() || !self.quitter_le_renommage() {
            return false;
        }
        let ligne = ligne(action, &self.contexte());
        if !ligne.pourquoi.is_empty() {
            self.dire(format!("{}.", ligne.pourquoi));
        }
        ligne.active
    }

    /// D'où part un geste fait maintenant sur ce que montre le panneau actif, pour le chantier.
    pub(in crate::liaison) fn origine(&self) -> Origine {
        Origine::de(self.numero, montre_de(self.nav.panneau()))
    }

    /// Les chemins des éléments choisis dans l'onglet montré, dans l'ordre de la liste.
    pub(in crate::liaison) fn chemins_choisis(&self) -> Vec<PathBuf> {
        self.choisis()
            .into_iter()
            .map(|(chemin, _)| chemin)
            .collect()
    }

    /// Le dossier choisi, seul, de ce PC ou d'ailleurs : où mène son ouverture.
    pub(in crate::liaison) fn lieu_choisi(&self) -> Option<Lieu> {
        let panneau = self.nav.panneau();
        if panneau.ailleurs().is_none() {
            return self.chemins_choisis().pop().map(Lieu::sur);
        }
        let contenu = panneau.contenu();
        let rang = contenu.selection.seul_choisi(contenu.entrees())?;
        panneau.dossier_distant_de(rang)
    }

    /// Les chemins de ce qui se copie, se déplace ou se supprime (voir [`Panneau::cibles`]).
    pub(in crate::liaison) fn chemins_des_cibles(&self) -> Vec<PathBuf> {
        let panneau = self.nav.panneau();
        let cibles = panneau.cibles();
        let cibles = cibles.iter();
        cibles.filter_map(|e| panneau.chemin_de(&e.nom)).collect()
    }

    /// Les éléments choisis dans l'onglet montré, dans l'ordre de la liste : leur chemin, et
    /// vrai pour un dossier.
    pub(in crate::liaison) fn choisis(&self) -> Vec<(PathBuf, bool)> {
        let panneau = self.nav.panneau();
        let contenu = panneau.contenu();
        contenu
            .selection
            .choisies(contenu.entrees())
            .filter_map(|e| Some((panneau.chemin_de(&e.nom)?, e.est_dossier)))
            .collect()
    }

    /// Ce que le choix est pour l'appli de soundboard, s'il est d'un seul fichier de ce PC. Rien ne s'y lit du disque.
    fn sur_un_son(&self) -> Option<SurUnSon> {
        let panneau = self.nav.panneau();
        let contenu = panneau.contenu();
        if !choix::soundboard() || contenu.selection.dossiers_choisis() > 0 {
            return None;
        }
        let element = &contenu.entrees()[contenu.selection.seul_choisi(contenu.entrees())?];
        if element.jete.is_some() || element.ailleurs.is_some() {
            return None;
        }
        let fichier = panneau.chemin_de(&element.nom)?;
        Some(SurUnSon::de(&fichier, element.taille_connue(), est_a_ce_pc))
    }

    /// Ce dont dépend la disponibilité des actions dans l'onglet montré. Le chantier pris (ce
    /// qui n'arrive pas ici : il ne rappelle pas les fenêtres en travaillant) compte pour rien
    /// à annuler et rien en cours.
    pub(in crate::liaison) fn contexte(&self) -> Contexte {
        let contenu = self.nav.panneau().contenu();
        let (annulable, en_cours) =
            avec_chantier(|c| (c.annulable(), c.occupe())).unwrap_or_default();
        Contexte {
            choisis: contenu.selection.bilan().0,
            dossiers_choisis: contenu.selection.dossiers_choisis(),
            peut_coller: exterieur::avec(|e| e.a_des_fichiers() || e.a_du_distant()),
            annulable,
            en_cours,
            en_face: self.en_face_pret(),
            a_plat: self.nav.panneau().a_plat(),
            montre: montre_de(self.nav.panneau()),
            montre_en_face: self.face_visible().map(montre_de).unwrap_or_default(),
            meme_hote: self.meme_hote_en_face(),
            lecture_seule: lecture_seule(self.nav.panneau()),
            lecture_seule_en_face: self.face_visible().is_some_and(lecture_seule),
            pas_lu: !self.nav.panneau().peut_recevoir_ailleurs(),
            a_la_racine: a_la_racine(self.nav.panneau()),
            racine_en_face: self.face_visible().is_some_and(a_la_racine),
            premier_niveau: self.premier_niveau_choisi(),
            muette: est_muette(Some(self.nav.panneau())),
            muette_en_face: est_muette(self.face_visible()),
            loin_du_dossier: self.nav.panneau().emplacement_du_choix().is_some(),
            pages_attendues: pages::avec(|_| ()).is_err(),
            corbeille_vide: corbeille::est_vide(self.nav.panneau()),
            recents_a_effacer: recents::reste_a_effacer(),
            archives: outils::archives::seules(self),
            jeux: self.sur_les_jeux(),
            assistants: assistants_de(self.nav.panneau()),
            sans_vscode: !choix::vscode(),
            sans_terminal: !choix::terminal(),
            favoris: self.sur_les_favoris(),
            son: self.sur_un_son().unwrap_or_default(),
            refus_du_terminal: refus_du_terminal(self.nav.panneau()),
        }
    }
}
