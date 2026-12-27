//! Ce que la page Jeux change aux actions : un jeu trouvé sur ce PC s'y masque, faute de pouvoir quitter une page qui
//! le retrouverait au relevé suivant.

use super::{Action, CibleMenu, Contexte, Raccourci};

/// La page Jeux que montre la liste, et ce qui y est choisi.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SurLesJeux {
    /// Combien des jeux choisis Suppr masque, combien il retire (ajoutés à la main, aucun relevé ne les rendrait), et
    /// combien sont déjà masqués.
    pub a_masquer: usize,
    pub a_retirer: usize,
    pub masques: usize,
    /// Combien de jeux de la page sont masqués, choisis ou non, et s'ils se montrent quand même.
    pub masques_de_la_page: usize,
    pub masques_montres: bool,
    /// La page se montre par nom, et non dans l'ordre choisi.
    pub par_nom: bool,
    /// Le jeu choisi, s'il est seul.
    pub seul: Option<JeuSeul>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JeuSeul {
    /// Son magasin ou son programme le lance.
    pub a_lancer: bool,
    /// Aucun magasin ne le lance : son programme se choisit.
    pub sans_magasin: bool,
    /// Le dossier de ses sauvegardes a été choisi.
    pub sauvegardes: bool,
}

/// Le libellé d'une action qui n'est qu'à la page Jeux, et son raccourci ; vides pour une autre.
pub(super) fn nom(action: Action) -> (&'static str, Raccourci) {
    match action {
        Action::Remontrer => ("Montrer de nouveau", Raccourci::Aucun),
        Action::MontrerLesMasques => ("Montrer les jeux masqués", Raccourci::Aucun),
        Action::TrierLesJeux => ("Trier par ordre choisi", Raccourci::Aucun),
        Action::LancerLeJeu => ("Lancer", Raccourci::Fixe("Maj+Entrée")),
        Action::OuvrirLesSauvegardes => ("Ouvrir les sauvegardes", Raccourci::Aucun),
        Action::AjouterUnJeu => ("Ajouter un jeu…", Raccourci::Aucun),
        Action::ChoisirLeProgramme => ("Choisir le programme…", Raccourci::Aucun),
        Action::ChoisirLesSauvegardes => ("Choisir le dossier des sauvegardes…", Raccourci::Aucun),
        Action::ChoisirUneImage => ("Choisir une image…", Raccourci::Aucun),
        _ => ("", Raccourci::Aucun),
    }
}

/// Pourquoi `action` est éteinte sur la page Jeux, `choisis` jeux choisis ; vide si cela se comprend sans.
pub(super) fn pourquoi(action: Action, choisis: usize) -> &'static str {
    match action {
        Action::Supprimer | Action::SupprimerDefinitivement if choisis > 0 => "Déjà masqué",
        Action::LancerLeJeu if choisis == 1 => "Choisis d'abord son programme",
        _ => "",
    }
}

impl SurLesJeux {
    /// Cette action, qui n'est qu'à la page Jeux, a un sens ici.
    pub(super) fn disponible(&self, action: Action, c: &Contexte) -> bool {
        let seul = |oui: fn(JeuSeul) -> bool| self.seul.is_some_and(oui);
        match action {
            Action::Remontrer => self.masques > 0,
            Action::MontrerLesMasques => self.masques_de_la_page > 0 || self.masques_montres,
            Action::TrierLesJeux => true,
            Action::AjouterUnJeu => !c.pages_attendues,
            Action::LancerLeJeu => seul(|jeu| jeu.a_lancer),
            Action::OuvrirLesSauvegardes => seul(|jeu| jeu.sauvegardes),
            Action::ChoisirLeProgramme => seul(|jeu| jeu.sans_magasin),
            Action::ChoisirLesSauvegardes | Action::ChoisirUneImage => self.seul.is_some(),
            _ => false,
        }
    }

    /// Suppr n'a rien à faire du choix.
    pub(super) fn deja_masques(&self) -> bool {
        self.masques > 0 && self.a_masquer + self.a_retirer == 0
    }

    /// Le libellé que la page Jeux donne à `action`, s'il n'est pas celui d'ailleurs.
    pub(super) fn libelle(&self, action: Action, c: &Contexte) -> Option<&'static str> {
        let un_seul = c.choisis <= 1;
        Some(match action {
            Action::Ouvrir => "Ouvrir le dossier du jeu",
            Action::Supprimer | Action::SupprimerDefinitivement if self.se_masque() => {
                if un_seul {
                    "Masquer ce jeu"
                } else {
                    "Masquer ces jeux"
                }
            }
            Action::Remontrer if un_seul => "Montrer de nouveau ce jeu",
            Action::Remontrer => "Montrer de nouveau ces jeux",
            Action::MontrerLesMasques if self.masques_montres => "Cacher les jeux masqués",
            Action::TrierLesJeux if !self.par_nom => "Trier par nom",
            _ => return None,
        })
    }

    /// Suppr masque, au moins en partie, sauf un choix fait des seuls jeux ajoutés à la main.
    pub(super) fn se_masque(&self) -> bool {
        self.a_masquer + self.masques > 0 || self.a_retirer == 0
    }

    /// Les actions du clic droit. Ce qui ne s'y fait jamais, ou ne sert qu'à un dossier de travail, n'y est pas : F12
    /// et les autres raccourcis marchent quand même.
    pub(super) fn menu(&self, cible: CibleMenu, c: &Contexte) -> Vec<Option<Action>> {
        use Action as A;
        if cible == CibleMenu::Fond {
            return vec![
                Some(A::AjouterUnJeu),
                None,
                Some(A::MontrerLesMasques),
                Some(A::TrierLesJeux),
                None,
                Some(A::Annuler),
            ];
        }
        let mut actions = Vec::new();
        if let Some(jeu) = self.seul {
            actions.extend([Some(A::LancerLeJeu), Some(A::Ouvrir)]);
            if jeu.sauvegardes {
                actions.push(Some(A::OuvrirLesSauvegardes));
            }
            if c.dossier_seul() {
                actions.extend([Some(A::OuvrirNouvelOnglet), Some(A::OuvrirEnFace)]);
            }
            actions.push(None);
            if jeu.sans_magasin {
                actions.push(Some(A::ChoisirLeProgramme));
            }
            actions.extend([
                Some(A::ChoisirLesSauvegardes),
                Some(A::ChoisirUneImage),
                None,
            ]);
        }
        actions.extend([Some(A::Renommer), Some(A::Copier)]);
        if self.masques > 0 {
            actions.push(Some(A::Remontrer));
        }
        if !self.deja_masques() {
            actions.push(Some(A::Supprimer));
        }
        actions.extend([
            None,
            Some(A::CopierChemin),
            Some(A::AjouterAUnePage),
            Some(A::Etiqueter),
            None,
            Some(A::PlusDOptions),
            Some(A::Proprietes),
        ]);
        actions
    }
}
