//! Effacer définitivement chez un hôte distant, qui n'a pas de corbeille (R2216) : une seule boîte pour Suppr et Maj+Suppr, qui
//! nomme le lieu, compte tout ce qui partira, et laisse « Annuler » d'office ; et pour les originaux d'un F8 (R2212), que
//! l'avis de sa fin propose.

use std::collections::HashSet;
use std::sync::Arc;

use recif_core::citation::{citer, sans_delimiteurs};
use recif_core::distant::{
    AEffacer, CheminDistant, DemandeDistante, Genre, LieuDistant, Recense, SiPris,
};
use recif_core::format::{accorder, elements, nombre};

use super::preparer::Place;
use super::rapporter::Distants;
use super::{nom_du_lieu, nom_et_hote};
use crate::actions::Montre;
use crate::actions::ailleurs::PREMIER_NIVEAU_NE_S_EFFACE_PAS;
use crate::actions::chantier::{Originaux, Origine, agir_au_chantier};
use crate::ailleurs::adresse::hote_cite;
use crate::liaison::avis::gardes;
use crate::liaison::boites::conflit::Question;
use crate::liaison::{Liaison, Regard};
use crate::ouvriers::compter_ce_qui_partirait;

const LISTE_CHANGEE: &str = "Rien n'a été supprimé : la liste a changé pendant le compte.";
const DEJA_PARTIS: &str = "Ces éléments n'y sont déjà plus.";
const SUPPRIMER: &str = "Supprimer définitivement";

/// « de « jeux » » ; vide à la racine, dont l'hôte est le nom.
fn d_ou(de: &LieuDistant) -> String {
    match de.chemin == CheminDistant::racine() {
        true => String::new(),
        false => format!(" de {}", citer(&nom_du_lieu(de))),
    }
}

/// `partants` : combien d'éléments partiraient, contenu des dossiers compris.
fn question(distants: &Distants, partants: usize) -> Question {
    let quoi = match &distants.elements[..] {
        [(nom, _)] => format!("{} de {}", citer(&nom.affiche()), nom_et_hote(&distants.de)),
        tous => format!("{} de {}", elements(tous.len()), nom_et_hote(&distants.de)),
    };
    let dossiers = (distants.elements.iter()).any(|(_, genre)| *genre == Genre::Dossier);
    let mut phrases = vec![format!(
        "Il n'y a pas de corbeille là-bas : tu ne pourras pas {} récupérer.",
        accorder(partants as u64, "le", "les")
    )];
    if dossiers {
        let partiront = accorder(partants as u64, "partira", "partiront");
        phrases.push(format!(
            "{} {partiront}, contenu des dossiers compris.",
            elements(partants)
        ));
    }
    if (distants.elements.iter()).any(|(_, genre)| *genre == Genre::Lien) {
        phrases.push("Un lien s'efface seul : ce qu'il montre reste.".to_owned());
    }
    if distants.incomplets {
        phrases.push(
            "La liste de ce dossier est incomplète : ce qu'elle ne montre pas reste.".to_owned(),
        );
    }
    Question {
        titre: sans_delimiteurs(&format!("Supprimer définitivement {quoi} ?")),
        message: sans_delimiteurs(&phrases.join(" ")),
        boutons: vec![("Annuler", None), (SUPPRIMER, Some(SiPris::GarderLesDeux))],
        office: 0,
        prudent: true,
        danger: Some(1),
    }
}

fn question_des_originaux(originaux: &Originaux) -> Question {
    let ou = citer(&hote_cite(&originaux.de.hote)).to_string();
    let (n, dedans) = (originaux.noms.len(), originaux.elements().len());
    let quoi = match &originaux.noms[..] {
        [seul] => {
            let dans = match originaux.de.chemin == CheminDistant::racine() {
                true => String::new(),
                false => format!(", dans {}", citer(&nom_du_lieu(&originaux.de))),
            };
            format!("l'original de {}{dans}", citer(&seul.affiche()))
        }
        _ => format!("les {} originaux{}", nombre(n as u64), d_ou(&originaux.de)),
    };
    let mut phrases = Vec::new();
    if dedans > n {
        phrases.push(format!(
            "{} en tout, contenu des dossiers compris.",
            elements(dedans)
        ));
    }
    phrases.push(match dedans {
        1 => "Sa copie est sur ce PC, vérifiée.".to_owned(),
        _ => "Leurs copies sont sur ce PC, vérifiées.".to_owned(),
    });
    phrases.push(
        "Il n'y a pas de corbeille là-bas. Ce qui a changé depuis, ou n'a pas été copié, reste."
            .to_owned(),
    );
    Question {
        titre: sans_delimiteurs(&format!("Supprimer définitivement {quoi} sur {ou} ?")),
        message: phrases.join(" "),
        boutons: vec![("Garder", None), (SUPPRIMER, Some(SiPris::GarderLesDeux))],
        office: 0,
        prudent: true,
        danger: Some(1),
    }
}

/// Ceux que le compte n'a plus trouvés chez leur hôte : leurs copies sont peut-être les seules.
fn noter_les_partis(distants: &Distants, recenses: &[Recense]) {
    let trouves: HashSet<_> = recenses.iter().map(|recense| &recense.chemin).collect();
    let demandes = distants.noms();
    let partis: Vec<_> = (demandes.iter())
        .map(|nom| distants.de.joindre(nom))
        .filter(|element| !trouves.contains(&element.chemin))
        .collect();
    if !partis.is_empty() {
        agir_au_chantier(move |chantier| {
            chantier.dire_partis(&partis);
            Vec::new()
        });
    }
}

impl Liaison {
    /// Suppr ou Maj+Suppr dans un lieu distant. Un dossier se compte d'abord, chez son hôte ; puis la boîte s'ouvre, si rien n'a
    /// changé sous les yeux de l'utilisateur.
    pub(in crate::liaison) fn demander_d_effacer_la_bas(&mut self) {
        let Some(distants) = self.distants_choisis() else {
            return;
        };
        if distants.tiennent_a_la_racine() {
            return self.dire(format!("{PREMIER_NIVEAU_NE_S_EFFACE_PAS}."));
        }
        let regard = Regard::de(&self.nav);
        let visee = DemandeDistante::Supprimer {
            de: distants.de.clone(),
            noms: distants.noms(),
            quoi: AEffacer::default(),
        };
        let origine = Origine::de(self.numero, Montre::Ailleurs);
        self.preparer(origine, visee, move |liaison, place| {
            if !regard.tient(&liaison.nav) {
                return liaison.dire(LISTE_CHANGEE.to_owned());
            }
            let un_dossier = |genre: &Genre| matches!(genre, Genre::Dossier | Genre::Illisible);
            if !distants.elements.iter().any(|(_, genre)| un_dossier(genre)) {
                let recenses = distants.elements.iter().map(|(nom, _)| Recense {
                    chemin: distants.de.chemin.joindre(nom),
                    est_un_dossier: false,
                });
                let recenses = recenses.collect();
                return liaison.confirmer_l_effacement(place, &distants, recenses);
            }
            let (de, noms) = (distants.de.clone(), distants.noms());
            liaison.chercher_puis(
                place,
                |jeton, retour| compter_ce_qui_partirait(de, noms, jeton, retour),
                move |liaison, place, compte| {
                    if let Ok(recenses) = &compte {
                        // Vrai quoi que l'utilisateur réponde ensuite.
                        noter_les_partis(&distants, recenses);
                    }
                    match compte {
                        _ if !regard.tient(&liaison.nav) => liaison.dire(LISTE_CHANGEE.to_owned()),
                        Ok(recenses) if recenses.is_empty() => liaison.dire(DEJA_PARTIS.to_owned()),
                        Ok(recenses) => liaison.confirmer_l_effacement(place, &distants, recenses),
                        Err(panne) => liaison.dire(format!("Rien n'a été supprimé : {panne}")),
                    }
                },
            );
        });
    }

    fn confirmer_l_effacement(
        &mut self,
        place: Place,
        distants: &Distants,
        recenses: Arc<[Recense]>,
    ) {
        let question = question(distants, recenses.len());
        self.poser_la_question(place, question, move |liaison, place, _| {
            liaison.laisser_partir(place, move |demande| {
                if let DemandeDistante::Supprimer { quoi, .. } = demande {
                    *quoi = AEffacer::Recenses(recenses);
                }
            });
        });
    }

    /// Le bouton de l'avis gardé de ce `rang` : efface les originaux de son F8, une fois confirmé. L'avis reste tant qu'il en reste
    /// ([`gardes::suivre_les_partis`]).
    pub(in crate::liaison) fn proposer_les_originaux(&mut self, rang: i32) {
        let Some(originaux) = gardes::originaux(rang) else {
            return;
        };
        let origine = Origine::de(self.numero, Montre::Ailleurs);
        let question = question_des_originaux(&originaux);
        self.preparer(origine, originaux.demande(), move |liaison, place| {
            liaison.poser_la_question(place, question, move |liaison, place, _| {
                liaison.laisser_partir(place, |_| {});
            });
        });
    }
}
