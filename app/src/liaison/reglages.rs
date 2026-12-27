//! La page de réglages (`app/ui/reglages.slint`) : ses rubriques, où y est le clavier, et ce que fait chaque geste. Une
//! rubrique donne ses lignes et reçoit les gestes par la clé de la ligne ; ses choix sont ceux de toutes les fenêtres,
//! et une page ouverte dans deux fenêtres dit la même chose.

mod a_propos;
mod avis;
mod barre;
mod disques;
mod general;
mod lignes;
mod page;
mod raccourcis;
mod windows;

use std::any::Any;
use std::cell::Cell;

use recif_core::assistants::{Assistant, Assistants};
use recif_core::disposition::Cote;
use recif_ui::{
    AssistantUi, AssistantsMontres, AssistantsUi, FenetrePrincipale, FrappeDeReglages, GenreBoite,
    LigneDeReglage, ReglagesUi, RubriqueUi,
};
use slint::{ComponentHandle, SharedString};

use self::page::PageDeReglages;
pub(super) use self::page::Reprise;
use super::boites::Boite;
use super::{FENETRES, Liaison, a_chaque_fenetre, agir};
use crate::reglages::cibles::Retire;
use crate::reglages::{self, Quoi};
use crate::{caches, choix, lien};

/// Des réglages ont changé (`crate::reglages`) : chaque fenêtre suit ceux-là, au tour suivant de la boucle si elle
/// travaille encore.
pub(crate) fn reglages_changes(quoi: Quoi) {
    // Même sans fenêtre : la prochaine les lira.
    caches::montrer(reglages::avec(|r| r.voir_caches));
    if quoi.raccourcis {
        crate::raccourcis::dire_les_faux();
    }
    a_chaque_fenetre(move |liaison| {
        if quoi.raccourcis {
            liaison.suivre_les_raccourcis();
        }
        if quoi.caches {
            liaison.montrer_les_caches(caches::montres());
        }
        if quoi.vue {
            liaison.suivre_la_vue_par_defaut();
        }
        if quoi.favoris || quoi.disques {
            liaison.barre.suivre_les_favoris();
        }
        if quoi.favoris {
            liaison.suivre_le_favori_vise();
            liaison.oublier_l_avis_des_favoris_revenus();
            liaison.montrer_actions();
        }
        if quoi.hotes {
            liaison.barre.hotes().montrer();
            if let Some(ui) = liaison.ui.upgrade() {
                liaison.marquer_l_hote_ouvert(&ui);
            }
        }
        if quoi.disques {
            liaison.barre.montrer_disques();
            for cote in Cote::TOUS {
                liaison.montrer_segments(cote);
            }
        }
        if quoi.depart && liaison.montre_les_reglages() {
            general::regarder_le_depart();
        }
        liaison.remontrer_les_reglages();
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rubrique {
    General,
    Barre,
    Disques,
    Raccourcis,
    Assistants,
    Windows,
    APropos,
}

/// Ce qu'on fait à une ligne.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Acte {
    /// Allumer ou éteindre, ou changer une touche.
    Choisir,
    /// La valeur de ce rang.
    Prendre(usize),
    /// Le geste de ce rang.
    Faire(usize),
    /// La remettre d'origine.
    Remettre,
}

/// Ce qu'un acte demande encore à la page.
enum Suite {
    Rien,
    /// Écrire un autre nom, à partir de celui-ci. Il revient par [`Rubrique::nommer`].
    Nommer(String),
    /// La ligne visée est maintenant celle de cette clé.
    Viser(SharedString),
    /// Un favori vient de partir : de quoi le remettre, et la ligne qui prend le clavier.
    Retire(Retire, SharedString),
    /// Attendre une touche : tout ce qui se presse et se relâche va à celle-ci.
    Toucher(raccourcis::Attendue),
}

impl Rubrique {
    /// Dans l'ordre de la page.
    const TOUTES: [Self; 7] = [
        Self::General,
        Self::Barre,
        Self::Disques,
        Self::Raccourcis,
        Self::Assistants,
        Self::Windows,
        Self::APropos,
    ];

    fn ui(self) -> RubriqueUi {
        let (libelle, picto) = match self {
            Self::General => ("Général", "sliders-horizontal"),
            Self::Barre => ("Barre latérale", "panel-left"),
            Self::Disques => ("Disques", "hard-drive"),
            Self::Raccourcis => ("Raccourcis", "keyboard"),
            Self::Assistants => ("Assistants", "bot"),
            Self::Windows => ("Windows", "app-window"),
            Self::APropos => ("À propos", "info"),
        };
        RubriqueUi {
            libelle: libelle.into(),
            picto: picto.into(),
        }
    }

    /// Ses lignes, sans rien lire sur un disque : elles se refont à chaque touche.
    fn lignes(self, liaison: &Liaison) -> Vec<LigneDeReglage> {
        match self {
            Self::General => general::lignes(liaison),
            Self::Disques => disques::lignes(liaison.barre.disques()),
            Self::Barre => barre::lignes(liaison),
            Self::Raccourcis => raccourcis::lignes(),
            Self::Assistants => windows::assistants(),
            Self::Windows => windows::windows(),
            Self::APropos => a_propos::lignes(),
        }
    }

    fn agir(self, liaison: &mut Liaison, cle: &str, acte: Acte) -> Suite {
        match self {
            Self::General => general::agir(liaison, cle, acte),
            Self::Disques => return disques::agir(liaison, cle, acte),
            Self::Barre => return barre::agir(liaison, cle, acte),
            Self::Raccourcis => return raccourcis::agir(cle, acte),
            Self::Assistants | Self::Windows => windows::agir(liaison, cle, acte),
            Self::APropos => a_propos::agir(liaison, cle, acte),
        }
        Suite::Rien
    }

    /// Le nom que l'utilisateur a écrit dans cette ligne, sans les espaces autour.
    fn nommer(self, liaison: &Liaison, cle: &str, nom: &str) {
        match self {
            Self::Disques => disques::nommer(liaison, cle, nom),
            Self::Barre => barre::nommer(cle, nom),
            Self::General | Self::Raccourcis | Self::Assistants | Self::Windows | Self::APropos => {
            }
        }
    }
}

thread_local! {
    /// La dernière montrée, jusqu'à l'arrêt de Récif.
    static RETENUE: Cell<Option<Rubrique>> = const { Cell::new(None) };
}

pub(super) fn assistant_de(assistant: AssistantUi) -> Assistant {
    match assistant {
        AssistantUi::ClaudeCode => Assistant::ClaudeCode,
        AssistantUi::Codex => Assistant::Codex,
    }
}

pub(super) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    let reglages = ui.global::<ReglagesUi>();
    reglages.on_ouvrir(move || agir(numero, Liaison::ouvrir_les_reglages));
    reglages.on_touche(move |frappe| frapper(numero, &frappe));
    reglages.on_relachee(move |frappe| {
        dans_la_page(numero, move |page, _| page.relacher(&frappe));
    });
    reglages.on_clavier_perdu(move || {
        dans_la_page(numero, |page, _| page.perdre_le_clavier());
    });
    reglages.on_aller(move |rang| {
        let voulue = Rubrique::TOUTES.get(rang as usize).copied();
        if let Some(rubrique) = voulue {
            dans_la_page(numero, move |page, liaison| page.aller(liaison, rubrique));
        }
    });
    let a_la_souris = move |rang: i32, acte: Acte| {
        dans_la_page(numero, move |page, liaison| {
            page.cliquer(liaison, rang as usize, acte);
        });
    };
    reglages.on_choisir(move |rang| a_la_souris(rang, Acte::Choisir));
    reglages.on_prendre(move |rang, valeur| a_la_souris(rang, Acte::Prendre(valeur as usize)));
    reglages.on_faire(move |rang, geste| a_la_souris(rang, Acte::Faire(geste as usize)));
    reglages.on_remettre(move |rang| a_la_souris(rang, Acte::Remettre));
    reglages.on_ouvrir_la_liste(move |rang| {
        dans_la_page(numero, move |page, liaison| {
            page.ouvrir_la_liste_au_clic(liaison, rang as usize);
        });
    });
    reglages.on_fermer_la_liste(move || {
        dans_la_page(numero, |page, _| page.fermer_la_liste());
    });
}

/// Fait `f` sur la page de la fenêtre `numero`, si elle est ouverte, puis remontre ce qui a changé.
fn dans_la_page(numero: u64, f: impl FnOnce(&mut PageDeReglages, &mut Liaison) + 'static) {
    agir(numero, move |liaison| {
        liaison.dans_la_boite::<PageDeReglages>(|page, liaison| {
            f(page, liaison);
            page.montrer(liaison);
            true
        });
    });
}

/// Vrai si la page prend la touche. Slint attend la réponse : une fenêtre occupée la laisse.
fn frapper(numero: u64, frappe: &FrappeDeReglages) -> bool {
    let Some(partage) = FENETRES.with(|r| r.borrow().trouver(numero)) else {
        return false;
    };
    let Ok(mut liaison) = partage.try_borrow_mut() else {
        return false;
    };
    let mut prise = false;
    liaison.dans_la_boite::<PageDeReglages>(|page, liaison| {
        prise = true;
        page.frapper(liaison, frappe)
    });
    prise
}

impl Liaison {
    /// Une boîte s'est fermée : la page qu'elle remplaçait revient, si la fenêtre se voit toujours.
    pub(super) fn reprendre_les_reglages(&self) {
        if self.outils.reglages.is_none() {
            return;
        }
        let numero = self.numero;
        // Au tour suivant : ce que la boîte a fait est fini, et a pu en ouvrir une autre.
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            agir(numero, |liaison| {
                if liaison.boite.is_some() {
                    return;
                }
                if let Some(ou) = liaison.outils.reglages.take()
                    && !liaison.nav.est_suspendue()
                {
                    let page = PageDeReglages::reprise(liaison, ou);
                    liaison.montrer_la_page_de_reglages(page);
                }
            });
        });
    }

    fn ouvrir_les_reglages(&mut self) {
        self.outils.reglages = None;
        self.montrer_la_page_de_reglages(PageDeReglages::neuve(self));
    }

    fn montrer_la_page_de_reglages(&mut self, page: PageDeReglages) {
        if self.ouvrir_la_boite(GenreBoite::Reglages, Box::new(page)) {
            choix::oublier_le_message();
            self.poser_les_reglages();
            reglages::relire();
            general::regarder_le_depart();
            self.barre.relire_les_hotes();
            choix::relire();
            lien::relire();
            super::mise_a_jour::regarder();
        }
    }

    /// Ce que montre la page a pu changer, si elle est ouverte.
    pub(super) fn remontrer_les_reglages(&mut self) {
        self.dans_la_boite::<PageDeReglages>(|page, liaison| {
            page.montrer(liaison);
            true
        });
    }

    pub(crate) fn montre_les_reglages(&self) -> bool {
        let boite = match &self.boite {
            Some(Boite::Outil(boite)) => &**boite,
            _ => return false,
        };
        (boite as &dyn Any).is::<PageDeReglages>()
    }

    /// Les assistants qui se proposent dans cette fenêtre, et ce que dit sa page.
    pub(crate) fn poser_les_reglages(&mut self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let vers_ui = |montres: Assistants| AssistantsMontres {
            claude_code: montres.claude_code,
            codex: montres.codex,
        };
        let assistants = ui.global::<AssistantsUi>();
        assistants.set_ici(vers_ui(choix::assistants()));
        assistants.set_chez_un_serveur(vers_ui(choix::assistants_d_un_serveur()));
        self.remontrer_les_reglages();
    }
}

#[cfg(test)]
pub(crate) mod essais {
    /// « Nouvelle page… », demandé depuis la page de réglages de cette fenêtre.
    pub(crate) fn ouvrir_une_page_depuis_les_reglages(numero: u64) {
        super::dans_la_page(numero, |_, liaison| liaison.creer_une_page(Vec::new()));
    }
}
