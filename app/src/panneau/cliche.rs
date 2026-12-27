//! Ce qu'on voyait d'un panneau, pour savoir plus tard si on le voit encore.

use recif_core::historique::Lieu;
use recif_core::selection::Selection;

use super::Panneau;

/// Ce qu'on voyait d'un panneau : son dossier et son choix. Une confirmation (la suppression définitive,
/// dessin C) suppose que rien n'en a changé ([`Panneau::tient`]) ; l'avis de la barre d'état permet au
/// dossier de changer de chemin ([`Panneau::tient_malgre_le_chemin`]).
#[derive(Clone)]
pub struct Cliche {
    ouvertures: u64,
    lieu: Lieu,
    selection: Selection,
}

impl Panneau {
    /// Ce que suppose une confirmation demandée maintenant (voir [`Cliche`]).
    pub fn cliche(&self) -> Cliche {
        Cliche {
            ouvertures: self.ouvertures,
            lieu: self.lieu(),
            selection: self.contenu.borrow().selection.clone(),
        }
    }

    /// Vrai si rien de ce que `cliche` suppose n'a changé : ni le dossier, ni son chemin, ni le choix.
    /// Une relecture qui retrouve les mêmes fichiers choisis n'y change rien.
    pub fn tient(&self, cliche: &Cliche) -> bool {
        self.lieu() == cliche.lieu && self.tient_malgre_le_chemin(cliche)
    }

    /// Vrai si ni le dossier ni le choix n'ont changé depuis `cliche` ; renommé ou déplacé, c'est encore
    /// le même dossier (l'avis d'une opération, qui a pu le faire).
    pub fn tient_malgre_le_chemin(&self, cliche: &Cliche) -> bool {
        self.ouvertures == cliche.ouvertures
            && self
                .contenu
                .borrow()
                .selection
                .meme_choix(&cliche.selection)
    }

    /// Le choix que l'appli vient de faire (les éléments d'une opération, choisis à leur
    /// arrivée) entre dans `cliche` : il tient avec lui.
    pub fn reprendre_le_choix(&self, cliche: &mut Cliche) {
        cliche.selection = self.contenu.borrow().selection.clone();
    }
}
