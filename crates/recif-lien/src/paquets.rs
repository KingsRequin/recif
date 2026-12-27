//! Les paquets épars qui mettent « Ouvrir dans Claude Code » et « Ouvrir dans Codex » dans le menu court de Windows 11. Un par
//! assistant : Windows range dans un sous-menu les entrées d'un même paquet. Ils partagent la DLL, posée à côté de la porte
//! sous un nom tiré de son contenu : l'Explorateur peut tenir l'ancienne pendant que la neuve s'installe. Chaque manifeste a
//! son dossier à lui, que Windows garde.

mod vrais;

use std::cell::OnceCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use recif_core::assistants::Assistant;
use recif_core::empreinte;

use crate::fichiers;
use crate::reglages::Simples;

pub use vrais::PaquetsDeWindows;

/// Un paquet que Windows dit inscrit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inscrit {
    /// Celui qui le retire.
    pub nom_entier: String,
    /// D'où il a été inscrit : le dossier de son manifeste.
    pub dossier: PathBuf,
    /// Windows n'y trouve rien à redire.
    pub entier: bool,
}

pub trait Paquets {
    /// Il permet d'inscrire un paquet sans signature.
    fn mode_developpeur(&self) -> io::Result<bool>;
    /// La version de Windows.
    fn windows(&self) -> String;
    /// Ceux de ce nom, pour cet utilisateur.
    fn inscrits(&self, nom: &str) -> io::Result<Vec<Inscrit>>;
    /// Ses programmes sont dans `externe`.
    fn inscrire(&self, manifeste: &Path, externe: &Path) -> io::Result<()>;
    fn retirer(&self, nom_entier: &str) -> io::Result<()>;
}

/// Ce qui accompagne `recif.exe`, dans un dossier à sa version.
pub const COMPAGNONS: [&str; 6] = [PORTE, DLL, CLAUDE, CODEX, IMAGE, SECOURS];
pub(crate) const PORTE: &str = crate::cles::PORTE;
const DLL: &str = "recif_menu.dll";
const CLAUDE: &str = "AppxManifest.xml";
const CODEX: &str = "AppxManifest-Codex.xml";
const IMAGE: &str = "recif.png";
pub(crate) const SECOURS: &str = "rendre-windows.ps1";

/// Le nom de la DLL dans les manifestes d'origine, et le début de celui qu'elle prend.
const A_NOMMER: &str = r#"Path="recif-menu.dll""#;
const DEBUT: &str = "recif-menu-";
/// Le manifeste, tel que Windows le veut nommé.
const MANIFESTE: &str = "AppxManifest.xml";

/// Le nom du paquet, son manifeste d'origine, et le nom de son dossier à côté de celui de la porte.
const fn fiche(assistant: Assistant) -> (&'static str, &'static str, &'static str) {
    match assistant {
        Assistant::ClaudeCode => ("Recif.MenuDeWindows", CLAUDE, "paquet"),
        Assistant::Codex => ("Recif.MenuDeWindows.Codex", CODEX, "paquet-codex"),
    }
}

/// Le menu court, tel que Récif le pose.
pub(crate) struct MenuCourt<'a> {
    pub paquets: &'a dyn Paquets,
    pub compagnons: &'a Path,
    /// Le dossier de la porte.
    pub porte: &'a Path,
    pub permis: bool,
    /// Ce qui suit le nom de chaque paquet : rien, sauf dans l'essai aux vrais paquets.
    pub suffixe: &'static str,
    /// La DLL venue avec cette version, lue une fois, et le nom qu'elle prend.
    pub venue: OnceCell<(Vec<u8>, String)>,
}

pub(crate) fn compagnon(dossier: &Path, nom: &str) -> io::Result<Vec<u8>> {
    fs::read(dossier.join(nom)).map_err(|e| io::Error::new(e.kind(), format!("{nom} : {e}")))
}

impl MenuCourt<'_> {
    pub fn dossier(&self, assistant: Assistant) -> PathBuf {
        self.porte.with_file_name(fiche(assistant).2)
    }

    fn dll(&self) -> io::Result<&(Vec<u8>, String)> {
        if let Some(venue) = self.venue.get() {
            return Ok(venue);
        }
        let dll = compagnon(self.compagnons, DLL)?;
        let nom = format!("{DEBUT}{}.dll", empreinte::courte(&dll));
        Ok(self.venue.get_or_init(|| (dll, nom)))
    }

    pub fn nom_de_la_dll(&self) -> io::Result<&str> {
        self.dll().map(|(_, nom)| &**nom)
    }

    /// Le manifeste à inscrire : celui d'origine, avec le nom de la DLL posée.
    fn manifeste(&self, assistant: Assistant) -> io::Result<String> {
        let origine = compagnon(self.compagnons, fiche(assistant).1)?;
        let origine = String::from_utf8(origine).map_err(io::Error::other)?;
        if !origine.contains(A_NOMMER) {
            return Err(io::Error::other("le manifeste ne nomme pas la DLL"));
        }
        let nommee = format!(r#"Path="{}""#, self.nom_de_la_dll()?);
        Ok(origine.replace(A_NOMMER, &nommee))
    }

    /// Pourquoi le menu court n'est pas possible, ou rien.
    pub fn raison_sans(&self) -> io::Result<Option<String>> {
        let raison = if !self.permis {
            "le menu court est écarté"
        } else if !self.paquets.mode_developpeur()? {
            "le mode développeur de Windows est coupé"
        } else if !self.compagnons.join(DLL).is_file() {
            "la DLL du menu manque"
        } else {
            return Ok(None);
        };
        Ok(Some(raison.into()))
    }

    pub fn inscrits(&self, assistant: Assistant) -> io::Result<Vec<Inscrit>> {
        let nom = format!("{}{}", fiche(assistant).0, self.suffixe);
        self.paquets.inscrits(&nom)
    }

    /// Le manifeste de ces `inscrits`, si Windows les dit entiers et à leur place.
    fn en_place(&self, inscrits: &[Inscrit], assistant: Assistant) -> Option<String> {
        let dossier = self.dossier(assistant);
        let ici = |inscrit: &Inscrit| {
            let [la, voulu] =
                [&inscrit.dossier, &dossier].map(|d| d.to_string_lossy().to_lowercase());
            inscrit.entier && la == voulu
        };
        let bon = !inscrits.is_empty() && inscrits.iter().all(ici);
        bon.then(|| fs::read_to_string(dossier.join(MANIFESTE)).ok())
            .flatten()
    }

    /// Vrai si ces `inscrits` sont le paquet voulu, entier, et sa DLL à sa place.
    pub fn a_jour(&self, inscrits: &[Inscrit], assistant: Assistant) -> io::Result<bool> {
        let Some(manifeste) = self.en_place(inscrits, assistant) else {
            return Ok(false);
        };
        let (dll, nom) = self.dll()?;
        Ok(manifeste == self.manifeste(assistant)? && fichiers::est(dll, &self.porte.join(nom)))
    }

    /// Vrai si le paquet inscrit, même ancien, montre bien l'entrée : la DLL que nomme son manifeste est là. Dans le doute,
    /// non.
    pub fn sert(&self, assistant: Assistant) -> bool {
        let inscrits = self.inscrits(assistant).unwrap_or_default();
        let Some(manifeste) = self.en_place(&inscrits, assistant) else {
            return false;
        };
        let nommee = manifeste.split_once(&format!(r#"Path="{DEBUT}"#));
        let nommee = nommee.and_then(|(_, suite)| suite.split_once('"'));
        nommee.is_some_and(|(fin, _)| self.porte.join(format!("{DEBUT}{fin}")).is_file())
    }

    /// Ce que Windows aurait à accepter : un refus noté sous ce nom vaut tant que ni Récif, ni Windows, ni ce qu'on lui demande
    /// (inscrire, ou seulement retirer) ne change, ni si un paquet est `deja` là : parti ou venu depuis, tout se reprend.
    pub fn demande(&self, assistant: Assistant, inscrire: bool, deja: bool) -> String {
        let windows = self.paquets.windows();
        let version = env!("CARGO_PKG_VERSION");
        let manifeste = self.manifeste(assistant).unwrap_or_default();
        empreinte::courte(format!("{version} {windows} {inscrire} {deja} {manifeste}").as_bytes())
    }

    /// Ce que les clés simples gardent une fois le paquet inscrit : ce qu'il ne met pas lui-même dans le menu.
    pub fn cession(&self, assistant: Assistant) -> io::Result<Simples> {
        let manifeste = fs::read_to_string(self.dossier(assistant).join(MANIFESTE))?;
        Ok(if manifeste.contains(r#"Type="Drive""#) {
            Simples::Aucune
        } else {
            Simples::Disques
        })
    }

    /// Pose les fichiers du paquet, que Windows ne connaît pas encore.
    pub fn preparer(&self, assistant: Assistant) -> io::Result<()> {
        let (dll, nom) = self.dll()?;
        fichiers::poser(dll, &self.porte.join(nom))?;
        let dossier = self.dossier(assistant);
        let image = compagnon(self.compagnons, IMAGE)?;
        fichiers::poser(&image, &dossier.join(IMAGE))?;
        let manifeste = self.manifeste(assistant)?;
        fichiers::poser(manifeste.as_bytes(), &dossier.join(MANIFESTE))
    }

    /// Inscrit le paquet préparé et le relit : en erreur s'il n'est pas là. Un autre de ce nom doit être parti, Windows
    /// refuserait celui-ci à version égale.
    pub fn inscrire(&self, assistant: Assistant) -> io::Result<()> {
        let manifeste = self.dossier(assistant).join(MANIFESTE);
        self.paquets.inscrire(&manifeste, self.porte)?;
        if self.a_jour(&self.inscrits(assistant)?, assistant)? {
            Ok(())
        } else {
            let perdu = "le paquet ne se relit pas après son inscription";
            Err(io::Error::other(perdu))
        }
    }

    /// Désinscrit le paquet s'il l'est, et le vérifie.
    pub fn desinscrire(&self, assistant: Assistant) -> io::Result<()> {
        for inscrit in self.inscrits(assistant)? {
            self.paquets.retirer(&inscrit.nom_entier)?;
        }
        if self.inscrits(assistant)?.is_empty() {
            Ok(())
        } else {
            Err(io::Error::other("Windows garde le paquet"))
        }
    }

    /// Le dossier du manifeste, à nous seuls : le paquet n'est plus inscrit, Windows ne le garde plus.
    pub fn oublier_le_dossier(&self, assistant: Assistant) -> io::Result<()> {
        fichiers::retirer_le_dossier(&self.dossier(assistant))
    }

    /// Enlève les DLL posées, sauf `garder`. Celle que l'Explorateur tient encore reste jusqu'à la fois suivante, ou s'en va
    /// dans le dossier temporaire si `ecarter`.
    pub fn oublier_les_dll(&self, garder: Option<&str>, ecarter: bool) {
        let posees = fichiers::noms(self.porte).into_iter();
        for nom in posees.filter(|nom| nom.starts_with(DEBUT) && Some(&**nom) != garder) {
            // Elle repassera ici.
            let _ = fichiers::retirer(&self.porte.join(nom), ecarter);
        }
    }
}
