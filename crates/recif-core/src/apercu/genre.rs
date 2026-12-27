//! Le genre d'un fichier pour l'aperçu : il décide du lecteur. Une seule table, à côté de celle
//! des familles (`famille.rs`), lue sur l'extension ; une seconde, de noms entiers, prime sur
//! elle (R291).

use std::collections::HashMap;
use std::ffi::OsStr;
use std::sync::LazyLock;

/// Ce que l'aperçu sait faire d'un fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Genre {
    /// Un codec de WIC : bitmap, photo, RAW, HEIC…
    Image,
    /// Un GIF, que l'on anime.
    Animation,
    /// SVG, dessiné par resvg.
    Vectoriel,
    Texte,
    Code,
    Markdown,
    Video,
    Son,
    Pdf,
    Archive,
    Police,
    /// Un document que le gestionnaire d'aperçu d'Office sait montrer.
    Office,
    /// `.exe`, `.dll`, `.msi`, `.sys` : la fiche de version.
    Programme,
    /// `.lnk` et `.url`.
    Raccourci,
    Modele3d,
    /// Tout le reste : une fiche, ou du texte si le contenu en est (R269).
    Autre,
}

use Genre::{
    Animation, Archive, Autre, Code, Image, Markdown, Modele3d, Office, Pdf, Police, Programme,
    Raccourci, Son, Texte, Vectoriel, Video,
};

/// Extensions connues, en minuscules. L'Image suit les codecs de WIC de la machine : les formats
/// intégrés, HEIF, WebP, JPEG XL et les 36 extensions RAW que Windows déclare.
const EXTENSIONS: &[(&str, Genre)] = &[
    // Images.
    ("bmp", Image),
    ("dib", Image),
    ("png", Image),
    ("jpg", Image),
    ("jpeg", Image),
    ("jpe", Image),
    ("jfif", Image),
    ("ico", Image),
    ("tif", Image),
    ("tiff", Image),
    ("wdp", Image),
    ("jxr", Image),
    ("dds", Image),
    ("heic", Image),
    ("heif", Image),
    ("hif", Image),
    ("avif", Image),
    ("webp", Image),
    ("jxl", Image),
    // Les 36 extensions RAW de Windows.
    ("3fr", Image),
    ("ari", Image),
    ("arw", Image),
    ("bay", Image),
    ("cap", Image),
    ("cr2", Image),
    ("cr3", Image),
    ("crw", Image),
    ("dcs", Image),
    ("dcr", Image),
    ("drf", Image),
    ("eip", Image),
    ("erf", Image),
    ("fff", Image),
    ("iiq", Image),
    ("k25", Image),
    ("kdc", Image),
    ("mef", Image),
    ("mos", Image),
    ("mrw", Image),
    ("nef", Image),
    ("nrw", Image),
    ("orf", Image),
    ("ori", Image),
    ("pef", Image),
    ("ptx", Image),
    ("pxn", Image),
    ("raf", Image),
    ("raw", Image),
    ("rw2", Image),
    ("rwl", Image),
    ("sr2", Image),
    ("srf", Image),
    ("srw", Image),
    ("x3f", Image),
    ("dng", Image),
    // Animation et vectoriel.
    ("gif", Animation),
    ("svg", Vectoriel),
    ("svgz", Vectoriel),
    // Vidéos.
    ("mp4", Video),
    ("m4v", Video),
    ("mkv", Video),
    ("webm", Video),
    ("mov", Video),
    ("avi", Video),
    ("wmv", Video),
    ("flv", Video),
    ("mpg", Video),
    ("mpeg", Video),
    ("m2ts", Video),
    ("mts", Video),
    ("3gp", Video),
    ("ogv", Video),
    // Sons.
    ("mp3", Son),
    ("wav", Son),
    ("flac", Son),
    ("ogg", Son),
    ("oga", Son),
    ("opus", Son),
    ("m4a", Son),
    ("aac", Son),
    ("wma", Son),
    ("aiff", Son),
    ("aif", Son),
    ("mka", Son),
    // Texte et Markdown.
    ("txt", Texte),
    ("log", Texte),
    ("csv", Texte),
    ("tsv", Texte),
    ("nfo", Texte),
    ("srt", Texte),
    ("text", Texte),
    ("md", Markdown),
    ("markdown", Markdown),
    // Code : les extensions que `two-face` colore.
    ("rs", Code),
    ("py", Code),
    ("js", Code),
    ("mjs", Code),
    ("ts", Code),
    ("tsx", Code),
    ("jsx", Code),
    ("c", Code),
    ("h", Code),
    ("cpp", Code),
    ("hpp", Code),
    ("cs", Code),
    ("java", Code),
    ("kt", Code),
    ("go", Code),
    ("rb", Code),
    ("php", Code),
    ("sh", Code),
    ("ps1", Code),
    ("psm1", Code),
    ("bat", Code),
    ("cmd", Code),
    ("sql", Code),
    ("css", Code),
    ("scss", Code),
    ("html", Code),
    ("htm", Code),
    ("xml", Code),
    ("json", Code),
    ("yaml", Code),
    ("yml", Code),
    ("toml", Code),
    ("ini", Code),
    ("cfg", Code),
    ("slint", Code),
    // Jamais Texte : un lien vers un texte s'ouvre d'un clic (`lien.rs`), et celui-ci changerait le Registre.
    ("reg", Code),
    ("lua", Code),
    ("swift", Code),
    // PDF, polices.
    ("pdf", Pdf),
    ("ttf", Police),
    ("otf", Police),
    ("ttc", Police),
    ("woff", Police),
    ("woff2", Police),
    // Office : ce que le gestionnaire d'aperçu d'Office montre (R279).
    ("docx", Office),
    ("doc", Office),
    ("docm", Office),
    ("xlsx", Office),
    ("xls", Office),
    ("xlsm", Office),
    ("pptx", Office),
    ("ppt", Office),
    ("odt", Office),
    ("ods", Office),
    ("odp", Office),
    ("rtf", Office),
    ("msg", Office),
    ("vsdx", Office),
    // Programmes (R285), raccourcis, modèles 3D.
    ("exe", Programme),
    ("dll", Programme),
    ("msi", Programme),
    ("sys", Programme),
    ("lnk", Raccourci),
    ("url", Raccourci),
    ("stl", Modele3d),
    ("obj", Modele3d),
    ("3mf", Modele3d),
    ("glb", Modele3d),
    ("gltf", Modele3d),
    // Archives. `.tar.gz`, `.tar.xz` et `.tar.zst` sont dans `DOUBLES_EXTENSIONS`.
    ("zip", Archive),
    ("7z", Archive),
    ("rar", Archive),
    ("tar", Archive),
    ("tgz", Archive),
    ("txz", Archive),
    // Des zip sous un autre nom, et les bandes dessinées.
    ("apk", Archive),
    ("jar", Archive),
    ("epub", Archive),
    ("cbz", Archive),
    ("cbr", Archive),
    ("cb7", Archive),
];

/// Noms entiers, en minuscules : ils priment sur l'extension (`CMakeLists.txt` est du code, non
/// du texte).
const NOMS_ENTIERS: &[(&str, Genre)] = &[
    ("dockerfile", Code),
    ("makefile", Code),
    ("justfile", Code),
    ("cmakelists.txt", Code),
    (".gitignore", Code),
    (".gitattributes", Code),
    (".editorconfig", Code),
];

/// Fins de nom à deux extensions qui désignent une archive : `.gz` seul n'en est pas une.
const DOUBLES_EXTENSIONS: &[&str] = &[".tar.gz", ".tar.xz", ".tar.zst"];

static PAR_EXTENSION: LazyLock<HashMap<&'static str, Genre>> =
    LazyLock::new(|| EXTENSIONS.iter().copied().collect());
static PAR_NOM: LazyLock<HashMap<&'static str, Genre>> =
    LazyLock::new(|| NOMS_ENTIERS.iter().copied().collect());

/// Le genre d'un fichier d'après son nom (sans casse). Un nom hors Unicode se lit sur sa partie
/// valide : les extensions de la table sont toutes en ASCII.
pub fn genre_de(nom: &OsStr) -> Genre {
    let nom = nom.to_string_lossy().to_lowercase();
    if let Some(&genre) = PAR_NOM.get(nom.as_str()) {
        return genre;
    }
    if DOUBLES_EXTENSIONS.iter().any(|fin| nom.ends_with(fin)) {
        return Archive;
    }
    nom.rsplit_once('.')
        .and_then(|(_, extension)| PAR_EXTENSION.get(extension))
        .copied()
        .unwrap_or(Autre)
}

#[cfg(test)]
mod tests;
