//! Ce que Slint montre d'un panneau : sa liste, les modèles de ses onglets et de ses segments, et
//! l'écriture de l'état de sa [`Rangee`] dans la fenêtre. Seul ce qui a changé est réécrit.

use std::rc::Rc;

use recif_core::chemin::{Repli, lettre_du_chemin};
use recif_core::disposition::Cote;
use recif_core::disque::famille_du_disque;
use recif_core::grille::Grille;
use recif_core::historique::Lieu;
use recif_core::pages::{OrdreDesFiches, Pages};
use recif_core::requete::Filtres;
use recif_core::vues::Crans;
use recif_ui::{
    AdresseUi, Citation, CoteUi, EnteteCorbeilleUi, EnteteJeuxUi, EnteteRecentsUi, EtatUi, Famille,
    FenetrePrincipale, FiltresUi, ModeAdresse, OngletVue, OngletsUi, Panneaux, SegmentVue, SigneUi,
    VueListe,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::Liaison;
use super::actions::possibles::montre_de;
use super::ailleurs::poser_les_boutons;
use super::ailleurs::terminal::{chez_un_serveur, refus_du_terminal};
use super::docker::{VueDeDocker, ou_ouvrir};
use super::pages::signe_de;
use super::recherche::AppelDuChamp;
use super::vues::rang_de;
use crate::actions::Montre;
use crate::ailleurs::adresse::DOCKER;
use crate::apercu::Tir;
use crate::barre_bas::{Etat, citation, citation_d_un_dossier};
use crate::barre_laterale::ailleurs::signe_de_l_hote;
use crate::liste::{Liste, ReponseListe, famille_ui, message, modifier_la_vue, vue_ui};
use crate::modeles::poser;
use crate::navigation::rangee::Rangee;
use crate::navigation::rangee::adresse::avant_plis;
use crate::ouvriers::Retour;
use crate::pages;
use crate::panneau::{Panneau, Resultats};
use crate::reglages;
use crate::sous_dossiers::Destination;

/// La plus petite largeur laissée au dossier courant : sa flèche et un peu de son nom.
const DERNIER_MIN: f32 = 32.0;

/// Un côté, tel que Slint le nomme.
pub(crate) fn cote_ui(cote: Cote) -> CoteUi {
    match cote {
        Cote::Premier => CoteUi::Premier,
        Cote::Second => CoteUi::Second,
    }
}

/// Le côté que Slint nomme.
pub(crate) fn cote_de(cote: CoteUi) -> Cote {
    match cote {
        CoteUi::Premier => Cote::Premier,
        CoteUi::Second => Cote::Second,
    }
}

/// Ce que montre la barre d'adresse : le chemin, sa saisie ou la recherche.
pub(super) fn mode_de(rangee: &Rangee) -> ModeAdresse {
    if rangee.saisie().is_some() {
        ModeAdresse::Saisie
    } else if rangee.panneau().recherche().is_some() {
        ModeAdresse::Recherche
    } else {
        ModeAdresse::Chemin
    }
}

fn filtres_ui(filtres: &Filtres) -> FiltresUi {
    FiltresUi {
        images: filtres.contient(recif_core::famille::Famille::Image),
        videos: filtres.contient(recif_core::famille::Famille::Video),
        sons: filtres.contient(recif_core::famille::Famille::Son),
        documents: filtres.contient(recif_core::famille::Famille::Document),
        dossiers: filtres.contient(recif_core::famille::Famille::Dossier),
    }
}

/// Un panneau, tel que Slint le montre.
pub(super) struct VuePanneau {
    cote: Cote,
    pub(super) liste: Liste,
    pub(super) docker: VueDeDocker,
    /// Ctrl+molette, d'un cran à l'autre.
    pub(super) crans: Crans,
    modele_onglets: Rc<VecModel<OngletVue>>,
    modele_segments: Rc<VecModel<SegmentVue>>,
    /// La version du chemin dont les segments sont dans le modèle : une autre les recrée, et
    /// Slint les remesure.
    version_montree: Option<u64>,
    /// Armé tant qu'une recherche en cours peut encore se dire longue (R820).
    pub(super) attente: Tir,
    /// De même pour la connexion à un hôte distant.
    pub(super) connexion: Tir,
    /// Le chemin que la barre d'état montre, et ses formes : les mêmes ne la redessinent pas.
    chemin: (String, Citation),
}

impl VuePanneau {
    /// La vue du panneau `cote` de la fenêtre `ui` ; les ouvriers de sa liste rapportent par `poste`.
    pub(super) fn nouvelle(
        ui: &FenetrePrincipale,
        cote: Cote,
        poste: Retour<ReponseListe>,
    ) -> Self {
        Self {
            cote,
            liste: Liste::nouvelle(ui, cote, poste),
            docker: VueDeDocker::default(),
            crans: Crans::default(),
            modele_onglets: Rc::default(),
            modele_segments: Rc::default(),
            version_montree: None,
            attente: Tir::default(),
            connexion: Tir::default(),
            chemin: Default::default(),
        }
    }

    pub(super) fn montrer_onglets(&self, ui: &FenetrePrincipale, rangee: &Rangee) {
        let vues = rangee
            .panneaux()
            .map(|p| OngletVue {
                titre: p.titre().into(),
                chemin: match (p.dossier_de_l_onglet(), p.lieu_distant()) {
                    (Some(dossier), _) => crate::exterieur::avec(|e| {
                        e.chemin_montre(dossier).to_string_lossy().as_ref().into()
                    }),
                    (None, Some(lieu)) => lieu.affiche().into(),
                    (None, None) => match p.docker() {
                        Some(alias) => format!("{} › {DOCKER}", alias.texte()).into(),
                        None => p.titre().into(),
                    },
                },
                signe: signe_de(p),
            })
            .collect();
        poser(&self.modele_onglets, vues);
        let vue = OngletsUi {
            onglets: ModelRc::from(self.modele_onglets.clone()),
            actif: rangee.onglet_actif() as i32,
        };
        let panneaux = ui.global::<Panneaux>();
        match self.cote {
            Cote::Premier => panneaux.set_onglets_1(vue),
            Cote::Second => panneaux.set_onglets_2(vue),
        }
    }

    pub(super) fn montrer_adresse(
        &self,
        ui: &FenetrePrincipale,
        rangee: &Rangee,
        appel: AppelDuChamp,
    ) {
        let panneau = rangee.panneau();
        let vue = AdresseUi {
            segments: ModelRc::from(self.modele_segments.clone()),
            mode: mode_de(rangee),
            peut_reculer: panneau.historique.peut_reculer(),
            peut_avancer: panneau.historique.peut_avancer(),
            peut_monter: panneau.a_un_parent(),
            nom_dossier: panneau.titre().into(),
            invite: panneau.invite().into(),
            signe: signe_de(panneau),
            refus_des_assistants: refus_du_terminal(panneau).into(),
            ou_ouvrir: ou_ouvrir(panneau),
            chez_un_serveur: chez_un_serveur(panneau),
            saisie_texte: rangee.saisie().unwrap_or_default().into(),
            recherche_texte: (panneau.recherche())
                .map_or_else(SharedString::new, |r| r.texte.as_str().into()),
            // Le champ de recherche reprend son texte quand il montre une autre recherche.
            cle_recherche: panneau.resultats().map_or(0, |r| r.numero() as i32),
            recherche_rendue: panneau.resultats().is_some_and(Resultats::rendue),
            cherche: panneau.recherche().is_some(),
            partout: panneau.en_partout(),
            sans_partout: panneau.ne_cherche_qu_ici(),
            filtres: (panneau.recherche())
                .map_or_else(Default::default, |r| filtres_ui(&r.filtres)),
            appel_recherche: appel.numero,
            appel_choisit: appel.choisit,
        };
        let panneaux = ui.global::<Panneaux>();
        match self.cote {
            Cote::Premier => panneaux.set_adresse_1(vue),
            Cote::Second => panneaux.set_adresse_2(vue),
        }
    }

    pub(super) fn montrer_segments(&mut self, rangee: &Rangee) {
        let segments = rangee.segments();
        let racine = famille_de_la_racine(segments);
        let version = rangee.version_chemin();
        if self.version_montree != Some(version) {
            // Un autre chemin : Slint recrée ses segments, qui annoncent leurs largeurs.
            self.version_montree = Some(version);
            self.modele_segments
                .set_vec(vues_segments(segments, racine, None));
            return;
        }
        poser(
            &self.modele_segments,
            vues_segments(segments, racine, rangee.repli()),
        );
    }

    /// La liste du `panneau` montré : ses lignes, ou ce qui se dit à leur place, et son tri.
    pub(super) fn montrer_liste(&mut self, ui: &FenetrePrincipale, panneau: &Panneau) {
        let placer = self.liste.montrer(panneau);
        let par_nom = panneau.montre_les_jeux()
            && pages::avec(Pages::ordre_des_jeux) != Ok(OrdreDesFiches::Choisi);
        let jeux = EnteteJeuxUi {
            par_nom,
            masques: i32::try_from(panneau.jeux_masques()).unwrap_or(i32::MAX),
            masques_montres: panneau.montre_les_masques(),
        };
        modifier_la_vue(ui, self.cote, |vue| {
            vue.vue = match montre_de(panneau) {
                Montre::Corbeille => VueListe::Corbeille,
                Montre::Recents => VueListe::Recents,
                Montre::Dossier | Montre::Partout | Montre::Page | Montre::Ailleurs => {
                    vue_ui(panneau.vue().genre)
                }
                Montre::Docker => VueListe::Docker,
            };
            vue.mini = i32::from(panneau.vue().mini);
            vue.message = message(panneau).into();
            poser_les_boutons(vue, panneau);
            // Un lieu distant dont rien n'est lu n'a pas de colonnes ; tant qu'il se tait, elles restent.
            let sans_liste = panneau
                .message_d_ailleurs()
                .is_some_and(|dit| !dit.is_empty());
            vue.entete =
                panneau.erreur_montree().is_none() && !sans_liste && panneau.docker().is_none();
            vue.tri_colonne = rang_de(panneau.tri().colonne);
            vue.tri_croissant = panneau.tri().croissant;
            vue.jeux = jeux;
        });
        if let Some(haut) = placer {
            ui.invoke_placer_liste(cote_ui(self.cote), haut);
        }
        self.docker.montrer(ui, self.cote, panneau);
    }

    /// Les textes de la barre d'état, si la vue est à plat (le bouton des options le dit), et les en-têtes de la
    /// corbeille et des Récents.
    pub(super) fn montrer_etat(
        &mut self,
        ui: &FenetrePrincipale,
        etat: Etat,
        a_plat: bool,
        (corbeille, recents): (EnteteCorbeilleUi, EnteteRecentsUi),
    ) {
        let (dit, abreger): (_, fn(&str) -> Citation) = match etat.note.is_empty() {
            true => (etat.chemin, citation_d_un_dossier),
            false => (etat.note, citation),
        };
        if self.chemin.0 != dit {
            let citation = abreger(&dit);
            self.chemin = (dit, citation);
        }
        let vue = EtatUi {
            selection: etat.selection.into(),
            chemin: self.chemin.1.clone(),
            bouton: etat.bouton.into(),
            taille: etat.taille.into(),
            elements: etat.elements.into(),
            elements_courts: etat.elements_courts.into(),
            a_plat,
            libre: etat.libre.into(),
            ailleurs: etat.ailleurs,
            corbeille,
            recents,
        };
        let panneaux = ui.global::<Panneaux>();
        match self.cote {
            Cote::Premier => panneaux.set_etat_1(vue),
            Cote::Second => panneaux.set_etat_2(vue),
        }
    }
}

/// Les panneaux de la fenêtre, tels que Slint les montre.
impl Liaison {
    /// Celui de ce côté, s'il est là.
    pub(super) fn vue(&self, cote: Cote) -> Option<&VuePanneau> {
        self.vues[cote.rang()].as_ref()
    }

    pub(super) fn vue_mut(&mut self, cote: Cote) -> Option<&mut VuePanneau> {
        self.vues[cote.rang()].as_mut()
    }

    /// Un ouvrier de la liste de ce côté a répondu. Un type lu sert aussi à l'aperçu, qui montre
    /// la sélection du panneau actif.
    pub(super) fn recevoir_de_la_liste(&mut self, cote: Cote, reponse: ReponseListe) {
        let type_lu = matches!(reponse, ReponseListe::Type { .. });
        if let Some(vue) = self.vue_mut(cote) {
            vue.liste.recevoir(reponse);
        }
        if type_lu && cote == self.nav.actif() {
            self.retyper_l_apercu();
        }
    }

    /// La place des éléments du panneau actif, et la hauteur de sa liste.
    pub(super) fn rangees(&self) -> (Rc<Grille>, f32) {
        self.vue(self.nav.actif())
            .map(|vue| (vue.liste.grille(), vue.liste.hauteur()))
            .unwrap_or_default()
    }

    /// Défile la liste de ce côté juste assez pour montrer l'élément de ce rang.
    pub(super) fn montrer_la_ligne(&mut self, ui: &FenetrePrincipale, cote: Cote, rang: usize) {
        if let Some(vue) = self.vue_mut(cote) {
            let etat = ui.invoke_vue_de_la_liste(cote_ui(cote));
            ui.invoke_defiler_la_liste(cote_ui(cote), vue.liste.ramener(rang, &etat));
        }
    }

    /// Le pointeur a bougé dans la liste de ce côté, ou l'a quittée.
    pub(super) fn pointeur_bouge(&mut self, cote: Cote) {
        if let Some(ui) = self.ui.upgrade()
            && let Some(vue) = self.vue_mut(cote)
        {
            (vue.liste).pointeur_bouge(&ui.invoke_pointeur_de_la_liste(cote_ui(cote)));
        }
    }

    /// La première image depuis [`Liaison::montrer_la_ligne`] : si la fenêtre se croyait d'une autre
    /// hauteur, l'élément se montre à nouveau.
    pub(super) fn revoir_la_ligne(&mut self, cote: Cote) {
        if let Some(ui) = self.ui.upgrade()
            && let Some(vue) = self.vue_mut(cote)
            && let Some(haut) = (vue.liste).revoir(&ui.invoke_vue_de_la_liste(cote_ui(cote)))
        {
            ui.invoke_placer_liste(cote_ui(cote), haut);
        }
    }

    /// Redessine les lignes de chaque liste : ce qui est coupé a changé.
    pub(super) fn redessiner_les_listes(&self) {
        for vue in self.vues.iter().flatten() {
            vue.liste.redessiner();
        }
    }

    /// Oublie ce que chaque liste gardait.
    pub(super) fn lacher_ce_qui_est_garde(&mut self) {
        for vue in self.vues.iter_mut().flatten() {
            vue.liste.vider();
        }
        self.lacher_l_element_distant();
    }
}

/// Les vues des segments, repliés selon `repli` (aucun tant qu'il n'est pas calculé).
fn vues_segments(
    segments: &[Destination],
    racine: Famille,
    repli: Option<&Repli>,
) -> Vec<SegmentVue> {
    let n = segments.len();
    let plis = repli.and_then(avant_plis);
    segments
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let dernier = repli
                .filter(|_| i + 1 == n)
                .and_then(|r| r.dernier)
                .map_or(0.0, |l| l.max(DERNIER_MIN));
            SegmentVue {
                nom: s.nom.as_str().into(),
                disque: i == 0,
                signe: signe_de_la_racine(&s.lieu, i == 0),
                famille: if i == 0 { racine } else { Famille::Dossier },
                sans_suite: s
                    .lieu
                    .ailleurs
                    .as_ref()
                    .is_some_and(|a| a.docker().is_some()),
                replie: repli.is_some_and(|r| r.replies.get(i) == Some(&true)),
                plis: plis == Some(i),
                largeur: dernier,
            }
        })
        .collect()
}

/// Le signe de l'hôte à la racine d'un chemin distant ; vide pour un disque, et ailleurs qu'à la racine.
pub(super) fn signe_de_la_racine(lieu: &Lieu, racine: bool) -> SigneUi {
    let hote = lieu.ailleurs.as_ref().filter(|_| racine);
    hote.map(|ailleurs| signe_de_l_hote(ailleurs.hote().as_ref()))
        .unwrap_or_default()
}

/// La famille de la racine du chemin : celle de son disque dans les réglages.
pub(super) fn famille_de_la_racine(segments: &[Destination]) -> Famille {
    let lettre = (segments.first())
        .filter(|s| s.lieu.ailleurs.is_none())
        .and_then(|s| lettre_du_chemin(&s.nom));
    famille_ui(reglages::avec(|reglages| {
        let role = lettre.and_then(|lettre| reglages.role_du_disque(lettre));
        let couleur = lettre.and_then(|lettre| reglages.couleur_du_disque(lettre));
        famille_du_disque(role.unwrap_or_default(), couleur)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_replies_dossier_courant_raccourci() {
        let chemin = std::path::Path::new(r"E:\Visuels\Logos\Final");
        let segments = crate::sous_dossiers::segments(chemin);
        let repli = Repli {
            replies: vec![false, true, false, false],
            dernier: Some(10.0),
        };
        let vues = vues_segments(&segments, Famille::Image, Some(&repli));
        let replies: Vec<bool> = vues.iter().map(|v| v.replie).collect();
        assert_eq!(replies, [false, true, false, false]);
        assert!(vues[2].plis && !vues[1].plis && !vues[3].plis);
        assert_eq!(vues[3].largeur, DERNIER_MIN, "jamais moins que sa flèche");
        assert_eq!(vues[0].famille, Famille::Image);
        assert_eq!(vues[1].famille, Famille::Dossier);
        // Avant tout repli, tout se montre à sa largeur naturelle.
        let vues = vues_segments(&segments, Famille::Image, None);
        assert!(
            vues.iter()
                .all(|v| !v.replie && !v.plis && v.largeur == 0.0)
        );
    }
}
