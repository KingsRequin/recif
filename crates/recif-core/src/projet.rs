//! Ce que la fiche d'un projet en dit (R1205) : sa sorte, d'après les seuls noms de sa racine, et sa branche,
//! d'après les fichiers de git. Rien ici ne lit le disque.

use std::path::{Component, Path, PathBuf};

use Indice::{Dossier, Extension, Fichier};

#[cfg(test)]
mod tests;

/// Ce qui se lit d'un dossier de projet ; vide pour un dossier ordinaire.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Projet {
    pub sorte: Option<Sorte>,
    pub tete: Option<Tete>,
}

impl Projet {
    /// Rien ne dit que ce dossier est un projet.
    pub fn est_vide(&self) -> bool {
        self.sorte.is_none() && self.tete.is_none()
    }
}

/// Avec quoi un projet est fait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sorte {
    Godot,
    Unity,
    Unreal,
    Flutter,
    Android,
    Tauri,
    Rust,
    DotNet,
    Cpp,
    Go,
    Php,
    Java,
    Ruby,
    Python,
    Web,
}

impl Sorte {
    pub fn nom(self) -> &'static str {
        match self {
            Self::Godot => "Godot",
            Self::Unity => "Unity",
            Self::Unreal => "Unreal",
            Self::Flutter => "Flutter",
            Self::Android => "Android",
            Self::Tauri => "Tauri",
            Self::Rust => "Rust",
            Self::DotNet => ".NET",
            Self::Cpp => "C++",
            Self::Go => "Go",
            Self::Php => "PHP",
            Self::Java => "Java",
            Self::Ruby => "Ruby",
            Self::Python => "Python",
            Self::Web => "Web",
        }
    }
}

/// Le nom d'un élément de la racine, sans casse.
enum Indice {
    Fichier(&'static str),
    Dossier(&'static str),
    /// Un fichier qui a cette extension.
    Extension(&'static str),
}

impl Indice {
    fn est(&self, nom: &str, est_dossier: bool) -> bool {
        match self {
            Self::Fichier(voulu) => !est_dossier && nom.eq_ignore_ascii_case(voulu),
            Self::Dossier(voulu) => est_dossier && nom.eq_ignore_ascii_case(voulu),
            Self::Extension(voulue) => {
                let extension = Path::new(nom).extension();
                !est_dossier && extension.is_some_and(|e| e.eq_ignore_ascii_case(voulue))
            }
        }
    }
}

/// Tous les indices d'une ligne sont là : c'est sa sorte. La première ligne l'emporte, de la plus précise à la
/// plus vague : beaucoup de projets ont un `package.json` ou un script Python pour leurs seuls outils.
const TABLE: &[(Sorte, &[Indice])] = &[
    (Sorte::Godot, &[Fichier("project.godot")]),
    (
        Sorte::Unity,
        &[Dossier("Assets"), Dossier("ProjectSettings")],
    ),
    (Sorte::Unreal, &[Extension("uproject")]),
    (Sorte::Flutter, &[Fichier("pubspec.yaml")]),
    (
        Sorte::Android,
        &[Dossier("app"), Fichier("settings.gradle.kts")],
    ),
    (
        Sorte::Android,
        &[Dossier("app"), Fichier("settings.gradle")],
    ),
    (Sorte::Android, &[Dossier("app"), Fichier("gradlew")]),
    (Sorte::Tauri, &[Dossier("src-tauri")]),
    (Sorte::Rust, &[Fichier("Cargo.toml")]),
    (Sorte::Cpp, &[Extension("vcxproj")]),
    (Sorte::DotNet, &[Extension("csproj")]),
    (Sorte::DotNet, &[Extension("fsproj")]),
    (Sorte::DotNet, &[Extension("vbproj")]),
    (Sorte::DotNet, &[Extension("sln")]),
    (Sorte::DotNet, &[Extension("slnx")]),
    (Sorte::Cpp, &[Fichier("CMakeLists.txt")]),
    (Sorte::Go, &[Fichier("go.mod")]),
    (Sorte::Php, &[Fichier("composer.json")]),
    (Sorte::Java, &[Fichier("pom.xml")]),
    (Sorte::Java, &[Fichier("build.gradle")]),
    (Sorte::Java, &[Fichier("build.gradle.kts")]),
    (Sorte::Ruby, &[Fichier("Gemfile")]),
    (Sorte::Python, &[Fichier("pyproject.toml")]),
    (Sorte::Web, &[Fichier("package.json")]),
    (Sorte::Web, &[Fichier("deno.json")]),
    (Sorte::Python, &[Fichier("requirements.txt")]),
    (Sorte::Python, &[Fichier("setup.py")]),
    (Sorte::Python, &[Fichier("Pipfile")]),
    (Sorte::Web, &[Fichier("index.html")]),
    (Sorte::Web, &[Fichier("index.php")]),
    (Sorte::Python, &[Extension("py")]),
];

/// La sorte d'un projet dont la racine a ces éléments : le nom de chacun, et vrai pour un dossier.
pub fn sorte<'a>(racine: impl IntoIterator<Item = (&'a str, bool)>) -> Option<Sorte> {
    let mut trouves: Vec<Vec<bool>> = (TABLE.iter())
        .map(|(_, indices)| vec![false; indices.len()])
        .collect();
    for (nom, est_dossier) in racine {
        for ((_, indices), trouves) in TABLE.iter().zip(&mut trouves) {
            for (indice, trouve) in indices.iter().zip(trouves) {
                *trouve |= indice.est(nom, est_dossier);
            }
        }
    }
    (TABLE.iter().zip(trouves))
        .find(|(_, trouves)| trouves.iter().all(|trouve| *trouve))
        .map(|((sorte, _), _)| *sorte)
}

/// Où en est un dépôt : ce que dit son fichier `HEAD`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tete {
    Branche(String),
    /// Sur un commit, hors de toute branche : le début de son numéro.
    Detachee(String),
}

impl Tete {
    /// Lit le contenu d'un fichier `HEAD` ; `None` si ce n'en est pas un.
    pub fn lire(contenu: &str) -> Option<Self> {
        let contenu = contenu.trim_end();
        if let Some(branche) = contenu.strip_prefix("ref: refs/heads/") {
            // Aucune branche ne commence par un point : un dépôt `reftable` écrit ici « .invalid ».
            let lisible = !branche.is_empty()
                && !branche.starts_with('.')
                && !branche.contains(char::is_control);
            return lisible.then(|| Self::Branche(branche.to_owned()));
        }
        // SHA-1 ou SHA-256.
        let est_un_numero =
            matches!(contenu.len(), 40 | 64) && contenu.bytes().all(|b| b.is_ascii_hexdigit());
        est_un_numero.then(|| Self::Detachee(contenu[..7].to_owned()))
    }

    /// Ce qu'une fiche en écrit ; `None` sur `main` ou `master`, où il n'y a rien à dire (R1205).
    pub fn a_dire(&self) -> Option<String> {
        match self {
            Self::Branche(nom) if nom == "main" || nom == "master" => None,
            Self::Branche(nom) => Some(nom.clone()),
            Self::Detachee(numero) => Some(format!("détachée à {numero}")),
        }
    }
}

/// Le dépôt que désigne le fichier `.git` d'un arbre de travail ou d'un sous-module, dans `dossier` ; `None` si
/// ce n'est pas ce qu'il dit.
pub fn depot_designe(dossier: &Path, contenu: &str) -> Option<PathBuf> {
    let designe = contenu.strip_prefix("gitdir:")?.trim();
    if designe.is_empty() {
        return None;
    }
    let mut depot = PathBuf::new();
    for composant in dossier.join(designe).components() {
        match composant {
            Component::ParentDir => {
                depot.pop();
            }
            Component::CurDir => {}
            _ => depot.push(composant),
        }
    }
    Some(depot)
}
