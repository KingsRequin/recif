//! Les choix de l'utilisateur sur le lien avec Windows, chacun à un seul endroit. La porte les dit
//! aux scripts (`recif-porte.exe --choix`).

/// « Ouvrir dans Claude Code » et « Ouvrir dans Codex » au premier niveau du clic droit, par un paquet chacun ; les clés
/// simples servent de repli. Lesquels des deux se montrent, l'utilisateur le dit dans la page de réglages
/// ([`crate::reglages`]).
pub const ASSISTANTS_AU_PREMIER_NIVEAU: bool = true;

/// La première installation allume « Ouvrir les dossiers de Windows dans Récif ». Les suivantes n'y touchent pas.
pub const ALLUME_A_L_INSTALLATION: bool = false;

/// Où s'ouvre un dossier qu'une autre appli demande.
pub const DOSSIER_D_AILLEURS: DossierDAilleurs = DossierDAilleurs::Onglet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DossierDAilleurs {
    /// Dans un nouvel onglet de la dernière fenêtre utilisée ; sans fenêtre montrée, dans une fenêtre.
    Onglet,
    /// Toujours dans une nouvelle fenêtre.
    Fenetre,
}

/// Récif écoute le clavier pour Win+E, et lui seul, tant que le réglage « Win+E ouvre Récif » est allumé, ce qu'il est au
/// départ. L'ouverture des dossiers n'y est pour rien. À `false`, aucune touche n'est
/// écoutée, quel que soit le réglage.
pub const WIN_E_PAR_CROCHET: bool = true;

/// Ce qu'ouvre Win+E, sur le dossier de démarrage.
pub const WIN_E_OUVRE: DossierDAilleurs = DossierDAilleurs::Fenetre;

/// Une ligne « NOM=oui » ou « NOM=non » par choix que lisent les scripts (`ConvertFrom-StringData`).
pub fn lignes() -> String {
    [
        ("ASSISTANTS_AU_PREMIER_NIVEAU", ASSISTANTS_AU_PREMIER_NIVEAU),
        ("ALLUME_A_L_INSTALLATION", ALLUME_A_L_INSTALLATION),
    ]
    .map(|(nom, choix)| format!("{nom}={}\n", if choix { "oui" } else { "non" }))
    .concat()
}
