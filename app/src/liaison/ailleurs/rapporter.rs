//! Copier sur ce PC ce qui est choisi dans un lieu distant : ce qui part, et ce qui se demande avant (R2215, R2216).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use recif_core::citation::{citer, sans_delimiteurs};
use recif_core::distant::arrivee::noms_d_arrivee;
use recif_core::distant::{
    CheminDistant, DemandeDistante, Genre, LieuDistant, NomDistant, Panne, SiPris,
};
use recif_core::format::{accorder, elements};

use super::preparer::Place;
use crate::actions::Montre;
use crate::actions::ailleurs::PREMIER_NIVEAU_NE_SE_DEPLACE_PAS;
use crate::actions::chantier::Origine;
use crate::ailleurs::adresse::hote_cite;
use crate::exterieur::Relu;
use crate::liaison::Liaison;
use crate::liaison::boites::conflit::Question;
use crate::liaison::resultats::relire;
use crate::navigation::nom_du_dossier;
use crate::ouvriers::Verifies;
use crate::ouvriers::verifier_les_genres;
use crate::recents;

/// Des éléments d'un lieu distant, tels qu'ils étaient au moment du geste.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::liaison) struct Distants {
    pub de: LieuDistant,
    pub elements: Vec<(NomDistant, Genre)>,
    /// Leurs genres viennent du presse-papiers, où n'importe quel programme peut écrire : l'hôte les dira.
    pub annonces: bool,
    /// Tout ce que montrait une liste qui n'était pas entière : il en manque, on ne sait lesquels.
    pub incomplets: bool,
    /// F8 : une fois copiés, leurs originaux se proposeront à l'effacement (R2212).
    pub pour_deplacer: bool,
}

impl Distants {
    /// Ce que l'hôte vient d'en dire remplace ce qui en était annoncé.
    fn apprendre(&mut self, verifies: Verifies) {
        if verifies.a_la_racine {
            self.de.chemin = CheminDistant::racine();
        }
        for ((_, genre), vrai) in self.elements.iter_mut().zip(verifies.genres) {
            *genre = vrai;
        }
        self.annonces = false;
    }

    /// Ceux qui arriveront, sauf panne, et s'ils sont des dossiers : ni un lien, ni un périphérique (R2220), ni ce qui ne se lit pas.
    fn copiables(&self) -> Vec<(NomDistant, bool)> {
        let copiables = (self.elements.iter())
            .filter(|(_, genre)| matches!(genre, Genre::Fichier | Genre::Dossier));
        copiables
            .map(|(nom, genre)| (nom.clone(), *genre == Genre::Dossier))
            .collect()
    }

    /// Les dossiers de premier niveau, qui portent souvent tout le système.
    fn de_premier_niveau(&self) -> Vec<String> {
        let dossiers = (self.elements.iter()).filter(|(_, genre)| *genre == Genre::Dossier);
        dossiers
            .filter(|(nom, _)| self.de.chemin.joindre(nom).est_de_premier_niveau())
            .map(|(nom, _)| nom.affiche())
            .collect()
    }

    /// Vrai si l'un d'eux est un dossier de premier niveau, ou un lien qui en tient la place : il ne quitte pas l'hôte (R2357).
    pub fn tiennent_a_la_racine(&self) -> bool {
        (self.elements.iter()).any(|(nom, genre)| {
            !matches!(genre, Genre::Fichier | Genre::Special)
                && self.de.chemin.joindre(nom).est_de_premier_niveau()
        })
    }

    pub fn noms(&self) -> Vec<NomDistant> {
        self.elements.iter().map(|(nom, _)| nom.clone()).collect()
    }

    /// Leur copie dans `dossier`, avant toute réponse.
    fn vers(&self, dossier: PathBuf) -> DemandeDistante {
        DemandeDistante::Rapporter {
            de: self.de.clone(),
            noms: self.noms(),
            dossier,
            si_pris: SiPris::default(),
            cites: Vec::new(),
            liste_incomplete: self.incomplets,
            pour_deplacer: self.pour_deplacer,
        }
    }
}

/// Les arrivées dont le nom est déjà pris.
#[derive(Debug, Default, PartialEq)]
struct Pris {
    noms: Vec<String>,
    /// Combien peuvent se remplacer : un fichier, par un fichier.
    remplacables: usize,
}

impl Pris {
    /// `arrivees` : le nom de chacune, et si c'est un dossier ; `relus` : ce qui le porte déjà.
    fn de(arrivees: Vec<(String, bool)>, relus: Vec<Relu>) -> Self {
        let mut pris = Self::default();
        for ((nom, est_dossier), relu) in arrivees.into_iter().zip(relus) {
            let un_fichier = match relu {
                Relu::Absent => continue,
                Relu::La(entree) => !entree.est_dossier,
                Relu::Illisible | Relu::Refuse => false,
            };
            pris.noms.push(nom);
            pris.remplacables += usize::from(un_fichier && !est_dossier);
        }
        pris
    }

    fn question(&self, dossier: &Path) -> Question {
        let ou = citer(&nom_du_dossier(dossier));
        let n = self.noms.len();
        let titre = match &self.noms[..] {
            [seul] => format!("{} est déjà dans {ou}", citer(seul)),
            _ => format!("{} sont déjà dans {ou}", elements(n)),
        };
        let mut phrases = Vec::new();
        if n > 1 {
            phrases.push(format!("{}.", enumerer(&self.noms)));
        }
        let dossiers = n - self.remplacables;
        if self.remplacables > 0 {
            phrases.push(format!(
                "« Remplacer » met {} à la corbeille.",
                accorder(
                    self.remplacables as u64,
                    "l'ancien fichier",
                    "les anciens fichiers"
                )
            ));
            if dossiers > 0 {
                phrases
                    .push("Un dossier ne se remplace pas : les deux seraient gardés.".to_owned());
            }
        }
        if phrases.is_empty() {
            phrases.push("Garder les deux donne un autre nom à celui qui arrive.".to_owned());
        }
        let mut boutons = vec![("Annuler", None)];
        if self.remplacables > 0 {
            boutons.push(("Remplacer", Some(SiPris::Remplacer)));
        }
        boutons.push(("Ignorer", Some(SiPris::Ignorer)));
        boutons.push(("Garder les deux", Some(SiPris::GarderLesDeux)));
        Question {
            titre: sans_delimiteurs(&titre),
            message: sans_delimiteurs(&phrases.join(" ")),
            office: boutons.len() - 1,
            prudent: false,
            danger: None,
            boutons,
        }
    }
}

/// Les premiers de ces noms, et combien d'autres.
pub(super) fn enumerer(noms: &[String]) -> String {
    const MONTRES: usize = 3;
    let cites: Vec<String> = noms.iter().take(MONTRES).map(|nom| citer(nom)).collect();
    let reste = noms.len() - cites.len();
    let (dernier, premiers) = match reste {
        0 => cites.split_last().map(|(d, p)| (d.clone(), p)),
        _ => {
            let autres = accorder(reste as u64, "autre", "autres");
            Some((format!("{reste} {autres}"), &cites[..]))
        }
    }
    .unwrap_or_default();
    match premiers {
        [] => dernier,
        _ => format!("{} et {dernier}", premiers.join(", ")),
    }
}

fn question_d_une_liste_incomplete(dossier: &Path) -> Question {
    let ou = citer(&nom_du_dossier(dossier));
    let message = format!(
        "Récif n'a pas lu ce dossier en entier : tout ce qui se voit est choisi, mais d'autres éléments manqueront dans {ou}."
    );
    Question {
        titre: "La liste de ce dossier est incomplète".to_owned(),
        message: sans_delimiteurs(&message),
        boutons: vec![
            ("Annuler", None),
            ("Copier quand même", Some(SiPris::GarderLesDeux)),
        ],
        office: 0,
        prudent: true,
        danger: None,
    }
}

fn question_du_premier_niveau(noms: &[String], hote: &str, dossier: &Path) -> Question {
    let ou = citer(&nom_du_dossier(dossier));
    let (titre, tient) = match noms {
        [seul] => (format!("Copier tout {} ?", citer(seul)), "Il tient"),
        _ => (
            format!("Copier {} dossiers entiers ?", noms.len()),
            "Ils tiennent",
        ),
    };
    let message = format!(
        "{tient} directement à la racine de {}, et peu{} contenir beaucoup de fichiers. Tout arriverait dans {ou}.",
        citer(hote),
        accorder(noms.len() as u64, "t", "vent"),
    );
    Question {
        titre: sans_delimiteurs(&titre),
        message: sans_delimiteurs(&message),
        boutons: vec![("Annuler", None), ("Copier", Some(SiPris::GarderLesDeux))],
        office: 0,
        prudent: true,
        danger: None,
    }
}

impl Liaison {
    /// Ce qui est choisi dans le lieu distant que montre l'actif ; `None` s'il n'en montre pas, ou si rien n'est choisi.
    pub(in crate::liaison) fn distants_choisis(&self) -> Option<Distants> {
        let panneau = self.nav.panneau();
        let de = panneau.lieu_distant()?.clone();
        let cibles = panneau.cibles().into_iter();
        let elements: Vec<_> = cibles
            .filter_map(|entree| entree.ailleurs)
            .map(|element| (element.nom, element.etat.genre))
            .collect();
        let tout = elements.len() == panneau.contenu().entrees().len();
        (!elements.is_empty()).then_some(Distants {
            de,
            elements,
            annonces: false,
            incomplets: tout && !panneau.est_entier_ailleurs(),
            pour_deplacer: false,
        })
    }

    /// Copie `distants` dans `dossier`, de ce PC. Ce qui y porte déjà un de leurs noms se cherche d'abord, hors de ce fil ; puis ce
    /// qu'il faut demander se demande, dans cette fenêtre, avant que l'hôte ne reçoive rien.
    pub(in crate::liaison) fn rapporter(&mut self, distants: Distants, dossier: PathBuf) {
        let origine = Origine::de(self.numero, Montre::Ailleurs);
        let visee = distants.vers(dossier.clone());
        self.preparer(origine, visee, move |liaison, place| {
            if !distants.annonces {
                return liaison.chercher_les_arrivees(place, distants, dossier);
            }
            let (de, noms) = (distants.de.clone(), distants.noms());
            liaison.chercher_puis(
                place,
                |jeton, retour| verifier_les_genres(de, noms, jeton, retour),
                move |liaison, place, verifies| {
                    liaison.verifies(place, distants, dossier, verifies)
                },
            );
        });
    }

    fn verifies(
        &mut self,
        place: Place,
        mut distants: Distants,
        dossier: PathBuf,
        verifies: Result<Verifies, Panne>,
    ) {
        match verifies {
            Err(panne) => return self.dire(format!("Rien n'a été copié : {panne}")),
            Ok(verifies) => distants.apprendre(verifies),
        }
        if distants.pour_deplacer && distants.tiennent_a_la_racine() {
            return self.dire(format!("{PREMIER_NIVEAU_NE_SE_DEPLACE_PAS}."));
        }
        self.chercher_les_arrivees(place, distants, dossier);
    }

    fn chercher_les_arrivees(&mut self, place: Place, distants: Distants, dossier: PathBuf) {
        let copiables = distants.copiables();
        let arrivants = noms_d_arrivee(&copiables);
        let chemins = arrivants.iter().map(|a| dossier.join(&a.nom)).collect();
        let arrivees: Vec<(String, bool)> = (arrivants.iter().zip(&copiables))
            .map(|(a, (_, est_dossier))| (a.nom.to_string_lossy().into_owned(), *est_dossier))
            .collect();
        self.chercher_puis(
            place,
            |_, retour| relire(chemins, move |relus| retour(relus)),
            move |liaison, place, relus| {
                let copie = Copie {
                    pris: Pris::de(arrivees, relus),
                    distants,
                    dossier,
                };
                liaison.demander_si_la_liste_est_incomplete(place, copie);
            },
        );
    }

    fn demander_si_la_liste_est_incomplete(&mut self, place: Place, copie: Copie) {
        if !copie.distants.incomplets {
            return self.demander_le_premier_niveau(place, copie);
        }
        let question = question_d_une_liste_incomplete(&copie.dossier);
        self.poser_la_question(place, question, move |liaison, place, _| {
            liaison.demander_le_premier_niveau(place, copie);
        });
    }

    fn demander_le_premier_niveau(&mut self, place: Place, copie: Copie) {
        let noms = copie.distants.de_premier_niveau();
        if noms.is_empty() {
            return self.demander_pour_les_noms_pris(place, copie);
        }
        let hote = hote_cite(&copie.distants.de.hote);
        let question = question_du_premier_niveau(&noms, &hote, &copie.dossier);
        self.poser_la_question(place, question, move |liaison, place, _| {
            liaison.demander_pour_les_noms_pris(place, copie);
        });
    }

    fn demander_pour_les_noms_pris(&mut self, place: Place, copie: Copie) {
        let Copie { dossier, pris, .. } = copie;
        if pris.noms.is_empty() {
            recents::noter_un_dossier(&dossier);
            return self.laisser_partir(place, |_| {});
        }
        let question = pris.question(&dossier);
        self.poser_la_question(place, question, move |liaison, place, choix| {
            recents::noter_un_dossier(&dossier);
            liaison.laisser_partir(place, move |demande| {
                if let DemandeDistante::Rapporter { si_pris, cites, .. } = demande {
                    *si_pris = choix;
                    *cites = pris.noms.into_iter().map(OsString::from).collect();
                }
            });
        });
    }
}

/// Une copie vers ce PC, et ce que ses questions ont à dire.
struct Copie {
    distants: Distants,
    dossier: PathBuf,
    pris: Pris,
}

#[cfg(test)]
mod tests {
    use recif_core::distant::{Alias, CheminDistant, Hote};
    use recif_core::entree::Entree;

    use super::*;

    fn la(est_dossier: bool) -> Relu {
        Relu::La(Entree {
            est_dossier,
            ..Entree::default()
        })
    }

    fn pris(dits: Vec<(&str, bool, Relu)>) -> Pris {
        let (arrivees, relus) = (dits.into_iter())
            .map(|(nom, est_dossier, relu)| ((nom.to_owned(), est_dossier), relu))
            .unzip();
        Pris::de(arrivees, relus)
    }

    fn libelles(question: &Question) -> Vec<&'static str> {
        question
            .boutons
            .iter()
            .map(|(libelle, _)| *libelle)
            .collect()
    }

    /// « Remplacer » ne se propose que d'un fichier à un fichier ; ce qui ne se lit pas est pris.
    #[test]
    fn remplacer_ne_vaut_que_pour_des_fichiers() {
        let dossier = Path::new(r"D:\Photos");
        for (est_dossier, relu, remplacable) in [
            (false, la(false), true),
            (true, la(false), false),
            (false, la(true), false),
            (true, la(true), false),
            (false, Relu::Illisible, false),
        ] {
            let dite = format!("{est_dossier} {relu:?}");
            let question = pris(vec![("a", est_dossier, relu)]).question(dossier);
            let libelles = libelles(&question);
            assert_eq!(libelles.contains(&"Remplacer"), remplacable, "{dite}");
            assert_eq!(libelles[question.office], "Garder les deux", "{dite}");
            assert_eq!(question.titre, "« a » est déjà dans « Photos »");
        }
        assert_eq!(pris(vec![("a", false, Relu::Absent)]), Pris::default());
    }

    /// Ce que le moteur ne copiera pas ne se demande pas : un lien, un périphérique, un élément qui ne se lit pas.
    #[test]
    fn la_question_ne_compte_que_ce_qui_arrivera() {
        let genres = [
            Genre::Fichier,
            Genre::Dossier,
            Genre::Lien,
            Genre::Special,
            Genre::Illisible,
        ];
        let distants = Distants {
            de: LieuDistant {
                hote: Hote::Serveur(Alias::new("alpha").unwrap()),
                chemin: CheminDistant::new("/srv").unwrap(),
            },
            elements: (genres.iter().enumerate())
                .map(|(i, genre)| (NomDistant::new(i.to_string()).unwrap(), *genre))
                .collect(),
            annonces: false,
            incomplets: false,
            pour_deplacer: false,
        };
        let copiables = distants.copiables().into_iter();
        let copiables: Vec<_> = copiables.map(|(nom, d)| (nom.affiche(), d)).collect();
        assert_eq!(copiables, [("0".to_owned(), false), ("1".to_owned(), true)]);
    }

    #[test]
    fn plusieurs_noms_se_disent_en_une_question() {
        let noms = |n: usize| -> Vec<String> {
            let noms = ["a", "b", "c", "d", "e"].into_iter().take(n);
            noms.map(str::to_owned).collect()
        };
        let dite = |n| sans_delimiteurs(&enumerer(&noms(n)));
        assert_eq!(dite(2), "« a » et « b »");
        assert_eq!(dite(3), "« a », « b » et « c »");
        assert_eq!(dite(4), "« a », « b », « c » et 1 autre");
        assert_eq!(dite(5), "« a », « b », « c » et 2 autres");
        let deux = pris(vec![("a", false, la(false)), ("b", true, la(true))]);
        let question = deux.question(Path::new(r"D:\Photos"));
        assert_eq!(question.titre, "2 éléments sont déjà dans « Photos »");
        assert!(question.message.contains("Un dossier ne se remplace pas"));
    }
}
