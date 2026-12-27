//! Les options de départ de mpv (R275, R429) : ce qu'il montre, et tout ce qu'il ne doit ni lire, ni
//! écrire, ni entendre.

use std::path::Path;

/// Celles qui n'existent que si mpv est compilé avec Lua. La libmpv de Récif n'en a pas ; celle que
/// l'utilisateur mettrait à sa place peut en avoir.
pub(super) const DE_LUA: [&str; 3] = ["osc", "ytdl", "load-scripts"];

/// Les options d'une instance de vidéo (`wid` : la fenêtre enfant où elle dessine) ou de son
/// (`None`, sans aucune sortie vidéo) ; `fond` est la couleur derrière l'image, `#RRGGBB`. Les
/// nuanceurs compilés se gardent dans le dossier `cache` (R440). `muettes`, rien ne s'entend jamais.
pub(super) fn options_de_depart(
    wid: Option<isize>,
    fond: &str,
    cache: Option<&Path>,
    muettes: bool,
) -> Vec<(&'static str, String)> {
    let mut options: Vec<(&'static str, String)> = vec![
        ("config", "no".into()),
        ("terminal", "no".into()),
        ("idle", "yes".into()),
        ("keep-open", "yes".into()),
        ("hwdec", "auto-safe".into()),
        ("mute", "yes".into()),
        ("aid", "no".into()),
        ("background-color", fond.into()),
    ];
    let fixes = [
        // Ni clavier, ni souris, ni touches multimédias, ni menu de lecture de Windows.
        ("input-default-bindings", "no"),
        ("input-vo-keyboard", "no"),
        ("input-cursor", "no"),
        ("input-media-keys", "no"),
        ("media-controls", "no"),
        ("osc", "no"),
        ("osd-level", "0"),
        // Le seul lecteur de fichiers est celui de FFmpeg, choisi d'après le contenu : une liste de
        // lecture (.m3u, .cue, EDL), un raccourci ou une archive sous un nom de vidéo ne mène nulle
        // part, et un fichier n'en ouvre pas un autre, ni sur le disque ni sur le réseau.
        ("demuxer", "lavf"),
        ("access-references", "no"),
        // Ce que FFmpeg ouvrirait de lui-même (`ffconcat`, qui échappe à l'option d'avant) : aucun
        // protocole ne porte ce nom. Le fichier demandé, lui, est ouvert par mpv.
        ("demuxer-lavf-o", "protocol_whitelist=none"),
        ("load-unsafe-playlists", "no"),
        ("ordered-chapters", "no"),
        ("ytdl", "no"),
        ("load-scripts", "no"),
        // Aucun fichier voisin.
        ("autoload-files", "no"),
        ("sub-auto", "no"),
        ("audio-file-auto", "no"),
        ("cover-art-auto", "no"),
        // Une pochette n'est pas une image à lire : seule, mpv la montrerait sans fin.
        ("audio-display", "no"),
        // Rien d'autre ne s'écrit que les nuanceurs.
        ("cache-on-disk", "no"),
        ("icc-cache", "no"),
        ("resume-playback", "no"),
        ("save-position-on-quit", "no"),
        ("save-watch-history", "no"),
        // La lecture d'avance sur un partage, 200 Mio par défaut.
        ("demuxer-max-bytes", "48MiB"),
        ("demuxer-max-back-bytes", "16MiB"),
    ];
    options.extend(fixes.map(|(nom, valeur)| (nom, valeur.to_owned())));
    options.extend(match cache.and_then(Path::to_str) {
        Some(dossier) => vec![
            ("gpu-shader-cache", "yes".into()),
            ("gpu-shader-cache-dir", dossier.to_owned()),
        ],
        None => vec![("gpu-shader-cache", "no".into())],
    });
    match wid {
        Some(wid) => options.extend([("wid", wid.to_string()), ("force-window", "yes".into())]),
        None => options.extend([
            ("vo", "null".into()),
            ("vid", "no".into()),
            ("force-window", "no".into()),
        ]),
    }
    if muettes {
        options.extend([("ao", "null".into()), ("aid", "no".into())]);
    }
    options
}

/// Vrai si mpv ne doit rien faire entendre : demandé, ou compilé pour des essais.
pub(super) fn sans_son(demande: bool) -> bool {
    demande || cfg!(any(test, feature = "garde-essais"))
}
