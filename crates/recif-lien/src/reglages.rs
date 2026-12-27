//! Les choix de la page de réglages qui valent hors de Récif : les assistants que montre le clic droit de Windows, et
//! Win+E, et si un assistant demande ses permissions. Ils vivent dans `HKCU\Software\Recif\Reglages`, que la DLL du menu
//! court lit à chaque clic droit, et nulle part ailleurs : il n'y a pas deux états à accorder.
//!
//! Une valeur absente vaut le départ : tout est allumé, sauf « sans demande de permission » (R3022).

use std::io;

use recif_core::assistants::{Assistant, Assistants, Permissions};

use crate::cles::{Brut, Valeur};
use crate::registre::{RegistreDeWindows, RegistreEcrit};

const CLE: &str = "Reglages";
const WIN_E: &str = "WinE";
const SANS_DEMANDE: &str = "SansDemande";
/// Écrit par la désinstallation, et par `rendre-windows.ps1`.
const RETIRE: &str = "Retire";

/// Dans un essai seulement : le numéro de la racine d'essai où la DLL et la porte lisent ces choix. Sans elle, un essai a
/// ceux du départ, jamais ceux de ce PC.
pub const RACINE_POUR_L_ESSAI: &str = "RECIF_ESSAI_REGLAGES";

/// Ce que les clés simples (« Afficher plus d'options ») ont à montrer ; le paquet du menu court montre le reste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Simples {
    Aucune,
    /// Pour un paquet qui ne prend pas les disques.
    Disques,
    Toutes,
}

/// Ce que dit la page, relu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lus {
    pub voulus: Assistants,
    /// Ceux que la dernière recherche a trouvés sur ce PC.
    pub installes: Assistants,
    /// Ceux que l'installation a mis au clic droit de Windows, quel que soit le menu.
    pub au_clic_droit: Assistants,
    pub permissions: Permissions,
    pub win_e: bool,
}

impl Default for Lus {
    fn default() -> Self {
        Self {
            voulus: Assistants::TOUS,
            installes: Assistants::TOUS,
            au_clic_droit: Assistants::AUCUN,
            permissions: Permissions::default(),
            win_e: true,
        }
    }
}

impl Lus {
    /// Pour les scripts, une ligne « nom=oui » ou « nom=non » par choix (`ConvertFrom-StringData`).
    pub fn lignes(&self) -> String {
        let des_assistants = Assistant::TOUS.into_iter().flat_map(|assistant| {
            let option = match assistant {
                Assistant::ClaudeCode => "claude",
                Assistant::Codex => "codex",
            };
            [
                (option.to_owned(), self.voulus.a(assistant)),
                (format!("{option}-installe"), self.installes.a(assistant)),
            ]
        });
        des_assistants
            .chain([("win-e".to_owned(), self.win_e)])
            .map(|(nom, oui)| format!("{nom}={}\n", if oui { "oui" } else { "non" }))
            .collect()
    }
}

pub struct Reglages<'a>(pub &'a dyn RegistreEcrit);

/// Celui où lire ces choix : le vrai, ou la racine que nomme l'essai.
pub fn registre() -> Option<RegistreDeWindows> {
    if !crate::EN_ESSAI {
        return Some(RegistreDeWindows::a_nous());
    }
    let numero = std::env::var(RACINE_POUR_L_ESSAI).ok()?.parse().ok()?;
    Some(RegistreDeWindows::d_essai(numero))
}

const fn nom(assistant: Assistant) -> &'static str {
    match assistant {
        Assistant::ClaudeCode => "ClaudeCode",
        Assistant::Codex => "Codex",
    }
}

fn absent(assistant: Assistant) -> String {
    format!("{}.Absent", nom(assistant))
}

fn simples(assistant: Assistant) -> String {
    format!("{}.ClesSimples", nom(assistant))
}

fn refus(assistant: Assistant) -> String {
    format!("{}.Refus", nom(assistant))
}

impl Reglages<'_> {
    pub fn lire(&self) -> io::Result<Lus> {
        let mut lus = Lus {
            win_e: self.nombre(WIN_E)? != Some(0),
            permissions: self.permissions()?,
            ..Lus::default()
        };
        for assistant in Assistant::TOUS {
            lus.voulus = lus.voulus.avec(assistant, self.voulu(assistant)?);
            lus.installes = lus.installes.avec(assistant, self.installe(assistant)?);
            let pose = self.simples(assistant)?.is_some();
            lus.au_clic_droit = lus.au_clic_droit.avec(assistant, pose);
        }
        Ok(lus)
    }

    /// Vrai si le clic droit de Windows montre cet assistant : deux valeurs lues, rien au disque.
    pub fn montre(&self, assistant: Assistant) -> io::Result<bool> {
        Ok(self.voulu(assistant)? && self.installe(assistant)?)
    }

    /// Seul un choix écrit dispense un assistant de demander.
    pub fn permissions(&self) -> io::Result<Permissions> {
        Ok(match self.nombre(SANS_DEMANDE)? {
            Some(1) => Permissions::SansDemande,
            _ => Permissions::Demandees,
        })
    }

    pub fn regler_les_permissions(&self, voulues: Permissions) -> io::Result<()> {
        self.ecrire(SANS_DEMANDE, u32::from(voulues == Permissions::SansDemande))
    }

    fn voulu(&self, assistant: Assistant) -> io::Result<bool> {
        Ok(self.nombre(nom(assistant))? != Some(0))
    }

    fn installe(&self, assistant: Assistant) -> io::Result<bool> {
        Ok(self.nombre(&absent(assistant))? != Some(1))
    }

    /// Rien tant que l'installation n'a pas dit où va cette entrée.
    pub fn simples(&self, assistant: Assistant) -> io::Result<Option<Simples>> {
        Ok(match self.nombre(&simples(assistant))? {
            Some(0) => Some(Simples::Aucune),
            Some(1) => Some(Simples::Disques),
            Some(2) => Some(Simples::Toutes),
            _ => None,
        })
    }

    pub fn regler_win_e(&self, oui: bool) -> io::Result<()> {
        self.ecrire(WIN_E, u32::from(oui))
    }

    pub(crate) fn vouloir(&self, assistant: Assistant, oui: bool) -> io::Result<()> {
        self.ecrire(nom(assistant), u32::from(oui))
    }

    /// Seule l'absence se note.
    pub(crate) fn noter_installe(&self, assistant: Assistant, oui: bool) -> io::Result<()> {
        if oui {
            self.effacer(&absent(assistant))
        } else {
            self.ecrire(&absent(assistant), 1)
        }
    }

    /// Sans rien, l'entrée n'est plus au clic droit.
    pub(crate) fn noter_simples(
        &self,
        assistant: Assistant,
        voulues: Option<Simples>,
    ) -> io::Result<()> {
        let nombre = match voulues {
            None => return self.effacer(&simples(assistant)),
            Some(Simples::Aucune) => 0,
            Some(Simples::Disques) => 1,
            Some(Simples::Toutes) => 2,
        };
        self.ecrire(&simples(assistant), nombre)
    }

    /// Vrai si le lien avec Windows a été retiré exprès : seule une installation voulue le remet.
    pub(crate) fn retire(&self) -> io::Result<bool> {
        Ok(self.nombre(RETIRE)? == Some(1))
    }

    pub(crate) fn noter_retire(&self, oui: bool) -> io::Result<()> {
        match (oui, self.retire()?) {
            (true, _) => self.ecrire(RETIRE, 1),
            (false, true) => self.effacer(RETIRE),
            (false, false) => Ok(()),
        }
    }

    /// Ce que Windows a refusé la dernière fois pour le menu court de cet assistant.
    pub(crate) fn refus(&self, assistant: Assistant) -> io::Result<Option<String>> {
        let brut = self.0.lire(&Valeur::nouvelle(CLE, &refus(assistant)))?;
        Ok(brut.and_then(|brut| brut.en_texte()))
    }

    pub(crate) fn noter_refus(&self, assistant: Assistant, quoi: Option<&str>) -> io::Result<()> {
        if self.refus(assistant)?.as_deref() == quoi {
            return Ok(());
        }
        let Some(quoi) = quoi else {
            return self.effacer(&refus(assistant));
        };
        let ici = Valeur::nouvelle(CLE, &refus(assistant));
        self.0.ecrire(&ici, &Brut::texte(quoi))
    }

    /// Tous les choix, et nos clés si elles ne portent rien d'autre.
    pub(crate) fn oublier(&self) -> io::Result<()> {
        for assistant in Assistant::TOUS {
            self.effacer(nom(assistant))?;
            self.effacer(&absent(assistant))?;
            self.effacer(&simples(assistant))?;
            self.effacer(&refus(assistant))?;
        }
        self.effacer(WIN_E)?;
        self.effacer(SANS_DEMANDE)?;
        // En dernier : coupé avant, rien ne revient au lancement suivant.
        self.effacer(RETIRE)?;
        self.0.supprimer_cle_vide(CLE)?;
        self.0.supprimer_cle_vide("")
    }

    fn nombre(&self, nom: &str) -> io::Result<Option<u32>> {
        let brut = self.0.lire(&Valeur::nouvelle(CLE, nom))?;
        Ok(brut.and_then(|brut| brut.en_nombre()))
    }

    fn ecrire(&self, nom: &str, nombre: u32) -> io::Result<()> {
        if self.nombre(nom)? == Some(nombre) {
            return Ok(());
        }
        self.0
            .ecrire(&Valeur::nouvelle(CLE, nom), &Brut::nombre(nombre))
    }

    fn effacer(&self, nom: &str) -> io::Result<()> {
        self.0.supprimer(&Valeur::nouvelle(CLE, nom))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faux::RegistreFaux;

    #[test]
    fn sans_rien_d_ecrit_tout_est_au_depart() {
        let registre = RegistreFaux::default();
        assert_eq!(Reglages(&registre).lire().unwrap(), Lus::default());
        // Une valeur d'un autre genre ne dit rien.
        registre.ailleurs(CLE, "Codex", Brut::texte("0"));
        registre.ailleurs(CLE, "Codex.ClesSimples", Brut::nombre(9));
        for douteuse in [Brut::texte("1"), Brut::nombre(0), Brut::nombre(2)] {
            registre.ailleurs(CLE, SANS_DEMANDE, douteuse);
            let lus = Reglages(&registre).lire().unwrap();
            assert_eq!(lus, Lus::default());
            assert_eq!(lus.permissions, Permissions::Demandees);
        }
    }

    #[test]
    fn chaque_choix_se_relit_seul() {
        let registre = RegistreFaux::default();
        let reglages = Reglages(&registre);
        reglages.regler_win_e(false).unwrap();
        reglages
            .regler_les_permissions(Permissions::SansDemande)
            .unwrap();
        reglages.vouloir(Assistant::Codex, false).unwrap();
        reglages
            .noter_installe(Assistant::ClaudeCode, false)
            .unwrap();
        reglages
            .noter_simples(Assistant::Codex, Some(Simples::Aucune))
            .unwrap();
        let lus = Lus {
            voulus: Assistants::TOUS.avec(Assistant::Codex, false),
            installes: Assistants::TOUS.avec(Assistant::ClaudeCode, false),
            au_clic_droit: Assistants::AUCUN.avec(Assistant::Codex, true),
            permissions: Permissions::SansDemande,
            win_e: false,
        };
        assert_eq!(reglages.lire().unwrap(), lus);
        for assistant in Assistant::TOUS {
            assert!(!reglages.montre(assistant).unwrap());
        }
        assert_eq!(
            lus.lignes(),
            "claude=oui\nclaude-installe=non\ncodex=non\ncodex-installe=oui\nwin-e=non\n"
        );
        reglages.vouloir(Assistant::Codex, true).unwrap();
        assert!(reglages.montre(Assistant::Codex).unwrap());
        // Rallumé, un choix reste écrit : ce n'est plus celui du départ.
        assert_eq!(reglages.nombre("Codex").unwrap(), Some(1));
        reglages.oublier().unwrap();
        assert!(registre.image().is_empty());
    }
}
