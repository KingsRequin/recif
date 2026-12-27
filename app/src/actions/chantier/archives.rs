//! Compresser, extraire, et ce qu'une archive demande à l'utilisateur : l'opération finit alors sans rien avoir fait, et la réponse
//! en lance une autre. Rien ne reste bloqué si personne ne répond.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use recif_apercu::archives::Secret;
use recif_core::annulation::Faite;
use recif_core::citation::citer;
use recif_core::extraction::Mot;
use recif_core::format::{accorder, nombre};
use recif_sys::operations::{Bilan, BilanDArchive, Cites, Demande, Manque};

use super::avis::{CITES, nom_de};
use super::passage::{Effet, Memoire, Passage};
use super::suivi::se_defera;
use super::{Chantier, Nature, Operation, Origine, Suite, avis_des_disparus};
use crate::exterieur::Accords;

/// Au troisième mot de passe faux, l'extraction s'arrête (R1712).
const ESSAIS: u8 = 3;

/// Une question d'une archive. Sans mot de passe dedans : elle s'affiche, et se note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// Ce que la réponse donne à [`Chantier::repondre`], et « Annuler » à [`Chantier::arreter`].
    pub operation: u64,
    /// L'archive à extraire, ou à créer.
    pub archive: PathBuf,
    pub manque: Manque,
}

/// Ce que l'utilisateur répond à une [`Question`].
#[derive(Clone, Debug)]
pub enum Reponse {
    MotDePasse(Secret),
    /// « Continuer quand même » (taux dépassé), ou « Télécharger » (nuage).
    Continuer,
}

/// Ce que les archives d'un même geste ont en commun. La barre d'état ne montre qu'un avis : chacun redit ce qui a raté ou
/// manque avant lui, et ce qui n'existait plus.
#[derive(Clone, Debug, Default)]
pub(super) struct Geste(Rc<DuGeste>);

#[derive(Debug, Default)]
struct DuGeste {
    /// Combien d'éléments choisis n'existaient plus.
    disparus: usize,
    /// Le nom de chaque archive qui a raté, et pourquoi.
    echecs: RefCell<Vec<(String, String)>>,
    /// Le nom de chaque archive extraite en partie, et si c'est sûr.
    incompletes: RefCell<Vec<(String, bool)>>,
}

impl Geste {
    fn nouveau(disparus: usize) -> Self {
        Self(Rc::new(DuGeste {
            disparus,
            ..DuGeste::default()
        }))
    }

    pub fn disparus(&self) -> usize {
        self.0.disparus
    }

    /// L'archive de `demande` a raté ; `pourquoi` est une phrase.
    pub fn rater(&self, demande: &Demande, pourquoi: &str) {
        let nom = archive_de(demande).map(nom_de).unwrap_or_default();
        // « n'est pas extrait » le dit déjà.
        let court = pourquoi.strip_suffix(" : rien n'a été fait.");
        let pourquoi = court.map_or_else(|| pourquoi.to_owned(), |court| format!("{court}."));
        self.0.echecs.borrow_mut().push((nom, pourquoi));
    }

    /// L'archive de `demande` est faite, telle que `bilan` le dit : s'il y manque quelque chose, les avis suivants le rediront.
    pub fn retenir(&self, demande: &Demande, bilan: &BilanDArchive) {
        let surement = bilan.manquants() > 0;
        if surement || bilan.fin_incertaine {
            let nom = archive_de(demande).map(nom_de).unwrap_or_default();
            self.0.incompletes.borrow_mut().push((nom, surement));
        }
    }

    /// Ce qui a raté ou manque jusqu'ici.
    pub fn a_redire(&self, extraction: bool) -> Option<String> {
        let phrases = [
            self.echecs(extraction),
            self.incompletes(true),
            self.incompletes(false),
        ];
        en_un_avis(phrases)
    }

    fn incompletes(&self, surement: bool) -> Option<String> {
        let incompletes = self.0.incompletes.borrow();
        let noms = (incompletes.iter()).filter(|(_, sur)| *sur == surement);
        let noms = citer_les_premiers(noms.map(|(nom, _)| nom));
        let sont = accorder(noms.nombre, "est", "sont");
        let doute = if surement { "" } else { "peut-être " };
        let s = accorder(noms.nombre, "", "s");
        nommer(&noms).map(|noms| format!("{noms} {sont} {doute}incomplet{s}."))
    }

    fn echecs(&self, extraction: bool) -> Option<String> {
        let fait = if extraction { "extrait" } else { "créé" };
        let echecs = self.0.echecs.borrow();
        if let [(nom, pourquoi)] = &echecs[..] {
            let pourquoi = en_suite(pourquoi);
            return Some(format!("{} n'est pas {fait} : {pourquoi}", citer(nom)));
        }
        let noms = citer_les_premiers(echecs.iter().map(|(nom, _)| nom));
        nommer(&noms).map(|noms| format!("{noms} ne sont pas {fait}s."))
    }

    /// Ce qui est à redire, puis ce qui n'existait plus.
    fn avis(&self, extraction: bool) -> Option<String> {
        let disparus = avis_des_disparus(self.disparus());
        en_un_avis([self.a_redire(extraction), disparus])
    }
}

fn en_un_avis<const N: usize>(phrases: [Option<String>; N]) -> Option<String> {
    let phrases: Vec<String> = phrases.into_iter().flatten().collect();
    (!phrases.is_empty()).then(|| phrases.join(" "))
}

fn citer_les_premiers<'a>(noms: impl Iterator<Item = &'a String> + Clone) -> Cites {
    Cites {
        nombre: noms.clone().count() as u64,
        premiers: noms.take(CITES).cloned().collect(),
    }
}

impl EnSuspens {
    fn extraction(&self) -> bool {
        matches!(self.demande, Demande::Extraire { .. })
    }
}

/// `phrase` à la suite d'un deux-points.
fn en_suite(phrase: &str) -> String {
    let nom_propre = ["Windows", "Récif"].iter().any(|n| phrase.starts_with(n));
    let mut lettres = phrase.chars();
    match lettres.next() {
        Some(initiale) if !nom_propre => initiale.to_lowercase().chain(lettres).collect(),
        _ => phrase.to_owned(),
    }
}

/// L'archive que `demande` crée ou extrait.
fn archive_de(demande: &Demande) -> Option<&Path> {
    match demande {
        Demande::Compresser { archive, .. } | Demande::Extraire { archive, .. } => Some(archive),
        _ => None,
    }
}

/// Une archive qui attend une réponse. Son mot de passe ne vit qu'en mémoire, et `Debug` ne le montre pas.
#[derive(Debug)]
pub(super) struct EnSuspens {
    pub origine: Origine,
    pub demande: Demande,
    pub accords: Accords,
    pub geste: Geste,
    pub manque: Manque,
    /// Ses éléments peuvent changer de place, ou de main, pendant qu'elle attend.
    pub memoire: Memoire,
}

impl Chantier {
    /// Fait de `sources` le zip `archive` ; s'il existe déjà, le nouveau s'appelle « nom (2) ». À la fin, il est choisi et son
    /// nom s'édite. `disparus` : combien d'éléments choisis n'existaient plus.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn compresser(
        &mut self,
        origine: impl Into<Origine>,
        sources: Vec<PathBuf>,
        archive: PathBuf,
        disparus: usize,
    ) -> Vec<Suite> {
        if sources.is_empty() {
            return Vec::new();
        }
        let demande = Demande::Compresser { sources, archive };
        let geste = Geste::nouveau(disparus);
        self.lancer_l_archive(origine.into(), demande, Accords::default(), geste, None)
    }

    /// Extrait chacune de ces `archives` à côté d'elle, par une opération à elle : un même geste. `disparus` : combien
    /// d'autres, choisies aussi, n'existaient plus.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn extraire_a_cote(
        &mut self,
        origine: impl Into<Origine>,
        archives: Vec<PathBuf>,
        disparus: usize,
    ) -> Vec<Suite> {
        let origine = origine.into();
        let geste = Geste::nouveau(disparus);
        let mut suites = Vec::new();
        for archive in archives {
            let Some(dossier) = archive.parent().map(Path::to_owned) else {
                continue;
            };
            let demande = Demande::Extraire { archive, dossier };
            let accords = Accords::default();
            suites.extend(self.lancer_l_archive(origine, demande, accords, geste.clone(), None));
        }
        suites
    }

    /// Extrait `archive` dans `dossier`.
    #[cfg(test)]
    pub fn extraire(
        &mut self,
        origine: impl Into<Origine>,
        archive: PathBuf,
        dossier: PathBuf,
    ) -> Vec<Suite> {
        let demande = Demande::Extraire { archive, dossier };
        self.lancer_l_archive(
            origine.into(),
            demande,
            Accords::default(),
            Geste::default(),
            None,
        )
    }

    /// La réponse à la question de `operation` : l'archive repart, avec ce qui a déjà été répondu. Rien si elle n'attend plus.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn repondre(&mut self, operation: u64, reponse: Reponse) -> Vec<Suite> {
        let Some(suspens) = self.en_suspens.remove(&operation) else {
            return Vec::new();
        };
        let mut accords = suspens.accords;
        match (reponse, suspens.manque) {
            (Reponse::MotDePasse(secret), _) => {
                accords.secret = secret;
                accords.essais += 1;
            }
            (Reponse::Continuer, Manque::Taux) => accords.sans_taux = true,
            (Reponse::Continuer, Manque::Nuage { .. }) => accords.nuage = true,
            // Continuer sans mot de passe le redemanderait.
            (Reponse::Continuer, Manque::MotDePasse(_)) => return Vec::new(),
        }
        self.lancer_l_archive(
            suspens.origine,
            suspens.demande,
            accords,
            suspens.geste,
            Some(suspens.memoire),
        )
    }

    /// Personne ne répondra à la question de `operation`, sans que l'utilisateur l'ait voulu (un autre onglet, sa fenêtre
    /// partie) : elle s'oublie, avec son mot de passe. Rend l'avis à dire, et à quelle fenêtre.
    pub fn laisser_sans_reponse(&mut self, operation: u64) -> Option<(u64, String)> {
        let suspens = self.en_suspens.remove(&operation)?;
        let (demande, geste) = (&suspens.demande, &suspens.geste);
        let nom = archive_de(demande).map(nom_de).unwrap_or_default();
        let phrase = format!("{} attendait une réponse : rien n'a été fait.", citer(&nom));
        let avant = geste.avis(suspens.extraction());
        geste.rater(demande, "Une question est restée sans réponse.");
        let texte = [Some(phrase), avant].into_iter().flatten();
        Some((suspens.origine.fenetre, texte.collect::<Vec<_>>().join(" ")))
    }

    /// Une opération vient de finir : les archives qui attendent une réponse suivent leurs éléments. Une autre a pu prendre
    /// leur place : la question s'oublie, sinon cette autre recevrait la réponse.
    pub(super) fn suivre_les_questions(&mut self, passage: &Passage) -> Vec<Suite> {
        let mut suites = Vec::new();
        self.en_suspens.retain(|&operation, suspens| {
            let effet = passage.changer(&mut suspens.demande, &mut suspens.memoire);
            let Effet::Abandon(raison) = effet else {
                return true;
            };
            let fenetre = suspens.origine.fenetre;
            suspens.geste.rater(&suspens.demande, raison);
            suites.push(Suite::QuestionRetiree { fenetre, operation });
            let texte = suspens.geste.avis(suspens.extraction());
            suites.extend(texte.map(|texte| Suite::Avis { fenetre, texte }));
            false
        });
        suites
    }

    /// Combien d'archives attendent une réponse.
    #[cfg(test)]
    pub fn en_suspens(&self) -> usize {
        self.en_suspens.len()
    }

    /// L'opération dont l'archive de ce nom attend une réponse.
    #[cfg(test)]
    pub fn question_de(&self, archive: &str) -> Option<u64> {
        let mut attendent = self.en_suspens.iter();
        let la_sienne = |suspens: &EnSuspens| archive_de(&suspens.demande).map(nom_de);
        let trouvee = attendent.find(|(_, suspens)| la_sienne(suspens).as_deref() == Some(archive));
        trouvee.map(|(&operation, _)| operation)
    }

    /// `memoire` : ce qu'elle a vécu pendant sa question, si elle en revient.
    fn lancer_l_archive(
        &mut self,
        origine: Origine,
        demande: Demande,
        accords: Accords,
        geste: Geste,
        memoire: Option<Memoire>,
    ) -> Vec<Suite> {
        let nature = Nature::Archive {
            extraction: matches!(demande, Demande::Extraire { .. }),
            accords,
            geste,
        };
        self.suivre(|chantier| {
            let id = chantier.numeroter();
            let mut operation = Operation::nouvelle(id, origine, demande, nature, Instant::now());
            if let Some(memoire) = memoire {
                operation.memoire = memoire;
            }
            chantier.inscrire(operation);
            Vec::new()
        })
    }

    /// L'opération `id` a fini sans rien faire : il lui faut une réponse.
    pub(super) fn suspendre(&mut self, id: u64, suspens: EnSuspens) -> Vec<Suite> {
        let EnSuspens {
            origine,
            demande,
            accords,
            geste,
            manque,
            ..
        } = &suspens;
        let (fenetre, manque) = (origine.fenetre, *manque);
        let mut suites = vec![Suite::Progression { fenetre }];
        let Some(archive) = archive_de(demande).map(Path::to_owned) else {
            return suites;
        };
        if let Manque::MotDePasse(mot @ (Mot::Faux | Mot::Douteux)) = manque
            && accords.essais >= ESSAIS
        {
            let pourquoi = match mot {
                Mot::Douteux => "Mot de passe refusé trois fois, ou archive abîmée.",
                _ => "Mot de passe refusé trois fois.",
            };
            geste.rater(demande, pourquoi);
            let texte = geste.avis(suspens.extraction());
            suites.extend(texte.map(|texte| Suite::Avis { fenetre, texte }));
            return suites;
        }
        self.en_suspens.insert(id, suspens);
        let question = Question {
            operation: id,
            archive,
            manque,
        };
        suites.push(Suite::Question { fenetre, question });
        suites
    }

    /// Garde de quoi voir, le jour où l'opération `rang` se défera, si ses arrivées ont changé. Celles que Ctrl+Z ne défera
    /// plus s'oublient.
    pub(super) fn retenir_les_empreintes(&mut self, rang: u64, bilan: &Bilan) {
        if bilan.empreintes.is_empty() {
            return;
        }
        let (journal, operations) = (&self.journal, &self.operations);
        (self.empreintes).retain(|&rang, _| se_defera(journal, operations, rang));
        self.empreintes.insert(rang, bilan.empreintes.clone());
    }
}

/// Ce que Ctrl+Z défera : les archives se mettent en place comme une copie, mais se disent à leur nom.
pub(super) fn a_son_nom(nature: &Nature, faite: Faite) -> Faite {
    match (nature, faite) {
        (&Nature::Archive { extraction, .. }, Faite::Copie { copies: arrivees }) => {
            Faite::Archive {
                extraction,
                arrivees,
            }
        }
        (_, faite) => faite,
    }
}

/// Ce que dit une archive créée ou extraite : combien de fichiers, puis tout ce qui y manque ou y est douteux. `ailleurs` : le
/// dossier où ils sont arrivés, si l'avis se lit dans un autre.
pub(super) fn dire(extraction: bool, archive: &BilanDArchive, ailleurs: Option<&str>) -> String {
    let &BilanDArchive {
        fichiers,
        liens_sautes: liens,
        copies_manquantes: copies,
        noms_corriges: noms,
        marques_perdues: marques,
        fin_incertaine,
        trop_grande,
        ..
    } = archive;
    let fait = match extraction {
        true => "extrait",
        false => "compressé",
    };
    let s = accorder(fichiers, "", "s");
    let ou = ailleurs.map_or_else(String::new, |nom| format!(" dans {}", citer(nom)));
    let mut phrases = vec![format!("{} fichier{s} {fait}{s}{ou}.", nombre(fichiers))];
    if fin_incertaine {
        phrases.push("La fin de l'archive manque peut-être.".to_owned());
    }
    if let Some(noms) = nommer(&archive.illisibles) {
        let suite = accorder(
            archive.illisibles.nombre,
            "n'a pas pu se lire : l'archive ne l'a pas",
            "n'ont pas pu se lire : l'archive ne les a pas",
        );
        phrases.push(format!("{noms} {suite}."));
    }
    if let Some(noms) = nommer(&archive.refuses) {
        let suite = accorder(
            archive.refuses.nombre,
            "n'est pas dans l'archive : son nom y est déjà pris, ou trop long",
            "ne sont pas dans l'archive : leur nom y est déjà pris, ou trop long",
        );
        phrases.push(format!("{noms} {suite}."));
    }
    if let Some(noms) = nommer(&archive.changes) {
        let a = accorder(archive.changes.nombre, "a", "ont");
        phrases.push(format!("{noms} {a} changé pendant la compression."));
    }
    if liens > 0 {
        let suite = accorder(
            liens,
            "fichier manque : c'est un lien",
            "fichiers manquent : ce sont des liens",
        );
        phrases.push(format!("{liens} {suite}."));
    }
    if copies > 0 {
        let suite = accorder(
            copies,
            "fichier manque : l'archive n'en garde qu'un renvoi vers un autre, introuvable",
            "fichiers manquent : l'archive n'en garde que des renvois vers d'autres, introuvables",
        );
        phrases.push(format!("{copies} {suite}."));
    }
    if marques > 0 {
        let suite = accorder(marques, "fichier n'a pas gardé", "fichiers n'ont pas gardé");
        phrases.push(format!(
            "{marques} {suite} la marque « venu d'Internet » de l'archive."
        ));
    }
    if noms > 0 {
        let change = accorder(
            noms,
            "nom a été un peu changé",
            "noms ont été un peu changés",
        );
        phrases.push(format!("{noms} {change}."));
    }
    if trop_grande {
        // Courte : la barre d'état ne montre que deux lignes.
        phrases.push("Récif ne saura pas l'extraire : trop d'éléments ou de niveaux.".to_owned());
    }
    phrases.join(" ")
}

/// « « a.txt », « b.txt » et 3 autres ».
fn nommer(cites: &Cites) -> Option<String> {
    let noms: Vec<String> = cites.premiers.iter().map(|nom| citer(nom)).collect();
    let autres = cites.nombre.saturating_sub(noms.len() as u64);
    let (dernier, debut) = noms.split_last()?;
    Some(match (debut, autres) {
        ([], 0) => dernier.clone(),
        (debut, 0) => format!("{} et {dernier}", debut.join(", ")),
        (_, autres) => {
            let autre = accorder(autres, "autre", "autres");
            format!("{} et {autres} {autre}", noms.join(", "))
        }
    })
}
