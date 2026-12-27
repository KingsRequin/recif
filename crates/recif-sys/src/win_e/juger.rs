//! Ce qu'on fait d'un événement de la touche E. Rien ici ne lit Windows ni ne retient quoi que ce soit.

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sens {
    /// Un appui, ou sa répétition : Windows ne les distingue pas.
    Appui,
    Relachement,
}

/// Un événement de la touche E ; les autres touches ne viennent pas jusqu'ici.
#[derive(Clone, Copy)]
pub(super) struct Evenement {
    pub(super) sens: Sens,
    /// Le E tenu a été avalé à son appui.
    pub(super) avale: bool,
}

/// Les touches tenues avant l'événement.
#[derive(Clone, Copy, Default)]
pub(super) struct Modificateurs {
    pub(super) windows: bool,
    pub(super) ctrl: bool,
    pub(super) maj: bool,
    pub(super) alt: bool,
    /// E elle-même, pour Windows : son appui est passé, et celui-ci en est la répétition.
    pub(super) e: bool,
}

/// L'appli au premier plan.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Devant {
    Ordinaire,
    /// Win+E y est pour l'autre PC.
    BureauADistance,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Verdict {
    /// La touche suit son cours.
    Laisser,
    /// Un Win+E : l'avaler et ouvrir Récif.
    Prendre,
    /// La répétition d'un E avalé.
    Avaler,
    /// Le relâchement d'un E avalé : l'avaler, puis l'oublier.
    Finir,
}

/// Un appui qui commence un Win+E, sans autre touche. L'appli de devant ne se lit que dans ce cas.
pub(super) fn est_win_e(e: Evenement, m: Modificateurs) -> bool {
    e.sens == Sens::Appui && !e.avale && m.windows && !(m.ctrl || m.maj || m.alt || m.e)
}

/// Un E avalé à l'appui l'est jusqu'au bout, quoi que disent alors les autres touches ; un E passé à l'appui passe
/// jusqu'au bout. Une seule exception : si Windows voit tenu un E avalé (une fenêtre d'administrateur en a reçu les
/// répétitions, hors de la vue du crochet), il doit en voir aussi le relâchement.
pub(super) fn juger(e: Evenement, m: Modificateurs, devant: Devant) -> Verdict {
    match e.sens {
        _ if m.e => Verdict::Laisser,
        Sens::Appui if e.avale => Verdict::Avaler,
        Sens::Relachement if e.avale => Verdict::Finir,
        Sens::Appui if est_win_e(e, m) && devant == Devant::Ordinaire => Verdict::Prendre,
        _ => Verdict::Laisser,
    }
}

/// Les programmes de bureau à distance : Bureau à distance de Windows, AnyDesk, RustDesk, TeamViewer.
const A_DISTANCE: [&str; 4] = ["mstsc.exe", "anydesk.exe", "rustdesk.exe", "teamviewer.exe"];

/// L'appli de devant, d'après le chemin de son exe, vide s'il n'a pas pu se lire.
pub(super) fn devant(exe: &[u16]) -> Devant {
    let debut = exe.iter().rposition(|u| *u == u16::from(b'\\'));
    let nom = &exe[debut.map_or(0, |place| place + 1)..];
    let est = |connu: &str| {
        nom.len() == connu.len()
            && (nom.iter().zip(connu.bytes()))
                .all(|(u, c)| u8::try_from(*u).is_ok_and(|u| u.eq_ignore_ascii_case(&c)))
    };
    if A_DISTANCE.into_iter().any(est) {
        Devant::BureauADistance
    } else {
        Devant::Ordinaire
    }
}

/// Au-delà, un événement est en retard : Windows va retirer un crochet si lent, ou vient de le faire.
const RETARD_MS: i32 = 200;

/// `heure` est celle de l'événement, `maintenant` l'horloge dont elle vient : des millisecondes depuis le démarrage du
/// PC, qui repartent de zéro tous les 49,7 jours. Un événement « du futur » n'est pas en retard.
pub(super) fn en_retard(heure: u32, maintenant: u32) -> bool {
    maintenant.wrapping_sub(heure).cast_signed() > RETARD_MS
}
