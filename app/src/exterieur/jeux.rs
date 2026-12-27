//! Chercher les jeux de ce PC (`recif_sys::magasins`) : le réel sur un ouvrier, le fictif avec ce que l'essai lui pose.

use std::cell::{Cell, RefCell};
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

use std::path::PathBuf;

use recif_core::magasins::releve::Releve;
use recif_core::pages::ALancer;
use recif_sys::magasins::{Resultat, chercher};

#[cfg(test)]
use {
    recif_core::magasins::releve::{Jaquette, JeuTrouve, Trouvaille},
    recif_core::magasins::{Jeu, Lancement, NumeroSteam, Presence},
};

use super::Exterieur;
use crate::incidents::signaler;
use crate::ouvriers::{Retour, lancer};

#[cfg(test)]
mod tests;

/// Un jeu à lancer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JeuALancer {
    /// Ce qui doit être encore là : son dossier.
    pub dossier: PathBuf,
    pub jeu: ALancer,
}

/// Ce qu'une recherche répond : une première fois si un disque tarde, puis toujours une dernière.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reponse {
    /// Ce que les autres disques ont dit. La recherche continue.
    Premiere(Resultat),
    /// `None` si la recherche n'a pas pu se faire.
    Derniere(Option<Resultat>),
}

/// Les jeux du fictif : aucun, sauf posés.
#[derive(Debug, Default)]
pub struct JeuxFictifs {
    pub resultat: RefCell<Resultat>,
    /// Tant qu'il est vrai, les recherches ne finissent qu'à [`Self::finir`].
    pub retenir: Cell<bool>,
    retenues: RefCell<Vec<Retenue>>,
    /// Combien de recherches ont été demandées.
    pub demandes: Cell<usize>,
    /// Le relevé que la dernière recherche va suivre.
    pub avant: RefCell<Releve>,
}

struct Retenue(Retour<Reponse>);

impl fmt::Debug for Retenue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Retenue")
    }
}

impl JeuxFictifs {
    /// Les jeux de Steam que la prochaine recherche trouvera, nommés « Phare » et leur numéro, chacun dans son dossier.
    #[cfg(test)]
    pub fn installer(&self, jeux: &[(&str, PathBuf)], presence: Presence) {
        let jeux = jeux.iter().map(|(id, dossier)| {
            let lancement = Lancement::Steam(NumeroSteam::lire(id).unwrap());
            (*id, dossier.clone(), lancement)
        });
        self.installer_des_magasins(jeux, presence);
    }

    /// [`Self::installer`], pour des jeux de n'importe quel magasin.
    #[cfg(test)]
    pub fn installer_des_magasins<'a>(
        &self,
        jeux: impl IntoIterator<Item = (&'a str, PathBuf, Lancement)>,
        presence: Presence,
    ) {
        let jeux = jeux.into_iter().map(|(id, dossier, lancement)| JeuTrouve {
            jeu: Jeu {
                source: lancement.magasin(),
                id: id.into(),
                nom: format!("Phare {id}"),
                dossier,
                lancement,
                programme: None,
                a_mettre_a_jour: false,
            },
            presence,
            jaquette: Jaquette::Connue(None),
        });
        self.resultat.borrow_mut().trouvaille = Trouvaille {
            jeux: jeux.collect(),
            heure: 1000,
            ..Trouvaille::default()
        };
    }

    fn chercher(&self, avant: Releve, retour: Retour<Reponse>) {
        self.demandes.set(self.demandes.get() + 1);
        self.avant.replace(avant);
        if self.retenir.get() {
            self.retenues.borrow_mut().push(Retenue(retour));
        } else {
            retour(Reponse::Derniere(Some(self.resultat.borrow().clone())));
        }
    }

    /// Un disque tarde : les recherches retenues répondent une première fois, avec les jeux posés maintenant.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "seuls les tests retiennent une recherche")
    )]
    pub fn tarder(&self) {
        for Retenue(retour) in &*self.retenues.borrow() {
            retour(Reponse::Premiere(self.resultat.borrow().clone()));
        }
    }

    /// Finit les recherches retenues, avec les jeux posés maintenant ; en échec si `reussies` est faux.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "seuls les tests retiennent une recherche")
    )]
    pub fn finir(&self, reussies: bool) {
        for Retenue(retour) in self.retenues.take() {
            let resultat = reussies.then(|| self.resultat.borrow().clone());
            retour(Reponse::Derniere(resultat));
        }
    }
}

impl Exterieur {
    /// Cherche les jeux de ce PC, dont `avant` est le dernier relevé. `retour` vient de n'importe quel fil, une ou
    /// deux fois ([`Reponse`]). Le réel répond une première fois au bout d'une seconde s'il n'a pas fini, et finit en
    /// 30 secondes au plus.
    pub fn chercher_les_jeux(&self, avant: Releve, retour: Retour<Reponse>) {
        match self {
            Exterieur::Reel => en_fond(chercher, avant, retour),
            Exterieur::Fictif(fictif) => fictif.jeux.chercher(avant, retour),
        }
    }
}

type Chercher = fn(&Releve, &mut dyn FnMut(Resultat)) -> Resultat;

/// Cherche sur un ouvrier. Répond quoi qu'il arrive : un relevé sans réponse retiendrait tous les suivants.
fn en_fond(chercher: Chercher, avant: Releve, retour: Retour<Reponse>) {
    let pour_l_ouvrier = retour.clone();
    let travail = move || {
        let mut premier = |resultat| pour_l_ouvrier(Reponse::Premiere(resultat));
        // Une panique va d'elle-même au journal. Rien de ce qu'elle interrompt ne sert ensuite.
        let resultat = catch_unwind(AssertUnwindSafe(|| chercher(&avant, &mut premier)));
        pour_l_ouvrier(Reponse::Derniere(resultat.ok()));
    };
    if let Err(e) = lancer("recif-jeux", travail) {
        signaler(format_args!(
            "Le fil qui cherche les jeux n'a pas pu naître : {e}"
        ));
        retour(Reponse::Derniere(None));
    }
}
