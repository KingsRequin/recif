//! Comparer les deux dossiers (R619, R620) : une bascule, qui suit ce qui change dans l'un ou dans
//! l'autre et s'éteint quand l'un des panneaux change de dossier. Les entrées déjà lues se recopient
//! ici ; un ouvrier les compare (`ouvriers::comparer_face_a_face`), au plus une fois par seconde : un dossier qui change sans arrêt ne
//! fait ni recopier les listes en boucle, ni attendre ses marques.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use recif_core::apercu::Jeton;
use recif_core::comparaison::Caches;
use recif_core::disposition::Cote;
use recif_ui::{ComparaisonProfonde, Panneaux};
use slint::{ComponentHandle, Timer};

use super::{Liaison, Message, agir, outils};
use crate::actions::PAS_A_PLAT;
use crate::actions::ailleurs::PAS_LU;
use crate::ailleurs::meme_hote::parente;
use crate::caches;
use crate::exterieur::{self, Exterieur};
use crate::incidents::signaler;
use crate::liste::Differences;
use crate::ouvriers::{
    CoteLu, Distincts, Endroits, comparer_face_a_face, lancer, nouvelle_generation,
};
use crate::panneau::{GenreDEndroit, Panneau};

const MEME: &str = "C'est le même dossier des deux côtés";
pub(super) const DOUTE: &str =
    "Rien ne dit que ce sont deux dossiers différents : vérifie leurs chemins";
const CACHES_ILLISIBLES: &str =
    "Rien n'est comparé : les éléments cachés d'un de ces dossiers ne se lisent pas";
const LISTE_INCOMPLETE: &str = "La liste de ce lieu distant est incomplète";
/// Ce qui sépare au moins deux comparaisons.
const REPOS: Duration = Duration::from_secs(1);

/// Ce qu'un côté montre : son onglet, et combien de dossiers il a ouverts.
pub(super) type Sujet = (u64, u64);

/// La comparaison allumée ; ses paires vont par le rang des côtés.
pub(super) struct Comparaison {
    sujets: [Sujet; 2],
    /// Les versions des dossiers dont les différences se montrent.
    montrees: Option<[u64; 2]>,
    /// La comparaison demandée à un ouvrier, et les versions qu'elle compare.
    en_cours: Option<(u64, [u64; 2])>,
    /// La dernière demandée, tant qu'une autre viendrait trop tôt après elle.
    repos: Option<u64>,
    /// Ce qui dit si ce sont deux dossiers ; `None` : aucune comparaison n'est encore revenue.
    distincts: Option<Distincts>,
    /// Ce que dit le bandeau, sous les panneaux ; vide : il n'y en a pas.
    reserves: String,
    /// Change quand elle s'éteint : ce qui joint un hôte pour elle s'arrête.
    arret: Arc<AtomicU64>,
}

impl Drop for Comparaison {
    fn drop(&mut self) {
        self.arret.store(1, Ordering::Relaxed);
    }
}

impl Comparaison {
    fn nouvelle(sujets: [Sujet; 2]) -> Self {
        Self {
            sujets,
            montrees: None,
            en_cours: None,
            repos: None,
            distincts: None,
            reserves: String::new(),
            arret: Arc::default(),
        }
    }

    /// Vrai s'il faut comparer les dossiers maintenant qu'ils en sont à `versions`.
    fn a_refaire(&self, versions: [u64; 2]) -> bool {
        self.en_cours.is_none() && self.repos.is_none() && self.montrees != Some(versions)
    }

    fn partie(&mut self, numero: u64, versions: [u64; 2]) {
        self.en_cours = Some((numero, versions));
        self.repos = Some(numero);
    }

    /// La réponse `numero` arrive : les versions qu'elle compare, ou `None` si elle n'est plus
    /// attendue.
    fn revenue(&mut self, numero: u64) -> Option<[u64; 2]> {
        let (_, versions) = self.en_cours.take_if(|(attendue, _)| *attendue == numero)?;
        Some(versions)
    }

    /// Une seconde a passé depuis la demande `numero`.
    fn reposee(&mut self, numero: u64) {
        self.repos.take_if(|derniere| *derniere == numero);
    }
}

/// Ce qu'un ouvrier a trouvé pour la demande `numero`.
pub(super) struct Comparee {
    numero: u64,
    /// `None` : rien ne l'a cherché, c'est déjà su.
    distincts: Option<Distincts>,
    /// `None` : un des dossiers ne se lit pas en entier.
    trouvees: Option<([Differences; 2], Caches)>,
}

impl Liaison {
    /// Pourquoi les deux dossiers ne se comparent pas ; vide s'ils se comparent.
    pub(super) fn refus_de_comparer(&self) -> &'static str {
        let panneaux = [Some(self.nav.panneau()), self.nav.en_face()];
        let mut refus = panneaux.into_iter().flatten().filter_map(refus_de);
        let meme = || self.est_le_meme_dossier().then_some(MEME);
        refus.next().or_else(meme).unwrap_or_default()
    }

    /// Vrai si les deux panneaux qui se voient montrent, on le sait, le même dossier.
    fn est_le_meme_dossier(&self) -> bool {
        (self.face_a_face()).is_some_and(|[un, deux]| un.meme_dossier_que(deux))
    }

    /// Vrai si la comparaison a de quoi remplir le bandeau.
    pub(super) fn a_des_reserves(&self) -> bool {
        (self.comparaison.as_ref()).is_some_and(|c| !c.reserves.is_empty())
    }

    /// « Comparer » : allume la comparaison des deux dossiers qui se voient, ou l'éteint.
    pub(super) fn basculer_la_comparaison(&mut self) {
        if self.comparaison.is_some() {
            self.couper_la_comparaison();
        } else if let Some(sujets) = self.sujets_a_comparer()
            && !self.est_le_meme_dossier()
        {
            outils::profondeur::couper(self);
            self.comparaison = Some(Comparaison::nouvelle(sujets));
            self.dire_la_comparaison(true);
            self.suivre_la_comparaison();
        }
    }

    /// Vrai tant qu'un ouvrier compare.
    pub(super) fn compare_encore(&self) -> bool {
        (self.comparaison.as_ref()).is_some_and(|c| c.en_cours.is_some())
    }

    /// Les deux panneaux, s'ils se voient tous les deux.
    fn face_a_face(&self) -> Option<[&Panneau; 2]> {
        self.face_visible()?;
        let panneau = |cote| self.nav.rangee(cote).map(|rangee| rangee.panneau());
        Some([panneau(Cote::Premier)?, panneau(Cote::Second)?])
    }

    /// Ce que montrent les deux panneaux, s'ils se voient et se comparent.
    pub(super) fn sujets_a_comparer(&self) -> Option<[Sujet; 2]> {
        self.face_visible()?;
        let sujet = |cote| {
            let rangee = self.nav.rangee(cote)?;
            if refus_de(rangee.panneau()).is_some() {
                return None;
            }
            Some((rangee.numero_onglet(), rangee.panneau().ouvertures()))
        };
        Some([sujet(Cote::Premier)?, sujet(Cote::Second)?])
    }

    /// Un des dossiers a pu changer : la comparaison s'éteint si ce n'est plus le même ou s'il ne
    /// se voit plus, et se refait s'il a été relu. Pendant une relecture, elle reste telle quelle ;
    /// sans dossier lisible, plus rien n'est marqué.
    pub(super) fn suivre_la_comparaison(&mut self) {
        let Some(comparaison) = &self.comparaison else {
            return;
        };
        if self.sujets_a_comparer() != Some(comparaison.sujets) {
            self.couper_la_comparaison();
            return;
        }
        if self.est_le_meme_dossier() {
            return self.arreter_sur_le_meme();
        }
        let Some([un, deux]) = self.face_a_face() else {
            return;
        };
        // Une liste d'avant le silence de son partage ne se compare pas non plus.
        let illisible = |panneau: &Panneau| {
            panneau.erreur.is_some() || panneau.gardee().is_some() || panneau.panne().is_some()
        };
        if illisible(un) || illisible(deux) {
            if comparaison.montrees.is_some() {
                self.montrer_les_differences(None, Default::default());
                self.dire_les_reserves(String::new());
            }
            return;
        }
        let versions = [un.version_du_dossier(), deux.version_du_dossier()];
        if !comparaison.a_refaire(versions) {
            return;
        }
        let a_verifier = match comparaison.distincts {
            None => endroits([un, deux]),
            Some(_) => None,
        };
        let jeton = Jeton::new(Arc::clone(&comparaison.arret), 0);
        if let (Some(un), Some(deux)) = (cote_lu(un), cote_lu(deux)) {
            self.lancer_la_comparaison(versions, [un, deux], a_verifier, jeton);
        }
    }

    /// `a_verifier` : ce qui dira si ce sont deux dossiers, tant qu'on ne le sait pas.
    fn lancer_la_comparaison(
        &mut self,
        versions: [u64; 2],
        cotes: [CoteLu; 2],
        a_verifier: Option<Endroits>,
        jeton: Jeton,
    ) {
        let numero = nouvelle_generation();
        let poster = self.disposes.poster.clone();
        let voir_caches = caches::montres();
        let annuaire = exterieur::avec(Exterieur::lieux);
        let lancement = lancer("recif-comparaison", move || {
            let distincts = a_verifier.map(|endroits| endroits.distincts(&*annuaire, &jeton));
            let trouvees = comparer_face_a_face(cotes, voir_caches).ok();
            let trouvees = trouvees.map(|(differences, caches)| {
                let par_nom = |d: Vec<_>| Differences::simples(d.into_iter().collect());
                (differences.map(par_nom), caches)
            });
            poster(Message::Comparaison(Comparee {
                numero,
                distincts,
                trouvees,
            }));
        });
        match lancement {
            Ok(()) => {
                if let Some(comparaison) = &mut self.comparaison {
                    comparaison.partie(numero, versions);
                }
                let fenetre = self.numero;
                Timer::single_shot(REPOS, move || {
                    agir(fenetre, move |liaison| {
                        if let Some(comparaison) = &mut liaison.comparaison {
                            comparaison.reposee(numero);
                            liaison.suivre_la_comparaison();
                        }
                    });
                });
            }
            Err(e) => {
                signaler(format_args!("Comparaison des dossiers impossible : {e}"));
                self.couper_la_comparaison();
            }
        }
    }

    /// Un ouvrier a répondu. Sa réponse se montre même si un dossier a changé entre-temps : les
    /// marques vont par nom, et une ligne partie n'en prend aucune. La comparaison se refait ensuite.
    pub(super) fn recevoir_la_comparaison(&mut self, comparee: Comparee) {
        let Some(comparaison) = &mut self.comparaison else {
            return;
        };
        let Some(versions) = comparaison.revenue(comparee.numero) else {
            return;
        };
        comparaison.distincts = comparee.distincts.or(comparaison.distincts);
        let (sujets, distincts) = (comparaison.sujets, comparaison.distincts);
        if distincts == Some(Distincts::Non) {
            return self.arreter_sur_le_meme();
        }
        let lisibles = (self.face_a_face()).is_some_and(|deux| {
            deux.iter()
                .all(|p| p.erreur.is_none() && p.panne().is_none())
        });
        if lisibles && self.sujets_a_comparer() == Some(sujets) {
            let doute = (distincts == Some(Distincts::SansPreuve)).then(|| DOUTE.to_owned());
            let (differences, caches) = match comparee.trouvees {
                Some((differences, caches)) => (differences, caches.dits()),
                None => (Default::default(), Some(CACHES_ILLISIBLES.to_owned())),
            };
            self.montrer_les_differences(Some(versions), differences);
            let reserves: Vec<_> = [doute, caches].into_iter().flatten().collect();
            self.dire_les_reserves(reserves.join(". "));
        }
        self.suivre_la_comparaison();
    }

    /// Les deux côtés montrent le même dossier : rien à comparer.
    fn arreter_sur_le_meme(&mut self) {
        self.couper_la_comparaison();
        self.dire(format!("{MEME}."));
    }

    /// Ce qui oblige à se méfier des marques, ou ce qu'elles ne montrent pas, tient dans le bandeau tant que c'est vrai.
    fn dire_les_reserves(&mut self, reserves: String) {
        match &mut self.comparaison {
            Some(comparaison) if comparaison.reserves != reserves => {
                comparaison.reserves.clone_from(&reserves);
            }
            _ => return,
        }
        self.remplir_le_bandeau(reserves);
    }

    fn remplir_le_bandeau(&mut self, texte: String) {
        if let Some(ui) = self.ui.upgrade() {
            let bandeau = ui.global::<ComparaisonProfonde>();
            bandeau.set_bilan(texte.into());
            bandeau.set_a_lire(false);
        }
        self.poser_la_mise_en_page();
    }

    fn montrer_les_differences(&mut self, versions: Option<[u64; 2]>, trouvees: [Differences; 2]) {
        if let Some(comparaison) = &mut self.comparaison {
            comparaison.montrees = versions;
        }
        self.poser_les_differences(trouvees);
    }

    /// Celles de chaque panneau, le premier d'abord.
    pub(super) fn poser_les_differences(&mut self, trouvees: [Differences; 2]) {
        for (vue, differences) in self.vues.iter_mut().zip(trouvees) {
            if let Some(vue) = vue {
                vue.liste.poser_les_differences(differences);
            }
        }
    }

    /// Éteint la comparaison, simple ou en profondeur : plus rien n'est marqué. Une réponse encore attendue sera jetée.
    pub(super) fn couper_la_comparaison(&mut self) {
        outils::profondeur::couper(self);
        if let Some(comparaison) = self.comparaison.take() {
            self.montrer_les_differences(None, Default::default());
            self.dire_la_comparaison(false);
            if !comparaison.reserves.is_empty() {
                self.remplir_le_bandeau(String::new());
            }
        }
    }

    /// Les deux panneaux viennent de changer de côté : la comparaison les suit. Une réponse encore
    /// attendue les nommerait à l'envers : elle se redemande.
    pub(super) fn echanger_la_comparaison(&mut self) {
        outils::profondeur::echanger(self);
        if let Some(comparaison) = &mut self.comparaison {
            comparaison.sujets.reverse();
            comparaison.montrees = comparaison.montrees.map(|[un, deux]| [deux, un]);
            comparaison.en_cours = None;
            comparaison.repos = None;
        }
    }

    fn dire_la_comparaison(&self, allumee: bool) {
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<Panneaux>().set_comparaison(allumee);
        }
    }
}

/// Pourquoi ce panneau ne se compare à aucun autre : une vue à plat n'est pas un dossier (R846), et
/// « Partout » cache le sien.
fn refus_de(panneau: &Panneau) -> Option<&'static str> {
    if panneau.en_partout() {
        return Some("Pas dans « Partout »");
    }
    match panneau.genre() {
        GenreDEndroit::Dossier => panneau.a_plat().then_some(PAS_A_PLAT),
        GenreDEndroit::Page => Some("Pas sur une page"),
        GenreDEndroit::Corbeille => Some("Pas dans la corbeille"),
        GenreDEndroit::Recents => Some("Pas dans les Récents"),
        GenreDEndroit::Ailleurs if panneau.docker().is_some() => Some("Pas chez les conteneurs"),
        GenreDEndroit::Ailleurs if !panneau.peut_recevoir_ailleurs() => Some(PAS_LU),
        // Ce qui y manque passerait pour seul en face.
        GenreDEndroit::Ailleurs => (!panneau.est_entier_ailleurs()).then_some(LISTE_INCOMPLETE),
    }
}

fn endroits([un, deux]: [&Panneau; 2]) -> Option<Endroits> {
    let ici = |panneau: &Panneau| panneau.dossier_de_l_onglet().map(Path::to_path_buf);
    Some(match (un.lieu_distant(), deux.lieu_distant()) {
        (Some(un), Some(deux)) => {
            let parente = parente(&un.hote, &deux.hote);
            Endroits::LaBas([un.clone(), deux.clone()], parente)
        }
        (Some(_), None) => Endroits::UnSeulIci(ici(deux)?),
        (None, Some(_)) => Endroits::UnSeulIci(ici(un)?),
        (None, None) => Endroits::Ici([ici(un)?, ici(deux)?]),
    })
}

fn cote_lu(panneau: &Panneau) -> Option<CoteLu> {
    Some(CoteLu {
        entrees: panneau.dossier_entier()?,
        ici: panneau.dossier_de_l_onglet().map(Path::to_path_buf),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_dossier_qui_change_sans_arret_garde_ses_marques_et_se_recompare_une_fois_par_seconde() {
        let mut c = Comparaison::nouvelle([(1, 1), (2, 1)]);
        assert!(c.a_refaire([1, 1]), "la première part tout de suite");
        c.partie(10, [1, 1]);
        // Le dossier change avant la réponse, puis encore : elle compte quand même.
        assert!(!c.a_refaire([2, 1]));
        assert_eq!(c.revenue(9), None, "une réponse d'avant");
        assert_eq!(c.revenue(10), Some([1, 1]));
        c.montrees = Some([1, 1]);
        for version in 3..50 {
            assert!(!c.a_refaire([version, 1]), "avant la seconde");
        }
        c.reposee(9);
        assert!(!c.a_refaire([50, 1]), "la seconde d'une autre");
        c.reposee(10);
        assert!(c.a_refaire([50, 1]));
        assert!(!c.a_refaire([1, 1]), "rien n'a changé");
    }
}
