//! Les couleurs que montre la liste de chaque panneau. Elles se cherchent quand ce qu'il montre a fini de se lire, sur
//! un ouvrier, et se posent sur les lignes déjà là. Une seule recherche est attendue par panneau : une autre qui part
//! (il est allé ailleurs, une étiquette a changé) fait jeter la réponse de la première, qui finit de lire pour rien.
//! Quand sa liste change sans arrêt, il en part une par seconde ; un geste sur une étiquette, lui, n'attend pas.
//!
//! D'un dossier, l'ouvrier lit tout d'une passe. Ailleurs (une page, les Récents, une recherche, une vue à plat), les
//! chemins se rassemblent par tranches, pour ne pas tenir le fil de l'interface ; ce qui dort ne se réveille pas
//! ([`etiquettes::chercher_parmi`]). Un dossier qui dort non plus, quand sa liste n'a pas changé : seule une étiquette
//! l'a fait.

use std::ops::Range;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use recif_core::disposition::Cote;

use crate::etiquettes::{self, Recherche, Releve};
use crate::incidents::{signaler, sur_la_boucle};
use crate::liaison::{Liaison, agir};
use crate::liste::Etiquettes;
use crate::ouvriers::{lancer, nouvelle_generation};
use crate::panneau::{GenreDEndroit, Panneau};

/// Ce qui sépare au moins deux recherches d'un même panneau.
const REPOS: Duration = Duration::from_secs(1);
/// Ce qui se parcourt d'une liste en un tour de la boucle.
const TRANCHE: usize = 5_000;

/// Ce que montre un panneau : tout d'un dossier, ou des éléments pris un à un.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sorte {
    Dossier,
    Epars,
}

/// Où est un panneau : ailleurs, ses couleurs n'ont plus de sens. Une recherche dans son dossier, elle, les garde.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    onglet: u64,
    ouvertures: u64,
}

/// Une place, et les versions de ce qui y est montré.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Source {
    place: Place,
    sorte: Sorte,
    liste: u64,
    fiches: u64,
}

/// Où en est la recherche des couleurs d'un panneau.
#[derive(Debug, Default)]
pub(super) struct Suivi {
    ici: Option<(Place, Sorte)>,
    /// Ce dont les couleurs se montrent, ou se cherchent.
    source: Option<Source>,
    /// Ce dont les couleurs se sont déjà montrées : les chercher de nouveau ne vient que d'une étiquette.
    montree: Option<Source>,
    /// La recherche en cours : une réponse qui porte un autre numéro se jette.
    en_cours: Option<u64>,
    /// Quand la dernière est partie.
    partie: Option<Instant>,
}

impl Suivi {
    /// La réponse `numero` arrive ; faux si elle n'est plus attendue.
    fn revenue(&mut self, numero: u64) -> bool {
        self.en_cours
            .take_if(|attendue| *attendue == numero)
            .is_some()
    }

    pub(super) fn cherche(&self) -> bool {
        self.en_cours.is_some()
    }

    #[cfg(test)]
    pub(super) fn est_partie(&self) -> bool {
        self.partie.is_some()
    }

    fn partir(&mut self) -> u64 {
        let numero = nouvelle_generation();
        self.en_cours = Some(numero);
        numero
    }
}

/// Ce que montre ce panneau, s'il peut avoir des couleurs.
fn source_de(onglet: u64, panneau: &Panneau) -> Option<Source> {
    let resultats = panneau.resultats().is_some_and(|r| r.actifs());
    let sorte = match panneau.genre() {
        _ if panneau.en_partout() => Sorte::Epars,
        GenreDEndroit::Corbeille | GenreDEndroit::Ailleurs => return None,
        GenreDEndroit::Page | GenreDEndroit::Recents => Sorte::Epars,
        GenreDEndroit::Dossier if panneau.erreur.is_some() => return None,
        GenreDEndroit::Dossier if resultats || panneau.a_plat() => Sorte::Epars,
        GenreDEndroit::Dossier => Sorte::Dossier,
    };
    let contenu = panneau.contenu();
    Some(Source {
        place: Place {
            onglet,
            ouvertures: panneau.ouvertures(),
        },
        sorte,
        // Un tri ne change pas ce que contient un dossier.
        liste: match sorte {
            Sorte::Dossier => panneau.version_du_dossier(),
            Sorte::Epars => contenu.version(),
        },
        fiches: contenu.version_des_fiches(),
    })
}

/// Fait `travail` sur un ouvrier, puis `rendre` dans la fenêtre, avec ce qu'il a donné ; faux si aucun ne naît.
fn sur_un_ouvrier<T: Send + 'static>(
    fenetre: u64,
    travail: impl FnOnce() -> T + Send + 'static,
    rendre: impl FnOnce(&mut Liaison, T) + Send + 'static,
) -> bool {
    let lance = lancer("recif-bandes", move || {
        let rendu = travail();
        sur_la_boucle(
            || "les étiquettes d'une liste",
            move || agir(fenetre, move |liaison| rendre(liaison, rendu)),
        );
    });
    if let Err(e) = &lance {
        signaler(format_args!(
            "Les étiquettes d'une liste ne se cherchent pas, leur ouvrier n'a pas pu naître : {e}"
        ));
    }
    lance.is_ok()
}

impl Liaison {
    fn suivi(&mut self, cote: Cote) -> &mut Suivi {
        &mut self.outils.etiquettes.suivis[cote.rang()]
    }

    fn source_des_etiquettes(&self, cote: Cote) -> Option<Source> {
        self.vue(cote)?;
        let rangee = self.nav.rangee(cote)?;
        source_de(rangee.numero_onglet(), rangee.panneau())
    }

    /// Le côté dont la recherche `numero` est en cours ; `None` si plus rien ne l'attend.
    fn cote_cherche(&self, numero: u64) -> Option<Cote> {
        let suivis = &self.outils.etiquettes.suivis;
        Cote::TOUS
            .into_iter()
            .find(|cote| suivis[cote.rang()].en_cours == Some(numero))
    }

    /// Cherche les couleurs de ce que montre ce côté, s'il a changé.
    pub(super) fn suivre_les_etiquettes(&mut self, cote: Cote) {
        if self.nav.est_suspendue() {
            return;
        }
        let source = self.source_des_etiquettes(cote);
        let ici = source.map(|source| (source.place, source.sorte));
        let avant = self.suivi(cote).ici;
        if avant != ici {
            // Revenir sur un onglet ou fermer une recherche relit le dossier, même endormi : c'est l'utilisateur qui le
            // demande.
            *self.suivi(cote) = Suivi {
                ici,
                ..Suivi::default()
            };
            if avant.map(|(place, _)| place) != ici.map(|(place, _)| place) {
                self.poser_les_bandes(cote, Etiquettes::new());
            }
        }
        let Some(source) = source else {
            return;
        };
        let lit = (self.nav.rangee(cote)).is_some_and(|r| r.panneau().lit_encore());
        let suivi = self.suivi(cote);
        if lit || suivi.en_cours.is_some() || suivi.source == Some(source) {
            return;
        }
        let depuis = suivi.partie.map_or(REPOS, |partie| partie.elapsed());
        match REPOS.checked_sub(depuis).filter(|reste| !reste.is_zero()) {
            Some(reste) => self.patienter(cote, reste),
            None => self.chercher_les_etiquettes(cote, source),
        }
    }

    /// Une recherche est partie il y a peu : la suivante attend, et regardera la liste telle qu'elle sera.
    fn patienter(&mut self, cote: Cote, reste: Duration) {
        let numero = self.suivi(cote).partir();
        let reprendre = move |liaison: &mut Self, ()| {
            if let Some(cote) = liaison.cote_cherche(numero) {
                let suivi = liaison.suivi(cote);
                suivi.en_cours = None;
                suivi.partie = None;
                liaison.suivre_les_etiquettes(cote);
            }
        };
        if !sur_un_ouvrier(self.numero, move || thread::sleep(reste), reprendre) {
            self.suivi(cote).en_cours = None;
        }
    }

    fn chercher_les_etiquettes(&mut self, cote: Cote, source: Source) {
        let suivi = self.suivi(cote);
        suivi.source = Some(source);
        let Some(rangee) = self.nav.rangee(cote) else {
            return;
        };
        // Rien à chercher : aucune étiquette, nulle part.
        let base = rangee.panneau().base_des_noms();
        let Some(recherche) = base.and_then(etiquettes::chercher) else {
            return self.montrer_les_bandes(cote, Etiquettes::new());
        };
        let suivi = self.suivi(cote);
        let numero = suivi.partir();
        match source.sorte {
            Sorte::Dossier => {
                let recherche = match suivi.montree == Some(source) {
                    true => recherche.sans_reveil(),
                    false => recherche,
                };
                self.lire_les_etiquettes(cote, numero, recherche);
            }
            Sorte::Epars => self.rassembler(numero, 0, Vec::new()),
        }
    }

    /// Prend les chemins d'une tranche de la liste, puis de la suivante au tour d'après ; leurs étiquettes se cherchent
    /// à la fin, d'un coup. Ce qui n'est plus là n'en a pas.
    fn rassembler(&mut self, numero: u64, debut: usize, mut chemins: Vec<PathBuf>) {
        let Some(cote) = self.cote_cherche(numero) else {
            return;
        };
        let Some(rangee) = self.nav.rangee(cote) else {
            return;
        };
        let panneau = rangee.panneau();
        let suite = {
            let contenu = panneau.contenu();
            let entrees = contenu.entrees();
            let tranche = tranche(debut, entrees.len());
            let ici = (entrees[tranche.clone()].iter())
                .filter(|e| contenu.est_peut_etre_la(&e.nom))
                .filter_map(|e| panneau.chemin_de(&e.nom));
            chemins.extend(ici);
            (tranche.end < entrees.len()).then_some(tranche.end)
        };
        if let Some(suite) = suite {
            let fenetre = self.numero;
            sur_la_boucle(
                || "la suite des étiquettes d'une liste",
                move || agir(fenetre, move |l| l.rassembler(numero, suite, chemins)),
            );
            return;
        }
        // Rien à lire : cette recherche ne fera pas attendre celle de ce qui arrive. D'une liste encore vide, elle ne
        // dit rien des couleurs d'avant, que ses lignes vont peut-être reprendre.
        if panneau.contenu().entrees().is_empty() {
            self.suivi(cote).en_cours = None;
            return;
        }
        if chemins.is_empty() {
            return self.montrer_les_etiquettes(numero, None);
        }
        let base = panneau.dossier().map(PathBuf::from);
        match etiquettes::chercher_parmi(chemins) {
            Some(recherche) => {
                self.lire_les_etiquettes(cote, numero, recherche.nommer_depuis(base));
            }
            None => self.montrer_les_etiquettes(numero, None),
        }
    }

    fn lire_les_etiquettes(&mut self, cote: Cote, numero: u64, recherche: Recherche) {
        self.suivi(cote).partie = Some(Instant::now());
        let lire = move || recherche.lire();
        let parti = sur_un_ouvrier(self.numero, lire, move |liaison, releve| {
            liaison.montrer_les_etiquettes(numero, releve.as_ref());
        });
        if !parti {
            self.suivi(cote).en_cours = None;
        }
    }

    /// Le disque a répondu. Ses couleurs se montrent même si la liste a changé entre-temps : elles vont par nom, et une
    /// ligne partie n'en prend aucune. Elles se cherchent ensuite de nouveau.
    fn montrer_les_etiquettes(&mut self, numero: u64, releve: Option<&Releve>) {
        let Some(cote) = self.cote_cherche(numero) else {
            return;
        };
        self.suivi(cote).revenue(numero);
        let couleurs = releve.map_or_else(|| Ok(Etiquettes::new()), etiquettes::rapprocher);
        let Ok(couleurs) = couleurs else {
            // Des fichiers ou des étiquettes ont changé pendant la lecture. Elle se refait, mais pas sans repos : ils
            // peuvent changer sans arrêt.
            self.suivi(cote).source = None;
            return self.suivre_les_etiquettes(cote);
        };
        self.montrer_les_bandes(cote, couleurs);
        self.suivre_les_etiquettes(cote);
    }

    /// Les couleurs trouvées : l'aperçu et le sous-menu disent celle du choix.
    fn montrer_les_bandes(&mut self, cote: Cote, couleurs: Etiquettes) {
        let suivi = self.suivi(cote);
        suivi.montree = suivi.source;
        self.poser_les_bandes(cote, couleurs);
        if cote == self.nav.actif() {
            self.etiqueter_l_apercu();
            super::remplir_le_menu(self);
        }
    }

    fn poser_les_bandes(&mut self, cote: Cote, couleurs: Etiquettes) {
        if let Some(vue) = self.vue_mut(cote) {
            vue.liste.poser_les_etiquettes(couleurs);
        }
    }

    /// Ce qui se montre de ce côté est à chercher de nouveau, sans attendre : une recherche en cours a pu partir trop
    /// tôt.
    fn rechercher_les_etiquettes(&mut self, cote: Cote) {
        let suivi = self.suivi(cote);
        suivi.source = None;
        suivi.en_cours = None;
        suivi.partie = None;
        self.suivre_les_etiquettes(cote);
    }

    /// Une étiquette a changé, ici ou dans une autre fenêtre.
    pub(super) fn des_etiquettes_ont_change(&mut self) {
        for cote in Cote::TOUS {
            self.rechercher_les_etiquettes(cote);
        }
    }

    /// Les deux panneaux viennent de changer de côté : leurs recherches les suivent.
    pub(in crate::liaison) fn echanger_les_etiquettes(&mut self) {
        self.outils.etiquettes.suivis.reverse();
    }
}

/// Celle qui commence à `debut`, dans une liste de `nombre` éléments.
fn tranche(debut: usize, nombre: usize) -> Range<usize> {
    let debut = debut.min(nombre);
    debut..(debut + TRANCHE).min(nombre)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_reponse_perimee_se_jette() {
        let mut suivi = Suivi::default();
        let premiere = suivi.partir();
        // Le panneau a changé de dossier : une autre recherche est partie.
        let seconde = suivi.partir();
        assert!(!suivi.revenue(premiere));
        assert_eq!(
            suivi.en_cours,
            Some(seconde),
            "la bonne est encore attendue"
        );
        assert!(suivi.revenue(seconde));
        assert!(!suivi.revenue(seconde), "une seule fois");
    }

    #[test]
    fn une_longue_liste_se_parcourt_par_tranches() {
        let mut debut = 0;
        let mut tours = Vec::new();
        while debut < 12_000 {
            let tranche = tranche(debut, 12_000);
            tours.push(tranche.len());
            debut = tranche.end;
        }
        assert_eq!(tours, [5_000, 5_000, 2_000]);
        // La liste a raccourci entre deux tours.
        assert!(tranche(10_000, 3).is_empty());
    }
}
