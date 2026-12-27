//! Les rubriques « Assistants » et « Windows » : cinq interrupteurs, que retient le registre (`crate::choix`, `crate::lien`).

use recif_core::assistants::{Assistant, Assistants, Permissions};
use recif_lien::pose::Etat;
use recif_lien::reglages::Lus;
use recif_ui::{LigneDeReglage, SorteDeLigne};

use super::Acte;
use super::lignes::propos;
use crate::choix::{self, Geste};
use crate::exterieur::{self, Exterieur};
use crate::liaison::Liaison;
use crate::raccourcis;
use crate::{lien, win_e};

/// Une ligne de la page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reglage {
    Assistant(Assistant),
    SansDemande,
    WinE,
    /// « Ouvrir les dossiers de Windows dans Récif » (`crate::lien`).
    Dossiers,
}

const DES_ASSISTANTS: [Reglage; 3] = [
    Reglage::Assistant(Assistant::ClaudeCode),
    Reglage::Assistant(Assistant::Codex),
    Reglage::SansDemande,
];
const DE_WINDOWS: [Reglage; 2] = [Reglage::WinE, Reglage::Dossiers];

const ALLUME: &str = "Allumé";
const ETEINT: &str = "Éteint";
const INDISPONIBLE: &str = "Indisponible";
const EN_PANNE: &str = "En panne";
const PAS_L_INSTALLE: &str = "Seulement dans le Récif installé sur ce PC";

/// Tout ce qui se lit dans la page.
#[derive(Clone, Copy)]
struct Vus {
    lus: Lus,
    /// Windows Terminal est sur ce PC.
    terminal: bool,
    /// L'instance installée, qui a le droit d'écrire dans Windows.
    installee: bool,
    /// Windows refuse l'écoute de Win+E.
    win_e_en_panne: bool,
    /// L'interrupteur des dossiers (`lien::montre`).
    dossiers: Option<Option<Etat>>,
}

impl Vus {
    fn a_l_instant() -> Self {
        Self {
            lus: choix::lus(),
            terminal: choix::terminal(),
            installee: exterieur::avec(Exterieur::a_le_lien),
            win_e_en_panne: win_e::en_panne(),
            dossiers: lien::montre(),
        }
    }
}

fn etat(allume: bool) -> &'static str {
    if allume { ALLUME } else { ETEINT }
}

impl Reglage {
    fn cle(self) -> &'static str {
        match self {
            Self::Assistant(Assistant::ClaudeCode) => "claude",
            Self::Assistant(Assistant::Codex) => "codex",
            Self::SansDemande => "sans-demande",
            Self::WinE => "win-e",
            Self::Dossiers => "dossiers",
        }
    }

    /// Sans aucun assistant sur ce PC, il n'y a pas de permission à demander.
    fn se_montre(self, vus: &Vus) -> bool {
        self != Self::SansDemande || vus.lus.installes != Assistants::AUCUN
    }

    fn ligne(self, vus: &Vus) -> LigneDeReglage {
        let ligne = match self {
            Self::Assistant(assistant) => d_un_assistant(assistant, vus),
            Self::SansDemande => sans_demande(vus),
            Self::WinE => de_win_e(vus),
            Self::Dossiers => des_dossiers(vus),
        };
        LigneDeReglage {
            cle: self.cle().into(),
            ..ligne
        }
    }
}

fn de_win_e(vus: &Vus) -> LigneDeReglage {
    let allume = vus.lus.win_e;
    let (etat, detail) = if !vus.installee {
        (INDISPONIBLE, PAS_L_INSTALLE)
    } else if allume && vus.win_e_en_panne {
        (
            EN_PANNE,
            "Windows refuse : la touche ouvre l'Explorateur ; éteins puis rallume pour réessayer",
        )
    } else if allume {
        (ALLUME, "Quand Récif est fermé, Win+E ouvre l'Explorateur")
    } else {
        (ETEINT, "La touche ouvre l'Explorateur de Windows")
    };
    LigneDeReglage {
        sorte: SorteDeLigne::Bascule,
        picto: "keyboard".into(),
        libelle: "Win+E ouvre Récif".into(),
        detail: detail.into(),
        etat: etat.into(),
        allume: vus.installee && allume,
        fige: !vus.installee,
        ..LigneDeReglage::default()
    }
}

fn d_un_assistant(assistant: Assistant, vus: &Vus) -> LigneDeReglage {
    let (voulu, installe) = (vus.lus.voulus.a(assistant), vus.lus.installes.a(assistant));
    let commande = (vus.lus.voulus.et(vus.lus.installes)).commande(assistant);
    let touche = match commande.map_or("", raccourcis::texte) {
        "" => "Sans raccourci".to_owned(),
        touche => format!("Touche {touche}"),
    };
    let detail = if !voulu {
        "Ne se propose nulle part".to_owned()
    } else if !vus.terminal {
        "Il s'ouvre dans Windows Terminal, qui n'est pas installé. Une fois installé, rouvre cette page".to_owned()
    } else if !installe {
        "Sur un serveur seulement : pas installé sur ce PC, ou seulement par npm. Une fois installé, rouvre cette page"
            .to_owned()
    } else if !vus.installee {
        format!("{touche}. Ce choix ne vaut que pour cette fenêtre d'essai")
    } else if !vus.lus.au_clic_droit.a(assistant) {
        format!("{touche}. Pas encore au clic droit de Windows : il faut réinstaller Récif")
    } else {
        touche
    };
    LigneDeReglage {
        sorte: SorteDeLigne::Bascule,
        picto: match assistant {
            Assistant::ClaudeCode => "square-terminal",
            Assistant::Codex => "bot",
        }
        .into(),
        libelle: match assistant {
            Assistant::ClaudeCode => "Proposer Claude Code",
            Assistant::Codex => "Proposer Codex",
        }
        .into(),
        detail: detail.into(),
        etat: etat(voulu).into(),
        allume: voulu,
        ..LigneDeReglage::default()
    }
}

/// Éteint, le départ : l'assistant demande avant d'agir (R3022). Chez un serveur, il demande toujours.
fn sans_demande(vus: &Vus) -> LigneDeReglage {
    let allume = vus.lus.permissions == Permissions::SansDemande;
    LigneDeReglage {
        sorte: SorteDeLigne::Bascule,
        picto: "shield".into(),
        libelle: "Ouvrir sans demande de permission".into(),
        detail: if allume {
            "Claude Code et Codex modifient, suppriment et lancent ce qu'ils veulent sur ce PC, sans rien demander"
        } else {
            "Claude Code et Codex demandent avant d'agir, selon leurs propres réglages"
        }
        .into(),
        etat: etat(allume).into(),
        allume,
        ..LigneDeReglage::default()
    }
}

/// Sans rien à allumer ni à rendre, la ligne reste, et dit pourquoi elle ne se change pas.
fn des_dossiers(vus: &Vus) -> LigneDeReglage {
    let (etat, detail, allume) = match vus.dossiers {
        None if !vus.installee => (INDISPONIBLE, PAS_L_INSTALLE, false),
        None => (
            INDISPONIBLE,
            "Il faut réinstaller Récif pour l'allumer",
            false,
        ),
        Some(Some(Etat::Allume)) => (
            ALLUME,
            "Les dossiers que les autres applis ouvrent s'ouvrent dans Récif",
            true,
        ),
        Some(Some(Etat::EnPartie)) => (
            "En partie",
            "Un autre logiciel a repris une partie des dossiers ; un clic les redonne à Récif",
            false,
        ),
        Some(Some(Etat::SansPorte)) => (
            EN_PANNE,
            "Les autres applis ne peuvent plus ouvrir de dossier ; un clic les rend à l'Explorateur",
            true,
        ),
        Some(Some(Etat::Eteint) | None) => (
            ETEINT,
            "Les dossiers que les autres applis ouvrent vont à l'Explorateur",
            false,
        ),
    };
    LigneDeReglage {
        sorte: SorteDeLigne::Bascule,
        picto: "folder-open".into(),
        libelle: "Ouvrir les dossiers de Windows dans Récif".into(),
        detail: detail.into(),
        etat: etat.into(),
        allume,
        fige: vus.dossiers.is_none(),
        ..LigneDeReglage::default()
    }
}

fn lignes(reglages: &[Reglage], vus: &Vus) -> Vec<LigneDeReglage> {
    let montres = reglages.iter().filter(|reglage| reglage.se_montre(vus));
    montres.map(|reglage| reglage.ligne(vus)).collect()
}

pub(super) fn assistants() -> Vec<LigneDeReglage> {
    let mut montrees = vec![propos(
        "propos",
        "Ces boutons se montrent dans les menus, la barre d'adresse et l'aperçu de Récif, et au clic droit de Windows.",
    )];
    montrees.extend(lignes(&DES_ASSISTANTS, &Vus::a_l_instant()));
    montrees
}

pub(super) fn windows() -> Vec<LigneDeReglage> {
    lignes(&DE_WINDOWS, &Vus::a_l_instant())
}

pub(super) fn agir(liaison: &mut Liaison, cle: &str, acte: Acte) {
    let mut tous = DES_ASSISTANTS.into_iter().chain(DE_WINDOWS);
    let (Some(reglage), Acte::Choisir) = (tous.find(|r| r.cle() == cle), acte) else {
        return;
    };
    let lus = choix::lus();
    match reglage {
        Reglage::Assistant(assistant) => {
            let oui = !lus.voulus.a(assistant);
            choix::faire(liaison.numero, Geste::Assistant(assistant, oui));
        }
        Reglage::SansDemande => {
            let voulues = match lus.permissions {
                Permissions::Demandees => Permissions::SansDemande,
                Permissions::SansDemande => Permissions::Demandees,
            };
            choix::faire(liaison.numero, Geste::Permissions(voulues));
        }
        Reglage::WinE => choix::faire(liaison.numero, Geste::WinE(!lus.win_e)),
        Reglage::Dossiers => lien::basculer(liaison.numero),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toutes(vus: &Vus) -> Vec<LigneDeReglage> {
        [lignes(&DES_ASSISTANTS, vus), lignes(&DE_WINDOWS, vus)].concat()
    }

    fn vus() -> Vus {
        Vus {
            lus: Lus {
                au_clic_droit: Assistants::TOUS,
                ..Lus::default()
            },
            terminal: true,
            installee: true,
            win_e_en_panne: false,
            dossiers: Some(Some(Etat::Eteint)),
        }
    }

    fn textes(vus: &Vus) -> Vec<[String; 2]> {
        let lignes = toutes(vus).into_iter();
        lignes.map(|l| [l.etat.into(), l.detail.into()]).collect()
    }

    #[test]
    fn cinq_lignes_dont_deux_eteintes_au_depart() {
        let lignes = toutes(&vus());
        let libelles: Vec<_> = lignes.iter().map(|l| l.libelle.as_str()).collect();
        assert_eq!(
            libelles,
            [
                "Proposer Claude Code",
                "Proposer Codex",
                "Ouvrir sans demande de permission",
                "Win+E ouvre Récif",
                "Ouvrir les dossiers de Windows dans Récif"
            ]
        );
        let allumes: Vec<_> = lignes.iter().map(|l| l.allume).collect();
        assert_eq!(allumes, [true, true, false, true, false]);
    }

    #[test]
    fn chaque_assistant_dit_sa_touche_ou_pourquoi_il_manque() {
        let mut vus = vus();
        let details = |vus: &Vus| {
            textes(vus)
                .into_iter()
                .map(|[_, d]| d)
                .take(2)
                .collect::<Vec<_>>()
        };
        assert_eq!(details(&vus), ["Touche F12", "Touche Maj+F12"]);
        vus.lus.voulus.claude_code = false;
        assert_eq!(details(&vus), ["Ne se propose nulle part", "Touche F12"]);
        vus.lus = Lus {
            installes: Assistants::TOUS.avec(Assistant::Codex, false),
            ..Lus::default()
        };
        assert_eq!(
            details(&vus),
            [
                "Touche F12. Pas encore au clic droit de Windows : il faut réinstaller Récif",
                "Sur un serveur seulement : pas installé sur ce PC, ou seulement par npm. Une fois installé, rouvre cette page"
            ]
        );
        let codex = &toutes(&vus)[1];
        assert!(!codex.fige && codex.allume);
        assert_eq!(codex.etat, ALLUME);
        vus.terminal = false;
        for detail in details(&vus) {
            assert!(detail.starts_with("Il s'ouvre dans Windows Terminal, qui n'est pas"));
        }
        vus.lus.voulus.codex = false;
        assert_eq!(details(&vus)[1], "Ne se propose nulle part");
    }

    #[test]
    fn sans_demande_se_dit_et_ne_se_montre_qu_avec_un_assistant() {
        let mut vus = vus();
        let ligne = |vus: &Vus| {
            let lignes = toutes(vus).into_iter();
            { lignes }.find(|l| l.cle == Reglage::SansDemande.cle())
        };
        assert_eq!(ligne(&vus).unwrap().etat, ETEINT);
        vus.lus.permissions = Permissions::SansDemande;
        let allumee = ligne(&vus).unwrap();
        assert!(allumee.allume && allumee.detail.contains("sans rien demander"));
        vus.lus.installes = Assistants::AUCUN;
        assert_eq!(ligne(&vus), None);
    }

    #[test]
    fn une_ecoute_refusee_se_dit() {
        let mut vus = Vus {
            win_e_en_panne: true,
            ..vus()
        };
        let win_e = &toutes(&vus)[3];
        assert_eq!(win_e.etat, "En panne");
        assert!(win_e.allume && !win_e.fige);
        assert!(win_e.detail.contains("l'Explorateur"));
        // Éteint, il n'y a rien à écouter.
        vus.lus.win_e = false;
        assert_eq!(toutes(&vus)[3].etat, ETEINT);
    }

    /// Hors de l'instance installée, ce qui touche à Windows ne se change pas.
    #[test]
    fn une_instance_d_essai_ne_regle_que_ses_assistants() {
        let vus = Vus {
            installee: false,
            dossiers: None,
            ..vus()
        };
        let figes: Vec<_> = toutes(&vus).iter().map(|l| l.fige).collect();
        assert_eq!(figes, [false, false, false, true, true]);
        assert_eq!(textes(&vus)[3], [INDISPONIBLE, PAS_L_INSTALLE]);
    }
}
