//! Ce qui s'ouvre dans un terminal, chez un serveur.
//!
//! Le nom d'un dossier vient du serveur, et traverse Windows Terminal, les règles de Windows, `ssh.exe`, puis le shell du
//! compte, qui n'est pas toujours celui de POSIX. Windows Terminal ne rend pas tout ce qu'on lui donne : il perd les
//! guillemets, et remplace `%NOM%` par la variable de ce PC. Le script part donc en base 64, dans une [`enveloppe`] que rien
//! en route ne lit autrement que telle quelle ; il ne redevient du texte que chez le `sh` du serveur, où [`citer`] fait du
//! dossier un seul mot.

use super::citer::citer;
use crate::assistants::Assistant;
use crate::distant::CheminDistant;
use crate::distant::docker::IdConteneur;

/// Une liste fermée : rien d'autre ne se lance dans un terminal ouvert chez un serveur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandeDeTerminal {
    /// La connexion seule, où OpenSSH pose ses questions (R2206).
    Connexion,
    /// Le shell du compte, dans ce dossier.
    Shell(CheminDistant),
    /// Claude Code, dans ce dossier.
    Claude(CheminDistant),
    /// Codex, de même.
    Codex(CheminDistant),
    /// Un shell dans ce conteneur (R2576) ; `sudo` : par `sudo -n`, comme la lecture qui l'a trouvé (R2568).
    DansConteneur { id: IdConteneur, sudo: bool },
    /// Les derniers journaux de ce conteneur, puis ceux qui viennent ; de même.
    Journaux { id: IdConteneur, sudo: bool },
}

/// Le shell du compte, ouvert comme à la connexion.
const SON_SHELL: &str = "exec \"${SHELL:-/bin/sh}\" -l\n";

const DOSSIER_FERME: &str =
    "Ce dossier ne s'ouvre pas : il n'existe plus, ou ce compte n'y a pas accès.";

impl CommandeDeTerminal {
    pub fn assistant(&self) -> Option<Assistant> {
        match self {
            Self::Connexion
            | Self::Shell(_)
            | Self::DansConteneur { .. }
            | Self::Journaux { .. } => None,
            Self::Claude(_) => Some(Assistant::ClaudeCode),
            Self::Codex(_) => Some(Assistant::Codex),
        }
    }

    /// La commande à donner à `ssh.exe`, sans guillemet, ni `%`, ni `;` ; `None` pour la connexion seule.
    pub fn ligne(&self) -> Option<String> {
        match self {
            Self::Connexion => None,
            Self::Shell(dossier) => {
                let script = [aller_dans(dossier), SON_SHELL.into()].concat();
                Some(enveloppe(&script))
            }
            Self::Claude(dossier) => Some(ligne_d_un_assistant(Assistant::ClaudeCode, dossier)),
            Self::Codex(dossier) => Some(ligne_d_un_assistant(Assistant::Codex, dossier)),
            Self::DansConteneur { id, sudo } => {
                let (docker, id) = (docker(*sudo), id.texte());
                let script =
                    format!("exec {docker} exec -it {id} sh -c '{SHELL_D_UN_CONTENEUR}'\n");
                Some(enveloppe(script.as_bytes()))
            }
            Self::Journaux { id, sudo } => {
                let (docker, id) = (docker(*sudo), id.texte());
                // Ctrl+C arrête les journaux, pas ce qui suit.
                let suivre = format!("trap : INT\n{docker} logs --tail 200 -f {id}\n");
                let script = [
                    suivre.into_bytes(),
                    dire(FIN_DES_JOURNAUX),
                    b"read -r _\n".to_vec(),
                ];
                Some(enveloppe(&script.concat()))
            }
        }
    }
}

/// Ceux d'un conteneur arrêté finissent aussitôt, sans erreur : Windows Terminal fermerait la fenêtre avant qu'on les lise.
const FIN_DES_JOURNAUX: &str = "Fin des journaux. Entrée pour fermer.";

/// Bash s'il y est, sinon le `sh` de l'image. Sans aucun des deux, Docker finit en erreur, et Windows Terminal garde sa phrase.
const SHELL_D_UN_CONTENEUR: &str = "command -v bash >/dev/null 2>&1 && exec bash || exec sh";

/// Rien du serveur ne le suit qu'un [`IdConteneur`], vérifié : des chiffres, qu'aucun shell ne lit autrement.
fn docker(sudo: bool) -> &'static str {
    match sudo {
        true => "sudo -n docker",
        false => "docker",
    }
}

/// Entre dans `dossier`, ou le dit et s'arrête là : rien ne s'ouvre ailleurs à sa place. Ce que `cd` en dirait se tait, car
/// il citerait le nom, dont les signes de contrôle agiraient sur le terminal.
fn aller_dans(dossier: &CheminDistant) -> Vec<u8> {
    let mut script = b"cd -- ".to_vec();
    script.extend(citer(dossier.octets()));
    script.extend(b" 2>/dev/null || {\n");
    script.extend(dire(DOSSIER_FERME));
    script.extend(b"exit 1\n}\n");
    script
}

fn dire(phrase: &str) -> Vec<u8> {
    [b"printf '%s\\n' ", &citer(phrase.as_bytes())[..], b"\n"].concat()
}

/// Par un shell de connexion : c'est là que le compte ajoute les dossiers de ses programmes à son PATH. Sinon, dans
/// `~/.local/bin`, où s'installe Claude Code : bien des comptes ne l'ajoutent que pour un shell où l'on tape. L'assistant s'y
/// cherche avant d'entrer dans le dossier, et part par son chemin entier : un programme de ce nom posé dedans ne part pas à sa
/// place, même si le PATH contient « . ». Il part sans l'option qui saute ses permissions (R2225).
fn ligne_d_un_assistant(assistant: Assistant, dossier: &CheminDistant) -> String {
    let programme = match assistant {
        Assistant::ClaudeCode => "claude",
        Assistant::Codex => "codex",
    };
    let cherche = format!(
        "p=$(command -v {programme} 2>/dev/null)\n\
         case $p in /*) ;; *) p=$HOME/.local/bin/{programme} ;; esac\n\
         [ -f \"$p\" ] && [ -x \"$p\" ] || p=\n"
    );
    let absent = format!(
        "{} n'est pas installé sur ce serveur, ou ce compte ne le trouve pas. Le terminal reste ouvert dans ce dossier.",
        assistant.nom()
    );
    let script = [
        cherche.into_bytes(),
        aller_dans(dossier),
        b"[ -n \"$p\" ] && exec \"$p\"\n".to_vec(),
        dire(&absent),
        SON_SHELL.into(),
    ]
    .concat();
    let cite = citer(enveloppe(&script).as_bytes());
    // `sshd` pose toujours `SHELL`.
    format!("exec $SHELL -l -c {}", String::from_utf8_lossy(&cite))
}

/// Dit par l'enveloppe, qui ne porte ni accent, ni apostrophe, ni rien qu'un shell lirait.
const SANS_BASE64: &str = "La commande base64 manque sur ce serveur. Sans elle, pas de terminal.";

/// De quoi faire exécuter `script` par le `sh` du serveur, quel que soit le shell du compte, et quoi que le script porte.
/// Avec un `IFS` vide et `-f`, `$s` reste un seul mot sans guillemets. Le script n'a plus que des mots cités : aucun des deux ne
/// le change, et un programme qu'il lance ne les reçoit pas.
fn enveloppe(script: &[u8]) -> String {
    let ecrit = en_base64(script);
    format!(
        "exec sh -c 'set -f && IFS= && s=$(echo {ecrit} | base64 -d) || (echo {SANS_BASE64} && false) && eval $s'"
    )
}

fn en_base64(octets: &[u8]) -> String {
    const SIGNES: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut texte = String::with_capacity(octets.len().div_ceil(3) * 4);
    for trois in octets.chunks(3) {
        let octet = |rang: usize| u32::from(trois.get(rang).copied().unwrap_or_default());
        let bits = octet(0) << 16 | octet(1) << 8 | octet(2);
        for rang in 0..4 {
            texte.push(match rang <= trois.len() {
                true => char::from(SIGNES[(bits >> (18 - 6 * rang) & 63) as usize]),
                false => '=',
            });
        }
    }
    texte
}

#[cfg(test)]
mod tests;
