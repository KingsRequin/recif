//! La session de ce qui change un hôte, et ce qui se conclut d'un geste que la liaison a perdu : rien ne se dit fait, ni
//! refusé, avant d'avoir été relu.

use std::hash::{BuildHasher, RandomState};
use std::ops::ControlFlow;
use std::sync::Arc;

use recif_core::apercu::Jeton;
use recif_core::distant::noms::d_un_nom_du_pc;
use recif_core::distant::{CheminDistant, Hote, NomDistant, Panne, nom_provisoire};
use recif_core::noms::Distincts;
use recif_distant::{Annuaire, Lointain};
use recif_sys::operations::Annulation;

use super::super::archives::suivi::Arret;

pub(super) const A_VERIFIER: &str = "Récif ne sait pas si c'est fait : relis ce dossier.";
pub(super) const ARRET_A_VERIFIER: &str =
    "L'arrêt est tombé pendant ce geste, qui a pu se faire : relis ce dossier.";
/// Combien de noms voisins s'essaient avant d'abandonner.
const VOISINS_MAX: usize = 1000;

pub(super) struct LaBas<'a> {
    lieux: &'a dyn Annuaire,
    hote: &'a Hote,
    annulation: &'a Annulation,
    pub jeton: Jeton,
    pub session: Box<dyn Lointain>,
}

/// Ce qu'on sait d'un geste dont la réponse n'est pas venue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Fait,
    /// L'hôte est tel qu'avant.
    PasFait,
    /// Rien ne le prouve : pourquoi.
    Inconnu(&'static str),
}

impl<'a> LaBas<'a> {
    pub fn ouvrir(
        lieux: &'a dyn Annuaire,
        hote: &'a Hote,
        annulation: &'a Annulation,
    ) -> Result<Self, Arret> {
        let jeton = annulation.jeton();
        let session = (lieux.ouvrir(hote, &jeton)).map_err(|panne| arret_de(annulation, panne))?;
        Ok(Self {
            lieux,
            hote,
            annulation,
            jeton,
            session,
        })
    }

    /// Ce qui arrête tout après cette panne ; à qui vient d'arrêter, elle n'est pas celle du lieu.
    pub fn arret(&self, panne: Panne) -> Arret {
        arret_de(self.annulation, panne)
    }

    pub fn est_un_telephone(&self) -> bool {
        self.hote.est_un_telephone()
    }

    pub fn est_arrete(&self) -> bool {
        self.annulation.est_levee()
    }

    /// Un geste a rendu `panne`. Si elle a fermé la session, une neuve s'ouvre et `relire` y juge ce qui est là-bas : `Some(true)`,
    /// il est fait. Un hôte qui s'est seulement tu peut encore le faire après coup : « pas fait » n'y prouve rien. Après un
    /// arrêt, personne n'attend plus : rien ne se relit.
    pub fn conclure(
        &mut self,
        panne: Panne,
        relire: impl Fn(&mut dyn Lointain, &Jeton) -> Result<Option<bool>, Panne>,
    ) -> Verdict {
        let verdicts =
            self.conclure_tous(panne, &[()], |session, (), jeton| relire(session, jeton));
        verdicts[0]
    }

    /// De même, pour plusieurs gestes que la même panne a perdus : une seule session neuve les juge tous.
    pub fn conclure_tous<G>(
        &mut self,
        panne: Panne,
        gestes: &[G],
        relire: impl Fn(&mut dyn Lointain, &G, &Jeton) -> Result<Option<bool>, Panne>,
    ) -> Vec<Verdict> {
        let tous = |verdict| gestes.iter().map(|_| verdict).collect();
        if !panne.ferme_la_session() {
            return tous(Verdict::PasFait);
        }
        if self.est_arrete() {
            return tous(Verdict::Inconnu(ARRET_A_VERIFIER));
        }
        if self.rouvrir().is_err() {
            return tous(Verdict::Inconnu(A_VERIFIER));
        }
        let juger = |geste| match relire(&mut *self.session, geste, &self.jeton) {
            Ok(Some(true)) => Verdict::Fait,
            Ok(Some(false)) if panne != Panne::Muet => Verdict::PasFait,
            Ok(Some(false) | None) | Err(_) => Verdict::Inconnu(A_VERIFIER),
        };
        gestes.iter().map(juger).collect()
    }

    /// Fait `f` même après un arrêt : quelque chose est resté au milieu, qui ne peut pas y rester.
    pub fn malgre_l_arret<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let sien = std::mem::replace(&mut self.jeton, Jeton::new(Arc::default(), 0));
        let fait = f(self);
        self.jeton = sien;
        fait
    }

    pub fn rouvrir(&mut self) -> Result<(), Panne> {
        self.session = self.lieux.ouvrir(self.hote, &self.jeton)?;
        Ok(())
    }

    /// Efface un provisoire dont plus rien ne viendra, même après un arrêt. Au mieux : le carnet garde ceux qui restent.
    pub fn effacer(&mut self, provisoire: &CheminDistant) {
        self.effacer_tous([provisoire]);
    }

    /// De même, plusieurs : une session coupée ne se rouvre qu'une fois.
    pub fn effacer_tous<'p>(&mut self, provisoires: impl IntoIterator<Item = &'p CheminDistant>) {
        let jeton = Jeton::new(Arc::default(), 0);
        let mut rouverte = false;
        for provisoire in provisoires {
            if self.session.supprimer_fichier(provisoire, &jeton) != Err(Panne::Coupee) {
                continue;
            }
            if rouverte || self.est_arrete() || self.rouvrir().is_err() {
                return;
            }
            rouverte = true;
            let _ = self.session.supprimer_fichier(provisoire, &jeton);
        }
    }

    pub fn est_libre(&mut self, chemin: &CheminDistant) -> Result<bool, Panne> {
        libre(&mut *self.session, chemin, &self.jeton)
    }

    /// Le nom, dans `dossier`, que prend `nom` : lui-même s'il est libre, ou le premier voisin libre. Rien ne le retient : c'est le geste
    /// qui suit qui le prend, ou se le voit refuser.
    pub fn nom_libre(
        &mut self,
        dossier: &CheminDistant,
        nom: &NomDistant,
        est_dossier: bool,
    ) -> Result<NomDistant, Panne> {
        if self.est_libre(&dossier.joindre(nom))? {
            return Ok(nom.clone());
        }
        // Celui de ce PC, ou qui s'y est tapé.
        let texte = str::from_utf8(nom.octets()).map_err(|_| Panne::NomPris)?;
        let mut distincts = Distincts::default();
        distincts.nommer(texte.as_ref(), est_dossier);
        for _ in 0..VOISINS_MAX {
            let voisin = distincts.nommer(texte.as_ref(), est_dossier);
            let voisin = d_un_nom_du_pc(&voisin).ok_or(Panne::NomPris)?;
            if self.est_libre(&dossier.joindre(&voisin))? {
                return Ok(voisin);
            }
        }
        Err(Panne::NomPris)
    }

    /// Vrai si un fichier peut se poser dans `dossier` : un téléphone garde pour elles les dossiers des applis, et ne le dit qu'à
    /// l'envoi. Un fichier vide l'éprouve, avant de créer quoi que ce soit d'autre.
    pub fn eprouver(&mut self, dossier: &CheminDistant) -> Result<(), Panne> {
        let provisoire = dossier.joindre(&nom_neuf());
        let vide = &mut std::io::empty();
        (self.session).ecrire_provisoire(
            &provisoire,
            vide,
            0,
            &Default::default(),
            &self.jeton,
            &mut |_| {},
        )?;
        self.effacer(&provisoire);
        Ok(())
    }

    /// Vrai si le dossier de `chemin` porte exactement ce nom, casse comprise.
    pub fn porte_ce_nom(&mut self, chemin: &CheminDistant) -> Result<bool, Panne> {
        let (Some(dossier), Some(nom)) = (chemin.parent(), chemin.nom()) else {
            return Ok(false);
        };
        let mut trouve = false;
        self.session.lister(&dossier, &self.jeton, &mut |lot| {
            trouve |= lot.iter().any(|entree| entree.nom == nom);
            ControlFlow::Continue(())
        })?;
        Ok(trouve)
    }
}

fn arret_de(annulation: &Annulation, panne: Panne) -> Arret {
    match annulation.est_levee() || panne == Panne::Arretee {
        true => Arret::Demande,
        false => Arret::Echec(panne.phrase().to_owned()),
    }
}

/// Vrai si rien ne porte ce nom.
pub(super) fn libre(
    session: &mut dyn Lointain,
    chemin: &CheminDistant,
    jeton: &Jeton,
) -> Result<bool, Panne> {
    match session.etat(chemin, jeton) {
        Ok(_) => Ok(false),
        Err(Panne::Introuvable) => Ok(true),
        Err(panne) => Err(panne),
    }
}

/// Un nom provisoire que rien ne porte.
pub(super) fn nom_neuf() -> NomDistant {
    // Le hasard y est, propre à chaque état.
    nom_provisoire(RandomState::new().hash_one(0))
}
