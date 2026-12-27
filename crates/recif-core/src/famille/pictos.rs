//! Les pictogrammes embarqués qui ne sont à aucune famille.

/// Pictogrammes qu'un favori peut prendre en plus de ceux des familles ; embarqués dans
/// `app/icones/lucide/`, et connus de `PictosFavoris.de` dans `app/ui/barre-laterale.slint`.
pub(super) const PICTOS_FAVORIS: &[&str] = &["monitor", "download"];

/// Pictogrammes Lucide de l'interface, embarqués dans `app/icones/lucide/`.
pub(super) const PICTOS_INTERFACE: &[&str] = &[
    "arrow-left",
    "arrow-right",
    "arrow-up",
    "chevron-right",
    "chevron-down",
    "chevron-up",
    "ellipsis",
    "folder-open",
    "pencil",
    "search",
    "square-terminal",
    "bot",
    "plus",
    "x",
    "minus",
    "square",
    "copy",
    "panel-left",
    "settings",
    "hard-drive",
    "folder-kanban",
    "list",
    "layout-grid",
    "align-justify",
    "image-plus",
    "check",
    // Les lieux distants.
    "server",
    "smartphone",
    // Les actions (barre du bas, menus) et leurs avis.
    "folder-plus",
    "folder-search",
    "scissors",
    "clipboard-paste",
    "text-cursor-input",
    "trash-2",
    "eraser",
    "history",
    "archive-restore",
    "bookmark-minus",
    "bookmark-plus",
    "eye",
    "eye-off",
    "save",
    "undo-2",
    "rotate-cw",
    "file-plus",
    "clipboard-copy",
    // Les outils.
    "replace",
    "package-open",
    "tag",
    "copy-check",
    "info",
    "external-link",
    "terminal",
    "code",
    "triangle-alert",
    "circle-alert",
    // L'aperçu : sa bascule (à droite ou en bas) et la vue en grand.
    "panel-right",
    "panel-bottom",
    "maximize-2",
    "chevron-left",
    // Le double panneau : sa bascule, le panneau du haut dans l'aperçu, et le pont, dont chaque
    // flèche a ses quatre sens (le moteur logiciel ne tourne pas une image).
    "columns-2",
    "panel-top",
    "arrow-down",
    "arrow-right-to-line",
    "arrow-left-to-line",
    "arrow-down-to-line",
    "arrow-up-to-line",
    "git-compare-arrows",
    "folder-tree",
    "arrow-left-right",
    "arrow-down-up",
    // Les options d'affichage.
    "sliders-horizontal",
    // La barre d'une vidéo.
    "play",
    "pause",
    "volume-x",
    "volume-2",
    // La branche d'un projet, sur sa fiche.
    "git-branch",
    // Les conteneurs d'un serveur.
    "container",
    // Les raccourcis, dans les réglages.
    "keyboard",
];
