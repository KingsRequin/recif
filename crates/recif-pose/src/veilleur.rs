//! L'échange (R3004 à R3012), fait par un processus à part, le veilleur : la version d'avant, qu'on sait marcher.
//!
//! Tout ce qui est long se fait pendant que Récif tourne encore : la version d'avant se garde, la neuve se copie à côté et
//! montre qu'elle sait démarrer. Puis Récif s'arrête, son état se met de côté, un seul appel échange `recif.exe`, et la neuve
//! naît sous les yeux du veilleur. Si elle ne tient pas, celle d'avant revient, avec son état.
//!
//! Chaque étape s'écrit dans `pose.json` ; si le veilleur meurt, le Récif suivant finit ou défait ([`crate::reprise`]).

use std::cell::Cell;
use std::fmt;
use std::io;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::disque;
use crate::epreuve::{self, Avis, Epreuve, Fenetre};
use crate::lieux::Lieux;
use crate::manifeste::{EXE, LECTEUR, Version};
use crate::processus::Processus;
use crate::source::{FICHIER_REFUSE, PLUS_DE_PLACE, Prete};
use crate::verrou::Verrou;

/// Le temps laissé à la neuve pour dire « je vis » : le premier lancement passe devant l'antivirus.
pub const NAISSANCE: Duration = Duration::from_secs(60);
/// Ce qu'elle doit vivre ensuite.
pub const TENUE: Duration = Duration::from_secs(10);
/// Ce que doit vivre une version d'avant, qui ne sait peut-être pas le dire.
const TENUE_D_AVANT: Duration = Duration::from_secs(5);
const PAS: Duration = Duration::from_millis(50);
const UN_INSTANT: Duration = Duration::from_secs(1);
/// Les attentes entre les essais de prendre la place : un antivirus tient souvent un programme qui vient d'arriver.
const ESSAIS: [Duration; 3] = [
    Duration::from_millis(300),
    Duration::from_secs(1),
    Duration::from_secs(3),
];

/// Ce que le veilleur demande au reste du monde.
pub trait Monde {
    /// Attend la fin du Récif qui tourne, ses opérations finies (R126). En erreur, il tourne toujours, ou un autre s'est
    /// ouvert : ce que l'utilisateur a ouvert ne se ferme jamais sans lui.
    fn arreter(&self) -> Result<(), String>;
    /// Aucun Récif ne tourne.
    fn est_libre(&self) -> bool;
    /// Lance ce programme juste pour voir : vrai s'il est arrivé jusqu'à son `main`. En erreur, Windows ne l'a pas laissé
    /// naître ou finir.
    fn sait_demarrer(&self, exe: &Path) -> io::Result<bool>;
    /// Lance ce Récif comme il doit l'être : en fond, ou avec ses fenêtres.
    fn lancer(&self, exe: &Path) -> io::Result<Processus>;
    /// `None` s'il vit encore, sinon son code de sortie.
    fn fini(&self, qui: Processus) -> Option<u32>;
    fn tuer(&self, qui: Processus);
    fn attendre(&self, temps: Duration);
    /// Windows est en train de fermer la session : une mort n'y est la faute de personne.
    fn session_finit(&self) -> bool;
    /// Une étape, pour le journal : jamais un chemin.
    fn dire(&self, texte: &str);
}

/// La dernière chose faite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Etape {
    /// La version d'avant est gardée, la neuve est à côté.
    Copiee,
    /// Récif est arrêté, son état est de côté.
    EtatGarde,
    Echangee,
    Lancee,
    /// Elle a tenu : le reste de l'épreuve est le sien.
    Eprouvee,
}

/// `pose.json` : un échange commencé.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Pose {
    pub etape: Etape,
    pub version: Version,
    pub locale: bool,
    /// L'empreinte du `recif.exe` neuf.
    pub neuve: String,
    /// Celle de la version où revenir ; aucune à la première installation.
    pub ancienne: Option<String>,
    /// Celle où revenir, si on la connaît.
    pub avant: Option<Version>,
    /// Celle d'avant est en train de revenir, et voici ce qu'il advient de la neuve.
    pub retour: Option<Sort>,
}

/// Ce qu'il advient d'une version qui rend la place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Sort {
    /// Elle a vécu, puis elle est tombée : elle est malade, et ne revient jamais.
    Refusee,
    /// Rien ne le prouve : un antivirus, un PC débordé. Elle s'essaiera encore, un nombre de fois borné.
    AReessayer,
    /// On a demandé celle d'avant : elle ne revient que si on la demande.
    Ecartee,
}

impl Pose {
    /// En erreur, il y en a un, et il ne se lit pas pour l'instant.
    pub fn lire(lieux: &Lieux) -> io::Result<Option<Self>> {
        disque::lire_json(&lieux.journal())
    }

    fn ecrire(&self, lieux: &Lieux) -> io::Result<()> {
        disque::ecrire_json(&lieux.journal(), self)
    }

    pub fn etat_garde(&self) -> bool {
        self.etape >= Etape::EtatGarde
    }
}

/// Pourquoi rien n'a changé ; on réessaiera.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Empechement {
    DejaEnCours,
    /// Récif ne s'est pas arrêté : ce qu'il en a dit.
    Arret(String),
    SansEcriture,
    DisquePlein,
    /// Un autre programme tient `recif.exe`.
    Tenu,
    /// La neuve a disparu, ou Windows refuse qu'elle se lance.
    Antivirus,
    /// Ce qui était prêt ne l'est plus : à télécharger de nouveau.
    Abimee,
    /// Elle n'arrive pas jusqu'à son `main`.
    NeDemarrePas,
    /// Le programme n'est pas de la version que dit son manifeste.
    AutreVersion,
    /// Windows se ferme.
    Fermeture,
    Disque(String),
}

impl fmt::Display for Empechement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DejaEnCours => {
                "un échange est en cours, ou un autre programme tient la mise à jour"
            }
            Self::Arret(raison) => return write!(f, "Récif ne s'est pas arrêté : {raison}"),
            Self::SansEcriture => "Récif n'a pas le droit d'écrire dans son dossier",
            Self::DisquePlein => "le disque est plein",
            Self::Tenu => "un autre programme, un antivirus peut-être, tient le fichier de Récif",
            Self::Antivirus => "Windows ou l'antivirus a bloqué la nouvelle version",
            Self::Abimee => "le téléchargement est abîmé, il sera refait",
            Self::NeDemarrePas => "la nouvelle version n'a pas démarré",
            Self::AutreVersion => "le programme n'est pas de la version annoncée",
            Self::Fermeture => "Windows se ferme",
            Self::Disque(erreur) => return write!(f, "le disque a refusé : {erreur}"),
        })
    }
}

impl Empechement {
    /// Ce qui se montre à l'utilisateur : ce qui se passe, et ce qu'il peut y faire. Le détail ([`fmt::Display`]) va au
    /// journal.
    pub fn en_clair(&self) -> &'static str {
        match self {
            Self::DejaEnCours => "une autre mise à jour est en cours",
            Self::Arret(_) => "Récif n'a pas pu s'arrêter",
            Self::SansEcriture => {
                "Récif ne peut pas écrire dans son dossier. Télécharge-la toi-même, depuis « À propos »"
            }
            Self::DisquePlein => PLUS_DE_PLACE,
            Self::Tenu => {
                "un autre programme, un antivirus peut-être, la bloque. Redémarre le PC si ça continue"
            }
            Self::Antivirus => "Windows ou l'antivirus l'a bloquée. Regarde leurs alertes",
            Self::Abimee => "le téléchargement est abîmé, il sera refait",
            Self::NeDemarrePas => "elle n'a pas démarré",
            Self::AutreVersion => "le téléchargement n'est pas le bon",
            Self::Fermeture => "Windows se ferme",
            Self::Disque(_) => FICHIER_REFUSE,
        }
    }

    /// Le même, pour une écriture dans ce dossier.
    pub fn d_ecriture(erreur: &io::Error, dossier: &Path) -> Self {
        if erreur.kind() == io::ErrorKind::PermissionDenied && !disque::peut_ecrire(dossier) {
            return Self::SansEcriture;
        }
        Self::de(erreur)
    }

    /// Le moment seul manquait : la version n'a pas été essayée.
    fn est_du_moment(&self) -> bool {
        matches!(self, Self::DejaEnCours | Self::Arret(_) | Self::Fermeture)
    }

    /// Ce que cette erreur de Windows empêche.
    pub fn de(erreur: &io::Error) -> Self {
        const VIRUS: [i32; 2] = [225, 226];
        const POLITIQUES: [i32; 2] = [1260, 4551];
        const TENUS: [i32; 4] = [5, 32, 33, 1224];
        match erreur.raw_os_error() {
            _ if disque::est_abime(erreur) => Self::Abimee,
            _ if erreur.kind() == io::ErrorKind::StorageFull => Self::DisquePlein,
            Some(code) if VIRUS.contains(&code) || POLITIQUES.contains(&code) => Self::Antivirus,
            Some(code) if TENUS.contains(&code) => Self::Tenu,
            _ => Self::Disque(erreur.to_string()),
        }
    }
}

/// Pourquoi une version ne reste pas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chute {
    /// Windows ne l'a pas lancée, ou elle s'est arrêtée avant de dire qu'elle vit.
    NeDemarrePas,
    /// Morte sous les yeux du veilleur, avec ce code, après avoir dit qu'elle vit.
    Morte(u32),
    /// Elle n'a jamais dit qu'elle vivait.
    Muette,
    /// Tombée [`epreuve::CHUTES`] fois, ou à sa première fenêtre.
    TropDeChutes,
    /// L'utilisateur veut celle d'avant.
    Demandee,
}

impl fmt::Display for Chute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NeDemarrePas => f.write_str("elle n'a pas démarré"),
            Self::Morte(code) => write!(f, "elle s'est arrêtée seule (code {code:#x})"),
            Self::Muette => f.write_str("elle ne répond pas"),
            Self::TropDeChutes => {
                f.write_str("elle est tombée à sa première fenêtre, ou trop de fois")
            }
            Self::Demandee => f.write_str("retour demandé"),
        }
    }
}

impl Chute {
    /// Seule celle qui a vécu, puis est tombée, est malade.
    fn sort(self) -> Sort {
        match self {
            Self::Morte(_) | Self::TropDeChutes => Sort::Refusee,
            Self::NeDemarrePas | Self::Muette => Sort::AReessayer,
            Self::Demandee => Sort::Ecartee,
        }
    }
}

/// Comment l'échange a fini.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Issue {
    /// La neuve est là et elle tient.
    Posee,
    /// Rien n'a changé, et Récif tourne comme avant.
    PasMaintenant(Empechement),
    /// La neuve n'a pas tenu : celle d'avant tourne. Faux : elle est là, mais ne reste pas lancée.
    Revenue(Chute, bool),
    /// La neuve ne tient pas, et il n'y a rien où revenir.
    SansRetour(Chute),
    /// Celle d'avant n'a pas pu reprendre sa place : elle tourne à côté, ou un Récif est ouvert ; le prochain départ finira.
    RetourEnAttente(Chute),
    /// La session de Windows se ferme : le prochain départ finira.
    Interrompue,
}

/// Vrai si un veilleur a tout préparé, et n'attend plus que l'arrêt de Récif ; ou s'il est mort en route.
pub fn est_commence(lieux: &Lieux) -> bool {
    disque::present(&lieux.journal())
}

/// Copie le Récif installé à côté, pour y revenir : c'est aussi le programme du veilleur. Déjà fait, rien ne se copie. Celle
/// qui est gardée reste, tant que l'installée n'a pas montré une fenêtre, ou lui rend la place.
pub fn garder_l_ancienne(lieux: &Lieux) -> io::Result<String> {
    let exe = lieux.exe();
    let installee = disque::empreinte(&exe)?;
    let precedent = lieux.precedent();
    if disque::empreinte(&precedent).is_ok_and(|gardee| gardee == installee) {
        return Ok(installee);
    }
    let rend_la_place = Pose::lire(lieux)?.is_some_and(|pose| pose.retour.is_some());
    if disque::present(&precedent) && (rend_la_place || !epreuve::est_sure(lieux)) {
        return Ok(installee);
    }
    disque::copier(&exe, &precedent, Some(&installee))
}

/// Pose `prete` à la place du Récif installé, et ne rend la main qu'une fois sûr de celui qui tourne.
pub fn poser(prete: &Prete, lieux: &Lieux, monde: &dyn Monde) -> Issue {
    let Some(_verrou) = Verrou::prendre(lieux) else {
        return Issue::PasMaintenant(Empechement::DejaEnCours);
    };
    monde.dire(&format!("Version {} : l'échange commence", prete.version));
    let echange = Echange::nouveau(lieux, monde);
    let issue = match echange.preparer(prete) {
        Ok(pose) => echange.faire(pose),
        Err(quoi) => {
            echange.nettoyer();
            // Windows qui se ferme tue ce qui démarre, et refuse le reste.
            let ferme = monde.session_finit();
            Issue::PasMaintenant(if ferme { Empechement::Fermeture } else { quoi })
        }
    };
    if let Issue::PasMaintenant(quoi) = &issue {
        monde.dire(&format!(
            "Version {} : pas maintenant, {quoi}",
            prete.version
        ));
        if *quoi == Empechement::Abimee && !prete.locale {
            let _ = disque::effacer_dossier(&lieux.telechargee(prete.version));
        }
        if !prete.locale {
            noter_l_empechement(lieux, prete.version, quoi);
        }
    }
    issue
}

/// Compte cet essai raté, et prépare ce que Récif en dira. Le moment qui manquait n'est pas un essai.
pub fn noter_l_empechement(lieux: &Lieux, version: Version, quoi: &Empechement) {
    if !quoi.est_du_moment() {
        let _ = epreuve::noter_un_essai(lieux, version, quoi);
    }
}

/// Tient l'installation, si personne d'autre n'y touche, tant que ceci vit : ni échange, ni réparation.
pub fn tenir(lieux: &Lieux) -> Option<impl Sized + use<>> {
    Verrou::prendre(lieux)
}

fn empreinte_si_presente(chemin: &Path) -> io::Result<Option<String>> {
    match disque::empreinte(chemin) {
        Ok(lue) => Ok(Some(lue)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Remet la version d'avant, parce que la neuve tombe ou parce qu'on le demande. Elle relance Récif.
pub fn revenir(lieux: &Lieux, monde: &dyn Monde, pourquoi: Chute) -> Issue {
    let Some(_verrou) = Verrou::prendre(lieux) else {
        return Issue::PasMaintenant(Empechement::DejaEnCours);
    };
    let sort = Some(pourquoi.sort());
    let preparer = || -> io::Result<Pose> {
        // Vide s'il a disparu : celle d'avant n'en revient pas moins.
        let neuve = empreinte_si_presente(&lieux.exe())?.unwrap_or_default();
        let ancienne = empreinte_si_presente(&lieux.precedent())?;
        if let Some(pose) = Pose::lire(lieux)?.filter(|pose| pose.neuve == neuve) {
            return Ok(pose);
        }
        let epreuve = epreuve::relire(lieux)?;
        let etat = epreuve.as_ref().is_some_and(|epreuve| epreuve.etat);
        Ok(Pose {
            etape: if etat { Etape::Eprouvee } else { Etape::Copiee },
            version: epreuve
                .as_ref()
                .map_or(lieux.actuelle, |epreuve| epreuve.version),
            // Sans épreuve, rien ne dit quelle version s'en va.
            locale: epreuve.as_ref().is_none_or(|epreuve| epreuve.locale),
            // Déjà revenue, celle d'avant est celle qui s'en va : il n'y en a pas d'autre.
            ancienne: ancienne.filter(|ancienne| *ancienne != neuve),
            avant: epreuve.and_then(|epreuve| epreuve.avant),
            neuve,
            retour: sort,
        })
    };
    let mut pose = match preparer() {
        Ok(pose) => pose,
        Err(e) => return Issue::PasMaintenant(Empechement::de(&e)),
    };
    // Un retour déjà commencé garde sa raison.
    pose.retour = pose.retour.or(sort);
    // Tant que rien n'est écrit, un Récif qui ne s'arrête pas garde tout.
    if let Err(raison) = monde.arreter() {
        return Issue::PasMaintenant(Empechement::Arret(raison));
    }
    let issue = Echange::nouveau(lieux, monde).remettre(pose, pourquoi);
    if let Issue::SansRetour(_) = issue {
        // Celle qui tombait a laissé la place : elle vaut mieux que rien.
        let _ = monde.lancer(&lieux.exe());
    }
    issue
}

impl From<io::Error> for Empechement {
    fn from(erreur: io::Error) -> Self {
        Self::de(&erreur)
    }
}

/// Ce qu'a montré la neuve.
enum Preuve {
    /// Ce processus est Récif, et il tient ; `None` : on l'a arrêté proprement avant la fin.
    Tient(Option<Processus>),
    Chute(Chute),
    SessionFinie,
}

struct Echange<'a> {
    lieux: &'a Lieux,
    monde: &'a dyn Monde,
    /// Tant qu'elle est là, la porte donne les dossiers à l'Explorateur.
    marque: Cell<Option<Marque>>,
    /// L'état déjà de côté est celui de la version où revenir : la version installée, pas encore sûre, ne le remplace pas.
    etat_a_sa_place: Cell<bool>,
}

impl<'a> Echange<'a> {
    fn nouveau(lieux: &'a Lieux, monde: &'a dyn Monde) -> Self {
        Self {
            lieux,
            monde,
            marque: Cell::new(None),
            etat_a_sa_place: Cell::new(false),
        }
    }

    /// Tout ce qui se fait pendant que Récif tourne ; rien de ce qu'il lit n'y change.
    fn preparer(&self, prete: &Prete) -> Result<Pose, Empechement> {
        let lieux = self.lieux;
        disque::creer_dossier(&lieux.maj)?;
        let sans_ecriture = |erreur: io::Error| Empechement::d_ecriture(&erreur, &lieux.programme);
        disque::creer_dossier(&lieux.programme).map_err(sans_ecriture)?;
        disque::effacer(&lieux.neuf()).map_err(sans_ecriture)?;
        let nouvel_exe = prete.fichier(EXE).ok_or(Empechement::Abimee)?;
        let neuve = disque::copier_a_cote(
            &nouvel_exe.source,
            &lieux.neuf(),
            nouvel_exe.empreinte.as_deref(),
        )
        .map_err(|erreur| match erreur.kind() {
            // La source elle-même est partie.
            io::ErrorKind::NotFound => Empechement::Antivirus,
            _ => sans_ecriture(erreur),
        })?;
        // Se croyant plus vieille, elle se reposerait sans fin.
        let autre = |portee: Version| portee != prete.version;
        if !prete.locale && disque::version_de(&lieux.neuf()).is_some_and(autre) {
            return Err(Empechement::AutreVersion);
        }
        self.sait_demarrer()?;
        for fichier in prete.fichiers.iter().filter(|fichier| fichier.nom != EXE) {
            let place = lieux.place(&fichier.nom, prete.version);
            // Celui de ce nom est le bon, ou celui que l'utilisateur a mis à sa place (R3009).
            let deja = fichier.nom.starts_with(LECTEUR) && disque::present(&place);
            if !deja {
                disque::creer_dossier(place.parent().unwrap_or(&lieux.programme))?;
                disque::copier(&fichier.source, &place, fichier.empreinte.as_deref())?;
            }
        }
        let installee = empreinte_si_presente(&lieux.exe())?;
        let epreuve = epreuve::relire(lieux)?;
        if installee
            .as_ref()
            .is_some_and(|installee| *installee != neuve)
        {
            garder_l_ancienne(lieux)?;
        }
        let ancienne = empreinte_si_presente(&lieux.precedent())?;
        // Pas encore sûre, la version installée n'a pas remplacé celle où revenir.
        let restee = epreuve.filter(|epreuve| {
            epreuve.fenetre != Fenetre::Tenue && ancienne.is_some() && ancienne != installee
        });
        self.etat_a_sa_place
            .set(restee.as_ref().is_some_and(|epreuve| epreuve.etat));
        let pose = Pose {
            etape: Etape::Copiee,
            version: prete.version,
            locale: prete.locale,
            ancienne: ancienne.filter(|ancienne| *ancienne != neuve),
            neuve,
            avant: match restee {
                Some(epreuve) => epreuve.avant,
                // Le veilleur d'une version téléchargée est celle d'avant elle-même.
                None => (!prete.locale).then_some(lieux.actuelle),
            },
            retour: None,
        };
        pose.ecrire(lieux)?;
        Ok(pose)
    }

    fn sait_demarrer(&self) -> Result<(), Empechement> {
        const PAS_UN_PROGRAMME: [i32; 3] = [193, 216, 14001];
        match self.monde.sait_demarrer(&self.lieux.neuf()) {
            Ok(true) => Ok(()),
            Ok(false) => Err(Empechement::NeDemarrePas),
            Err(erreur) => Err(match (erreur.raw_os_error(), erreur.kind()) {
                (Some(code), _) if PAS_UN_PROGRAMME.contains(&code) => Empechement::NeDemarrePas,
                (_, io::ErrorKind::NotFound) => Empechement::Antivirus,
                // Un antivirus qui l'examine, ou un PC débordé.
                (_, io::ErrorKind::TimedOut) => Empechement::Tenu,
                _ => erreur.into(),
            }),
        }
    }

    /// L'arrêt, l'échange, l'épreuve.
    fn faire(&self, mut pose: Pose) -> Issue {
        let (lieux, monde) = (self.lieux, self.monde);
        self.marque
            .set(lieux.porte.as_deref().and_then(Marque::poser));
        if let Err(raison) = monde.arreter() {
            self.nettoyer();
            return Issue::PasMaintenant(Empechement::Arret(raison));
        }
        monde.dire("Récif est arrêté");
        if let Err(quoi) = self.echanger(&mut pose) {
            self.nettoyer();
            let _ = monde.lancer(&lieux.exe());
            return Issue::PasMaintenant(quoi);
        }
        monde.dire(&format!(
            "Version {} : à sa place, elle démarre",
            pose.version
        ));
        let _ = disque::effacer(&lieux.vivante());
        let preuve = match self.lancer_verifie(&lieux.exe(), &pose.neuve) {
            Ok(nee) => {
                self.noter(&mut pose, Etape::Lancee);
                self.eprouver(nee)
            }
            Err(erreur) => {
                monde.dire(&format!(
                    "Windows ne la lance pas : {}",
                    Empechement::de(&erreur)
                ));
                Preuve::Chute(Chute::NeDemarrePas)
            }
        };
        match preuve {
            Preuve::Tient(ouverte) => {
                self.noter(&mut pose, Etape::Eprouvee);
                self.finir(&pose, ouverte);
                monde.dire(&format!("Version {} : elle tient", pose.version));
                Issue::Posee
            }
            Preuve::SessionFinie => Issue::Interrompue,
            Preuve::Chute(chute) => {
                // Disparue ou changée depuis l'échange : un antivirus l'a arrêtée.
                let entiere = disque::empreinte(&lieux.exe()).is_ok_and(|lue| lue == pose.neuve);
                pose.retour = Some(if entiere {
                    chute.sort()
                } else {
                    Sort::AReessayer
                });
                self.remettre(pose, chute)
            }
        }
    }

    /// Met l'état de côté, puis échange. En erreur, `recif.exe` est toujours celui d'avant, et son épreuve est intacte.
    fn echanger(&self, pose: &mut Pose) -> Result<(), Empechement> {
        let lieux = self.lieux;
        let garder = || -> io::Result<()> {
            disque::effacer_dossier(&lieux.etat_garde())?;
            if let Some(etats) = &lieux.etats {
                disque::creer_dossier(&lieux.etat_garde())?;
                for nom in &etats.noms {
                    let fichier = etats.dossier.join(nom);
                    if disque::present(&fichier) {
                        disque::copier(&fichier, &lieux.etat_garde().join(nom), None)?;
                    }
                }
            }
            Ok(())
        };
        if !self.etat_a_sa_place.get() {
            garder().map_err(|erreur| Empechement::de(&erreur))?;
        }
        pose.etape = Etape::EtatGarde;
        pose.ecrire(lieux)
            .map_err(|erreur| Empechement::de(&erreur))?;
        self.prendre_la_place(&pose.neuve)?;
        self.noter(pose, Etape::Echangee);
        // Celle de la version partie ; tenue, la suivante la remplacera.
        let _ = disque::effacer(&lieux.epreuve());
        Ok(())
    }

    fn lancer_verifie(&self, exe: &Path, empreinte: &str) -> io::Result<Processus> {
        let _programme = disque::programme_verifie(exe, empreinte)?;
        self.monde.lancer(exe)
    }

    /// Trois essais de plus : un antivirus, ou un Récif qui finit de mourir, tient `recif.exe` un instant.
    fn prendre_la_place(&self, attendue: &str) -> Result<(), Empechement> {
        let (neuf, exe) = (self.lieux.neuf(), self.lieux.exe());
        let mut attentes = ESSAIS.iter();
        loop {
            // Après chaque attente le fichier peut avoir changé, y compris pendant un retour.
            let lue = disque::empreinte(&neuf).map_err(|erreur| match erreur.kind() {
                io::ErrorKind::NotFound => Empechement::Antivirus,
                _ => Empechement::de(&erreur),
            })?;
            if lue != attendue {
                return Err(Empechement::Abimee);
            }
            let Err(erreur) = disque::prendre_la_place(&neuf, &exe) else {
                return Ok(());
            };
            if !disque::present(&neuf) {
                return Err(Empechement::Antivirus);
            }
            match attentes.next() {
                Some(&attente) => self.monde.attendre(attente),
                None => return Err(Empechement::de(&erreur)),
            }
        }
    }

    /// Après l'échange, un journal qui ne s'écrit pas n'arrête rien : l'empreinte de `recif.exe` dit la même chose.
    fn noter(&self, pose: &mut Pose, etape: Etape) {
        pose.etape = etape;
        if let Err(erreur) = pose.ecrire(self.lieux) {
            self.monde
                .dire(&format!("L'étape {etape:?} ne s'est pas notée : {erreur}"));
        }
    }

    fn eprouver(&self, nee: Processus) -> Preuve {
        let monde = self.monde;
        // La fin de la session tue Récif avant de se dire.
        let session_finie = || {
            monde.attendre(UN_INSTANT);
            monde.session_finit()
        };
        let vivante = || epreuve::vivante(self.lieux).filter(|qui| monde.fini(*qui).is_none());
        let mut attendu = Duration::ZERO;
        // Celui qui parle n'est pas toujours celui qu'on a lancé : l'utilisateur a pu en ouvrir un avant.
        let qui = loop {
            if let Some(qui) = vivante() {
                break qui;
            }
            if let Some(code) = monde.fini(nee) {
                if session_finie() {
                    return Preuve::SessionFinie;
                }
                attendu += UN_INSTANT;
                // Celui qui l'a devancée n'a peut-être pas encore parlé.
                if monde.est_libre() && vivante().is_none() {
                    monde.dire(&format!(
                        "Elle s'est arrêtée sans dire qu'elle vit ({code:#x})"
                    ));
                    return Preuve::Chute(Chute::NeDemarrePas);
                }
            }
            if attendu >= NAISSANCE {
                monde.tuer(nee);
                return Preuve::Chute(Chute::Muette);
            }
            monde.attendre(PAS);
            attendu += PAS;
        };
        drop(self.marque.take());
        attendu = Duration::ZERO;
        while attendu < TENUE {
            match monde.fini(qui) {
                // Il parlait, puis s'est arrêté comme on le lui a demandé.
                Some(0) => return Preuve::Tient(None),
                Some(_) if session_finie() => return Preuve::SessionFinie,
                Some(code) => return Preuve::Chute(Chute::Morte(code)),
                None => monde.attendre(PAS),
            }
            attendu += PAS;
        }
        Preuve::Tient(Some(qui))
    }

    /// La neuve a tenu : la suite de son épreuve est à elle.
    fn finir(&self, pose: &Pose, ouverte: Option<Processus>) {
        let lieux = self.lieux;
        let avis = Avis::MisAJour(pose.version);
        let suite = commencer_l_epreuve(lieux, pose, ouverte).and_then(|()| {
            if pose.locale {
                Ok(())
            } else {
                epreuve::donner_un_avis(lieux, &avis)
            }
        });
        if let Err(erreur) = suite {
            self.monde.dire(&format!(
                "La suite de l'épreuve ne s'est pas notée : {erreur}"
            ));
        }
        let _ = disque::effacer(&lieux.vivante());
        let _ = epreuve::oublier_les_essais(lieux);
    }

    /// Celle d'avant reprend la place, avec son état, si rien n'est ouvert.
    fn remettre(&self, pose: Pose, chute: Chute) -> Issue {
        let (lieux, monde) = (self.lieux, self.monde);
        monde.dire(&format!(
            "Version {} : {chute} ; celle d'avant revient",
            pose.version
        ));
        let bonne = match empreinte_si_presente(&lieux.precedent()) {
            Ok(lue) => lue,
            Err(e) => {
                monde.dire(&format!(
                    "La version d'avant ne se lit pas pour l'instant : {e}"
                ));
                if let Err(erreur) = pose.ecrire(lieux) {
                    monde.dire(&format!("Le retour ne s'est pas noté : {erreur}"));
                }
                return Issue::RetourEnAttente(chute);
            }
        };
        let Some(ancienne) = pose
            .ancienne
            .clone()
            .filter(|ancienne| bonne.as_ref() == Some(ancienne))
        else {
            monde.dire("Il n'y a pas de version d'avant où revenir");
            self.oublier();
            return Issue::SansRetour(chute);
        };
        if let Err(erreur) = pose.ecrire(lieux) {
            monde.dire(&format!("Le retour ne s'est pas noté : {erreur}"));
        }
        if !monde.est_libre() {
            monde.dire("Un Récif s'est ouvert : celle d'avant reviendra au prochain départ");
            return Issue::RetourEnAttente(chute);
        }
        let copiee = disque::copier_a_cote(&lieux.precedent(), &lieux.neuf(), Some(&ancienne));
        let remise = copiee
            .map_err(|erreur| Empechement::de(&erreur))
            .and_then(|_| {
                rendre_l_etat(lieux, &pose).map_err(|erreur| Empechement::de(&erreur))?;
                self.prendre_la_place(&ancienne)
            });
        if let Err(quoi) = remise {
            monde.dire(&format!(
                "La version d'avant n'a pas repris sa place : {quoi}"
            ));
            let _ = disque::effacer(&lieux.neuf());
            // Lancée d'où elle est : l'utilisateur n'est pas sans Récif.
            let _ = self.lancer_verifie(&lieux.precedent(), &ancienne);
            return Issue::RetourEnAttente(chute);
        }
        if let Err(erreur) = noter_le_sort(lieux, &pose) {
            monde.dire(&format!(
                "Le sort de cette version ne s'est pas noté : {erreur}"
            ));
        }
        self.oublier();
        let tient = self
            .lancer_verifie(&lieux.exe(), &ancienne)
            .is_ok_and(|nee| self.tient(nee));
        monde.dire(if tient {
            "La version d'avant tourne"
        } else {
            "La version d'avant ne reste pas lancée"
        });
        Issue::Revenue(chute, tient)
    }

    fn tient(&self, nee: Processus) -> bool {
        let mut attendu = Duration::ZERO;
        while attendu < TENUE_D_AVANT {
            if self.monde.fini(nee).is_some() {
                return false;
            }
            self.monde.attendre(PAS);
            attendu += PAS;
        }
        true
    }

    /// Rien n'a changé : ce qui était à côté s'en va.
    fn nettoyer(&self) {
        let lieux = self.lieux;
        let _ = disque::effacer(&lieux.neuf());
        // Un retour commencé par un autre veilleur reste à finir.
        if Pose::lire(lieux).is_ok_and(|pose| pose.is_some_and(|pose| pose.retour.is_none())) {
            let _ = disque::effacer(&lieux.journal());
        }
    }

    fn oublier(&self) {
        oublier_l_echange(self.lieux);
    }
}

/// Un échange coupé avant que `recif.exe` change : la version installée garde son épreuve, et l'état qui va avec.
pub(crate) fn defaire_l_echange(lieux: &Lieux) {
    let _ = disque::effacer(&lieux.journal());
    if epreuve::relire(lieux).is_ok_and(|lue| lue.is_none()) {
        let _ = disque::effacer_dossier(&lieux.etat_garde());
    }
}

pub(crate) fn oublier_l_echange(lieux: &Lieux) {
    let _ = disque::effacer(&lieux.epreuve());
    let _ = disque::effacer(&lieux.journal());
    let _ = disque::effacer_dossier(&lieux.etat_garde());
}

/// Au retour de celle d'avant. Une version compilée ici n'a pas de sort : la suivante aura le même numéro.
pub(crate) fn noter_le_sort(lieux: &Lieux, pose: &Pose) -> io::Result<()> {
    match pose.retour.filter(|_| !pose.locale) {
        Some(Sort::Refusee) => noter_le_refus(lieux, pose.version),
        Some(Sort::AReessayer) => {
            epreuve::noter_un_essai(lieux, pose.version, &Empechement::NeDemarrePas)
        }
        Some(Sort::Ecartee) => epreuve::ecarter(lieux, pose.version),
        None => Ok(()),
    }
}

pub(crate) fn noter_le_refus(lieux: &Lieux, version: Version) -> io::Result<()> {
    epreuve::refuser(lieux, version)?;
    epreuve::oublier_les_telechargements(lieux, |autre| autre != version);
    epreuve::donner_un_avis(lieux, &Avis::Refusee(version))
}

/// La neuve est installée et personne ne la veille plus : `epreuve.json` prend la suite du journal.
pub(crate) fn commencer_l_epreuve(
    lieux: &Lieux,
    pose: &Pose,
    ouverte: Option<Processus>,
) -> io::Result<()> {
    let epreuve = Epreuve {
        version: pose.version,
        locale: pose.locale,
        etat: pose.etat_garde(),
        chutes: 0,
        ouverte,
        avant: pose.avant,
        vecue: false,
        fenetre: Fenetre::Jamais,
    };
    epreuve::ecrire(lieux, &epreuve)?;
    disque::effacer(&lieux.journal())
}

/// Remet les fichiers d'état mis de côté. Ceux que la neuve a créés restent : celle d'avant ne les connaît pas.
fn rendre_l_etat(lieux: &Lieux, pose: &Pose) -> io::Result<()> {
    let Some(etats) = lieux.etats.as_ref().filter(|_| pose.etat_garde()) else {
        return Ok(());
    };
    for nom in &etats.noms {
        let garde = lieux.etat_garde().join(nom);
        if disque::present(&garde) {
            disque::copier(&garde, &etats.dossier.join(nom), None)?;
        }
    }
    Ok(())
}

/// `installation.txt`, à côté de la porte : tant que ce processus vit, elle donne les dossiers à l'Explorateur (R3011).
struct Marque(std::path::PathBuf);

impl Marque {
    /// `None` sans porte, ou si un script d'installation a déjà mis la sienne.
    fn poser(porte: &Path) -> Option<Self> {
        let marque = porte.join("installation.txt");
        if !porte.is_dir() || est_vivante(&marque) {
            return None;
        }
        let Processus { numero, ne } = Processus::courant();
        disque::poser_octets(&marque, format!("{numero} {ne}").as_bytes()).ok()?;
        Some(Self(marque))
    }
}

fn est_vivante(marque: &Path) -> bool {
    let ecrite = std::fs::read_to_string(marque).unwrap_or_default();
    let mut mots = ecrite.split_whitespace();
    let numero = mots.next().and_then(|mot| mot.parse().ok());
    let ne = mots.next().and_then(|mot| mot.parse().ok());
    numero
        .zip(ne)
        .is_some_and(|(numero, ne)| Processus { numero, ne }.vit())
}

impl Drop for Marque {
    fn drop(&mut self) {
        let _ = disque::effacer(&self.0);
    }
}

#[cfg(test)]
mod tests;
