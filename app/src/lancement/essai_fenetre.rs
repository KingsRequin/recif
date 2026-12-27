//! `--essai-fenetre --place x,y,largeur,hauteur [--dossier <chemin>] [--second <chemin>]
//! [--choisir <nom>] [--apercu oui|non] [--instance <nom>] [--rafale <nombre> [--cadence <ms>]]
//! [--regle <secondes>]` : une fenêtre d'essai, pour les
//! captures et les mesures des essais en vrai (R325). Elle
//! tourne hors de l'instance unique (ni mutex ni transmission : l'instance installée n'en sait
//! rien), se pose à la place donnée en pixels physiques du bureau virtuel, ne s'active jamais, et
//! n'écrit que son propre journal. Le processus sort quand on ferme sa dernière fenêtre.
//!
//! `--second <chemin>` l'ouvre à deux panneaux, le second sur ce dossier, le premier actif.
//! `--instance <nom>` lui donne un nom à elle, jamais celui de l'instance installée : un autre
//! lancement où `RECIF_INSTANCE` le porte lui passe sa demande, une seconde fenêtre ou `--quit`.
//! `--rafale <nombre>` descend d'autant d'éléments, comme une flèche tenue, ou un toutes les
//! `--cadence` millisecondes (`essai::rafale`). `--regle <secondes>` : sa dernière fenêtre fermée se
//! cache au lieu d'arrêter le processus, et la règle des 5 minutes passe au bout de ce temps-là.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use recif_core::place::Rect;

use super::{Lancement, absolu, valeur};
use crate::essai::rafale::{self, Rafale};
use crate::vie::nom::NOM;

/// Ce que demande `--essai-fenetre`.
#[derive(Debug, Clone, PartialEq)]
pub struct EssaiFenetre {
    /// Sa place, en pixels physiques du bureau virtuel.
    pub place: Rect,
    /// Le dossier montré, absolu ; sans lui, le dossier de démarrage des réglages.
    pub dossier: Option<PathBuf>,
    /// Le dossier du second panneau, absolu : la fenêtre s'ouvre en double, le premier actif.
    pub second: Option<PathBuf>,
    /// Le nom à choisir dans ce dossier dès que la liste le montre.
    pub choisir: Option<OsString>,
    /// L'aperçu ouvert (`oui`) ou fermé (`non`) ; sans l'option, comme l'état retenu le dit.
    pub apercu: Option<bool>,
    /// Le nom sous lequel elle reçoit les demandes ; sans lui, aucune.
    pub instance: Option<String>,
    /// Ce qu'il faut descendre, depuis l'élément de `choisir`.
    pub rafale: Option<Rafale>,
    /// Fermée, elle se cache comme celle de l'instance, et la règle des 5 minutes passe après ce délai.
    pub regle: Option<Duration>,
}

impl EssaiFenetre {
    /// Vérifie sur le disque, avant toute fenêtre, que le dossier se lit et que le nom à choisir
    /// y est : sinon l'essai sort en erreur sans rien montrer, au lieu d'une fenêtre qui ne
    /// montrerait pas ce que la capture attend.
    pub fn verifier(&self) -> Result<(), String> {
        for (option, dossier) in [("--dossier", &self.dossier), ("--second", &self.second)] {
            if let Some(dossier) = dossier {
                std::fs::read_dir(dossier)
                    .map_err(|e| format!("{option} {} : {e}", dossier.display()))?;
            }
        }
        if let (Some(dossier), Some(nom)) = (&self.dossier, &self.choisir)
            && let Err(e) = std::fs::symlink_metadata(dossier.join(nom))
        {
            return Err(format!(
                "--choisir {} : absent de {} ({e})",
                nom.to_string_lossy(),
                dossier.display()
            ));
        }
        Ok(())
    }
}

/// Les options de la fenêtre d'essai, lues telles quelles avant d'être vérifiées.
#[derive(Default)]
pub(super) struct OptionsEssaiFenetre {
    /// Vrai dès que `--essai-fenetre` est là.
    pub(super) demandee: bool,
    pub(super) place: Option<Option<OsString>>,
    pub(super) dossier: Option<Option<OsString>>,
    pub(super) second: Option<Option<OsString>>,
    pub(super) choisir: Option<Option<OsString>>,
    pub(super) apercu: Option<Option<OsString>>,
    pub(super) instance: Option<Option<OsString>>,
    pub(super) rafale: Option<Option<OsString>>,
    pub(super) cadence: Option<Option<OsString>>,
    pub(super) regle: Option<Option<OsString>>,
}

impl OptionsEssaiFenetre {
    /// La fenêtre d'essai demandée, ou, si elle ne peut pas se faire,
    /// [`Lancement::EssaiFenetreImpossible`] et sa raison.
    pub(super) fn lancement(self) -> Lancement {
        self.verifier()
            .map_or_else(Lancement::EssaiFenetreImpossible, Lancement::EssaiFenetre)
    }

    fn verifier(self) -> Result<EssaiFenetre, String> {
        let place =
            place_donnee(self.place)?.ok_or("--essai-fenetre sans --place x,y,largeur,hauteur")?;
        let dossier = chemin_absolu("--dossier", self.dossier)?;
        let second = chemin_absolu("--second", self.second)?;
        let choisir = self
            .choisir
            .map(|v| v.ok_or("--choisir sans nom".to_owned()).and_then(nom_seul))
            .transpose()?;
        if choisir.is_some() && dossier.is_none() {
            return Err("--choisir va avec --dossier".into());
        }
        let apercu = valeur("--apercu", self.apercu)?
            .map(|texte| match texte.to_lowercase().as_str() {
                "oui" => Ok(true),
                "non" => Ok(false),
                _ => Err(format!("--apercu {texte} : oui ou non est attendu")),
            })
            .transpose()?;
        let instance = valeur("--instance", self.instance)?;
        if let Some(nom) = &instance
            && (nom.trim().is_empty() || nom.eq_ignore_ascii_case(NOM))
        {
            return Err(format!("--instance {nom} : un nom à elle est attendu"));
        }
        let nombre = positif("--rafale", self.rafale)?;
        let cadence = positif("--cadence", self.cadence)?;
        if nombre.is_some() && choisir.is_none() {
            return Err("--rafale va avec --choisir".into());
        }
        if cadence.is_some() && nombre.is_none() {
            return Err("--cadence va avec --rafale".into());
        }
        let regle = positif("--regle", self.regle)?;
        let cadence = cadence.map_or(rafale::CADENCE, |ms| Duration::from_millis(ms.into()));
        Ok(EssaiFenetre {
            place,
            dossier,
            second,
            choisir,
            apercu,
            instance,
            rafale: nombre.map(|nombre| Rafale { nombre, cadence }),
            regle: regle.map(|s| Duration::from_secs(s.into())),
        })
    }

    /// Les options de la fenêtre d'essai données sans `--essai-fenetre`.
    pub(super) fn orphelines(&self) -> impl Iterator<Item = &'static str> {
        [
            ("--place", self.place.is_some()),
            ("--dossier", self.dossier.is_some()),
            ("--second", self.second.is_some()),
            ("--choisir", self.choisir.is_some()),
            ("--apercu", self.apercu.is_some()),
            ("--instance", self.instance.is_some()),
            ("--rafale", self.rafale.is_some()),
            ("--cadence", self.cadence.is_some()),
            ("--regle", self.regle.is_some()),
        ]
        .into_iter()
        .filter_map(|(option, donnee)| donnee.then_some(option))
    }
}

/// Le dossier donné à `option`, rendu absolu.
fn chemin_absolu(option: &str, lu: Option<Option<OsString>>) -> Result<Option<PathBuf>, String> {
    lu.map(|v| {
        v.as_deref()
            .and_then(absolu)
            .ok_or_else(|| format!("{option} sans dossier"))
    })
    .transpose()
}

/// Le nombre positif donné à `option`.
fn positif(option: &str, lu: Option<Option<OsString>>) -> Result<Option<u32>, String> {
    valeur(option, lu)?
        .map(|texte| match texte.parse() {
            Ok(nombre) if nombre > 0 => Ok(nombre),
            _ => Err(format!("{option} {texte} : un nombre positif est attendu")),
        })
        .transpose()
}

/// La place donnée à `--place`, s'il est là.
pub(super) fn place_donnee(lu: Option<Option<OsString>>) -> Result<Option<Rect>, String> {
    valeur("--place", lu)?
        .map(|texte| {
            lire_place(&texte).ok_or_else(|| {
                format!(
                    "--place {texte} : x,y,largeur,hauteur attendus, en pixels physiques, largeur \
                     et hauteur positives"
                )
            })
        })
        .transpose()
}

/// `x,y,largeur,hauteur` en pixels physiques (des espaces autour des nombres sont admis) ; la
/// largeur et la hauteur sont positives, et le rectangle tient dans les entiers de Windows.
fn lire_place(texte: &str) -> Option<Rect> {
    let nombres = texte
        .split(',')
        .map(|n| n.trim().parse::<i32>().ok())
        .collect::<Option<Vec<_>>>()?;
    let [gauche, haut, largeur, hauteur] = nombres[..] else {
        return None;
    };
    if largeur <= 0 || hauteur <= 0 {
        return None;
    }
    Some(Rect {
        gauche,
        haut,
        droite: gauche.checked_add(largeur)?,
        bas: haut.checked_add(hauteur)?,
    })
}

/// Le nom à choisir : un nom du dossier, pas un chemin (ni `..`, ni lettre de disque).
fn nom_seul(nom: OsString) -> Result<OsString, String> {
    let mut parties = Path::new(&nom).components();
    match (parties.next(), parties.next()) {
        (Some(Component::Normal(_)), None) => Ok(nom),
        _ => Err(format!(
            "--choisir {} : un nom du dossier est attendu, sans chemin",
            nom.to_string_lossy()
        )),
    }
}
