//! Compresser et extraire : ce que leurs actions demandent au chantier, et la boîte où une archive attend une réponse
//! (R1700 à R1712).

use std::collections::{HashSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use recif_apercu::archives::Secret;
use recif_core::apercu::{Genre, genre_de};
use recif_core::citation::{citer, sans_delimiteurs};
use recif_core::disposition::Cote;
use recif_core::extraction::volumes;
use recif_core::format::{accorder, taille_lisible};
use recif_sys::operations::Manque;
use recif_ui::{Extraction, FenetrePrincipale, GenreBoite};
use slint::ComponentHandle;

use super::lot::sujet;
use crate::actions::Contexte;
use crate::actions::chantier::archives::{Question, Reponse};
use crate::actions::chantier::{agir_au_chantier, laisser_sans_reponse, oublier_la_question};
use crate::exterieur;
use crate::incidents::sur_la_boucle;
use crate::liaison::avis::est_a_l_ecran;
use crate::liaison::boites::outil::BoiteDOutil;
use crate::liaison::{Liaison, agir};

const UN_ELEMENT: &str = "Choisis d'abord un élément";
const UNE_ARCHIVE: &str = "Choisis d'abord une archive";
const UN_DISQUE: &str = "Un disque entier ne se compresse pas : choisis ce qu'il contient.";

/// Ce que l'outil retient d'une fenêtre.
#[derive(Default)]
pub(in crate::liaison) struct Etat {
    /// Les questions qui attendent que l'utilisateur ait fini ce qu'il fait, dans l'ordre de leur arrivée.
    a_poser: VecDeque<APoser>,
}

/// Une question sans réponse. Abandonnée, de quelque façon que ce soit (un autre onglet, fenêtre cachée ou détruite), le
/// chantier l'oublie, avec le mot de passe déjà donné, et le dit ; sauf si l'utilisateur y a renoncé.
struct APoser(Option<Question>);

impl APoser {
    fn question(&self) -> Option<&Question> {
        self.0.as_ref()
    }

    /// Vrai pour la question de cette opération.
    fn est_de(&self, operation: u64) -> bool {
        self.question().is_some_and(|q| q.operation == operation)
    }

    /// La réponse est là, ou le chantier n'en veut plus.
    fn reglee(&mut self) {
        self.0 = None;
    }

    /// « Annuler », Échap, ou un clic sur le voile.
    fn renoncer(&mut self) {
        if let Some(question) = self.0.take() {
            oublier_la_question(question.operation);
        }
    }
}

impl Drop for APoser {
    fn drop(&mut self) {
        if let Some(question) = self.0.take() {
            laisser_sans_reponse(question.operation);
        }
    }
}

pub(super) fn refus_de_compresser(c: &Contexte) -> Option<&'static str> {
    (c.choisis == 0).then_some(UN_ELEMENT)
}

pub(super) fn refus_d_extraire(c: &Contexte) -> Option<&'static str> {
    (!c.archives).then_some(UNE_ARCHIVE)
}

/// Vrai si le choix n'est fait que de fichiers que l'aperçu lit comme des archives, ou de leurs volumes
/// (`Contexte::archives`).
pub(in crate::liaison) fn seules(liaison: &Liaison) -> bool {
    let contenu = liaison.nav.panneau().contenu();
    let mut choisies = contenu.selection.choisies(contenu.entrees()).peekable();
    let est_une_archive =
        |nom: &OsStr| genre_de(nom) == Genre::Archive || volumes::est_un_ancien_volume(nom);
    choisies.peek().is_some() && choisies.all(|e| !e.est_dossier && est_une_archive(e.nom_seul()))
}

/// Le zip de ces éléments : à côté d'un seul, et à son nom ; de plusieurs, dans `dossier`, celui que montre la liste, et au
/// sien ; sans lui (une page, « Partout », les Récents), à côté du premier. `None` pour un disque entier.
fn zip_de(choisis: &[(PathBuf, bool)], dossier: Option<&Path>) -> Option<PathBuf> {
    let (premier, est_dossier) = choisis.first()?;
    if choisis.iter().any(|(chemin, _)| chemin.parent().is_none()) {
        return None;
    }
    let (ou, nom) = match choisis {
        [_] if *est_dossier => (premier.parent()?, premier.file_name()),
        [_] => (premier.parent()?, premier.file_stem()),
        _ => {
            let ou = dossier.or(premier.parent())?;
            (ou, ou.file_name())
        }
    };
    let mut nom = nom.map_or_else(|| OsString::from("Archive"), ToOwned::to_owned);
    nom.push(".zip");
    Some(ou.join(nom))
}

/// Réunit les éléments choisis en une archive.
pub(super) fn compresser(liaison: &mut Liaison) {
    let origine = liaison.origine();
    let dossier = liaison.nav.panneau().dossier().map(Path::to_owned);
    let nombre = liaison.choisis().len();
    liaison.relire_les_choisis_puis(move |liaison, choisis| {
        let disparus = nombre - choisis.len();
        if choisis.is_empty() {
            return;
        }
        let Some(archive) = zip_de(&choisis, dossier.as_deref()) else {
            return liaison.dire(UN_DISQUE.to_owned());
        };
        let sources = choisis.into_iter().map(|(chemin, _)| chemin).collect();
        agir_au_chantier(move |c| c.compresser(origine, sources, archive, disparus));
    });
}

/// Extrait les archives choisies, chacune à côté d'elle, par une opération à elle ; des volumes d'une même archive, par une
/// seule.
pub(super) fn extraire(liaison: &mut Liaison) {
    let origine = liaison.origine();
    let nombre = liaison.choisis().len();
    liaison.relire_les_choisis_puis(move |_, choisis| {
        let disparus = nombre - choisis.len();
        let archives = choisis.into_iter().map(|(chemin, _)| chemin).collect();
        reunir_les_volumes(archives, move |archives| {
            agir_au_chantier(move |c| c.extraire_a_cote(origine, archives, disparus));
        });
    });
}

/// Fait `suite` avec un seul volume de chaque archive découpée. Avant d'en écarter, les en-têtes se lisent hors du fil de
/// l'interface : une archive entière peut avoir le nom d'un volume.
fn reunir_les_volumes(archives: Vec<PathBuf>, suite: impl FnOnce(Vec<PathBuf>) + Send + 'static) {
    let reunies = volumes::reunir(archives.clone(), |_| false);
    if reunies.len() == archives.len() {
        return suite(archives);
    }
    let a_lire = archives.clone();
    let attente = Mutex::new(Some((archives, suite)));
    let retour = Arc::new(move |entieres: Vec<bool>| {
        let attente = attente
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let Some((archives, suite)) = attente else {
            return;
        };
        let lues = archives.iter().cloned().zip(entieres);
        let entieres: HashSet<PathBuf> = lues.filter(|(_, e)| *e).map(|(a, _)| a).collect();
        let reunies = volumes::reunir(archives, |archive| entieres.contains(archive));
        sur_la_boucle(|| "l'extraction de volumes", move || suite(reunies));
    });
    exterieur::avec(|e| e.reconnaitre_les_rar_entiers(a_lire, retour));
}

/// Une archive demande un mot de passe, ou s'il faut continuer (`Suite::Question`). Sans fenêtre à l'écran où le demander, rien
/// n'attend, et l'avis le dit.
pub(in crate::liaison) fn demander(fenetre: u64, question: Question) {
    let a_poser = APoser(Some(question));
    if !est_a_l_ecran(fenetre) {
        return;
    }
    agir(fenetre, move |liaison| {
        liaison.outils.archives.a_poser.push_back(a_poser);
        reprendre(liaison);
    });
}

/// L'archive de cette question n'est plus la même : personne n'a plus à répondre (`Suite::QuestionRetiree`).
pub(in crate::liaison) fn retirer(fenetre: u64, operation: u64) {
    agir(fenetre, move |liaison| {
        let en_attente = &mut liaison.outils.archives.a_poser;
        for a_poser in en_attente.iter_mut().filter(|a| a.est_de(operation)) {
            a_poser.reglee();
        }
        en_attente.retain(|a_poser| a_poser.question().is_some());
        liaison.dans_la_boite(|boite: &mut BoiteExtraction, _| {
            let la_sienne = boite.a_poser.est_de(operation);
            if la_sienne {
                boite.a_poser.reglee();
            }
            !la_sienne
        });
    });
}

/// La fenêtre se cache : ce qu'elle demandait ne se demande plus.
pub(in crate::liaison) fn suspendre(liaison: &mut Liaison) {
    liaison.outils.archives.a_poser.clear();
    liaison.dans_la_boite(|boite: &mut BoiteExtraction, _| {
        boite.sans_objet = true;
        false
    });
}

/// La liste, ou ce qui y est choisi, a pu changer : la fenêtre est peut-être libre. Au tour suivant : elle se montre encore.
pub(super) fn suivre(liaison: &Liaison) {
    if !liaison.outils.archives.a_poser.is_empty() {
        let numero = liaison.numero;
        slint::Timer::single_shot(Duration::ZERO, move || agir(numero, reprendre));
    }
}

/// Pose la question suivante, si l'utilisateur ne fait rien qu'elle interromprait. Appelée souvent.
pub(in crate::liaison) fn reprendre(liaison: &mut Liaison) {
    if liaison.outils.archives.a_poser.is_empty() || est_occupee(liaison) {
        return;
    }
    let Some(ui) = liaison.ui.upgrade() else {
        return;
    };
    let suivante = liaison.outils.archives.a_poser.pop_front();
    let Some(question) = suivante.as_ref().and_then(APoser::question) else {
        return;
    };
    Texte::de(question).montrer(&ui);
    let boite = BoiteExtraction {
        sujet: sujet(liaison),
        demande_un_mot: matches!(question.manque, Manque::MotDePasse(_)),
        sans_objet: false,
        a_poser: suivante.unwrap_or(APoser(None)),
    };
    liaison.ouvrir_la_boite(GenreBoite::Extraction, Box::new(boite));
}

/// Une autre boîte, un menu, un nom ou un chemin qui se tape, ou ce que la souris tient.
pub(in crate::liaison) fn est_occupee(liaison: &Liaison) -> bool {
    // Un chemin ouvert se tape : sans le clavier, il se ferme. Son champ ne naît qu'à l'image suivante.
    let tape = |cote| {
        let rangee = liaison.nav.rangee(cote);
        rangee.is_some_and(|r| r.saisie().is_some() || r.panneau().renommage().is_some())
    };
    // Une recherche reste ouverte sans qu'on y tape. Inactive, la fenêtre ne sait plus si elle avait le clavier.
    let cherche = |cote| {
        let rangee = liaison.nav.rangee(cote);
        rangee.is_some_and(|r| r.panneau().recherche().is_some())
    };
    liaison.boite.is_some()
        || liaison.menu_actions.is_some()
        || liaison.glisse.is_some()
        || liaison.tirage.is_some()
        || Cote::TOUS.into_iter().any(tape)
        || (liaison.inactive && Cote::TOUS.into_iter().any(cherche))
        || liaison.ui.upgrade().is_none_or(|ui| ui.get_occupee())
}

fn nom_de(question: &Question) -> String {
    let nom = question.archive.file_name().unwrap_or_default();
    nom.to_string_lossy().into_owned()
}

/// Ce que dit la boîte.
#[derive(Debug, PartialEq, Eq)]
struct Texte {
    titre: &'static str,
    message: String,
    erreur: &'static str,
    bouton: &'static str,
    /// Il faut un mot de passe.
    secret: bool,
    /// Continuer peut nuire : « Annuler » a le clavier d'abord.
    prudent: bool,
}

impl Texte {
    fn de(question: &Question) -> Self {
        let nom = sans_delimiteurs(&citer(&nom_de(question)));
        match question.manque {
            Manque::MotDePasse(mot) => Self {
                titre: "Mot de passe de l'archive",
                message: format!("{nom} ne s'ouvre qu'avec son mot de passe."),
                erreur: mot.refus().unwrap_or_default(),
                bouton: "Extraire",
                secret: true,
                prudent: false,
            },
            Manque::Taux => Self {
                titre: "Cette archive prend une place anormale",
                message: format!(
                    "Extraite, {nom} fait plus de 1 000 fois sa taille. C'est parfois un piège, fait pour remplir le \
                     disque."
                ),
                erreur: "",
                bouton: "Continuer quand même",
                secret: false,
                prudent: true,
            },
            Manque::Nuage { fichiers, octets } => Self {
                titre: "Télécharger d'abord ?",
                message: format!(
                    "Pour {nom}, {fichiers} {} en ligne : {} à télécharger.",
                    accorder(fichiers, "fichier est encore", "fichiers sont encore"),
                    taille_lisible(octets).replace(' ', "\u{a0}")
                ),
                erreur: "",
                bouton: "Télécharger",
                secret: false,
                prudent: false,
            },
        }
    }

    fn montrer(&self, ui: &FenetrePrincipale) {
        let boite = ui.global::<Extraction>();
        boite.set_titre(self.titre.into());
        boite.set_message(self.message.as_str().into());
        boite.set_erreur(self.erreur.into());
        boite.set_bouton(self.bouton.into());
        boite.set_secret(self.secret);
        boite.set_prudent(self.prudent);
        boite.set_question(boite.get_question().wrapping_add(1));
        oublier_le_mot(ui);
    }
}

fn oublier_le_mot(ui: &FenetrePrincipale) {
    let boite = ui.global::<Extraction>();
    boite.set_mot_de_passe(Default::default());
    boite.set_visible(false);
}

struct BoiteExtraction {
    /// L'onglet où elle s'est ouverte : un autre la ferme.
    sujet: (u64, u64),
    demande_un_mot: bool,
    /// Elle se ferme sans que l'utilisateur y ait renoncé.
    sans_objet: bool,
    a_poser: APoser,
}

impl BoiteExtraction {
    /// Le bouton, ou Entrée. Faux : la boîte se ferme.
    fn repondre(&mut self, liaison: &mut Liaison) -> bool {
        let Some(ui) = liaison.ui.upgrade() else {
            return false;
        };
        let reponse = if self.demande_un_mot {
            let mot = ui.global::<Extraction>().get_mot_de_passe();
            if mot.is_empty() {
                return true;
            }
            Reponse::MotDePasse(Secret::new(mot.into()))
        } else {
            Reponse::Continuer
        };
        if let Some(operation) = self.a_poser.question().map(|q| q.operation) {
            self.a_poser.reglee();
            agir_au_chantier(move |c| c.repondre(operation, reponse));
        }
        false
    }
}

impl BoiteDOutil for BoiteExtraction {
    fn fermer(mut self: Box<Self>, liaison: &mut Liaison) {
        if !self.sans_objet {
            self.a_poser.renoncer();
        }
        if let Some(ui) = liaison.ui.upgrade() {
            oublier_le_mot(&ui);
        }
    }

    fn suivre(&mut self, liaison: &mut Liaison) -> bool {
        self.sans_objet = self.sujet != sujet(liaison);
        !self.sans_objet
    }
}

pub(super) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    let boite = ui.global::<Extraction>();
    boite.on_repondre(move || {
        agir(numero, |liaison| {
            liaison.dans_la_boite(BoiteExtraction::repondre);
        });
    });
    boite.on_libre(move || {
        agir(numero, |liaison| {
            liaison.reprendre_la_question();
            reprendre(liaison);
        });
    });
}

/// Ce que l'outil attend encore d'un ouvrier : rien, le chantier suit les siens.
pub(super) fn attente(_liaison: &Liaison) -> Option<&'static str> {
    None
}

#[cfg(test)]
mod tests {
    use recif_core::extraction::Mot;

    use super::*;

    #[test]
    fn le_zip_prend_le_nom_de_l_element_seul_ou_du_dossier() {
        let zip = |choisis: &[(&str, bool)], dossier: Option<&str>| {
            let choisis: Vec<_> = (choisis.iter())
                .map(|&(chemin, est_dossier)| (PathBuf::from(chemin), est_dossier))
                .collect();
            zip_de(&choisis, dossier.map(Path::new)).map(|zip| zip.to_str().unwrap().to_owned())
        };
        let ici = Some(r"C:\d");
        let deux = [(r"C:\x\a.txt", false), (r"C:\y\b", true)];
        for (choisis, dossier, attendu) in [
            (
                &[(r"C:\d\photo.été.jpg", false)][..],
                ici,
                r"C:\d\photo.été.zip",
            ),
            (&[(r"C:\d\v1.2", true)], ici, r"C:\d\v1.2.zip"),
            (&[(r"C:\d\.gitignore", false)], ici, r"C:\d\.gitignore.zip"),
            // Seul, il reste à côté de lui, même trouvé dans un sous-dossier.
            (&[(r"C:\d\e\a.txt", false)], ici, r"C:\d\e\a.zip"),
            (&deux, ici, r"C:\d\d.zip"),
            (&deux, None, r"C:\x\x.zip"),
            (
                &[(r"C:\a", true), (r"C:\b", true)],
                Some(r"C:\"),
                r"C:\Archive.zip",
            ),
        ] {
            assert_eq!(zip(choisis, dossier).as_deref(), Some(attendu));
        }
        assert_eq!(zip(&[(r"D:\", true)], None), None);
        assert_eq!(zip(&[], ici), None);
    }

    #[test]
    fn chaque_question_nomme_l_archive() {
        let texte = |manque| {
            Texte::de(&Question {
                operation: 1,
                archive: r"C:\d\été.7z".into(),
                manque,
            })
        };
        let mot = texte(Manque::MotDePasse(Mot::Absent));
        assert!(mot.secret && mot.erreur.is_empty());
        let faux = texte(Manque::MotDePasse(Mot::Faux));
        assert_eq!(faux.erreur, "Ce mot de passe n'est pas le bon.");
        let taux = texte(Manque::Taux);
        assert!(!taux.secret && taux.prudent);
        let nuage = |fichiers| {
            texte(Manque::Nuage {
                fichiers,
                octets: 3 << 20,
            })
        };
        assert_eq!(
            nuage(1).message,
            "Pour « été.7z », 1 fichier est encore en ligne : 3,0\u{a0}Mo à télécharger."
        );
        assert!(nuage(2).message.contains("2 fichiers sont encore en ligne"));
        for texte in [mot, faux, taux] {
            assert!(texte.message.contains("« été.7z »"), "{texte:?}");
        }
    }
}
