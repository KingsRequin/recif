//! Les avis de la barre d'état ; ceux des opérations et des lancements, remis à la fenêtre qui les dira.

pub(super) mod gardes;

use std::sync::Arc;
use std::time::Instant;

use recif_core::citation::sans_noms;
use recif_core::etiquettes::Retrait;
use recif_core::pages::GesteDePage;
use recif_ui::Panneaux;
use slint::ComponentHandle;

use super::{FENETRES, Liaison, Regard, a_chaque_fenetre, agir};
use crate::actions::chantier::{AvisDArrivee, Promesse, Sinon, avec_chantier};
use crate::exterieur::{Programme, SiEchec};
use crate::incidents::sur_la_boucle;
use crate::maj::Version;
use crate::reglages::cibles::Retire;
use crate::{barre_bas, journal};

/// Ce que fait le bouton d'un avis.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum GesteDit {
    Page(GesteDePage),
    Etiquettes(Retrait),
    /// L'opération de ce rang, tant que Ctrl+Z la défait.
    Operation(u64),
    /// Les favoris retirés d'un même dossier, le dernier de la liste d'abord.
    Favoris(Vec<Retire>),
    /// Les journaux du conteneur qu'il nomme.
    Journaux(Programme),
    /// La question de Docker qui se prépare.
    Question,
    /// La page de ce que cette version a de neuf.
    Nouveautes(Version),
}

impl GesteDit {
    fn bouton(&self) -> &'static str {
        match self {
            Self::Page(_) | Self::Etiquettes(_) | Self::Operation(_) | Self::Question => "Annuler",
            Self::Favoris(_) => "Remettre",
            Self::Journaux(_) => "Voir les journaux",
            Self::Nouveautes(_) => "Nouveautés",
        }
    }
}

/// L'avis de la barre d'état.
pub(super) struct AvisMontre {
    /// Ce qu'on voyait.
    pub regard: Regard,
    pub dit: Instant,
    /// Celui de son bouton.
    pub geste: Option<GesteDit>,
    /// Ce qu'il promet de Ctrl+Z, et ce qu'il dira quand ce ne sera plus vrai.
    pub promesse: Option<(Promesse, String)>,
}

impl Liaison {
    /// Montre `texte` dans la barre d'état, jusqu'au premier changement de dossier ou de
    /// sélection.
    pub(crate) fn dire(&mut self, texte: String) {
        self.dire_a_l_instant(texte, Instant::now());
    }

    pub(crate) fn dire_a_l_instant(&mut self, texte: String, dit: Instant) {
        self.poser_l_avis(
            &texte,
            Some(AvisMontre {
                regard: Regard::de(&self.nav),
                dit,
                geste: None,
                promesse: None,
            }),
        );
    }

    /// L'avis que la fenêtre vient de dire promet que Ctrl+Z défera son geste.
    fn retenir_la_promesse(&mut self, promesse: Promesse, sinon: Sinon) {
        let sinon = sinon.lu_dans(self.nav.panneau().dossier());
        if let Some(avis) = &mut self.avis {
            avis.promesse = Some((promesse, sinon));
        }
    }

    /// Un geste a pu passer devant celui que dit l'avis, d'ici ou d'une autre fenêtre, ou la corbeille s'être
    /// vidée : il ne promet plus Ctrl+Z s'il ferait autre chose (R1369). Il part toujours quand il devait, ou quand
    /// l'opération que défait son « Annuler » l'est déjà.
    pub(super) fn corriger_l_avis(&mut self) {
        let geste = self.avis.as_ref().and_then(|avis| avis.geste.as_ref());
        if let Some(&GesteDit::Operation(rang)) = geste
            && !peut_se_defaire(rang)
        {
            self.oublier_l_avis();
            return;
        }
        let promesse = self.avis.as_ref().and_then(|avis| avis.promesse.as_ref());
        // Le chantier pris, la suite d'après le redemandera.
        let rompue = promesse
            .is_some_and(|(promesse, _)| avec_chantier(|c| !c.tient(promesse)).unwrap_or_default());
        if let Some(mut avis) = self.avis.take_if(|_| rompue)
            && let Some((_, sinon)) = avis.promesse.take()
        {
            self.poser_l_avis(&sinon, Some(avis));
        }
    }

    /// L'avis qui se montre a un bouton, qui fait `geste`.
    pub(super) fn offrir_un_bouton(&mut self, geste: GesteDit) {
        if let (Some(avis), Some(ui)) = (&mut self.avis, self.ui.upgrade()) {
            (ui.global::<Panneaux>()).set_avis_bouton(geste.bouton().into());
            avis.geste = Some(geste);
        }
    }

    /// L'avis de la barre d'état s'en va.
    pub(super) fn oublier_l_avis(&mut self) {
        self.poser_l_avis("", None);
    }

    /// Il laisse la place à ce qui se montre à côté de lui, sauf celui de la question qui se prépare (R2709).
    pub(super) fn laisser_partir_l_avis(&mut self) {
        let geste = self.avis.as_ref().and_then(|avis| avis.geste.as_ref());
        if geste != Some(&GesteDit::Question) {
            self.oublier_l_avis();
        }
    }

    /// `geste` est défait : l'avis qui le disait s'en va.
    pub(super) fn oublier_l_avis_de(&mut self, geste: &GesteDePage) {
        let avis = self.avis.as_ref();
        let dit = avis.and_then(|avis| avis.geste.as_ref());
        if matches!(dit, Some(GesteDit::Page(dit)) if dit == geste) {
            self.oublier_l_avis();
        }
    }

    /// La question que l'avis annonçait est posée, ou ne le sera pas.
    pub(super) fn oublier_l_avis_de_la_question(&mut self) {
        let geste = self.avis.as_ref().and_then(|avis| avis.geste.as_ref());
        if geste == Some(&GesteDit::Question) {
            self.oublier_l_avis();
        }
    }

    /// L'historique est effacé : aucun « Annuler » n'y rend plus rien.
    pub(super) fn oublier_l_avis_des_recents(&mut self) {
        let geste = self.avis.as_ref().and_then(|avis| avis.geste.as_ref());
        if matches!(geste, Some(GesteDit::Page(GesteDePage::Recents(_)))) {
            self.oublier_l_avis();
        }
    }

    /// Les favoris que l'avis proposait de remettre sont revenus autrement : son bouton ne ferait rien.
    pub(super) fn oublier_l_avis_des_favoris_revenus(&mut self) {
        let geste = self.avis.as_ref().and_then(|avis| avis.geste.as_ref());
        if let Some(GesteDit::Favoris(retires)) = geste
            && retires.iter().all(|retire| retire.place().is_none())
        {
            self.oublier_l_avis();
        }
    }

    fn poser_l_avis(&mut self, texte: &str, avis: Option<AvisMontre>) {
        self.avis = avis;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_etat_avis(match texte {
                "" => Default::default(),
                texte => barre_bas::citation(texte),
            });
            ui.global::<Panneaux>().set_avis_bouton("".into());
        }
    }
}

/// Un avis bref dans la barre d'état de la fenêtre `numero` : il part au premier changement
/// de dossier ou de sélection (R33).
pub fn dire(numero: u64, texte: String) {
    agir(numero, move |liaison| liaison.dire(texte));
}

/// Comme [`dire`], à la suite de l'avis qui se montre.
pub fn dire_a_la_suite(numero: u64, texte: String) {
    agir(numero, move |liaison| {
        let montre = liaison.ui.upgrade().map(|ui| ui.get_etat_avis().texte);
        let geste = liaison.avis.as_mut().and_then(|avis| avis.geste.take());
        liaison.dire(a_la_suite(&montre.unwrap_or_default(), &texte));
        // Ce que dit l'avis d'avant se lit toujours : ses nouveautés s'ouvrent encore.
        if let Some(geste @ GesteDit::Nouveautes(_)) = geste {
            liaison.offrir_un_bouton(geste);
        }
    });
}

/// Deux avis en un ; celui qui se lit déjà ne se répète pas.
pub fn a_la_suite(avant: &str, texte: &str) -> String {
    // Entier : « 3 éléments » n'est pas dans « 13 éléments ».
    let se_lit = |place: usize| {
        let (tete, suite) = (&avant[..place], &avant[place + texte.len()..]);
        (tete.is_empty() || tete.ends_with(". "))
            && (suite.is_empty() || suite.starts_with(". ") || texte.ends_with('.'))
    };
    match avant {
        "" => texte.to_owned(),
        _ if avant.match_indices(texte).any(|(place, _)| se_lit(place)) => avant.to_owned(),
        _ if avant.ends_with('.') => format!("{avant} {texte}"),
        _ => format!("{avant}. {texte}"),
    }
}

/// Dit `texte` dans la barre d'état de la fenêtre `fenetre`, ou d'une autre fenêtre montrée si
/// elle a été fermée entre-temps, sinon au journal : l'avis d'une opération ou d'un lancement
/// qui finit après la fermeture de sa fenêtre.
pub(super) fn dire_a(fenetre: u64, texte: String) {
    match destinataire(fenetre, &fenetres_montrees()) {
        Some(numero) => dire(numero, texte),
        None => journal::info(format_args!(
            "Avis sans fenêtre montrée pour le dire : {}",
            sans_noms(&texte)
        )),
    }
}

/// Comme [`dire_a`], avec un bouton qui fait `geste`.
pub(super) fn dire_avec_un_geste(fenetre: u64, texte: String, geste: Option<GesteDit>) {
    match (geste, destinataire(fenetre, &fenetres_montrees())) {
        (Some(geste), Some(numero)) => agir(numero, move |liaison| {
            liaison.dire(texte);
            liaison.offrir_un_bouton(geste);
        }),
        _ => dire_a(fenetre, texte),
    }
}

/// La fenêtre qui vient de dire `dit`, seul ou parmi d'autres avis, offre les nouveautés de `version`.
pub(crate) fn offrir_les_nouveautes(dit: &'static str, version: Version) {
    a_chaque_fenetre(move |liaison| {
        let montre = liaison.ui.upgrade().map(|ui| ui.get_etat_avis().texte);
        if montre.is_some_and(|montre| montre.contains(dit)) {
            liaison.offrir_un_bouton(GesteDit::Nouveautes(version));
        }
    });
}

/// Le chantier pris, on ne sait pas : la suite d'après le redemandera.
fn peut_se_defaire(rang: u64) -> bool {
    avec_chantier(|c| c.peut_defaire(rang)).unwrap_or(true)
}

/// L'avis que [`dire_a`], ou [`dire_l_arrivee`], vient de dire pour la fenêtre `fenetre` promet Ctrl+Z.
pub(super) fn promettre(fenetre: u64, promesse: Promesse, sinon: Sinon) {
    if let Some(numero) = destinataire(fenetre, &fenetres_montrees()) {
        agir(numero, move |liaison| {
            liaison.retenir_la_promesse(promesse, sinon);
        });
    }
}

/// Dit `texte` dans la fenêtre où est l'utilisateur, ou dans une autre fenêtre montrée : un avis qui ne
/// vient du geste d'aucune.
pub fn dire_ou_l_on_est(texte: &str) {
    let active = |&numero: &u64| {
        let partage = FENETRES.with(|r| r.borrow().trouver(numero));
        partage.is_some_and(|partage| partage.try_borrow().map_or(true, |l| !l.inactive))
    };
    let montrees = fenetres_montrees();
    let numero = montrees.iter().copied().find(active).unwrap_or_default();
    dire_a(numero, texte.to_owned());
}

/// De quoi dire, de n'importe quel fil, qu'un lancement demandé dans la fenêtre `numero` a échoué.
pub(super) fn avis_d_un_lancement(numero: u64) -> SiEchec {
    Arc::new(move |texte: String| {
        let pour_le_journal = sans_noms(&texte);
        sur_la_boucle(
            move || format!("l'avis « {pour_le_journal} »"),
            move || dire_a(numero, texte),
        );
    })
}

/// Dit la fin d'un envoi, comme [`dire_a`], selon le dossier que montre alors le panneau actif. Son « Annuler » défait
/// l'opération `annulable`, si elle le peut encore.
pub(super) fn dire_l_arrivee(fenetre: u64, avis: AvisDArrivee, annulable: Option<u64>) {
    match destinataire(fenetre, &fenetres_montrees()) {
        Some(numero) => agir(numero, move |liaison| {
            let texte = avis.lu_dans(liaison.nav.panneau().dossier());
            liaison.dire(texte);
            if let Some(rang) = annulable.filter(|&rang| peut_se_defaire(rang)) {
                liaison.offrir_un_bouton(GesteDit::Operation(rang));
            }
        }),
        None => dire_a(fenetre, avis.lu_dans(None)),
    }
}

/// La fenêtre qui dira l'avis de la fenêtre `fenetre` : elle-même si elle est montrée, sinon la
/// première des autres fenêtres `montrees` ; aucune s'il n'y en a pas.
fn destinataire(fenetre: u64, montrees: &[u64]) -> Option<u64> {
    if montrees.contains(&fenetre) {
        Some(fenetre)
    } else {
        montrees.first().copied()
    }
}

/// Vrai si la fenêtre `numero` est montrée à l'écran.
pub(super) fn est_a_l_ecran(numero: u64) -> bool {
    fenetres_montrees().contains(&numero)
}

/// Les fenêtres montrées à l'écran, dans l'ordre de leur inscription. Une fenêtre occupée (son
/// action en cours) compte pour montrée.
fn fenetres_montrees() -> Vec<u64> {
    FENETRES.with(|registre| {
        let registre = registre.borrow();
        registre
            .numeros()
            .into_iter()
            .filter(|&numero| {
                registre.trouver(numero).is_some_and(|partage| {
                    partage
                        .try_borrow()
                        .map_or(true, |liaison| liaison.est_montree())
                })
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_avis_d_une_fenetre_fermee_va_a_une_autre() {
        assert_eq!(destinataire(2, &[1, 2, 3]), Some(2), "elle-même d'abord");
        assert_eq!(destinataire(4, &[3, 1]), Some(3), "la première des autres");
        assert_eq!(destinataire(4, &[]), None, "aucune : le journal");
    }
}
