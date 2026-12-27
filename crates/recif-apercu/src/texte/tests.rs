//! Les essais du texte : des fichiers écrits dans un dossier temporaire, lus pour de bon.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use tempfile::TempDir;

use super::*;

mod markdown;
mod mesures;

fn valable() -> Jeton {
    Jeton::new(Arc::new(AtomicU64::new(1)), 1)
}

fn perime() -> Jeton {
    Jeton::new(Arc::new(AtomicU64::new(2)), 1)
}

fn lire(nom: &str, contenu: impl AsRef<[u8]>, genre: Genre) -> Result<TexteLu, Echec> {
    let dossier = TempDir::new().unwrap();
    let chemin = dossier.path().join(nom);
    fs::write(&chemin, contenu).unwrap();
    lire_texte(&chemin, genre, &valable())
}

/// Les morceaux de `ligne` : leur texte sans ses blancs, et leur rôle.
fn morceaux(ligne: &LigneColoree) -> Vec<(&str, Role)> {
    ligne
        .morceaux
        .iter()
        .map(|(plage, role)| (ligne.texte[plage.clone()].trim(), *role))
        .collect()
}

fn textes(lu: &TexteLu) -> Vec<&str> {
    lu.lignes.iter().map(|l| l.texte.as_str()).collect()
}

/// Les morceaux couvrent la ligne, dans l'ordre et sans trou.
#[track_caller]
fn couvre(ligne: &LigneColoree) {
    let mut fin = 0;
    for (plage, _) in &ligne.morceaux {
        assert_eq!(plage.start, fin, "{ligne:?}");
        fin = plage.end;
    }
    assert_eq!(fin, ligne.texte.len(), "{ligne:?}");
}

#[test]
fn rust_colore_mots_cles_chaines_commentaires() {
    let lu = lire("a.rs", "fn main() { let s = \"a\"; // note\n", Genre::Code).unwrap();
    assert_eq!(lu.langage.as_deref(), Some("Rust"));
    let ligne = &lu.lignes[0];
    couvre(ligne);
    let morceaux = morceaux(ligne);
    for attendu in [
        ("fn", Role::MotCle),
        ("main", Role::Fonction),
        ("let", Role::MotCle),
        ("\"a\"", Role::Chaine),
        ("// note", Role::Commentaire),
    ] {
        assert!(morceaux.contains(&attendu), "{attendu:?} : {morceaux:?}");
    }
}

#[test]
fn toml_et_powershell_reconnus() {
    let langage = |nom: &str, contenu: &str| lire(nom, contenu, Genre::Code).unwrap().langage;
    assert_eq!(
        langage("Cargo.toml", "[a]\nb = 1\n").as_deref(),
        Some("TOML")
    );
    assert_eq!(langage("x.ps1", "$a = 1\n").as_deref(), Some("PowerShell"));
    assert_eq!(
        langage("Makefile", "a:\n\tb\n").as_deref(),
        Some("Makefile")
    );
}

#[test]
fn powershell_colore() {
    let source = "\
<# aide
#>
[CmdletBinding()]
param([string]$Nom = \"a`n\") # note
function Lire-Tout { if ($Nom -eq 'b') { Get-Item -Path 12kb } }
$t = @\"
if
\"@
return $true
";
    let lu = lire("x.ps1", source, Genre::Code).unwrap();
    lu.lignes.iter().for_each(couvre);
    let attendus: [&[(&str, Role)]; 9] = [
        &[("<# aide", Role::Commentaire)],
        &[("#>", Role::Commentaire)],
        &[("CmdletBinding", Role::Attribut)],
        &[
            ("param", Role::MotCle),
            ("string", Role::Type),
            ("`n", Role::Constante),
            ("# note", Role::Commentaire),
        ],
        &[
            ("function", Role::MotCle),
            ("Lire-Tout", Role::Fonction),
            ("if", Role::MotCle),
            ("-eq", Role::MotCle),
            ("'b'", Role::Chaine),
            ("Get-Item", Role::Fonction),
            ("12kb", Role::Nombre),
        ],
        &[("@\"", Role::Chaine)],
        &[("if", Role::Chaine)],
        &[("\"@", Role::Chaine)],
        &[("return", Role::MotCle), ("$true", Role::Constante)],
    ];
    for (ligne, attendus) in lu.lignes.iter().zip(attendus) {
        let morceaux = morceaux(ligne);
        for attendu in attendus {
            assert!(morceaux.contains(attendu), "{attendu:?} : {morceaux:?}");
        }
    }
}

#[test]
fn chaque_extension_de_code_a_sa_syntaxe() {
    let langage = |nom: &str| lire(nom, "a\n", Genre::Code).unwrap().langage;
    for (nom, attendu) in [
        ("a.mjs", "JavaScript"),
        ("a.jsx", "TypeScriptReact"),
        ("a.h", "C"),
        ("a.PSM1", "PowerShell"),
        ("Dockerfile", "Dockerfile"),
        ("CMakeLists.txt", "CMake"),
        (".gitignore", "Git Ignore"),
    ] {
        assert_eq!(langage(nom).as_deref(), Some(attendu), "{nom}");
    }
    // Sans syntaxe connue, le texte reste simple.
    assert_eq!(langage("a.slint"), None);
}

#[test]
fn premiere_ligne_dit_la_syntaxe_sans_extension() {
    let lu = lire("outil", "#!/usr/bin/env python3\nx = 1\n", Genre::Autre).unwrap();
    assert_eq!(lu.langage.as_deref(), Some("Python"));
}

#[test]
fn un_texte_ne_se_colore_pas() {
    let lu = lire("notes.txt", "let x = \"a\";\n\nb\n", Genre::Texte).unwrap();
    assert_eq!(lu.langage, None);
    assert_eq!(lu.lignes[0], LigneColoree::simple("let x = \"a\";".into()));
    assert!(lu.lignes[1].morceaux.is_empty(), "une ligne vide");
}

#[test]
fn une_ligne_garde_son_origine() {
    let longue = "x".repeat(2500);
    for genre in [Genre::Texte, Genre::Code] {
        let lu = lire("a.rs", format!("a\n\tb\tc\n{longue}\n"), genre).unwrap();
        assert_eq!(lu.lignes[0].origine, None, "rien de plus en mémoire");
        assert_eq!(lu.lignes[1].texte, "    b   c");
        let d_origine: Vec<_> = lu.lignes.iter().map(LigneColoree::d_origine).collect();
        assert_eq!(d_origine, ["a", "\tb\tc", &longue]);
    }
}

#[test]
fn portee_la_plus_profonde_l_emporte() {
    let role = role_de_portee;
    assert_eq!(
        role(&["source.rust", "meta.function", "entity.name.function"]),
        Role::Fonction
    );
    assert_eq!(
        role(&[
            "string.quoted.double.rust",
            "punctuation.definition.string.begin.rust"
        ]),
        Role::Chaine,
        "une portée sans rôle laisse celui qui l'entoure"
    );
    assert_eq!(
        role(&[
            "string.quoted.double.rust",
            "constant.character.escape.rust"
        ]),
        Role::Constante
    );
}

#[test]
fn chaque_portee_a_son_role() {
    for (portee, attendu) in [
        ("comment.line.rust", Role::Commentaire),
        ("string.quoted", Role::Chaine),
        ("constant.numeric.integer", Role::Nombre),
        ("constant.language", Role::Constante),
        ("keyword.control", Role::MotCle),
        ("storage.type", Role::MotCle),
        ("entity.name.type.x", Role::Type),
        ("entity.name.class", Role::Type),
        ("entity.name.struct", Role::Type),
        ("support.type", Role::Type),
        ("support.class", Role::Type),
        ("entity.name.function", Role::Fonction),
        ("support.function", Role::Fonction),
        ("variable.function", Role::Fonction),
        ("entity.other.attribute-name.html", Role::Attribut),
        ("meta.attribute.rust", Role::Attribut),
        ("support.macro.rust", Role::Attribut),
        ("entity.name.macro", Role::Attribut),
        ("entity.name.tag.html", Role::Attribut),
        ("variable.other", Role::Defaut),
        ("strings.a", Role::Defaut),
        ("source.rust", Role::Defaut),
    ] {
        assert_eq!(role_de_portee(&[portee]), attendu, "{portee}");
    }
    assert_eq!(role_de_portee(&[]), Role::Defaut);
}

#[test]
fn extension_inconnue_lue_si_utf8() {
    let lu = lire("x.zzz", "réc\n", Genre::Autre).unwrap();
    assert_eq!((textes(&lu), &lu.langage), (vec!["réc"], &None));
    assert_eq!(
        lire("y.zzz", [1, 0, 2], Genre::Autre),
        Err(Echec::SansLecteur)
    );
    assert_eq!(
        lire("y.zzz", [b'r', 0xE9, b'c'], Genre::Autre),
        Err(Echec::SansLecteur),
        "ni UTF-8 ni NUL"
    );
    assert_eq!(
        lire("z.txt", [1, 0, 2], Genre::Texte),
        Err(Echec::Illisible)
    );
    assert_eq!(lire("z.rs", [1, 0, 2], Genre::Code), Err(Echec::Illisible));
}

#[test]
fn sonde_coupee_dans_un_caractere_reste_du_texte() {
    // « é » à cheval sur la fin des 8 premiers Ko, puis sur celle des 2 Mo.
    for bord in [SONDE, OCTETS_MAX] {
        let contenu = format!("{}é{}", "a".repeat(bord - 1), "b".repeat(100));
        let lu = lire("x.zzz", &contenu, Genre::Autre).unwrap();
        assert_eq!(lu.encodage, Encodage::Utf8, "{bord}");
    }
}

#[test]
fn deux_mo_lus_au_plus() {
    let contenu = "x".repeat(99) + "\n";
    let lu = lire("a.log", contenu.repeat(30_000), Genre::Texte).unwrap();
    assert_eq!(lu.lignes.len(), LIGNES_MAX);
    assert_eq!(
        lu.coupe,
        Coupe::Lignes { total: None },
        "la suite n'est pas lue"
    );
    let lu = lire("a.log", "x".repeat(OCTETS_MAX + 1), Genre::Texte).unwrap();
    assert_eq!((lu.lignes.len(), lu.coupe), (1, Coupe::Octets));
    let lu = lire("a.log", "x".repeat(OCTETS_MAX), Genre::Texte).unwrap();
    assert_eq!(lu.coupe, Coupe::Aucune, "tout juste 2 Mo");
}

#[test]
fn json_d_une_ligne_remis_en_lignes() {
    let lu = lire("a.json", "{\"b\":1.50,\"a\":[]}\n", Genre::Code).unwrap();
    assert_eq!(textes(&lu), ["{", "  \"b\": 1.50,", "  \"a\": []", "}"]);
    assert_eq!(lu.langage.as_deref(), Some("JSON"));
    assert_eq!(lu.coupe, Coupe::Aucune);
    // Déjà en lignes, il reste tel quel.
    let lu = lire("a.json", "{\"b\":1,\n\"a\":2}", Genre::Code).unwrap();
    assert_eq!(textes(&lu), ["{\"b\":1,", "\"a\":2}"]);
    // Trop long une fois remis en lignes : le total n'est pas connu.
    let long = format!("[{}1]", "1,".repeat(5000));
    let lu = lire("a.json", long, Genre::Code).unwrap();
    assert_eq!(
        (lu.lignes.len(), lu.coupe),
        (2000, Coupe::Lignes { total: None })
    );
}

#[test]
fn ligne_coupee_ne_change_pas_la_couleur_des_suivantes() {
    // La chaîne se ferme au-delà de la coupe : la ligne d'après n'en est pas une.
    let contenu = format!("let a = \"{}\";\nlet b = 1;\n", "x".repeat(3000));
    let lu = lire("a.rs", contenu, Genre::Code).unwrap();
    assert_eq!(morceaux(&lu.lignes[1])[0], ("let", Role::MotCle));
}

#[test]
fn texte_annule_pendant_la_coloration() {
    let dossier = TempDir::new().unwrap();
    let chemin = dossier.path().join("a.rs");
    fs::write(&chemin, "fn a() {}\n".repeat(2000)).unwrap();
    assert_eq!(
        lire_texte(&chemin, Genre::Code, &perime()),
        Err(Echec::Annule)
    );
}

#[test]
fn les_licences_des_syntaxes_sont_citees() {
    let citees = include_str!("../../licences-syntaxes.md");
    let licences = two_face::acknowledgement::listing();
    assert!(!licences.for_syntaxes().is_empty());
    for licence in licences.for_syntaxes() {
        let nom = licence.rel_path.display().to_string();
        assert!(
            citees.contains(&nom),
            "{nom} : refaire licences-syntaxes.md"
        );
    }
}

#[test]
fn registre_en_utf16_et_sous_titres_en_windows_1252_se_lisent() {
    let registre = "Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\Été]\r\n";
    let utf16: Vec<u8> = std::iter::once(0xFEFF)
        .chain(registre.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    let sous_titres = b"1\r\n00:00:01,000 --> 00:00:02,000\r\nL'\xE9t\xE9.\r\n";
    for (nom, octets, encodage, ligne) in [
        (
            "a.reg",
            utf16.as_slice(),
            Encodage::Utf16,
            r"[HKEY_CURRENT_USER\Été]",
        ),
        ("a.srt", sous_titres, Encodage::Windows1252, "L'été."),
    ] {
        let genre = recif_core::apercu::genre_de(nom.as_ref());
        let lu = lire(nom, octets, genre).expect(nom);
        assert_eq!(lu.encodage, encodage, "{nom}");
        assert!(textes(&lu).contains(&ligne), "{nom} : {:?}", textes(&lu));
    }
}
