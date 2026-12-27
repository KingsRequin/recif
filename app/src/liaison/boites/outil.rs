//! La boîte d'un outil : elle se mène elle-même, derrière un trait. Elle s'ouvre par [`Liaison::ouvrir_la_boite`], et
//! ce qui lui revient de ses rappels ou de son ouvrier passe par [`Liaison::dans_la_boite`].

use std::any::Any;

use recif_ui::{Boites, GenreBoite};
use slint::ComponentHandle;

use super::Boite;
use crate::liaison::Liaison;

/// Ce qu'une boîte d'outil sait faire. Pendant chaque appel, elle est sortie de la fenêtre : `liaison` se change
/// librement.
pub(in crate::liaison) trait BoiteDOutil: Any {
    /// La boîte est fermée (« Annuler », Échap, sa fin, ou sa fenêtre qui se cache) : elle arrête ce qu'elle menait.
    fn fermer(self: Box<Self>, liaison: &mut Liaison);

    /// La liste du panneau actif, ou ce qui y est choisi, a pu changer derrière elle. Faux : elle n'a plus d'objet,
    /// et se ferme.
    fn suivre(&mut self, liaison: &mut Liaison) -> bool;
}

impl Liaison {
    /// Ouvre la boîte d'un outil, que Slint montre sous `genre`. Faux, sans rien faire, si une autre attend déjà sa
    /// réponse, ou si le nom en cours est refusé.
    pub(in crate::liaison) fn ouvrir_la_boite(
        &mut self,
        genre: GenreBoite,
        boite: Box<dyn BoiteDOutil>,
    ) -> bool {
        if self.boite.is_some() || !self.quitter_le_renommage() {
            return false;
        }
        let Some(ui) = self.ui.upgrade() else {
            return false;
        };
        self.laisser_le_clavier_a_la_boite();
        self.boite = Some(Boite::Outil(boite));
        ui.global::<Boites>().set_genre(genre);
        true
    }

    /// Fait `f` sur la boîte ouverte si c'est une `B` ; faux, sans rien faire, sinon : la réponse d'un ouvrier
    /// arrive après sa fermeture. `f` rend faux pour la fermer.
    pub(in crate::liaison) fn dans_la_boite<B: BoiteDOutil>(
        &mut self,
        f: impl FnOnce(&mut B, &mut Self) -> bool,
    ) -> bool {
        let la_sienne = match &self.boite {
            Some(Boite::Outil(boite)) => (&**boite as &dyn Any).is::<B>(),
            _ => false,
        };
        la_sienne
            && self.avec_la_boite_d_outil(|boite, liaison| {
                match (boite as &mut dyn Any).downcast_mut::<B>() {
                    Some(boite) => f(boite, liaison),
                    None => true,
                }
            })
    }

    /// La liste a changé sous la boîte d'un outil.
    pub(super) fn suivre_la_boite_d_outil(&mut self) {
        self.avec_la_boite_d_outil(|boite, liaison| boite.suivre(liaison));
    }

    /// Fait `f` sur la boîte ouverte, si c'est celle d'un outil ; faux sinon. Si `f` rend faux, ou en a ouvert une
    /// autre, elle se ferme.
    fn avec_la_boite_d_outil(
        &mut self,
        f: impl FnOnce(&mut dyn BoiteDOutil, &mut Self) -> bool,
    ) -> bool {
        let Some(Boite::Outil(mut boite)) =
            self.boite.take_if(|boite| matches!(boite, Boite::Outil(_)))
        else {
            return false;
        };
        let reste = f(&mut *boite, self);
        if self.boite.is_some() {
            boite.fermer(self);
            return true;
        }
        self.boite = Some(Boite::Outil(boite));
        if !reste {
            self.renoncer();
        }
        true
    }
}

#[cfg(test)]
pub(in crate::liaison) mod essai;
