//! Essais de ce paquet seulement : des réglages posés le temps d'un `lancer` sur le fil de
//! l'essai, puis reportés par `lancer` sur le fil de l'opération. Hors de `cfg(test)`, rien de
//! tout cela n'existe, et `Options` n'en sait rien (R125).
//!
//! - Ce que fait un conflit, sans fenêtre. Par défaut, il renomme (`FOF_RENAMEONCOLLISION`) ;
//!   un essai peut demander la fusion des dossiers (« Oui pour tout ») ou de garder le plus
//!   récent (`FOFX_KEEPNEWERFILE`, qui fait ignorer un fichier plus ancien), comme dans les
//!   boîtes de Windows.
//! - Un arrêt demandé au milieu du travail, sans dépendre de la vitesse du disque.
//! - Une panique provoquée à un endroit donné du moteur, pour vérifier qu'une fin est toujours
//!   rendue (R135).
//! - Ce qu'un autre programme ferait entre deux passes d'un renommage en lot.

use std::cell::{Cell, RefCell};

use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOF_RENAMEONCOLLISION, FOFX_ADDUNDORECORD, FOFX_KEEPNEWERFILE,
};

use super::Annulation;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Conflit {
    #[default]
    Renommer,
    Fusionner,
    GarderLePlusRecent,
    /// Comme la vraie appli, questions comprises, sauf que le Ctrl+Z de l'explorateur n'en sait rien.
    Demander,
}

impl Conflit {
    pub(crate) fn appliquer(self, drapeaux: FILEOPERATION_FLAGS) -> FILEOPERATION_FLAGS {
        let sans_renommage = FILEOPERATION_FLAGS(drapeaux.0 & !FOF_RENAMEONCOLLISION.0);
        match self {
            Self::Renommer => drapeaux,
            Self::Fusionner => sans_renommage,
            Self::GarderLePlusRecent => sans_renommage | FOFX_KEEPNEWERFILE,
            Self::Demander => FILEOPERATION_FLAGS(drapeaux.0 & !FOFX_ADDUNDORECORD.0),
        }
    }
}

/// L'endroit du moteur où un essai le fait paniquer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Endroit {
    /// Sur le fil de l'opération, hors de tout événement de Windows : juste avant
    /// `PerformOperations`, le puits abonné.
    AvantLOperation,
    /// Dans un événement de Windows : au début de `PostCopyItem`.
    DansPostCopyItem,
}

/// Une panique provoquée par un essai, avec un message qui n'appartient qu'à lui : les
/// incidents sont communs à tout le processus d'essai.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Panique {
    pub(crate) ici: Endroit,
    pub(crate) message: &'static str,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reglages {
    pub(crate) conflit: Conflit,
    pub(crate) panique: Option<Panique>,
    /// L'arrêt est demandé dès que Windows dit avoir dépassé ce pourcentage du travail.
    pub(crate) arreter_au_dela: Option<u64>,
    /// L'arrêt est demandé dès que Windows a dit la fin d'autant d'éléments demandés.
    pub(crate) arreter_apres: Option<usize>,
    /// Un renommage en lot se met en file à l'envers : l'ordre d'une même opération ne compte pas.
    pub(crate) a_l_envers: bool,
}

const DEFAUT: Reglages = Reglages {
    conflit: Conflit::Renommer,
    panique: None,
    arreter_au_dela: None,
    arreter_apres: None,
    a_l_envers: false,
};

thread_local! {
    static REGLAGES: Cell<Reglages> = const { Cell::new(DEFAUT) };
}

/// Où en est la passe d'un renommage en lot, comptée de 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Moment {
    /// Avant que Récif ne regarde quels noms sont libres pour elle.
    AvantDeVoir(usize),
    /// Avant de laisser un répit à ceux qui n'ont pas pu finir.
    Repit(usize),
    /// Mise en file, juste avant que Windows ne la mène.
    AvantDAgir(usize),
}

type AuMoment = Box<dyn FnMut(Moment)>;

thread_local! {
    static AU_MOMENT: RefCell<Option<AuMoment>> = const { RefCell::new(None) };
}

/// Fait `f` à chaque [`Moment`] des lots de ce fil, qui n'en mène pas d'autre ensuite.
pub(crate) fn a_chaque_moment(f: AuMoment) {
    AU_MOMENT.set(Some(f));
}

pub(super) fn au_moment(quand: Moment) {
    AU_MOMENT.with_borrow_mut(|f| {
        if let Some(f) = f {
            f(quand);
        }
    });
}

/// Les réglages de ce fil.
pub(super) fn lire() -> Reglages {
    REGLAGES.with(Cell::get)
}

/// Reporte `reglages` sur le fil de l'opération.
pub(super) fn poser(reglages: Reglages) {
    REGLAGES.with(|r| r.set(reglages));
}

/// Pose `reglages` sur ce fil, puis remet le défaut, même après une panique.
pub(crate) fn pendant<T>(reglages: Reglages, f: impl FnOnce() -> T) -> T {
    struct Remise;
    impl Drop for Remise {
        fn drop(&mut self) {
            poser(DEFAUT);
        }
    }
    poser(reglages);
    let _remise = Remise;
    f()
}

/// Windows en est à `fait` sur `total`, ni au début ni à la fin : lève `annulation` si les réglages de
/// ce fil le demandent.
pub(super) fn arreter_en_copiant(annulation: &Annulation, fait: u32, total: u32) {
    if lire()
        .arreter_au_dela
        .is_some_and(|part| u64::from(fait) * 100 > part * u64::from(total))
    {
        annulation.annuler();
    }
}

/// Windows vient de dire la fin du `faits`-ième élément : lève `annulation` si c'est là que les réglages
/// de ce fil le demandent.
pub(super) fn arreter_entre_deux(annulation: &Annulation, faits: usize) {
    if lire().arreter_apres == Some(faits) {
        annulation.annuler();
    }
}

/// Panique, avec le message de l'essai, si les réglages de ce fil le demandent `ici`.
pub(super) fn paniquer_si(ici: Endroit) {
    if let Some(panique) = lire().panique
        && panique.ici == ici
    {
        panic!("{}", panique.message);
    }
}

#[cfg(test)]
mod essais {
    use windows::Win32::UI::Shell::FOF_NO_UI;

    use super::*;

    #[test]
    fn chaque_conflit_retouche_les_drapeaux() {
        let essai = FOF_NO_UI | FOF_RENAMEONCOLLISION;
        assert_eq!(Conflit::Renommer.appliquer(essai), essai);
        assert_eq!(Conflit::Fusionner.appliquer(essai), FOF_NO_UI);
        assert_eq!(
            Conflit::GarderLePlusRecent.appliquer(essai),
            FOF_NO_UI | FOFX_KEEPNEWERFILE
        );
    }

    #[test]
    fn reglages_le_temps_de_pendant_meme_apres_une_panique() {
        let fusion = Reglages {
            conflit: Conflit::Fusionner,
            panique: Some(Panique {
                ici: Endroit::AvantLOperation,
                message: "réglages d'essai 2d8b",
            }),
            ..Reglages::default()
        };
        let charge = std::panic::catch_unwind(|| {
            pendant(fusion, || {
                assert_eq!(lire(), fusion);
                paniquer_si(Endroit::DansPostCopyItem);
                paniquer_si(Endroit::AvantLOperation);
                unreachable!("la panique demandée est partie");
            })
        })
        .unwrap_err();
        assert_eq!(
            charge.downcast_ref::<String>().unwrap(),
            "réglages d'essai 2d8b"
        );
        assert_eq!(lire(), Reglages::default());
        // Sans réglage, rien ne panique.
        paniquer_si(Endroit::AvantLOperation);
    }
}
