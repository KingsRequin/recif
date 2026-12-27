//! Tout ce que l'installation de Récif change à Windows, hors du dossier de `recif.exe` : le démarrage avec la session, le
//! menu Démarrer, la porte, le script de secours, et les assistants au clic droit.
//!
//! Chaque entrée du clic droit est à un seul endroit à la fois : dans le menu court de Windows 11, par son paquet, si le mode
//! développeur le permet ; sinon dans « Afficher plus d'options », par les clés simples. Les clés ne cèdent la place qu'à un
//! paquet inscrit et relu ; tout échec les laisse, et se dit. Laquelle des deux entrées se montre, la page de réglages le dit :
//! l'installation ne change pas ce choix.

use std::cell::OnceCell;
use std::fs;
use std::io;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process;

use recif_core::assistants::{Assistant, Assistants};

use crate::choix;
use crate::cles::{Brut, Cle, PORTE, Valeur};
use crate::clic_droit::ClicDroit;
use crate::explorateur::{Interrupteur, Vue};
use crate::fichiers;
use crate::paquets::{MenuCourt, Paquets, SECOURS, compagnon};
use crate::pose::Pose;
use crate::registre::RegistreEcrit;
use crate::reglages::{Reglages, Simples};

/// Lu par la porte.
const CHEMIN: &str = "chemin-recif.txt";
/// Tant qu'elle est là et que ce processus vit, la porte donne les dossiers à l'Explorateur : « <processus> <naissance> ».
const MARQUE: &str = "installation.txt";
const RACCOURCI: &str = "Récif.lnk";
/// La valeur du démarrage, et celle où le Gestionnaire des tâches le coupe.
const NOM: &str = "Recif";
const DEMARRAGE: &str = "Run";
const COUPURE: &str = r"Explorer\StartupApproved\Run";
/// La ligne que l'installeur pose dans les applications de Windows ; son nom vient de packaging/recif.iss (AppId).
const APPLICATION: &str = r"Uninstall\{6F0B7C52-93C4-4E0B-8B7E-2B1C5D9E4A17}_is1";

/// Où sont les choses.
pub struct Lieux {
    pub exe: PathBuf,
    /// Le dossier des fichiers venus avec cette version ([`crate::paquets::COMPAGNONS`]).
    pub compagnons: PathBuf,
    /// Le dossier de la porte ; le secours, les paquets et la sauvegarde du démarrage sont à côté.
    pub porte: PathBuf,
    pub menu_demarrer: Option<PathBuf>,
    /// Ce que mpv se garde.
    pub nuanceurs: PathBuf,
    /// Ce que la mise à jour a téléchargé, et l'état d'avant qu'elle garde.
    pub maj: PathBuf,
    /// Les fichiers d'ailleurs que l'aperçu a fait venir.
    pub apercus: PathBuf,
    /// Les copies des fichiers d'ailleurs, ouvertes dans une autre appli.
    pub copies: PathBuf,
}

pub struct Installation<'a> {
    /// Les clés que Windows lit.
    pub classes: &'a dyn RegistreEcrit,
    /// Les nôtres.
    pub reglages: &'a dyn RegistreEcrit,
    /// Celles du démarrage avec la session.
    pub demarrage: &'a dyn RegistreEcrit,
    pub vue: &'a dyn Vue,
    pub paquets: &'a dyn Paquets,
    /// Crée ce raccourci vers ce programme.
    pub raccourci: &'a dyn Fn(&Path, &Path) -> io::Result<()>,
    /// Efface de ce dossier les copies ouvertes qui ne portent rien que leur hôte n'ait ; rend combien il en reste.
    pub ranger_les_copies: &'a dyn Fn(&Path) -> usize,
    pub lieux: Lieux,
    /// Ceux qui peuvent s'ouvrir sur ce PC.
    pub installes: Assistants,
    /// L'heure de naissance de ce processus.
    pub naissance: Option<u64>,
    pub premier_niveau: bool,
    pub allume: bool,
}

/// Ce qui s'est passé, pour le journal : jamais un chemin.
#[derive(Debug, Default)]
pub struct Compte {
    pub dits: Vec<String>,
    pub avis: Vec<String>,
    /// Ce qui a manqué. Vide, tout est fait.
    pub manques: Vec<String>,
    /// Windows, ou Récif, n'a pas répondu à temps.
    pub delai: bool,
}

impl Compte {
    fn noter(&mut self, quoi: &str, issue: io::Result<()>) {
        if let Err(e) = issue {
            self.delai |= e.kind() == io::ErrorKind::TimedOut;
            self.manques.push(format!("{quoi} : {e}"));
        }
    }
}

/// Où est une entrée.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Court,
    Simple,
    /// L'ancien paquet se montre peut-être encore.
    Double,
}

const fn nom(assistant: Assistant) -> &'static str {
    match assistant {
        Assistant::ClaudeCode => "Claude Code",
        Assistant::Codex => "Codex",
    }
}

impl Installation<'_> {
    pub const PREMIER_NIVEAU: bool = choix::ASSISTANTS_AU_PREMIER_NIVEAU;
    pub const ALLUME: bool = choix::ALLUME_A_L_INSTALLATION;

    /// L'installation voulue par l'utilisateur : tout, et le démarrage se rallume même coupé dans le Gestionnaire des tâches.
    /// Sans `lien`, ni porte ni clic droit. L'échec d'une étape ne retient pas les autres.
    pub fn installer(&self, lien: bool) -> Compte {
        let mut compte = Compte::default();
        if let Some(menu) = &self.lieux.menu_demarrer {
            let raccourci = menu.join(RACCOURCI);
            fichiers::permis(&raccourci);
            let pose = (self.raccourci)(&raccourci, &self.lieux.exe);
            compte.noter("le menu Démarrer", pose);
        }
        let demarre = self.avec_le_demarrage(|pose| pose.prendre(self.demarrage));
        let demarre = demarre.and_then(|()| self.demarrage.supprimer(&coupure()));
        compte.noter("le démarrage avec la session", demarre);
        if lien {
            self.lier(true, true, &mut compte);
        }
        compte
    }

    /// Ce que la version neuve, éprouvée, a à renouveler. Se refait sans risque, et ne touche à aucun choix de l'utilisateur :
    /// ni au démarrage, ni au menu Démarrer, ni à l'ouverture des dossiers, ni aux assistants éteints. Installé sans le lien,
    /// Récif reste sans lui ; retiré exprès (désinstallation même arrêtée en route, script de secours), le clic droit ne revient
    /// pas, et la porte ne se renouvelle que si elle est là. Ce que Windows a refusé ne se redemande que si Récif ou Windows a
    /// changé. Sans rien de neuf, le compte est vide.
    pub fn mettre_a_jour(&self) -> Compte {
        let mut compte = Compte::default();
        let reglages = Reglages(self.reglages);
        let au_clic_droit = || {
            let lus = reglages.lire()?;
            Ok(lus.au_clic_droit != Assistants::AUCUN && !reglages.retire()?)
        };
        match au_clic_droit() {
            Ok(placer) if placer || self.porte().is_file() => self.lier(false, placer, &mut compte),
            Ok(_) => {}
            Err(e) => compte.noter("les réglages", Err(e)),
        }
        compte.noter("la liste des applications", self.dire_la_version());
        compte
    }

    /// Windows montre la version que l'installeur a posée : celle-ci l'a remplacée depuis. Sans installeur, il n'y a rien à dire.
    fn dire_la_version(&self) -> io::Result<()> {
        let ligne = Valeur::nouvelle(APPLICATION, "DisplayVersion");
        let actuelle = Brut::texte(env!("CARGO_PKG_VERSION"));
        match self.demarrage.lire(&ligne)? {
            Some(dite) if dite != actuelle => self.demarrage.ecrire(&ligne, &actuelle),
            _ => Ok(()),
        }
    }

    fn porte(&self) -> PathBuf {
        self.lieux.porte.join(PORTE)
    }

    fn secours(&self) -> PathBuf {
        self.lieux.porte.with_file_name(SECOURS)
    }

    fn interrupteur(&self) -> Interrupteur<'_> {
        Interrupteur {
            registre: self.classes,
            vue: self.vue,
            dossier: &self.lieux.porte,
        }
    }

    fn clic_droit(&self) -> ClicDroit<'_> {
        ClicDroit {
            classes: self.classes,
            reglages: Reglages(self.reglages),
            dossier: &self.lieux.porte,
        }
    }

    fn menu(&self) -> MenuCourt<'_> {
        MenuCourt {
            paquets: self.paquets,
            compagnons: &self.lieux.compagnons,
            porte: &self.lieux.porte,
            permis: self.premier_niveau,
            suffixe: "",
            venue: OnceCell::new(),
        }
    }

    fn avec_le_demarrage(&self, geste: impl FnOnce(Pose) -> io::Result<()>) -> io::Result<()> {
        let mut commande = std::ffi::OsString::from("\"");
        commande.push(&self.lieux.exe);
        commande.push("\" --fond");
        // Un Récif installé ailleurs, ou avec une autre option : à nous encore.
        let actuelle = self.demarrage.lire(&Valeur::nouvelle(DEMARRAGE, NOM))?;
        let ancienne = actuelle.filter(|brut| brut.vise("recif.exe"));
        let cle = Cle {
            chemin: DEMARRAGE.into(),
            valeurs: vec![(NOM, Brut::texte(commande))],
            anciennes: ancienne.map(|brut| (NOM, brut)).into_iter().collect(),
        };
        let sauvegarde = self.lieux.porte.with_file_name("demarrage.json");
        fichiers::permis(&sauvegarde);
        geste(Pose {
            cles: &[cle],
            sauvegarde: &sauvegarde,
        })
    }

    /// La porte, puis ce qui la vise, si `placer`. Sans elle, rien de neuf ne se pose.
    fn lier(&self, voulue: bool, placer: bool, compte: &mut Compte) {
        let premiere = !self.porte().is_file();
        if let Err(e) = self.poser_la_porte() {
            return compte.noter("la porte", Err(e));
        }
        if !placer {
            return;
        }
        if voulue {
            compte.noter("les réglages", Reglages(self.reglages).noter_retire(false));
        }
        if voulue && premiere && self.allume {
            // Son échec laisse Windows comme avant, et ne retient pas le reste.
            if let Err(e) = self.interrupteur().allumer() {
                let garde = "L'Explorateur de Windows garde l'ouverture des dossiers";
                compte.avis.push(format!("{garde} : {e}"));
            }
        }
        let menu = self.menu();
        let mut places = Vec::new();
        for assistant in Assistant::TOUS {
            match self.placer(&menu, assistant, voulue, compte) {
                Ok(place) => places.push(place),
                Err(e) => compte.noter(&titre(assistant), Err(e)),
            }
        }
        // Les DLL d'avant, une fois sûr que rien ne les nomme plus.
        if places.len() == Assistant::TOUS.len() && !places.contains(&Place::Double) {
            let court = places.contains(&Place::Court);
            let garder = court.then(|| menu.nom_de_la_dll()).transpose();
            if let Ok(garder) = garder {
                menu.oublier_les_dll(garder, false);
            }
        }
        match Reglages(self.reglages).lire() {
            Ok(lus) if voulue && lus.voulus == Assistants::AUCUN && !lus.win_e => compte.avis.push(
                "Tout est éteint dans les réglages de Récif : les deux assistants et Win+E.".into(),
            ),
            Ok(_) => {}
            Err(e) => compte.noter("les réglages", Err(e)),
        }
    }

    fn poser_la_porte(&self) -> io::Result<()> {
        let venue = |nom| compagnon(&self.lieux.compagnons, nom);
        fichiers::poser(&venue(SECOURS)?, &self.secours())?;
        fichiers::poser(&venue(PORTE)?, &self.porte())?;
        let exe = self.lieux.exe.to_string_lossy();
        fichiers::poser(exe.as_bytes(), &self.lieux.porte.join(CHEMIN))
    }

    fn placer(
        &self,
        menu: &MenuCourt,
        assistant: Assistant,
        voulue: bool,
        compte: &mut Compte,
    ) -> io::Result<Place> {
        let clic = self.clic_droit();
        let reglages = Reglages(self.reglages);
        let installe = self.installes.a(assistant);
        let garder = |simples| clic.placer(assistant, simples, installe);
        let ceder = || garder(menu.cession(assistant)?);
        let lus = || Ok::<_, io::Error>((reglages.lire()?, reglages.simples(assistant)?));
        let avant = lus()?;

        let inscrits = menu.inscrits(assistant);
        let deja = inscrits.as_ref().is_ok_and(|inscrits| !inscrits.is_empty());
        let possible = inscrits.and_then(|inscrits| match menu.raison_sans()? {
            Some(raison) => Ok((Some(raison), false)),
            None => Ok((None, menu.a_jour(&inscrits, assistant)?)),
        });
        let (mut raison, mut court) = possible.unwrap_or_else(|e| (Some(e.to_string()), false));
        let inscrire = raison.is_none();
        let demande = menu.demande(assistant, inscrire, deja);
        // Ce que Windows refuse aujourd'hui, il le refusera au lancement suivant. Trop long à répondre, ou s'il ne dit plus ses
        // paquets, on n'en sait rien.
        let retenir = |echec: &io::Error| {
            if echec.kind() != io::ErrorKind::TimedOut
                && let Ok(inscrits) = menu.inscrits(assistant)
            {
                let refusee = menu.demande(assistant, inscrire, !inscrits.is_empty());
                // Pas noté, il se redemandera une fois de trop.
                let _ = reglages.noter_refus(assistant, Some(&refusee));
            }
        };
        let mut change = false;
        let mut trop_long = false;
        if court {
            ceder()?;
        } else if !voulue && reglages.refus(assistant)?.as_ref() == Some(&demande) {
            if raison.is_none() && deja && menu.sert(assistant) {
                ceder()?;
                return Ok(Place::Double);
            }
            garder(Simples::Toutes)?;
            raison.get_or_insert_with(|| "Windows l'a déjà refusé".into());
        } else {
            // Les clés d'abord : quoi qu'il arrive au paquet, l'entrée est là.
            garder(Simples::Toutes)?;
            change = deja;
            if deja && let Err(echec) = menu.desinscrire(assistant) {
                retenir(&echec);
                let reste = "le menu court d'avant ne se retire pas";
                // Trop long, son retrait peut finir plus tard.
                let partant = echec.kind() == io::ErrorKind::TimedOut;
                if raison.is_some() || partant || !menu.sert(assistant) {
                    let deux = "l'entrée simple reste, peut-être deux fois";
                    return Err(dit_ainsi(&echec, format!("{reste} ; {deux} : {echec}")));
                }
                // Il montre encore l'entrée : pas deux.
                let suite = ceder().err().map(|e| format!(" ; puis : {e}"));
                let suite = suite.unwrap_or_default();
                let dit = format!("{reste}, il reste en place : {echec}{suite}");
                return Err(dit_ainsi(&echec, dit));
            }
            if raison.is_none() {
                change = true;
                let prepare = menu.preparer(assistant);
                let prepare_bien = prepare.is_ok();
                let inscrit = prepare.and_then(|()| menu.inscrire(assistant));
                let refuse = prepare_bien && inscrit.is_err();
                match inscrit.and_then(|()| ceder()) {
                    Ok(()) => court = true,
                    Err(echec) => {
                        trop_long = echec.kind() == io::ErrorKind::TimedOut;
                        let mut dit = echec.to_string();
                        if let Err(e) = menu.desinscrire(assistant) {
                            trop_long |= e.kind() == io::ErrorKind::TimedOut;
                            dit = format!("{dit} ; puis : {e}");
                        }
                        garder(Simples::Toutes)
                            .map_err(|e| dit_ainsi(&e, format!("{dit} ; puis : {e}")))?;
                        if refuse && !trop_long {
                            retenir(&echec);
                        }
                        if trop_long {
                            let dite = dit_ainsi(&io::ErrorKind::TimedOut.into(), dit.clone());
                            compte.noter(&titre(assistant), Err(dite));
                        }
                        raison = Some(dit);
                    }
                }
            }
        }
        change |= voulue || lus()? != avant;
        if court {
            reglages.noter_refus(assistant, None)?;
            if change {
                let conseil = " S'il ne s'y montre pas, rouvrir la session de Windows.";
                self.dire(
                    assistant,
                    "au premier niveau du clic droit",
                    conseil,
                    compte,
                )?;
            }
            return Ok(Place::Court);
        }
        // Seulement si Windows dit que le paquet n'est plus là, et qu'aucune demande ne court : il viserait sinon une DLL partie.
        let reste = trop_long || !menu.inscrits(assistant).is_ok_and(|i| i.is_empty());
        let mut avis = Vec::new();
        if reste {
            avis.push(format!(
                "{} : le menu court est peut-être encore inscrit, l'entrée peut se montrer deux fois.",
                titre(assistant)
            ));
        } else if menu.oublier_le_dossier(assistant).is_err() {
            avis.push(DOSSIER_RESTE.into());
        }
        if change {
            compte.avis.append(&mut avis);
            let raison = raison.unwrap_or_default();
            let place = format!("dans « Afficher plus d'options » du clic droit ({raison})");
            self.dire(assistant, &place, "", compte)?;
        }
        Ok(if reste { Place::Double } else { Place::Simple })
    }

    /// Dit si cette entrée se montre vraiment à cette place, et sinon pourquoi ; `conseil` ne vaut que si elle s'y montre.
    fn dire(
        &self,
        assistant: Assistant,
        place: &str,
        conseil: &str,
        compte: &mut Compte,
    ) -> io::Result<()> {
        let lus = Reglages(self.reglages).lire()?;
        let (titre, nom) = (titre(assistant), nom(assistant));
        let (installe, voulu) = (lus.installes.a(assistant), lus.voulus.a(assistant));
        compte.dits.push(match (installe, voulu) {
            (true, true) => format!("{titre} est {place}.{conseil}"),
            (true, false) => {
                format!("{titre} ne se montre pas : il est éteint dans les réglages de Récif. Rallumé, il sera {place}.")
            }
            (false, voulu) => {
                let suite = if voulu {
                    format!("Installé, il sera {place}.")
                } else {
                    "Il est aussi éteint dans les réglages de Récif.".into()
                };
                format!("{titre} ne se montre pas : {nom} n'est pas installé sur ce PC, ou seulement par npm, ou Windows Terminal manque. {suite}")
            }
        });
        Ok(())
    }

    /// Rend Windows comme il était. Récif s'arrête (`arreter`), puis l'ouverture des dossiers, relue : si elle ne se rend pas, rien d'autre ne change.
    /// La porte part la dernière, une fois sûr que rien ne la vise. Coupé ou refusé n'importe où, un dossier s'ouvre encore,
    /// et une nouvelle désinstallation finit. Le dossier de `recif.exe` et ses données sont à l'appelant.
    pub fn desinstaller(&self, arreter: impl FnOnce() -> io::Result<()>) -> Compte {
        let mut compte = Compte::default();
        // Avant l'arrêt : la porte le relancerait.
        let marque = Marque::poser(&self.lieux.porte, self.naissance);
        if let Err(e) = arreter() {
            compte.noter("l'arrêt de Récif", Err(e));
            return compte;
        }
        if let Err(e) = self.interrupteur().eteindre() {
            compte.noter("l'ouverture des dossiers", Err(e));
            return compte;
        }
        // Arrêtée après ceci, elle ne se défait pas au lancement suivant.
        if let Err(e) = Reglages(self.reglages).noter_retire(true) {
            compte.noter("les réglages", Err(e));
            return compte;
        }
        let demarre = self.avec_le_demarrage(|pose| pose.rendre(self.demarrage));
        compte.noter("le démarrage avec la session", demarre);
        let coupure = self.demarrage.supprimer(&coupure());
        compte.noter("la coupure du démarrage", coupure);
        if let Some(menu) = &self.lieux.menu_demarrer {
            let parti = fichiers::retirer(&menu.join(RACCOURCI), false);
            compte.noter("le menu Démarrer", parti);
        }
        // Ils se refont : ce qui en reste n'est pas un échec.
        let _ = fichiers::retirer_le_dossier(&self.lieux.nuanceurs);
        let _ = fichiers::retirer_le_dossier(&self.lieux.maj);
        let _ = fichiers::retirer_le_dossier(&self.lieux.apercus);
        let gardees = self.ranger_les_copies();
        compte.avis.extend(gardees.map(copies_gardees));
        drop(marque);
        let delie = self.delier(gardees.is_some(), &mut compte);
        compte.noter("le clic droit de Windows", delie);
        compte
    }

    /// Combien de copies ouvertes portent encore un travail que leur hôte n'a pas, s'il en reste.
    fn ranger_les_copies(&self) -> Option<NonZeroUsize> {
        let copies = &self.lieux.copies;
        fichiers::permis(copies);
        let restent = copies.is_dir().then(|| (self.ranger_les_copies)(copies));
        restent.and_then(NonZeroUsize::new)
    }

    /// `copies_dites` : l'avis des copies qui restent est déjà donné.
    fn delier(&self, copies_dites: bool, compte: &mut Compte) -> io::Result<()> {
        let menu = self.menu();
        // Codex d'abord : les clés communes sont à Claude Code, posé le premier.
        for assistant in Assistant::TOUS.into_iter().rev() {
            self.clic_droit().retirer(assistant)?;
            if let Err(e) = menu.desinscrire(assistant) {
                // Sans son dossier, le paquet n'a jamais été posé : une panne de Windows n'arrête pas le reste.
                if menu.dossier(assistant).exists() {
                    return Err(e);
                }
                compte.avis.push(format!(
                    "Windows ne dit pas si le menu court est encore inscrit : {e}"
                ));
            }
            if menu.oublier_le_dossier(assistant).is_err() {
                compte.avis.push(DOSSIER_RESTE.into());
            }
        }
        Reglages(self.reglages).oublier()?;
        let _ = fichiers::retirer(&self.secours(), false);
        let porte = &self.lieux.porte;
        menu.oublier_les_dll(None, true);
        for nom in fichiers::noms(porte) {
            let de_la_porte = nom.strip_prefix(PORTE);
            let suite =
                |suite: &str| suite.is_empty() || suite == ".neuf" || suite.ends_with(".old");
            let rendu = nom.starts_with("rendu-") && nom.ends_with(".txt");
            if de_la_porte.is_some_and(suite) || nom == CHEMIN || rendu {
                let _ = fichiers::retirer(&porte.join(nom), true);
            }
        }
        // Vides seulement.
        if porte.exists() && fs::remove_dir(porte).is_err() {
            let garde = "Le dossier de la porte garde des fichiers (une sauvegarde abîmée mise de côté, par exemple) : les \
                         clés sont retirées, il peut être supprimé à la main.";
            compte.avis.push(garde.into());
        }
        if let Some(mere) = porte.parent()
            && mere.exists()
            && fs::remove_dir(mere).is_err()
        {
            let restes = fs::read_dir(mere).into_iter().flatten().flatten();
            let dit = |reste: &Path| copies_dites && reste == self.lieux.copies;
            let restes = restes.filter(|reste| reste.path() != *porte && !dit(&reste.path()));
            let noms: Vec<_> = restes
                .map(|reste| reste.file_name().to_string_lossy().into_owned())
                .collect();
            if !noms.is_empty() {
                let noms = noms.join(", ");
                compte
                    .avis
                    .push(format!("Il reste dans %LOCALAPPDATA%\\Recif : {noms}."));
            }
        }
        Ok(())
    }
}

const DOSSIER_RESTE: &str =
    "Le dossier d'un paquet n'a pas pu être supprimé, il peut l'être à la main.";

fn copies_gardees(combien: NonZeroUsize) -> String {
    let (sujet, suite) = match combien.get() {
        1 => (
            "1 fichier ouvert".to_owned(),
            "a changé ici sans y être renvoyé, ou sert encore : il reste",
        ),
        n => (
            format!("{n} fichiers ouverts"),
            "ont changé ici sans y être renvoyés, ou servent encore : ils restent",
        ),
    };
    format!(
        "{sujet} depuis un serveur ou un téléphone {suite} dans %LOCALAPPDATA%\\Recif\\ailleurs."
    )
}

/// Le même échec, dit autrement : trop long, il le reste.
fn dit_ainsi(echec: &io::Error, dit: String) -> io::Error {
    io::Error::new(echec.kind(), dit)
}

fn titre(assistant: Assistant) -> String {
    format!("« Ouvrir dans {} »", nom(assistant))
}

fn coupure() -> Valeur {
    Valeur::nouvelle(COUPURE, NOM)
}

/// Ôtée avec cette garde ; tué avant, ce processus en laisse une que la porte ignore.
struct Marque(PathBuf);

impl Marque {
    /// Sans porte, il n'y a personne à prévenir.
    fn poser(porte: &Path, naissance: Option<u64>) -> Option<Self> {
        let naissance = naissance.filter(|_| porte.is_dir())?;
        let marque = porte.join(MARQUE);
        fichiers::permis(&marque);
        fs::write(&marque, format!("{} {naissance}", process::id())).ok()?;
        Some(Self(marque))
    }
}

impl Drop for Marque {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests;
