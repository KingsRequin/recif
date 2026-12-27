//! Ce que le chantier fait de la corbeille : en restaurer des éléments, et la vider. Vider ne s'annule pas,
//! et tient la place d'une opération : tout ce qui est demandé après l'attend, et rien ne la vide pendant
//! qu'une autre y met, ou en sort, quelque chose.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use recif_core::annulation::{ALaCorbeille, Entree, Faite, Inverse};
use recif_core::chemin::CleDeChemin;
use recif_core::corbeille::fiche_de;
use recif_core::distant::{DemandeDistante, SiPris};
use recif_core::format::{accorder, elements, taille_lisible};
use recif_sys::corbeille::Bilan;
use recif_sys::operations::Demande;

use super::avis::{AvisDArrivee, elements_participe};
use super::operation::Lue;
use super::{Chantier, Nature, Nouvelle, Origine, Suite};
use crate::exterieur::{self, Exterieur};
use crate::ouvriers::corbeille::{AVider, IssueDuVidage, vider};

/// Pourquoi la corbeille ne se vide pas maintenant.
pub const CORBEILLE_OCCUPEE: &str =
    "Une opération touche la corbeille : vide-la après sa fin. Rien n'a été effacé.";
const EN_COURS: &str = "Vidage de la corbeille…";

/// Un vidage confirmé.
#[derive(Debug)]
pub struct Vidage {
    pub fenetre: u64,
    pub disques: Vec<AVider>,
}

/// Le vidage en cours, à sa place parmi les opérations.
#[derive(Debug)]
pub(super) struct VidageEnCours {
    id: u64,
    quoi: Vidage,
    parti: bool,
    /// Il a attendu les aperçus : sa fin les fait reprendre.
    a_attendu: bool,
}

/// Ce qu'un avis promet de Ctrl+Z : défaire l'entrée de ce `rang` du journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Promesse {
    rang: u64,
    /// Défaire, c'est reprendre dans la corbeille ce qui y est.
    de_la_corbeille: bool,
}

/// Ce qu'un avis dit quand sa promesse ne tient plus.
#[derive(Clone, Debug, PartialEq)]
pub enum Sinon {
    Avis(String),
    Arrivee(AvisDArrivee),
}

impl Sinon {
    /// Lu dans `dossier`, comme l'avis qu'il remplace.
    pub fn lu_dans(self, dossier: Option<&Path>) -> String {
        match self {
            Self::Avis(texte) => texte,
            Self::Arrivee(avis) => avis.lu_dans(dossier),
        }
    }
}

impl Promesse {
    pub(super) fn nouvelle(rang: u64, nature: &Nature) -> Self {
        Self {
            rang,
            de_la_corbeille: matches!(nature, Nature::Corbeille | Nature::Inverse { .. }),
        }
    }
}

/// Vrai si `chemin` est un contenu de la corbeille.
pub(super) fn est_jete(chemin: &Path) -> bool {
    fiche_de(chemin).is_some()
}

/// Vrai si `demande` met quelque chose à la corbeille, ou y prend quelque chose.
fn touche(demande: &Demande) -> bool {
    match demande {
        Demande::Corbeille { .. } | Demande::Inverse(Inverse::Corbeille(_)) => true,
        Demande::Inverse(Inverse::Restaurer(_)) => true,
        Demande::Copier { sources, .. } | Demande::Deplacer { sources, .. } => {
            sources.iter().any(|source| est_jete(source))
        }
        Demande::Supprimer { cibles } => cibles.iter().any(|cible| est_jete(cible)),
        Demande::Distante(DemandeDistante::Envoyer { sources, .. }) => {
            sources.iter().any(|source| est_jete(source))
        }
        // « Remplacer » met d'abord l'ancien à la corbeille (R2215).
        Demande::Distante(DemandeDistante::Rapporter { si_pris, .. }) => {
            *si_pris == SiPris::Remplacer
        }
        Demande::Distante(
            DemandeDistante::Creer { .. }
            | DemandeDistante::Renommer { .. }
            | DemandeDistante::Deplacer { .. }
            | DemandeDistante::Supprimer { .. },
        ) => false,
        Demande::Renommer { .. }
        | Demande::RenommerEnLot { .. }
        | Demande::Creer { .. }
        | Demande::Compresser { .. }
        | Demande::Extraire { .. }
        | Demande::Inverse(
            Inverse::Deplacer(_) | Inverse::RenommerEnLot { .. } | Inverse::RenommageDistant { .. },
        ) => false,
    }
}

impl Chantier {
    /// Ramène `elements` d'où ils viennent. Une place occupée, Windows demande quoi faire.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn restaurer(
        &mut self,
        origine: impl Into<Origine>,
        elements: Vec<ALaCorbeille>,
    ) -> Vec<Suite> {
        let origine = origine.into();
        if elements.is_empty() {
            return Vec::new();
        }
        self.suivre(|chantier| {
            let demande = Demande::Inverse(Inverse::Restaurer(elements));
            chantier.lancer(origine, demande, Nature::Restauration, Instant::now());
            Vec::new()
        })
    }

    /// Vrai si une opération en cours, ou en attente, touche la corbeille. Une lecture en cours compte : ce
    /// qu'elle fera n'est pas encore connu.
    pub fn touche_la_corbeille(&self) -> bool {
        !self.lectures.is_empty() || self.operations.iter().any(|o| touche(&o.demande))
    }

    /// Vide ces corbeilles, après la confirmation de l'utilisateur.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn vider_la_corbeille(&mut self, quoi: Vidage) -> Vec<Suite> {
        if self.touche_la_corbeille() {
            return vec![Suite::Avis {
                fenetre: quoi.fenetre,
                texte: CORBEILLE_OCCUPEE.to_owned(),
            }];
        }
        self.suivre(|chantier| {
            let id = chantier.garder_une_place(Lue::Vidage);
            let fenetre = quoi.fenetre;
            let dossiers = quoi.disques.iter().map(|d| d.racine.dossier.clone());
            let a_attendu = (chantier.lacher)(id, &dossiers.collect::<Vec<_>>());
            chantier.vidage = Some(VidageEnCours {
                id,
                quoi,
                parti: false,
                a_attendu,
            });
            if !a_attendu {
                chantier.partir_le_vidage(id);
            }
            // Il peut durer : l'avis de sa fin prendra la place.
            let texte = EN_COURS.to_owned();
            vec![Suite::Avis { fenetre, texte }]
        })
    }

    /// Le vidage `id` part, si c'est lui qui attend.
    pub(super) fn partir_le_vidage(&mut self, id: u64) {
        let Some(vidage) = (self.vidage.as_mut()).filter(|v| v.id == id && !v.parti) else {
            return;
        };
        vidage.parti = true;
        let disques = vidage.quoi.disques.clone();
        let retour = self.retour.clone();
        let rendre = Arc::new(move |issues| retour(Nouvelle::Videe { id, issues }));
        vider(exterieur::avec(Exterieur::corbeille), disques, rendre);
    }

    /// Le vidage `id` a fini. Même raté, il a pu effacer une partie : ce qu'un avis promettait de reprendre
    /// dans la corbeille ne tient plus.
    pub(super) fn recevoir_le_vidage(&mut self, id: u64, issues: &[IssueDuVidage]) -> Vec<Suite> {
        let Some(vidage) = self.vidage.take_if(|v| v.id == id) else {
            return Vec::new();
        };
        self.lectures.retain(|lecture| lecture.id != id);
        if issues.iter().any(|i| !matches!(i, IssueDuVidage::Change)) {
            self.dernier_vidage = id;
        }
        self.liberer_les_suivantes(id);
        let texte = avis_du_vidage(&vidage.quoi.disques, issues);
        let fenetre = vidage.quoi.fenetre;
        let mut suites = vec![Suite::Avis { fenetre, texte }];
        if vidage.a_attendu {
            suites.push(Suite::Reprise { operation: id });
        }
        suites
    }

    /// Un élément restauré est retourné à la corbeille, sous un autre nom : ce qui l'y avait mis d'abord le
    /// reprendra là.
    pub(super) fn suivre_les_rejetes(&mut self, defaite: &Faite, faite: Option<&Faite>) {
        if let (Faite::Restauration { paires }, Some(Faite::Corbeille { elements })) =
            (defaite, faite)
        {
            let par_origine: HashMap<_, _> = (elements.iter())
                .map(|nouveau| (CleDeChemin::de(&nouveau.origine), nouveau))
                .collect();
            let retours = paires.iter().filter_map(|(ancien, ou)| {
                let nouveau = par_origine.get(&CleDeChemin::de(ou))?;
                Some((CleDeChemin::de(ancien), *nouveau))
            });
            self.journal.suivre_dans_la_corbeille(&retours.collect());
        }
    }

    /// Vrai si le prochain Ctrl+Z fera ce que `promesse` disait.
    pub fn tient(&self, promesse: &Promesse) -> bool {
        self.ctrl_z_defera(promesse.rang)
            && !(promesse.de_la_corbeille
                && (promesse.rang < self.dernier_vidage || self.le_dernier_est_efface()))
    }

    /// Vrai si la dernière entrée du journal reprendrait un élément effacé pour de bon depuis.
    fn le_dernier_est_efface(&self) -> bool {
        let Some(Entree::Operation(a_annuler)) = self.journal.dernier() else {
            return false;
        };
        let Faite::Corbeille { elements } = &a_annuler.faite else {
            return false;
        };
        let efface = |e: &ALaCorbeille| {
            let cle = CleDeChemin::de(&e.dans_la_corbeille);
            self.effaces.contains(&cle)
        };
        elements.iter().any(efface)
    }
}

/// Un volume, tel qu'il se nomme dans une phrase : « C: ».
pub fn nom_du_volume(volume: &Path) -> String {
    let volume = volume.to_string_lossy();
    volume.trim_end_matches('\\').to_owned()
}

pub fn noms_des_volumes<'a>(volumes: impl Iterator<Item = &'a Path>) -> String {
    volumes.map(nom_du_volume).collect::<Vec<_>>().join(", ")
}

/// Ce que contenaient ces disques.
fn total(disques: &[AVider]) -> Bilan {
    let ajouter = |t: Bilan, d: &AVider| Bilan {
        nombre: t.nombre + d.attendu.nombre,
        taille: t.taille.saturating_add(d.attendu.taille),
    };
    disques.iter().fold(Bilan::default(), ajouter)
}

/// Ce que dit la fin d'un vidage : tout, ou ce qu'est devenu chaque disque.
fn avis_du_vidage(disques: &[AVider], issues: &[IssueDuVidage]) -> String {
    if issues.iter().all(|issue| *issue == IssueDuVidage::Vide) {
        let Bilan { nombre, taille } = total(disques);
        return format!(
            "Corbeille vidée : {} définitivement ({}).",
            elements_participe(nombre as usize, "supprimé"),
            taille_lisible(taille)
        );
    }
    let sorts = || {
        disques
            .iter()
            .map(|d| d.racine.volume.as_path())
            .zip(issues)
    };
    let qui = |voulue: &IssueDuVidage| {
        let siens: Vec<&Path> = (sorts().filter(|(_, issue)| *issue == voulue))
            .map(|(volume, _)| volume)
            .collect();
        (siens.len() as u64, noms_des_volumes(siens.into_iter()))
    };
    let mut phrases = Vec::new();
    let (n, vides) = qui(&IssueDuVidage::Vide);
    if n > 0 {
        phrases.push(format!("{vides} {}", accorder(n, "vidé", "vidés")));
    }
    for (volume, issue) in sorts() {
        let volume = nom_du_volume(volume);
        phrases.extend(match issue {
            IssueDuVidage::Rate { erreur, reste } => Some(match reste {
                Some(reste) => {
                    format!(
                        "{volume} garde {} ({erreur})",
                        elements(reste.nombre as usize)
                    )
                }
                None => format!("{volume} n'a pas pu être vidé ({erreur})"),
            }),
            IssueDuVidage::Vide | IssueDuVidage::Change => None,
        });
    }
    let (n, changes) = qui(&IssueDuVidage::Change);
    if n > 0 {
        let ont = accorder(n, "a", "ont");
        phrases.push(format!(
            "{changes} {ont} changé depuis la question : rien n'y a été effacé"
        ));
    }
    format!("{}.", phrases.join(" ; "))
}

/// Ce que dit la confirmation du vidage de ces disques.
pub fn message_du_vidage(disques: &[AVider]) -> String {
    let bilan = total(disques);
    let n = bilan.nombre;
    format!(
        "{} ({}) {} pour de bon. Ctrl+Z ne {} rendra pas.",
        elements(n as usize),
        taille_lisible(bilan.taille),
        accorder(n, "sera effacé", "seront effacés"),
        accorder(n, "le", "les")
    )
}
