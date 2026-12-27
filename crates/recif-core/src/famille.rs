//! Familles de fichiers : la famille décide de la couleur et du pictogramme d'un élément, et
//! l'extension (ou le nom entier) décide de la famille.
//!
//! La table suit la charte de couleurs de Récif, « Balise ». Les couleurs
//! n'y sont pas : elles vivent dans le thème Slint. Une seule table sert aux trois questions :
//! la famille, le pictogramme Lucide et le nom français du type.

mod pictos;

use std::collections::HashMap;
use std::sync::LazyLock;

/// Famille d'un élément : elle décide de sa couleur (dans le thème Slint) et de son pictogramme.
/// L'ordre de déclaration est l'ordre fixe des familles : il départage celles qui sont à égalité
/// dans le résumé de plusieurs éléments (R316).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Famille {
    Dossier,
    Image,
    Video,
    Son,
    Document,
    Code,
    Archive,
    Executable,
    Jeu,
    Modele3d,
    Autre,
}

use crate::pages::Picto;
use pictos::{PICTOS_FAVORIS, PICTOS_INTERFACE};

/// Une ligne de la table : famille, pictogramme Lucide, nom français du type.
type Entree = (Famille, &'static str, &'static str);

/// Famille et pictogramme d'un dossier, quelle que soit la fin de son nom.
const DOSSIER: (Famille, &str) = (Famille::Dossier, "folder");
const TYPE_DOSSIER: &str = "Dossier";
/// Famille et pictogramme d'un fichier que la table ne connaît pas (il n'a pas de nom de type).
const INCONNU: (Famille, &str) = (Famille::Autre, "file");

use Famille::{Archive, Code, Document, Executable, Image, Jeu, Modele3d, Son, Video};

/// Extensions connues, en minuscules : `(extension, famille, pictogramme, nom du type)`.
const EXTENSIONS: &[(&str, Famille, &str, &str)] = &[
    // Images.
    ("png", Image, "image", "Image PNG"),
    ("jpg", Image, "image", "Image JPEG"),
    ("jpeg", Image, "image", "Image JPEG"),
    ("jfif", Image, "image", "Image JPEG"),
    ("jpe", Image, "image", "Image JPEG"),
    ("gif", Image, "image", "Image GIF"),
    ("webp", Image, "image", "Image WebP"),
    ("avif", Image, "image", "Image AVIF"),
    ("heic", Image, "image", "Image HEIC"),
    ("heif", Image, "image", "Image HEIF"),
    ("hif", Image, "image", "Image HEIF"),
    ("jxl", Image, "image", "Image JPEG XL"),
    ("jxr", Image, "image", "Image JPEG XR"),
    ("wdp", Image, "image", "Image JPEG XR"),
    ("dds", Image, "image", "Texture DDS"),
    ("bmp", Image, "image", "Image BMP"),
    ("dib", Image, "image", "Image BMP"),
    ("tif", Image, "image", "Image TIFF"),
    ("tiff", Image, "image", "Image TIFF"),
    ("ico", Image, "image", "Icône"),
    ("svg", Image, "image", "Image SVG"),
    ("svgz", Image, "image", "Image SVG compressée"),
    ("dng", Image, "image", "Photo RAW DNG"),
    ("cr2", Image, "image", "Photo RAW Canon"),
    ("cr3", Image, "image", "Photo RAW Canon"),
    ("nef", Image, "image", "Photo RAW Nikon"),
    ("arw", Image, "image", "Photo RAW Sony"),
    ("orf", Image, "image", "Photo RAW Olympus"),
    ("rw2", Image, "image", "Photo RAW Panasonic"),
    ("3fr", Image, "image", "Photo RAW Hasselblad"),
    ("fff", Image, "image", "Photo RAW Hasselblad"),
    ("ari", Image, "image", "Photo RAW ARRI"),
    ("bay", Image, "image", "Photo RAW Casio"),
    ("cap", Image, "image", "Photo RAW Phase One"),
    ("eip", Image, "image", "Photo RAW Phase One"),
    ("iiq", Image, "image", "Photo RAW Phase One"),
    ("crw", Image, "image", "Photo RAW Canon"),
    ("dcr", Image, "image", "Photo RAW Kodak"),
    ("dcs", Image, "image", "Photo RAW Kodak"),
    ("drf", Image, "image", "Photo RAW Kodak"),
    ("k25", Image, "image", "Photo RAW Kodak"),
    ("kdc", Image, "image", "Photo RAW Kodak"),
    ("erf", Image, "image", "Photo RAW Epson"),
    ("mef", Image, "image", "Photo RAW Mamiya"),
    ("mos", Image, "image", "Photo RAW Leaf"),
    ("mrw", Image, "image", "Photo RAW Minolta"),
    ("nrw", Image, "image", "Photo RAW Nikon"),
    ("ori", Image, "image", "Photo RAW Olympus"),
    ("pef", Image, "image", "Photo RAW Pentax"),
    ("ptx", Image, "image", "Photo RAW Pentax"),
    ("pxn", Image, "image", "Photo RAW Logitech"),
    ("raf", Image, "image", "Photo RAW Fujifilm"),
    ("rwl", Image, "image", "Photo RAW Leica"),
    ("sr2", Image, "image", "Photo RAW Sony"),
    ("srf", Image, "image", "Photo RAW Sony"),
    ("srw", Image, "image", "Photo RAW Samsung"),
    ("x3f", Image, "image", "Photo RAW Sigma"),
    ("raw", Image, "image", "Photo RAW"),
    // Projets de dessin.
    ("psd", Image, "file-image", "Photoshop"),
    ("psb", Image, "file-image", "Photoshop (grand format)"),
    ("xcf", Image, "file-image", "Projet GIMP"),
    ("kra", Image, "file-image", "Projet Krita"),
    ("clip", Image, "file-image", "Clip Studio Paint"),
    ("ai", Image, "file-image", "Illustrator"),
    ("eps", Image, "file-image", "Image EPS"),
    // Vidéos.
    ("mp4", Video, "film", "Vidéo MP4"),
    ("mkv", Video, "film", "Vidéo MKV"),
    ("mov", Video, "film", "Vidéo MOV"),
    ("avi", Video, "film", "Vidéo AVI"),
    ("webm", Video, "film", "Vidéo WebM"),
    ("m4v", Video, "film", "Vidéo M4V"),
    ("wmv", Video, "film", "Vidéo WMV"),
    ("flv", Video, "film", "Vidéo FLV"),
    ("mpg", Video, "film", "Vidéo MPEG"),
    ("mpeg", Video, "film", "Vidéo MPEG"),
    ("m2ts", Video, "film", "Vidéo M2TS"),
    ("mts", Video, "film", "Vidéo MTS"),
    ("3gp", Video, "film", "Vidéo 3GP"),
    ("ogv", Video, "film", "Vidéo OGG"),
    // Projets de montage.
    ("aep", Video, "file-video", "After Effects"),
    ("aepx", Video, "file-video", "After Effects"),
    ("prproj", Video, "file-video", "Premiere Pro"),
    ("drp", Video, "file-video", "DaVinci Resolve"),
    ("kdenlive", Video, "file-video", "Projet Kdenlive"),
    ("veg", Video, "file-video", "Projet Vegas"),
    // Sons.
    ("mp3", Son, "audio-lines", "Son MP3"),
    ("wav", Son, "audio-lines", "Son WAV"),
    ("flac", Son, "audio-lines", "Son FLAC"),
    ("ogg", Son, "audio-lines", "Son OGG"),
    ("oga", Son, "audio-lines", "Son OGG"),
    ("opus", Son, "audio-lines", "Son Opus"),
    ("m4a", Son, "audio-lines", "Son M4A"),
    ("aac", Son, "audio-lines", "Son AAC"),
    ("wma", Son, "audio-lines", "Son WMA"),
    ("aiff", Son, "audio-lines", "Son AIFF"),
    ("aif", Son, "audio-lines", "Son AIFF"),
    ("mka", Son, "audio-lines", "Son Matroska"),
    ("mid", Son, "audio-lines", "Fichier MIDI"),
    ("midi", Son, "audio-lines", "Fichier MIDI"),
    // Projets audio.
    ("als", Son, "file-music", "Ableton Live"),
    ("flp", Son, "file-music", "FL Studio"),
    ("rpp", Son, "file-music", "Reaper"),
    // Documents.
    ("pdf", Document, "file-text", "Document PDF"),
    ("txt", Document, "file-text", "Texte"),
    ("text", Document, "file-text", "Texte"),
    ("nfo", Document, "file-text", "Texte"),
    ("srt", Document, "file-text", "Sous-titres SRT"),
    ("md", Document, "file-text", "Markdown"),
    ("markdown", Document, "file-text", "Markdown"),
    ("rtf", Document, "file-text", "Texte enrichi"),
    ("doc", Document, "file-text", "Document Word"),
    ("docx", Document, "file-text", "Document Word"),
    ("docm", Document, "file-text", "Document Word à macros"),
    ("odt", Document, "file-text", "Document OpenDocument"),
    ("xls", Document, "file-spreadsheet", "Classeur Excel"),
    ("xlsx", Document, "file-spreadsheet", "Classeur Excel"),
    (
        "xlsm",
        Document,
        "file-spreadsheet",
        "Classeur Excel à macros",
    ),
    ("ods", Document, "file-spreadsheet", "Classeur OpenDocument"),
    ("csv", Document, "file-spreadsheet", "Tableau CSV"),
    ("tsv", Document, "file-spreadsheet", "Tableau TSV"),
    ("ppt", Document, "file-text", "Présentation PowerPoint"),
    ("pptx", Document, "file-text", "Présentation PowerPoint"),
    ("odp", Document, "file-text", "Présentation OpenDocument"),
    ("msg", Document, "file-text", "Message Outlook"),
    ("vsdx", Document, "file-text", "Dessin Visio"),
    ("epub", Document, "file-text", "Livre EPUB"),
    ("log", Document, "file-text", "Journal"),
    ("ttf", Document, "file-type", "Police TrueType"),
    ("otf", Document, "file-type", "Police OpenType"),
    ("ttc", Document, "file-type", "Collection de polices"),
    ("woff", Document, "file-type", "Police web WOFF"),
    ("woff2", Document, "file-type", "Police web WOFF2"),
    // Code.
    ("rs", Code, "file-code", "Rust"),
    ("py", Code, "file-code", "Python"),
    ("js", Code, "file-code", "JavaScript"),
    ("mjs", Code, "file-code", "JavaScript"),
    ("ts", Code, "file-code", "TypeScript"),
    ("jsx", Code, "file-code", "JavaScript (JSX)"),
    ("tsx", Code, "file-code", "TypeScript (TSX)"),
    ("gd", Code, "file-code", "Script GDScript"),
    ("cs", Code, "file-code", "C#"),
    ("c", Code, "file-code", "C"),
    ("cpp", Code, "file-code", "C++"),
    ("hpp", Code, "file-code", "En-tête C++"),
    ("h", Code, "file-code", "En-tête C"),
    ("java", Code, "file-code", "Java"),
    ("kt", Code, "file-code", "Kotlin"),
    ("go", Code, "file-code", "Go"),
    ("rb", Code, "file-code", "Ruby"),
    ("php", Code, "file-code", "PHP"),
    ("lua", Code, "file-code", "Lua"),
    ("swift", Code, "file-code", "Swift"),
    ("html", Code, "file-code", "Page HTML"),
    ("htm", Code, "file-code", "Page HTML"),
    ("css", Code, "file-code", "Feuille de style CSS"),
    ("scss", Code, "file-code", "Feuille de style SCSS"),
    ("slint", Code, "file-code", "Interface Slint"),
    ("sql", Code, "file-code", "SQL"),
    ("sh", Code, "file-terminal", "Script shell"),
    ("ps1", Code, "file-terminal", "Script PowerShell"),
    ("psm1", Code, "file-terminal", "Module PowerShell"),
    ("bat", Code, "file-terminal", "Script batch"),
    ("cmd", Code, "file-terminal", "Script de commandes"),
    // Configuration.
    ("json", Code, "file-json", "JSON"),
    ("toml", Code, "file-cog", "Configuration TOML"),
    ("yaml", Code, "file-cog", "Configuration YAML"),
    ("yml", Code, "file-cog", "Configuration YAML"),
    ("xml", Code, "file-cog", "XML"),
    ("ini", Code, "file-cog", "Configuration INI"),
    ("cfg", Code, "file-cog", "Configuration"),
    ("conf", Code, "file-cog", "Configuration"),
    ("env", Code, "file-cog", "Variables d'environnement"),
    ("lock", Code, "file-cog", "Fichier de verrouillage"),
    ("reg", Code, "file-cog", "Fichier du Registre"),
    // Archives.
    ("zip", Archive, "file-archive", "Archive ZIP"),
    ("7z", Archive, "file-archive", "Archive 7-Zip"),
    ("rar", Archive, "file-archive", "Archive RAR"),
    ("tar", Archive, "file-archive", "Archive TAR"),
    ("gz", Archive, "file-archive", "Archive GZ"),
    ("tgz", Archive, "file-archive", "Archive TAR.GZ"),
    ("txz", Archive, "file-archive", "Archive TAR.XZ"),
    ("xz", Archive, "file-archive", "Archive XZ"),
    ("bz2", Archive, "file-archive", "Archive BZ2"),
    ("zst", Archive, "file-archive", "Archive Zstandard"),
    ("cab", Archive, "file-archive", "Archive CAB"),
    ("jar", Archive, "file-archive", "Archive Java"),
    ("cbz", Archive, "file-archive", "Bande dessinée CBZ"),
    ("cbr", Archive, "file-archive", "Bande dessinée CBR"),
    ("cb7", Archive, "file-archive", "Bande dessinée CB7"),
    ("iso", Archive, "package", "Image disque ISO"),
    ("img", Archive, "package", "Image disque"),
    ("vhd", Archive, "package", "Disque virtuel VHD"),
    ("vhdx", Archive, "package", "Disque virtuel VHDX"),
    ("wim", Archive, "package", "Image Windows WIM"),
    ("bak", Archive, "package", "Sauvegarde"),
    // Exécutables.
    ("exe", Executable, "app-window", "Application"),
    ("msi", Executable, "app-window", "Programme d'installation"),
    ("msix", Executable, "app-window", "Paquet MSIX"),
    ("appx", Executable, "app-window", "Paquet APPX"),
    (
        "appxbundle",
        Executable,
        "app-window",
        "Lot de paquets APPX",
    ),
    ("apk", Executable, "app-window", "Application Android"),
    ("lnk", Executable, "app-window", "Raccourci"),
    ("url", Executable, "app-window", "Raccourci Internet"),
    // Jeux.
    ("pck", Jeu, "gamepad-2", "Paquet Godot"),
    ("tscn", Jeu, "gamepad-2", "Scène Godot"),
    ("tres", Jeu, "gamepad-2", "Ressource Godot"),
    ("uproject", Jeu, "gamepad-2", "Projet Unreal"),
    ("uasset", Jeu, "gamepad-2", "Ressource Unreal"),
    ("unity", Jeu, "gamepad-2", "Scène Unity"),
    ("sav", Jeu, "gamepad-2", "Sauvegarde de jeu"),
    ("esp", Jeu, "gamepad-2", "Module de jeu ESP"),
    ("esm", Jeu, "gamepad-2", "Module de jeu ESM"),
    ("nes", Jeu, "gamepad-2", "ROM NES"),
    ("sfc", Jeu, "gamepad-2", "ROM Super Nintendo"),
    ("smc", Jeu, "gamepad-2", "ROM Super Nintendo"),
    ("gb", Jeu, "gamepad-2", "ROM Game Boy"),
    ("gbc", Jeu, "gamepad-2", "ROM Game Boy Color"),
    ("gba", Jeu, "gamepad-2", "ROM Game Boy Advance"),
    ("nds", Jeu, "gamepad-2", "ROM Nintendo DS"),
    ("n64", Jeu, "gamepad-2", "ROM Nintendo 64"),
    ("z64", Jeu, "gamepad-2", "ROM Nintendo 64"),
    // Modèles 3D.
    ("blend", Modele3d, "box", "Blender"),
    ("blend1", Modele3d, "box", "Sauvegarde Blender"),
    ("fbx", Modele3d, "box", "Modèle FBX"),
    ("glb", Modele3d, "box", "Modèle glTF binaire"),
    ("gltf", Modele3d, "box", "Modèle glTF"),
    ("obj", Modele3d, "box", "Modèle OBJ"),
    ("stl", Modele3d, "box", "Modèle STL"),
    ("3mf", Modele3d, "box", "Modèle 3MF"),
    ("bbmodel", Modele3d, "box", "Blockbench"),
    ("vox", Modele3d, "box", "MagicaVoxel"),
    ("dae", Modele3d, "box", "Modèle Collada"),
    ("ply", Modele3d, "box", "Modèle PLY"),
    ("usd", Modele3d, "box", "Scène USD"),
    ("usdz", Modele3d, "box", "Scène USDZ"),
    // Autres : fichiers système.
    ("dll", Famille::Autre, "file", "Bibliothèque DLL"),
    ("sys", Famille::Autre, "file", "Fichier système"),
    ("dat", Famille::Autre, "file", "Données"),
    ("tmp", Famille::Autre, "file", "Fichier temporaire"),
];

/// Noms entiers qui priment sur l'extension, en minuscules.
const NOMS_ENTIERS: &[(&str, Famille, &str, &str)] = &[
    ("project.godot", Jeu, "gamepad-2", "Projet Godot"),
    ("dockerfile", Code, "file-code", "Dockerfile"),
    ("makefile", Code, "file-code", "Makefile"),
    ("justfile", Code, "file-code", "Justfile"),
    ("cmakelists.txt", Code, "file-code", "Projet CMake"),
    (".gitignore", Code, "file-cog", "Configuration Git"),
    (".gitattributes", Code, "file-cog", "Configuration Git"),
    (
        ".editorconfig",
        Code,
        "file-cog",
        "Configuration de l'éditeur",
    ),
];

/// Pictogrammes Lucide des familles, que [`picto_de`] peut rendre ; embarqués dans
/// `app/icones/lucide/`, et connus de `Pictos.de` dans `app/ui/pictos.slint`.
const PICTOS_FAMILLES: &[&str] = &[
    "folder",
    "image",
    "file-image",
    "film",
    "file-video",
    "audio-lines",
    "file-music",
    "file-text",
    "file-spreadsheet",
    "file-type",
    "file-code",
    "file-cog",
    "file-json",
    "file-terminal",
    "file-archive",
    "package",
    "app-window",
    "gamepad-2",
    "box",
    "file",
];

type Index = HashMap<&'static str, Entree>;

static PAR_EXTENSION: LazyLock<Index> = LazyLock::new(|| index(EXTENSIONS));
static PAR_NOM: LazyLock<Index> = LazyLock::new(|| index(NOMS_ENTIERS));

fn index(table: &[(&'static str, Famille, &'static str, &'static str)]) -> Index {
    table
        .iter()
        .map(|&(cle, f, p, n)| (cle, (f, p, n)))
        .collect()
}

/// `texte` en minuscules ASCII dans `tampon`, ou `None` s'il ne tient pas : aucune clé de la
/// table n'est plus longue, donc un texte trop long ne peut rien désigner.
fn minuscules<'a>(texte: &str, tampon: &'a mut [u8; 32]) -> Option<&'a str> {
    let octets = texte.as_bytes();
    let tampon = tampon.get_mut(..octets.len())?;
    tampon.copy_from_slice(octets);
    tampon.make_ascii_lowercase();
    std::str::from_utf8(tampon).ok()
}

/// La ligne de la table qui décrit ce fichier : par son nom entier d'abord, puis par son
/// extension (sans casse). `None` pour une extension inconnue ou l'absence d'extension.
fn entree_fichier(nom: &str) -> Option<Entree> {
    let mut tampon = [0u8; 32];
    if let Some(entiere) = minuscules(nom, &mut tampon)
        && let Some(&entree) = PAR_NOM.get(entiere)
    {
        return Some(entree);
    }
    let (_, extension) = nom.rsplit_once('.')?;
    let mut tampon = [0u8; 32];
    PAR_EXTENSION
        .get(minuscules(extension, &mut tampon)?)
        .copied()
}

/// Famille d'un élément. Un dossier est toujours un dossier, quelle que soit la fin de son nom.
pub fn famille_de(nom: &str, est_dossier: bool) -> Famille {
    if est_dossier {
        return DOSSIER.0;
    }
    entree_fichier(nom).map_or(INCONNU.0, |(famille, _, _)| famille)
}

/// Les extensions d'une famille, en minuscules : celles de la table, sans les noms entiers. Aucune pour
/// les dossiers.
pub fn extensions(famille: Famille) -> impl Iterator<Item = &'static str> {
    let lignes = EXTENSIONS.iter().filter(move |ligne| ligne.1 == famille);
    lignes.map(|ligne| ligne.0)
}

/// Nom Lucide du pictogramme d'un élément (`folder`, `image`, `file-image` pour un projet de
/// dessin…). Toujours présent dans [`pictos_des_familles`].
pub fn picto_de(nom: &str, est_dossier: bool) -> &'static str {
    if est_dossier {
        return DOSSIER.1;
    }
    entree_fichier(nom).map_or(INCONNU.1, |(_, picto, _)| picto)
}

/// Nom français du type (« Image PNG », « Dossier »…), ou `None` pour une extension inconnue.
pub fn nom_de_type(nom: &str, est_dossier: bool) -> Option<&'static str> {
    if est_dossier {
        return Some(TYPE_DOSSIER);
    }
    entree_fichier(nom).map(|(_, _, type_)| type_)
}

/// Famille dont `picto` est le pictogramme dans la table, ou `None` pour un pictogramme qui ne
/// désigne pas une famille (`folder` est celui des dossiers, `file` celui des inconnus).
pub fn famille_du_picto(picto: &str) -> Option<Famille> {
    EXTENSIONS
        .iter()
        .chain(NOMS_ENTIERS)
        .find(|&&(_, famille, p, _)| p == picto && !matches!(famille, Famille::Autre))
        .map(|&(_, famille, _, _)| famille)
}

/// Pictogrammes Lucide que [`picto_de`] peut rendre : ceux que la liste pose dans ses lignes.
pub fn pictos_des_familles() -> &'static [&'static str] {
    PICTOS_FAMILLES
}

/// Pictogrammes qu'un favori peut prendre en plus de ceux des familles.
pub fn pictos_des_favoris() -> &'static [&'static str] {
    PICTOS_FAVORIS
}

/// Le pictogramme d'un favori : celui de ses réglages s'il est embarqué (une famille ou
/// [`pictos_des_favoris`]), sinon celui d'un dossier.
pub fn picto_du_favori(picto: &str) -> &'static str {
    PICTOS_FAMILLES
        .iter()
        .chain(PICTOS_FAVORIS)
        .find(|&&p| p == picto)
        .copied()
        .unwrap_or(DOSSIER.1)
}

/// Pictogrammes Lucide que l'appli embarque (`app/icones/lucide/<nom>.svg`) : ceux des
/// familles, ceux des favoris, ceux de l'interface, puis ceux que les pages sont seules à prendre (R1228).
pub fn pictos_utilises() -> impl Iterator<Item = &'static str> {
    let listes = [PICTOS_FAMILLES, PICTOS_FAVORIS, PICTOS_INTERFACE];
    let des_pages = Picto::TOUS.iter().map(|picto| picto.nom());
    let seules = des_pages.filter(move |nom| !listes.iter().any(|liste| liste.contains(nom)));
    listes.into_iter().flatten().copied().chain(seules)
}

#[cfg(test)]
mod tests;
