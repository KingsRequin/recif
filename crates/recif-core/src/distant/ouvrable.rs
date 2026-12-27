//! Ce qui s'ouvre d'un clic depuis un lieu distant : les types connus comme documents, et rien d'autre. Ouvrir lance l'appli que
//! Windows associe au type ; une liste de types à refuser en oublierait toujours un, que l'hôte choisirait.
//!
//! Le nom se juge d'abord ([`genre_ouvrable`]), puis ce que ce PC lancerait pour lui ([`refus`]). Un document va à tout programme qui
//! n'est pas un interprète connu ; du code, à un éditeur connu seulement.

use crate::noms::type_de_windows;

/// Comment un type s'ouvre d'ici.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ouvrable {
    /// Un document : toute appli convient, sauf une qui exécuterait le fichier.
    Document,
    /// Un document qui porte peut-être des macros sans que son nom le dise. Office les retient s'il le sait venu d'Internet : sans cette
    /// marque, il ne s'ouvre pas.
    AncienOffice,
    /// Du code : le même type se lit dans un éditeur ou s'exécute, selon ce PC. Seul un éditeur connu convient.
    Code,
}

/// Pourquoi ce que Windows lancerait ne convient pas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refus {
    /// Le programme exécuterait peut-être le fichier.
    Execute,
    /// Rien ne dit que c'est un éditeur.
    SansEditeur,
}

/// Ce que Windows lancerait pour ouvrir un fichier.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Association {
    /// Windows range ce type parmi les dangereux (`AssocIsDangerous`).
    pub dangereux: bool,
    /// `None` : aucune, et Windows demande avec quoi l'ouvrir ; ou une appli du Store, qui n'en donne pas.
    pub commande: Option<String>,
}

/// Texte, images, son, vidéo, PDF, bureautique sans macros, archives. Une page web en est : un navigateur est fait pour les pages
/// des autres.
///
/// Absents exprès : `xlsb`, qui porte des macros sans que son nom le dise ; les images de disque, que Windows monte ; les listes de lecture et les raccourcis, qui mènent ailleurs.
#[rustfmt::skip]
const DOCUMENTS: &[&str] = &[
    // Texte et réglages.
    "bib", "cfg", "cnf", "conf", "config", "csv", "diff", "editorconfig", "env", "gitattributes", "gitignore",
    "gitmodules", "dockerignore", "htaccess", "ini", "json", "json5", "jsonc", "jsonl", "list", "lock", "log", "markdown", "md",
    "mount", "ndjson", "nfo", "org", "patch", "path", "po", "properties", "rst", "service", "slice", "socket", "srt", "ssa", "ass",
    "sub", "target", "tex", "text", "timer", "toml", "tsv", "txt", "vtt", "xml", "yaml", "yml", "adoc",
    // Pages.
    "htm", "html", "xhtml",
    // Images.
    "avif", "bmp", "cr2", "dng", "gif", "heic", "heif", "ico", "jfif", "jpe", "jpeg", "jpg", "jxl", "nef", "png",
    "arw", "svg", "tif", "tiff", "webp",
    // Son.
    "aac", "aif", "aiff", "flac", "m4a", "m4b", "mid", "midi", "mka", "mp3", "oga", "ogg", "opus", "wav", "wma",
    // Vidéo.
    "3gp", "avi", "flv", "m2ts", "m4v", "mkv", "mov", "mp4", "mpeg", "mpg", "ogv", "webm", "wmv",
    // Bureautique.
    "docx", "dotx", "epub", "odg", "odp", "ods", "odt", "pdf", "potx", "ppsx", "pptx", "rtf", "xlsx", "xltx",
    // Archives.
    "7z", "br", "bz2", "gz", "lz4", "rar", "tar", "tbz2", "tgz", "txz", "xz", "zip", "zst",
];

/// Leurs successeurs disent dans leur nom s'ils portent des macros ; eux, non.
const ANCIENS_D_OFFICE: &[&str] = &["doc", "ppt", "xls"];

/// Du code source, dont certains types s'exécutent dès qu'un interprète est installé.
#[rustfmt::skip]
const CODE: &[&str] = &[
    "astro", "awk", "bash", "bash_aliases", "bash_logout", "bash_profile", "bashrc", "c", "cc", "cjs", "cmake", "cpp", "cs", "css",
    "cxx", "dart", "ex", "exs", "fish", "go", "gradle", "graphql", "h", "hpp", "ipynb", "java", "js", "jsx", "kt", "kts",
    "less", "lua", "mdx", "mjs", "mk", "nix", "php", "pl", "pm", "profile", "proto", "ps1", "psd1", "psm1", "py", "pyi", "r", "rb", "rs",
    "sass", "scala", "scss", "sed", "sh", "sql", "svelte", "swift", "tcl", "tf", "tfvars", "toit", "ts", "tsx", "vim", "vimrc",
    "vue", "zig", "zprofile", "zsh", "zshenv", "zshrc",
];

/// Les programmes qui montrent un fichier de code sans l'exécuter. `openwith` : Windows demande avec quoi l'ouvrir.
const EDITEURS: &[&str] = &[
    "atom",
    "clion",
    "code",
    "code - insiders",
    "codium",
    "cursor",
    "devenv",
    "emacsclientw",
    "geany",
    "goland",
    "gvim",
    "idea",
    "kate",
    "notepad",
    "notepad++",
    "nvim-qt",
    "openwith",
    "phpstorm",
    "pycharm",
    "rider",
    "runemacs",
    "rustrover",
    "sublime_text",
    "textpad",
    "uedit",
    "vscodium",
    "webstorm",
    "windsurf",
    "wordpad",
    "zed",
];

/// Les programmes qui exécutent, ou installent, le fichier qu'on leur donne.
const INTERPRETES: &[&str] = &[
    "bash",
    "bun",
    "cmd",
    "control",
    "cscript",
    "deno",
    "git-bash",
    "hh",
    "java",
    "javaw",
    "lua",
    "mintty",
    "mmc",
    "msdt",
    "mshta",
    "msiexec",
    "mstsc",
    "node",
    "perl",
    "php",
    "powershell",
    "presentationhost",
    "pwsh",
    "py",
    "python",
    "pythonw",
    "pyw",
    "regedit",
    "regsvr32",
    "rscript",
    "ruby",
    "rubyw",
    "rundll32",
    "sh",
    "tclsh",
    "vsixinstaller",
    "vslauncher",
    "winget",
    "wish",
    "wscript",
    "wsl",
    "wusa",
    "zsh",
];

/// Ceux dont le nom porte une variante : « AutoHotkeyUX », « AutoIt3_x64 », « pip3.11 ».
const FAMILLES_D_INTERPRETES: &[&str] = &["autohotkey", "autoit", "pip"];

/// Comment le fichier `nom`, tel qu'il s'appelle sous Windows, s'ouvre d'ici ; `None` : il ne s'ouvre pas. Seul le vrai type compte :
/// ce qui suit le dernier point, quoi que le reste du nom fasse croire.
pub fn genre_ouvrable(nom: &str) -> Option<Ouvrable> {
    // « a.exe:b.txt » : un flux de « a.exe ».
    if nom.contains(':') {
        return None;
    }
    // Sans type (« Makefile », « notes »), il va à l'éditeur de texte.
    let Some(genre) = type_de_windows(nom) else {
        return Some(Ouvrable::Document);
    };
    let genre = genre.to_lowercase();
    // « journal.log.1 ».
    let rotation = !genre.is_empty() && genre.bytes().all(|octet| octet.is_ascii_digit());
    if rotation || DOCUMENTS.contains(&&*genre) {
        Some(Ouvrable::Document)
    } else if ANCIENS_D_OFFICE.contains(&&*genre) {
        Some(Ouvrable::AncienOffice)
    } else if CODE.contains(&&*genre) {
        Some(Ouvrable::Code)
    } else {
        None
    }
}

/// Pourquoi ne pas laisser Windows ouvrir le fichier ; `None` : ce qu'il lancerait le montre sans l'exécuter.
pub fn refus(ouvrable: Ouvrable, association: &Association) -> Option<Refus> {
    let Association {
        dangereux,
        commande,
    } = association;
    // « %* » passe d'autres arguments à la suite : la commande d'un programme ou d'un script, pas d'un document.
    if (commande.as_ref()).is_some_and(|c| c.contains("%*") || execute(c)) {
        return Some(Refus::Execute);
    }
    match ouvrable {
        Ouvrable::Document | Ouvrable::AncienOffice => dangereux.then_some(Refus::Execute),
        // Dangereux ou non par son type, c'est un éditeur qui l'ouvre ; sans commande lisible, rien ne le dit.
        Ouvrable::Code => {
            let editeur = (commande.as_ref()).is_some_and(|c| est_l_un(EDITEURS, &programme(c)));
            (!editeur).then_some(Refus::SansEditeur)
        }
    }
}

/// Vrai si `commande` exécute son fichier : lui-même, ou par un interprète.
fn execute(commande: &str) -> bool {
    let nom = programme(commande);
    nom.starts_with("%1")
        || nom == "%l"
        || est_l_un(INTERPRETES, &nom)
        || (FAMILLES_D_INTERPRETES.iter()).any(|famille| nom.starts_with(famille))
}

/// Le programme que lance `commande`, sans son dossier ni « .exe », en minuscules.
fn programme(commande: &str) -> String {
    let commande = commande.trim_start().to_ascii_lowercase();
    let programme = match commande.strip_prefix('"') {
        Some(cite) => cite.split('"').next().unwrap_or_default(),
        // Sans guillemets, un chemin peut porter des espaces : jusqu'au premier « .exe ».
        None => match commande.find(".exe") {
            Some(fin) => &commande[..fin],
            None => commande.split(' ').next().unwrap_or_default(),
        },
    };
    let nom = programme.rsplit(['\\', '/']).next().unwrap_or_default();
    nom.strip_suffix(".exe").unwrap_or(nom).to_owned()
}

/// « python3.13 », « pycharm64 » : la version ne change pas ce qu'ils font.
fn est_l_un(liste: &[&str], nom: &str) -> bool {
    let sans_version = nom.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    liste.contains(&nom) || liste.contains(&sans_version)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lance(commande: &str) -> Association {
        Association {
            dangereux: false,
            commande: Some(commande.to_owned()),
        }
    }

    const VSCODE: &str = r#""C:\Program Files\Microsoft VS Code\Code.exe" "%1""#;

    /// Ce qui n'est pas connu ne s'ouvre pas : aucun de ces types n'a besoin d'être prévu.
    #[test]
    fn ce_qui_n_est_pas_un_document_connu_ne_s_ouvre_pas() {
        for nom in [
            "setup.exe",
            "a.BAT",
            "a.vbs",
            "a.wsf",
            "a.hta",
            "a.lnk",
            "a.url",
            "a.scr",
            "a.msi",
            "a.reg",
            "a.jar",
            "a.iso",
            "a.library-ms",
            "a.settingcontent-ms",
            "a.pyw",
            // Ce que des logiciels ajoutent : un script, un paquet, une configuration, des extensions.
            "notes.ahk",
            "paquet.whl",
            "a.winget",
            "a.vsix",
            "a.xpi",
            "a.accdc",
            "a.wiz",
            "a.au3",
            // Des macros, dites ou non par le nom.
            "a.docm",
            "a.xlsm",
            "a.xlsb",
            "a.dot",
            "a.genre-inconnu-de-tous",
        ] {
            assert_eq!(genre_ouvrable(nom), None, "{nom}");
        }
    }

    #[test]
    fn un_document_connu_s_ouvre() {
        for nom in [
            "notes.md",
            "a.TXT",
            "a.docx",
            "a.xlsx",
            "a.pdf",
            "a.jpg",
            "a.mkv",
            "a.flac",
            "a.conf",
            "a.yml",
            "Makefile",
            ".gitignore",
            ".env",
            "notes",
            "a.exe.txt",
            "a.zip",
            "a.html",
            "a.log.1",
            "exe",
        ] {
            assert_eq!(genre_ouvrable(nom), Some(Ouvrable::Document), "{nom}");
        }
        for nom in ["a.doc", "a.XLS", "a.ppt"] {
            assert_eq!(genre_ouvrable(nom), Some(Ouvrable::AncienOffice), "{nom}");
        }
        for nom in [
            "a.mdx", "a.py", "a.js", "a.ps1", "a.sh", ".bashrc", "a.rs", "a.sql",
        ] {
            assert_eq!(genre_ouvrable(nom), Some(Ouvrable::Code), "{nom}");
        }
    }

    /// Une double extension, un renversement du sens de lecture, un nom tout en extension, une classe du shell.
    #[test]
    fn un_nom_qui_trompe_ne_trompe_pas() {
        for nom in [
            "facture.pdf.exe",
            "facture\u{202e}fdp.exe",
            ".exe",
            ".BAT",
            "a.exe  ",
            "a.txt:b.exe",
            "a.exe:b.txt",
            "a.exe::$DATA",
            "a.exe . ",
            "photo.jpg                                        .scr",
            "a.{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
        ] {
            assert_eq!(genre_ouvrable(nom), None, "{nom:?}");
        }
    }

    /// Des commandes comme en écrivent les installeurs, si jamais un type connu les recevait.
    #[test]
    fn ce_qui_execute_son_fichier_ne_convient_jamais() {
        for commande in [
            r#""C:\Program Files\AutoHotkey\UX\AutoHotkeyUX.exe" "C:\Program Files\AutoHotkey\UX\launcher.ahk" "%1" %*"#,
            r#""C:\Program Files\AutoHotkey\v2\AutoHotkey64.exe" "%1""#,
            r#""C:\Python\Scripts\pip3.11.exe" install "%1""#,
            r#""C:\Outils\inconnu.exe" "%1" %*"#,
            r#""%1" %*"#,
            r#""%1""#,
            r"%1 %*",
            r#""C:\Windows\System32\WScript.exe" "%1""#,
            r"C:\Windows\System32\rundll32.exe x.dll,Ouvrir %1",
            r#""C:\Program Files\Git\git-bash.exe" --no-cd "%L""#,
            r"C:\Program Files\Python\python3.13.exe %1",
        ] {
            for ouvrable in [Ouvrable::Document, Ouvrable::AncienOffice, Ouvrable::Code] {
                let refus = refus(ouvrable, &lance(commande));
                assert_eq!(refus, Some(Refus::Execute), "{commande}");
            }
        }
    }

    /// Le même `.py` s'ouvre dans un éditeur, et se refuse dès que rien ne dit que c'en est un.
    #[test]
    fn du_code_ne_s_ouvre_que_dans_un_editeur() {
        let dangereux = |commande: &str| Association {
            dangereux: true,
            ..lance(commande)
        };
        for commande in [
            VSCODE,
            r#""C:\Program Files\WindowsApps\Microsoft.WindowsNotepad_11\Notepad\Notepad.exe""#,
            r"C:\Windows\system32\NOTEPAD.EXE %1",
            r#""C:\JetBrains\bin\pycharm64.exe" "%1""#,
            r#"C:\Windows\system32\OpenWith.exe "%1""#,
        ] {
            assert_eq!(
                refus(Ouvrable::Code, &dangereux(commande)),
                None,
                "{commande}"
            );
        }
        let inconnu = r#""C:\Outils\inconnu.exe" "%1""#;
        for sans_editeur in [lance(inconnu), Association::default()] {
            assert_eq!(
                refus(Ouvrable::Code, &sans_editeur),
                Some(Refus::SansEditeur)
            );
        }
        // Un document, lui, va à toute appli que Windows ne dit pas dangereuse.
        assert_eq!(refus(Ouvrable::Document, &lance(inconnu)), None);
        assert_eq!(refus(Ouvrable::Document, &Association::default()), None);
        let dangereux = refus(Ouvrable::Document, &dangereux(VSCODE));
        assert_eq!(dangereux, Some(Refus::Execute));
    }
}
