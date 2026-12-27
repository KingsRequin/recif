//! Les polices des textes SVG (R268), chargées en mémoire au premier SVG qui peut en avoir, et
//! gardées tant que des SVG se lisent (R501, R508) : KingsRequin (dans l'exe), puis Segoe UI, Arial et Consolas lues dans
//! le dossier des polices de Windows. Segoe UI tient lieu de toute famille absente.

use std::path::PathBuf;
use std::sync::Arc;

use resvg::usvg::fontdb::Database;

use crate::reserve::Reserve;

/// KingsRequin, la police de Récif. L'appli y mesure aussi ses textes. Un `static` : une `const` serait recopiée dans
/// chaque paquet qui s'en sert.
pub static KINGSREQUIN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../app/polices/KingsRequin-Medium.ttf"
));

/// Les fichiers lus dans le dossier des polices de Windows : quatre styles de chacune.
const DE_WINDOWS: [&str; 12] = [
    "segoeui.ttf",
    "segoeuib.ttf",
    "segoeuii.ttf",
    "segoeuiz.ttf",
    "arial.ttf",
    "arialbd.ttf",
    "ariali.ttf",
    "arialbi.ttf",
    "consola.ttf",
    "consolab.ttf",
    "consolai.ttf",
    "consolaz.ttf",
];

static POLICES: Reserve<Database> = Reserve::nouvelle(charger);

/// Lâche les polices ; le prochain SVG qui a du texte les relit.
pub(crate) fn lacher() {
    POLICES.lacher();
}

/// Les lâche si aucun SVG ne se lit ; faux sinon.
pub(crate) fn lacher_si_libres() -> bool {
    POLICES.lacher_si_libre()
}

/// Les polices pour le SVG `svg` : toutes s'il contient du texte (le mot `text` dans ses octets),
/// aucune sinon (un dessin sans texte ne les charge pas).
pub(super) fn pour(svg: &[u8]) -> Arc<Database> {
    if svg.windows(4).any(|mot| mot == b"text") {
        POLICES.prendre()
    } else {
        Arc::new(Database::new())
    }
}

fn charger() -> Database {
    let mut polices = Database::new();
    polices.load_font_data(KINGSREQUIN.to_vec());
    let dossier = std::env::var_os("SystemRoot")
        .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from)
        .join("Fonts");
    for nom in DE_WINDOWS {
        // Une police absente (une édition de Windows sans elle) laisse la suivante.
        if let Ok(octets) = std::fs::read(dossier.join(nom)) {
            polices.load_font_data(octets);
        }
    }
    let defaut = super::POLICE_PAR_DEFAUT;
    polices.set_serif_family(defaut);
    polices.set_sans_serif_family(defaut);
    polices.set_cursive_family(defaut);
    polices.set_fantasy_family(defaut);
    polices.set_monospace_family("Consolas");
    polices
}
