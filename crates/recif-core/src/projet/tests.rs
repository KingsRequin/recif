use super::*;

/// « nom/ » est un dossier.
fn sorte_de(racine: &[&str]) -> Option<&'static str> {
    let elements = racine.iter().map(|nom| match nom.strip_suffix('/') {
        Some(dossier) => (dossier, true),
        None => (*nom, false),
    });
    sorte(elements).map(Sorte::nom)
}

#[test]
fn la_racine_dit_la_sorte() {
    let cas: &[(&[&str], &str)] = &[
        (&["Cargo.toml", "src/"], "Rust"),
        (&["app/", "settings.gradle.kts", "gradlew"], "Android"),
        (&["app/", "settings.gradle"], "Android"),
        (&["pyproject.toml"], "Python"),
        (&["requirements.txt", "main.py"], "Python"),
        (&["essai.py", "lisez-moi.md"], "Python"),
        (&["package.json", "src/"], "Web"),
        (&["index.html", "style.css"], "Web"),
        (&["project.godot", "scenes/"], "Godot"),
        (&["Assets/", "ProjectSettings/"], "Unity"),
        (&["Jeu.uproject", "Content/"], "Unreal"),
        (&["pubspec.yaml", "android/"], "Flutter"),
        (&["src-tauri/", "package.json"], "Tauri"),
        (&["Outil.sln", "Outil/"], ".NET"),
        (&["Outil.csproj"], ".NET"),
        (&["CMakeLists.txt"], "C++"),
        (&["Moteur.sln", "Moteur.vcxproj"], "C++"),
        (&["go.mod"], "Go"),
        (&["composer.json"], "PHP"),
        (&["pom.xml"], "Java"),
        (&["build.gradle", "src/"], "Java"),
        (&["Gemfile"], "Ruby"),
    ];
    for (racine, attendue) in cas {
        assert_eq!(sorte_de(racine), Some(*attendue), "{racine:?}");
    }
}

#[test]
fn un_dossier_ordinaire_n_a_pas_de_sorte() {
    for racine in [
        &[] as &[&str],
        &["photo.jpg", "notes.txt"],
        // Un nom qui trompe : un dossier au lieu d'un fichier, ou l'inverse.
        &["Cargo.toml/", "index.html/", "essai.py/"],
        &["src-tauri", "Assets", "ProjectSettings"],
        // La moitié des indices.
        &["Assets/"],
        &["app/"],
        &["py", ".py"],
    ] {
        assert_eq!(sorte_de(racine), None, "{racine:?}");
    }
}

/// Les outils d'un projet ne disent pas avec quoi il est fait.
#[test]
fn la_sorte_la_plus_precise_l_emporte() {
    let cas: &[(&[&str], &str)] = &[
        (&["outil.py", "package.json", "Cargo.toml"], "Rust"),
        (&["requirements.txt", "project.godot"], "Godot"),
        (&["package.json", "pyproject.toml"], "Python"),
        (&["requirements.txt", "package.json"], "Web"),
        (&["outil.py", "index.html"], "Web"),
        (&["Cargo.toml", "src-tauri/", "package.json"], "Tauri"),
        (
            &["build.gradle.kts", "settings.gradle.kts", "app/"],
            "Android",
        ),
    ];
    for (racine, attendue) in cas {
        assert_eq!(sorte_de(racine), Some(*attendue), "{racine:?}");
        let mut envers = racine.to_vec();
        envers.reverse();
        assert_eq!(sorte_de(&envers), Some(*attendue), "{envers:?}");
    }
}

/// Windows ne distingue pas la casse.
#[test]
fn la_casse_ne_compte_pas() {
    assert_eq!(sorte_de(&["CARGO.TOML"]), Some("Rust"));
    assert_eq!(sorte_de(&["outil.CSPROJ"]), Some(".NET"));
    assert_eq!(sorte_de(&["SRC-TAURI/"]), Some("Tauri"));
}

#[test]
fn la_tete_dit_la_branche_ou_le_commit() {
    let branche = |nom: &str| Some(Tete::Branche(nom.into()));
    assert_eq!(Tete::lire("ref: refs/heads/main\n"), branche("main"));
    assert_eq!(
        Tete::lire("ref: refs/heads/carte/nuit\r\n"),
        branche("carte/nuit")
    );
    let numero = "0123456789abcdef0123456789abcdef01234567";
    let detachee = Some(Tete::Detachee("0123456".into()));
    assert_eq!(Tete::lire(&format!("{numero}\n")), detachee);
    let sha256 = format!("{numero}{}", &numero[..24]);
    assert_eq!(Tete::lire(&sha256), detachee);
    for illisible in [
        "",
        "\n",
        "ref: refs/heads/",
        "ref: refs/heads/a\nb",
        "ref: refs/remotes/origin/main",
        // Un dépôt `reftable` : sa vraie tête est ailleurs.
        "ref: refs/heads/.invalid\n",
        "0123456",
        "zzzz456789abcdef0123456789abcdef01234567",
        "n'importe quoi",
    ] {
        assert_eq!(Tete::lire(illisible), None, "{illisible:?}");
    }
}

#[test]
fn main_et_master_ne_se_disent_pas() {
    let dit = |nom: &str| Tete::Branche(nom.into()).a_dire();
    assert_eq!(dit("main"), None);
    assert_eq!(dit("master"), None);
    assert_eq!(dit("carte/main").as_deref(), Some("carte/main"));
    assert_eq!(dit("mains").as_deref(), Some("mains"));
    let detachee = Tete::Detachee("0123456".into());
    assert_eq!(detachee.a_dire().as_deref(), Some("détachée à 0123456"));
}

#[test]
fn le_fichier_git_designe_son_depot() {
    let dossier = Path::new(r"C:\essai\arbre");
    let designe = |contenu: &str| depot_designe(dossier, contenu);
    assert_eq!(
        designe("gitdir: C:/essai/depot/.git/worktrees/arbre\n"),
        Some(r"C:\essai\depot\.git\worktrees\arbre".into())
    );
    assert_eq!(
        designe("gitdir: ../.git/modules/arbre\r\n"),
        Some(r"C:\essai\.git\modules\arbre".into())
    );
    for illisible in ["", "gitdir:", "gitdir: \n", "C:/essai", "ref: refs/heads/a"] {
        assert_eq!(designe(illisible), None, "{illisible:?}");
    }
}
