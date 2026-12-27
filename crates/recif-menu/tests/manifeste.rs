//! Le manifeste de chaque paquet dit la même chose que la DLL. Aucun ne s'inscrit ici.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use recif_core::assistants::Assistant;
use recif_lien::cles::PORTE;
use recif_menu::classe_de;
use roxmltree::{Document, Node};
use windows::core::GUID;

fn paquet() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging")
}

fn manifeste(assistant: Assistant) -> String {
    let nom = match assistant {
        Assistant::ClaudeCode => "AppxManifest.xml",
        Assistant::Codex => "AppxManifest-Codex.xml",
    };
    let texte = fs::read_to_string(paquet().join(nom)).unwrap();
    texte.replace("\r\n", "\n")
}

#[track_caller]
fn attribut<'a>(noeud: Node<'a, 'a>, nom: &str) -> &'a str {
    let trouve = noeud.attributes().find(|a| a.name() == nom);
    trouve.unwrap_or_else(|| panic!("{nom} manque")).value()
}

/// Un paquet par entrée : Windows range dans un sous-menu celles d'un même paquet. Le second ne diffère du premier que par
/// ce qui les distingue.
#[test]
fn les_deux_paquets_se_ressemblent() {
    let [claude, codex] = Assistant::TOUS.map(manifeste);
    let sans_l_entete = |texte: &str| texte[texte.find("<Package").unwrap()..].to_owned();
    let guid = |assistant| format!("{:?}", classe_de(assistant)).to_lowercase();
    let attendu = sans_l_entete(&claude)
        .replace("Recif.MenuDeWindows", "Recif.MenuDeWindows.Codex")
        .replace("\"ClaudeCode\"", "\"Codex\"")
        .replace(&guid(Assistant::ClaudeCode), &guid(Assistant::Codex));
    assert_eq!(sans_l_entete(&codex), attendu);
    assert_ne!(sans_l_entete(&codex), sans_l_entete(&claude));
}

#[test]
fn le_manifeste_nomme_la_classe_de_la_dll() {
    for assistant in Assistant::TOUS {
        verifier(assistant);
    }
}

fn verifier(assistant: Assistant) {
    let texte = manifeste(assistant);
    let document = Document::parse(&texte).unwrap();
    let tous = |nom: &'static str| {
        document
            .descendants()
            .filter(move |n| n.tag_name().name() == nom)
    };
    let classe = |texte: &str| GUID::try_from(texte).unwrap();

    let classes: Vec<_> = tous("Class").collect();
    assert_eq!(classes.len(), 1);
    assert_eq!(classe(attribut(classes[0], "Id")), classe_de(assistant));
    // Le nom que `recif_lien::paquets` remplace.
    assert_eq!(attribut(classes[0], "Path"), "recif-menu.dll");
    assert_eq!(attribut(classes[0], "ThreadingModel"), "STA");
    assert_eq!(texte.matches("Path=\"recif-menu.dll\"").count(), 1);

    let types: Vec<_> = tous("ItemType").map(|n| attribut(n, "Type")).collect();
    assert_eq!(types, ["Directory", r"Directory\Background", "Drive"]);
    let verbes: Vec<_> = tous("Verb").map(|n| attribut(n, "Clsid")).collect();
    assert_eq!(verbes.len(), types.len());
    assert!(
        verbes
            .into_iter()
            .all(|verbe| classe(verbe) == classe_de(assistant))
    );

    let application = tous("Application").next().unwrap();
    assert_eq!(attribut(application, "Executable"), PORTE);
    // Aucun nom réel.
    let identite = tous("Identity").next().unwrap();
    assert_eq!(attribut(identite, "Publisher"), "CN=Recif");
    let editeur = tous("PublisherDisplayName").next().unwrap();
    assert_eq!(editeur.text(), Some("Récif"));
}

/// MakeAppx vérifie le schéma et la présence des fichiers ; le paquet reste dans un dossier temporaire.
#[test]
#[ignore = "demande MakeAppx, du SDK de Windows"]
fn makeappx_accepte_le_manifeste() {
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<_> = fs::read_dir(kits)
        .unwrap()
        .map(|e| e.unwrap().path().join(r"x64\makeappx.exe"))
        .filter(|outil| outil.is_file())
        .collect();
    versions.sort();
    let outil = versions.pop().unwrap();

    let racine = tempfile::tempdir().unwrap();
    let contenu = racine.path().join("contenu");
    fs::create_dir(&contenu).unwrap();
    fs::copy(paquet().join("recif.png"), contenu.join("recif.png")).unwrap();
    for programme in [PORTE, "recif-menu.dll"] {
        fs::write(contenu.join(programme), "programme").unwrap();
    }
    let empaqueter = |texte: &str| {
        fs::write(contenu.join("AppxManifest.xml"), texte).unwrap();
        let rendu = Command::new(&outil)
            .args(["pack", "/o", "/d"])
            .arg(&contenu)
            .arg("/p")
            .arg(racine.path().join("essai.msix"))
            .output()
            .unwrap();
        println!("{}", String::from_utf8_lossy(&rendu.stdout));
        rendu.status.success()
    };
    let [texte, codex] = Assistant::TOUS.map(manifeste);
    assert!(empaqueter(&codex));
    assert!(empaqueter(&texte));
    // Il voit bien les fautes : un type inconnu, un nom de fichier impossible.
    for (juste, faux) in [
        ("Type=\"Drive\"", "Type=\"Disque\""),
        ("Path=\"recif-menu.dll\"", "Path=\"recif:menu.dll\""),
    ] {
        assert!(texte.contains(juste));
        assert!(!empaqueter(&texte.replacen(juste, faux, 1)), "{faux}");
    }
}
