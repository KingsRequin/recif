//! Copier de ce PC dans un lieu distant, y créer, y déplacer : ce qui part, et ce qui se demande avant (R2215). Un nom pris se
//! demande avant le premier octet, et la demande est figée derrière la question.

use std::path::PathBuf;
use std::sync::Arc;

use recif_core::citation::{citer, sans_delimiteurs};
use recif_core::distant::noms::{d_un_nom_du_pc, depuis_la_saisie};
use recif_core::distant::{CheminDistant, DemandeDistante, LieuDistant, NomDistant, Panne, SiPris};
use recif_core::format::{accorder, elements, taille_lisible};
use recif_sys::operations::{Demande, Genre};

use super::preparer::Place;
use super::rapporter::{Distants, enumerer};
use super::{nom_du_lieu, nom_et_hote};
use crate::actions::Montre;
use crate::actions::ailleurs::PREMIER_NIVEAU_NE_SE_DEPLACE_PAS;
use crate::actions::chantier::{DuGlisser, Origine, agir_au_chantier};
use crate::ailleurs::PAS_A_LA_RACINE;
use crate::exterieur::Relu;
use crate::liaison::Liaison;
use crate::liaison::boites::conflit::Question;
use crate::liaison::resultats::relire;
use crate::ouvriers::{DejaLa, EnLigne, chercher_dans_le_nuage, chercher_les_noms_pris};

const SANS_REPONSE: &str = "Rien n'a été déplacé : une autre question attend sa réponse.";

/// Ce que l'envoi téléchargerait d'abord, ou pourrait télécharger ; `None` : rien.
fn question_du_nuage(en_ligne: &EnLigne) -> Option<Question> {
    let EnLigne {
        fichiers,
        octets,
        doute,
        ..
    } = *en_ligne;
    let (titre, message, continuer) = match (fichiers, doute) {
        (0, false) => return None,
        (0, true) => (
            "Copier sans tout savoir ?",
            "Récif n'a pas pu tout lire : s'il y a là des fichiers encore en ligne, ils se téléchargeront sur ce PC avant l'envoi."
                .to_owned(),
            "Copier quand même",
        ),
        _ => {
            let taille = taille_lisible(octets).replace(' ', "\u{a0}");
            let mut message = format!(
                "{fichiers} {} en ligne : {taille} à télécharger sur ce PC avant l'envoi.",
                accorder(fichiers, "fichier est encore", "fichiers sont encore"),
            );
            if doute {
                message.push_str(" Récif n'a pas pu tout lire : il y en a peut-être d'autres.");
            }
            ("Télécharger d'abord ?", message, "Télécharger et copier")
        }
    };
    Some(Question {
        titre: titre.to_owned(),
        message,
        boutons: vec![("Annuler", None), (continuer, Some(SiPris::GarderLesDeux))],
        office: usize::from(!doute),
        prudent: doute,
        danger: None,
    })
}

/// Il n'y a pas de corbeille là-bas : « Remplacer » dit ce qui se perd.
fn question_des_noms_pris(pris: &[DejaLa], vers: &LieuDistant) -> Question {
    let ou = nom_et_hote(vers);
    let noms: Vec<String> = pris.iter().map(|p| p.nom.affiche()).collect();
    let titre = match &noms[..] {
        [seul] => format!("{} est déjà dans {ou}", citer(seul)),
        _ => format!("{} sont déjà dans {ou}", elements(noms.len())),
    };
    let remplacables = pris.iter().filter(|p| p.remplacable).count();
    let mut phrases = Vec::new();
    if noms.len() > 1 {
        phrases.push(format!("{}.", enumerer(&noms)));
    }
    let mut boutons = vec![("Annuler", None)];
    if remplacables > 0 {
        let n = remplacables as u64;
        let anciens = accorder(n, "l'ancien fichier", "les anciens fichiers");
        phrases.push(format!(
            "« Remplacer » efface définitivement {anciens} : il n'y a pas de corbeille là-bas."
        ));
        if !vers.hote.est_un_telephone() {
            let [de, a] = match n {
                1 => ["de l'ancien", "au nouveau"],
                _ => ["des anciens", "aux nouveaux"],
            };
            phrases.push(format!(
                "Certains réglages avancés {de} (droits particuliers, autres noms) ne passeront pas {a}."
            ));
        }
        if remplacables < noms.len() {
            phrases.push("Un dossier ne se remplace pas : les deux seraient gardés.".to_owned());
        }
        boutons.push(("Remplacer", Some(SiPris::Remplacer)));
    } else {
        phrases.push("Garder les deux donne un autre nom à celui qui arrive.".to_owned());
    }
    boutons.push(("Ignorer", Some(SiPris::Ignorer)));
    boutons.push(("Garder les deux", Some(SiPris::GarderLesDeux)));
    Question {
        titre: sans_delimiteurs(&titre),
        message: sans_delimiteurs(&phrases.join(" ")),
        office: boutons.len() - 1,
        prudent: remplacables > 0,
        danger: None,
        boutons,
    }
}

fn question_d_une_liste_incomplete(vers: &LieuDistant) -> Question {
    let ou = citer(&nom_du_lieu(vers));
    let message = format!(
        "Récif n'a pas lu ce dossier en entier : tout ce qui se voit est choisi, mais d'autres éléments n'iront pas dans {ou}."
    );
    Question {
        titre: "La liste de ce dossier est incomplète".to_owned(),
        message: sans_delimiteurs(&message),
        boutons: vec![
            ("Annuler", None),
            ("Déplacer quand même", Some(SiPris::GarderLesDeux)),
        ],
        office: 0,
        prudent: true,
        danger: None,
    }
}

/// Complète un envoi avec ce que l'utilisateur a répondu.
fn repondu(nuage: bool, choix: SiPris, noms: Vec<NomDistant>) -> impl FnOnce(&mut DemandeDistante) {
    move |demande| {
        if let DemandeDistante::Envoyer {
            si_pris,
            cites,
            nuage_accepte,
            ..
        } = demande
        {
            (*si_pris, *cites, *nuage_accepte) = (choix, noms, nuage);
        }
    }
}

impl Liaison {
    /// Copie `sources`, de ce PC, dans `vers`.
    pub(in crate::liaison) fn envoyer(
        &mut self,
        sources: Vec<PathBuf>,
        vers: LieuDistant,
        origine: Origine,
    ) {
        self.envoyer_un_depot(sources, vers, origine, DuGlisser::default());
    }

    /// De même, pour ce qui vient de `glisser`.
    pub(in crate::liaison) fn envoyer_un_depot(
        &mut self,
        sources: Vec<PathBuf>,
        vers: LieuDistant,
        origine: Origine,
        glisser: DuGlisser,
    ) {
        if sources.is_empty() {
            return;
        }
        let visee = DemandeDistante::Envoyer {
            sources,
            vers: vers.clone(),
            si_pris: SiPris::default(),
            cites: Vec::new(),
            attendus: Vec::new(),
            recreer: false,
            nuage_accepte: false,
        };
        self.preparer_un_depot(origine, visee, glisser, move |liaison, place| {
            let sources = liaison.sources_de(&place);
            liaison.chercher_puis(
                place,
                |jeton, retour| chercher_dans_le_nuage(sources, jeton, retour),
                move |liaison, place, en_ligne| {
                    if vers.chemin == CheminDistant::racine() && en_ligne.un_dossier {
                        return liaison.dire(format!("{PAS_A_LA_RACINE}."));
                    }
                    let Some(question) = question_du_nuage(&en_ligne) else {
                        return liaison.chercher_ce_qui_est_pris(place, vers, false);
                    };
                    liaison.poser_la_question(place, question, move |liaison, place, _| {
                        liaison.chercher_ce_qui_est_pris(place, vers, true);
                    });
                },
            );
        });
    }

    /// `nuage` : ce qui est encore en ligne peut se télécharger.
    fn chercher_ce_qui_est_pris(&mut self, place: Place, vers: LieuDistant, nuage: bool) {
        let sources = self.sources_de(&place);
        let la_bas = vers.clone();
        self.chercher_puis(
            place,
            move |jeton, retour| {
                relire(sources.clone(), move |relus| {
                    let (mut arrivants, mut absentes) = (Vec::new(), Vec::new());
                    for (source, relu) in sources.into_iter().zip(relus) {
                        match relu {
                            Relu::Absent => absentes.push(source),
                            Relu::La(vu) => {
                                // Un nom que l'envoi refusera ne se demande pas.
                                let nom = source.file_name().and_then(d_un_nom_du_pc);
                                arrivants.extend(nom.map(|nom| (nom, vu.est_dossier)));
                            }
                            Relu::Illisible | Relu::Refuse => {}
                        }
                    }
                    let rendre = Arc::new(move |pris| retour((absentes.clone(), pris)));
                    chercher_les_noms_pris(vers, arrivants, jeton, rendre);
                });
            },
            move |liaison, place, (absentes, pris): (Vec<PathBuf>, Result<Vec<DejaLa>, Panne>)| {
                liaison.retirer_les_absentes(&place, absentes);
                match pris {
                    Err(panne) => liaison.dire(format!("Rien n'a été copié : {panne}")),
                    Ok(pris) if pris.is_empty() => {
                        liaison
                            .laisser_partir(place, repondu(nuage, SiPris::default(), Vec::new()));
                    }
                    Ok(pris) => {
                        let question = question_des_noms_pris(&pris, &la_bas);
                        liaison.poser_la_question(place, question, move |liaison, place, choix| {
                            let cites = pris.into_iter().map(|p| p.nom).collect();
                            liaison.laisser_partir(place, repondu(nuage, choix, cites));
                        });
                    }
                }
            },
        );
    }

    /// Déplace `distants` dans un autre dossier du même hôte. Un nom pris s'y dit à la fin : rien ne s'écrase, et rien ne se copie.
    pub(in crate::liaison) fn deplacer_la_bas(&mut self, distants: Distants, vers: LieuDistant) {
        if distants.de.hote != vers.hote {
            return;
        }
        if distants.tiennent_a_la_racine() {
            return self.dire(format!("{PREMIER_NIVEAU_NE_SE_DEPLACE_PAS}."));
        }
        let question = distants
            .incomplets
            .then(|| question_d_une_liste_incomplete(&vers));
        let demande = DemandeDistante::Deplacer {
            noms: distants.noms(),
            de: distants.de,
            vers: vers.chemin,
        };
        let Some(question) = question else {
            return self.demander_a_l_hote(demande);
        };
        let suite = move |liaison: &mut Self, _| liaison.demander_a_l_hote(demande);
        if !self.demander(question, Box::new(suite)) {
            self.dire(SANS_REPONSE.to_owned());
        }
    }

    /// Copie `distants` dans `dossier`, de ce PC ; l'avis de la fin proposera d'effacer les originaux (R2212).
    pub(in crate::liaison) fn rapporter_pour_deplacer(
        &mut self,
        mut distants: Distants,
        dossier: PathBuf,
    ) {
        if distants.tiennent_a_la_racine() {
            return self.dire(format!("{PREMIER_NIVEAU_NE_SE_DEPLACE_PAS}."));
        }
        distants.pour_deplacer = true;
        self.rapporter(distants, dossier);
    }

    /// Un dossier ou un fichier vide, sous un nom libre, dans le lieu distant montré ; choisi à son arrivée, il passera en
    /// renommage.
    pub(in crate::liaison) fn creer_la_bas(&self, dans: LieuDistant, genre: Genre) {
        if let Some(nom) =
            (self.nav.panneau().nom_nouveau(genre).to_str()).and_then(depuis_la_saisie)
        {
            self.demander_a_l_hote(DemandeDistante::Creer {
                dans,
                nom,
                dossier: matches!(genre, Genre::Dossier),
            });
        }
    }

    /// Fait partir `demande`, d'une liste distante.
    fn demander_a_l_hote(&self, demande: DemandeDistante) {
        let origine = Origine::de(self.numero, Montre::Ailleurs);
        let demande = Demande::Distante(demande);
        agir_au_chantier(move |c| c.agir_sur_des_resultats(origine, demande));
    }
}

#[cfg(test)]
mod tests {
    use recif_core::distant::{Alias, Hote};

    use super::*;

    /// Ce qui n'a pas pu se lire se demande aussi, « Annuler » d'office.
    #[test]
    fn dans_le_doute_le_nuage_se_demande() {
        let en_ligne = |fichiers, doute| EnLigne {
            fichiers,
            octets: 3 << 20,
            doute,
            un_dossier: false,
        };
        assert!(question_du_nuage(&en_ligne(0, false)).is_none());
        let douteuse = question_du_nuage(&en_ligne(0, true)).unwrap();
        assert_eq!((douteuse.office, douteuse.prudent), (0, true));
        let sure = question_du_nuage(&en_ligne(2, false)).unwrap();
        assert_eq!((sure.office, sure.prudent), (1, false));
        let les_deux = question_du_nuage(&en_ligne(2, true)).unwrap();
        assert_eq!(les_deux.office, 0);
        assert!(les_deux.message.contains("peut-être d'autres"));
    }

    #[test]
    fn plusieurs_noms_pris_se_disent_au_pluriel() {
        let vers = LieuDistant {
            hote: Hote::Serveur(Alias::new("alpha").unwrap()),
            chemin: CheminDistant::new("/srv/app").unwrap(),
        };
        let pris = ["a", "b"].map(|nom| DejaLa {
            nom: NomDistant::new(nom).unwrap(),
            remplacable: true,
        });
        let message = question_des_noms_pris(&pris, &vers).message;
        for dit in [
            "efface définitivement les anciens fichiers",
            "des anciens",
            "aux nouveaux",
        ] {
            assert!(message.contains(dit), "{dit} : {message}");
        }
    }
}
