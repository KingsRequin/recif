//! Ce qui se demande à Docker, chez un serveur : une liste fermée, où rien ne supprime ni ne tue (R2574).
//!
//! Du texte du serveur, seuls des [`IdConteneur`], vérifiés, entrent dans une commande. Jamais `docker compose` : il lit des
//! fichiers et des variables du serveur, qui peuvent viser un autre projet que celui de la question (R2592).

use super::citer::citer;
use crate::distant::docker::IdConteneur;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandeDocker {
    /// Tous les conteneurs, arrêtés compris.
    Lister,
    /// Le [`Reglage`](crate::distant::docker::Reglage) de chacun de ceux-ci, et rien d'autre : le reste porte des secrets.
    Reglages(Cibles),
    /// L'un après l'autre, niveau après niveau.
    Demarrer(Cibles),
    /// Du dernier niveau au premier ; ceux d'un même niveau, tous ensemble.
    Arreter(Cibles),
    /// Comme [`Self::Demarrer`].
    Redemarrer(Cibles),
}

/// Les conteneurs que vise une commande, rangés par niveaux : chacun ne dépend que de ceux des niveaux d'avant.
#[derive(Clone, PartialEq, Eq)]
pub struct Cibles(Vec<Vec<IdConteneur>>);

impl Cibles {
    /// Au-delà, Windows refuserait une ligne aussi longue.
    pub const MAX: usize = 300;

    /// Sans ordre entre eux : un au moins, [`Self::MAX`] au plus.
    pub fn new(ids: Vec<IdConteneur>) -> Option<Self> {
        (1..=Self::MAX)
            .contains(&ids.len())
            .then(|| Self(vec![ids]))
    }

    /// Autant de fois [`Self::MAX`] qu'il en faut.
    pub fn par_lots(ids: Vec<IdConteneur>) -> Vec<Self> {
        let lots = ids.chunks(Self::MAX);
        lots.map(|lot| Self(vec![lot.to_vec()])).collect()
    }

    /// Ceux d'une action, dont le nombre est déjà borné.
    pub(in crate::distant) fn par_niveaux(niveaux: Vec<Vec<IdConteneur>>) -> Self {
        Self(niveaux)
    }

    /// Dans l'ordre des niveaux.
    pub fn ids(&self) -> impl DoubleEndedIterator<Item = &IdConteneur> {
        self.0.iter().flatten()
    }
}

impl std::fmt::Debug for Cibles {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} conteneurs", self.ids().count())
    }
}

/// Une ligne par conteneur : la marque, puis un tableau JSON de ses champs, dans l'ordre où `lecture` les attend. Chaque champ
/// se nomme : ni la taille, longue à calculer, ni l'environnement, qui porte des secrets, ne se demandent (R2567).
const FORMAT: &str = concat!(
    "recif:[{{json .ID}},{{json .Names}},{{json .Image}},{{json .State}},{{json .Status}},",
    r#"{{json (.Label "com.docker.compose.project")}},"#,
    r#"{{json (.Label "com.docker.compose.project.working_dir")}},"#,
    r#"{{json (.Label "com.docker.compose.service")}},"#,
    r#"{{json (.Label "com.docker.compose.oneoff")}},"#,
    r#"{{json (.Label "com.docker.compose.depends_on")}}]"#
);

/// De même, pour [`CommandeDocker::Reglages`].
const FORMAT_DU_REGLAGE: &str =
    "recif:[{{json .Id}},{{json .HostConfig.NetworkMode}},{{json .HostConfig.AutoRemove}}]";

/// Ce que notre script écrit quand `sudo` n'est pas là, ou ne trouve pas `docker`.
pub(in crate::distant) const SANS_SUDO: &str = "recif:sans-sudo";

/// Ce qu'il écrit quand `sudo` refuse ce compte, ou veut un mot de passe.
pub(in crate::distant) const SUDO_REFUSE: &str = "recif:sudo-refuse";

/// Demande à `sudo` lui-même s'il laisse passer `docker`, par une commande qui ne touche à rien : son code le dit, quelle que
/// soit sa langue, et ses avertissements se taisent. La suite ne peut donc plus échouer que par Docker. Sur une seule ligne : csh ne
/// garde pas un retour à la ligne entre apostrophes.
fn essai_de_sudo() -> String {
    format!(
        "command -v sudo >/dev/null 2>&1 || {{ echo {SANS_SUDO} >&2; exit 1; }}; \
         sudo -n docker --version >/dev/null 2>&1 || \
         {{ sudo -n true >/dev/null 2>&1 && echo {SANS_SUDO} >&2 || echo {SUDO_REFUSE} >&2; exit 1; }}; "
    )
}

/// Des mots, chacun cité.
fn cites<'a>(mots: impl IntoIterator<Item = &'a str>) -> Vec<u8> {
    let mots = mots.into_iter().map(|mot| citer(mot.as_bytes()));
    mots.collect::<Vec<_>>().join(&b' ')
}

/// Mène une action, un appel de Docker par groupe, et rend le code du dernier qui échoue. Docker n'écrit que dans des tubes tenus
/// là-bas : la connexion coupée, écrire vers nous le tuerait à mi-chemin (R2595).
fn mener<'a>(
    docker: &str,
    geste: &str,
    groupes: impl Iterator<Item = &'a [IdConteneur]>,
) -> Vec<u8> {
    let mut script =
        format!("r=0; f() {{ {docker} '{geste}' \"$@\" >/dev/null || r=$?; }}; e=$( {{ ")
            .into_bytes();
    for groupe in groupes {
        script.extend(b"f ");
        script.extend(cites(groupe.iter().map(IdConteneur::texte)));
        script.extend(b"; ");
    }
    script.extend(b"exit $r; } 2>&1 ); r=$?; echo \"$e\" >&2; exit $r");
    script
}

impl CommandeDocker {
    /// La ligne à donner au shell du compte, quel qu'il soit : un script pour `sh`. `sudo` : par `sudo -n`, qui ne pose aucune
    /// question.
    pub fn ligne(&self, sudo: bool) -> Vec<u8> {
        let docker = if sudo { "sudo -n 'docker'" } else { "'docker'" };
        let lire = |mots: Vec<&str>| [b"exec ", docker.as_bytes(), b" ", &cites(mots)[..]].concat();
        // Les suivants ne partent qu'une fois les précédents faits : un seul appel suffit.
        let a_la_suite = |geste, Cibles(niveaux): &Cibles| {
            mener(docker, geste, std::iter::once(&niveaux.concat()[..]))
        };
        let commande = match self {
            Self::Lister => lire(vec!["ps", "-a", "--no-trunc", "--format", FORMAT]),
            Self::Reglages(cibles) => {
                let mut mots = vec!["inspect", "--type", "container", "--format"];
                mots.push(FORMAT_DU_REGLAGE);
                mots.extend(cibles.ids().map(IdConteneur::texte));
                lire(mots)
            }
            Self::Demarrer(cibles) => a_la_suite("start", cibles),
            Self::Redemarrer(cibles) => a_la_suite("restart", cibles),
            Self::Arreter(Cibles(niveaux)) => {
                mener(docker, "stop", niveaux.iter().rev().map(Vec::as_slice))
            }
        };
        let essai = if sudo { essai_de_sudo() } else { String::new() };
        let script = [essai.as_bytes(), &commande].concat();
        [b"exec sh -c ", &citer(&script)[..]].concat()
    }
}

#[cfg(test)]
mod tests;
