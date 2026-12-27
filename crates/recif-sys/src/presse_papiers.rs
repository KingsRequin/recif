//! Le vrai presse-papiers de l'utilisateur, par OLE, compatible avec l'explorateur dans les deux
//! sens : Récif y pose ses fichiers copiés ou coupés (un objet en mémoire, voir `donnees`), et
//! colle ceux d'une autre appli.
//!
//! Aucun test automatique n'appelle ces fonctions : l'utilisateur se sert de son presse-papiers
//! pendant les tests. La construction et la lecture des formats se testent sur un objet en
//! mémoire (`donnees`) ; le vrai presse-papiers, par des essais `#[ignore]` lancés à la main.
//!
//! Les fils :
//! - [`poser`], [`a_des_fichiers`], [`a_du_distant`], [`vider_le_notre`], [`le_notre_y_est`] et [`garder_apres_la_sortie`] se font sur
//!   le fil de l'interface (exceptions admises par R78 : un objet en mémoire, aucune lecture).
//!   `poser` y initialise OLE pour la vie du fil (R110) : nos fichiers restent sur le
//!   presse-papiers tant que ce fil vit ;
//! - [`lire_fichiers`], [`lire_ailleurs`] et [`collage_fait`] se font sur un ouvrier de l'appelant, jamais sur le
//!   fil de l'interface : la source est peut-être une autre appli, lente ou figée. Elles y
//!   initialisent OLE le temps de leur travail (R109).

use std::cell::RefCell;
use std::ffi::c_void;
use std::io;
use std::path::PathBuf;

use windows::Win32::Foundation::S_OK;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;
use windows::Win32::System::Ole::{CF_HDROP, OleFlushClipboard, OleGetClipboard, OleSetClipboard};
use windows_core::{HRESULT, Interface};

use crate::com::{OleSta, ole_pour_le_fil};
use crate::donnees::{
    self, ErreurPressePapiers, Fichiers, erreur_du_presse_papiers, marquer_le_collage,
};
use crate::erreurs::{erreur_io, message_de_windows};
use crate::incidents::signaler;

// `OleIsCurrentClipboard` brut : celui de `windows` rend `Ok` pour S_FALSE (« pas le nôtre »)
// comme pour S_OK.
windows_core::link!("ole32.dll" "system" fn OleIsCurrentClipboard(pdataobj: *mut c_void) -> HRESULT);

thread_local! {
    /// Le dernier objet posé par ce fil (celui de l'interface), pour [`le_notre_y_est`].
    static POSE: RefCell<Option<IDataObject>> = const { RefCell::new(None) };
}

/// OLE initialisé sur le fil de l'interface tant que la garde vit. Prise au début de la vie de
/// l'appli, avant que winit ou Slint ne touchent à COM sur ce fil (un fil passé en MTA ne pourrait
/// plus servir le presse-papiers ni le glisser-déposer), et lâchée à la toute fin, après
/// [`garder_apres_la_sortie`] (`OleUninitialize`). [`poser`] initialise aussi OLE pour la vie du
/// fil (R110) : les deux se cumulent.
pub struct OleDeLInterface {
    _ole: OleSta,
}

impl OleDeLInterface {
    /// Rend une erreur si le fil est déjà en MTA : le presse-papiers n'y marchera pas.
    pub fn initialiser() -> io::Result<Self> {
        OleSta::initialiser()
            .map(|ole| Self { _ole: ole })
            .map_err(erreur_io)
    }
}

/// Pose `donnees` sur le presse-papiers (`OleSetClipboard`), sur le fil de l'interface : l'objet
/// est en mémoire, et Windows n'en lit les formats qu'à la demande d'une autre appli. OLE est
/// initialisé sur ce fil au premier appel, pour toute sa vie. L'objet est gardé pour
/// [`le_notre_y_est`] et [`garder_apres_la_sortie`].
pub fn poser(donnees: IDataObject) -> Result<(), ErreurPressePapiers> {
    let erreur = |e: windows_core::Error| erreur_du_presse_papiers(e.code());
    ole_pour_le_fil().map_err(erreur)?;
    // SAFETY: objet valide ; OLE est initialisé sur ce fil.
    unsafe { OleSetClipboard(&donnees) }.map_err(erreur)?;
    POSE.with(|pose| pose.replace(Some(donnees)));
    Ok(())
}

/// Vrai si le presse-papiers annonce des fichiers (`CF_HDROP`), sans rien y lire.
pub fn a_des_fichiers() -> bool {
    // SAFETY: simple question, qui n'ouvre pas le presse-papiers.
    unsafe { IsClipboardFormatAvailable(u32::from(CF_HDROP.0)) }.is_ok()
}

/// Vrai si le presse-papiers annonce des éléments d'un lieu distant, sans rien y lire.
pub fn a_du_distant() -> bool {
    // SAFETY: simple question, qui n'ouvre pas le presse-papiers.
    donnees::numero_d_ailleurs()
        .is_some_and(|numero| unsafe { IsClipboardFormatAvailable(u32::from(numero)) }.is_ok())
}

/// Les octets du format des lieux distants ; `None` sans lui.
///
/// **Bloquant**, comme [`lire_fichiers`].
pub fn lire_ailleurs() -> Result<Option<Vec<u8>>, ErreurPressePapiers> {
    let erreur = |e: windows_core::Error| erreur_du_presse_papiers(e.code());
    let _ole = OleSta::initialiser().map_err(erreur)?;
    // SAFETY: OLE est initialisé sur ce fil ; l'objet rendu est rendu avant `_ole`.
    let donnees = unsafe { OleGetClipboard() }.map_err(erreur)?;
    donnees::lire_ailleurs(&donnees)
}

/// Vide le presse-papiers s'il porte encore ce que [`poser`] y a mis, sur le fil de l'interface.
pub fn vider_le_notre() {
    if le_notre_y_est() {
        // SAFETY: OLE est initialisé sur ce fil, qui a posé l'objet ; sans objet, le presse-papiers est vidé.
        if let Err(e) = unsafe { OleSetClipboard(None::<&IDataObject>) } {
            signaler(format_args!(
                "Presse-papiers : ce qui était coupé n'a pas pu en sortir : {}",
                message_de_windows(e.code())
            ));
        }
    }
}

/// Les fichiers du presse-papiers, quelle que soit l'appli qui les a posés.
///
/// **Bloquant** : la lecture passe par l'objet de l'appli source, qui peut être lente ou figée, et
/// rien ne borne son attente. Ne s'appelle que depuis un ouvrier dont le résultat peut être
/// abandonné (R109), jamais sur le fil de l'interface. OLE y est initialisé le temps de la
/// lecture.
pub fn lire_fichiers() -> Result<Option<Fichiers>, ErreurPressePapiers> {
    let erreur = |e: windows_core::Error| erreur_du_presse_papiers(e.code());
    let _ole = OleSta::initialiser().map_err(erreur)?;
    // SAFETY: OLE est initialisé sur ce fil ; l'objet rendu est rendu avant `_ole`.
    let donnees = unsafe { OleGetClipboard() }.map_err(erreur)?;
    donnees::lire_fichiers(&donnees)
}

/// Après le collage des fichiers `chemins` (tels que [`lire_fichiers`] les a rendus : l'appelant
/// garde la liste collée), le dit à leur source comme l'explorateur (voir
/// `donnees::marquer_le_collage`) ; après un couper-coller, vide le presse-papiers
/// (`OleSetClipboard(None)`), dont les anciens chemins n'existent plus (R51). Rien n'est fait si le
/// presse-papiers ne porte plus ces fichiers-là, de la même sorte (R107).
///
/// **Bloquant**, comme [`lire_fichiers`] : la source peut être figée. Ne s'appelle que depuis un
/// ouvrier dont le résultat peut être abandonné (R109), jamais sur le fil de l'interface.
pub fn collage_fait(chemins: &[PathBuf], coupes: bool) -> io::Result<()> {
    let _ole = OleSta::initialiser().map_err(erreur_io)?;
    // SAFETY: OLE est initialisé sur ce fil ; l'objet rendu est rendu avant `_ole`.
    let donnees = unsafe { OleGetClipboard() }.map_err(erreur_io)?;
    if marquer_le_collage(&donnees, chemins, coupes)? {
        // SAFETY: OLE est initialisé sur ce fil ; sans objet, le presse-papiers est vidé.
        unsafe { OleSetClipboard(None::<&IDataObject>) }.map_err(erreur_io)?;
    }
    Ok(())
}

/// Vrai si l'objet gardé par [`poser`] est encore celui du presse-papiers (`OleIsCurrentClipboard`)
/// ; faux s'il n'y en a pas. Sur le fil de l'interface, celui de `poser`.
pub fn le_notre_y_est() -> bool {
    POSE.with(|pose| {
        pose.borrow().as_ref().is_some_and(|donnees| {
            // SAFETY: objet valide pendant l'appel ; simple comparaison.
            unsafe { OleIsCurrentClipboard(donnees.as_raw()) == S_OK }
        })
    })
}

/// À la sortie de Récif, sur le fil de l'interface : si nos fichiers sont encore sur le
/// presse-papiers, OLE en rend tous les formats (`OleFlushClipboard`) pour qu'ils y restent après
/// la fin du processus. Un échec est signalé.
pub fn garder_apres_la_sortie() {
    if le_notre_y_est() {
        // SAFETY: OLE est initialisé sur ce fil, qui a posé l'objet.
        if let Err(e) = unsafe { OleFlushClipboard() } {
            signaler(format_args!(
                "Presse-papiers : les fichiers copiés n'ont pas pu y rester après la sortie : {}",
                message_de_windows(e.code())
            ));
        }
    }
    POSE.with(RefCell::take);
}

#[cfg(test)]
mod tests {
    //! Le vrai presse-papiers de l'utilisateur : ces essais sont `#[ignore]` et se lancent à la
    //! main, quand personne ne s'en sert :
    //! `cargo test -p recif-sys -j 1 --lib -- --ignored vrai_`

    use std::os::windows::io::AsRawHandle;
    use std::path::PathBuf;
    use std::thread::{self, JoinHandle};

    use recif_core::depot::EffetsDepot;
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
        TranslateMessage,
    };

    use super::*;
    use crate::donnees::{FormatEffet, donnees_de_fichiers, lire_effet};

    /// Attend la fin de `fil` en pompant les messages de ce fil-ci, qui a posé l'objet : OLE peut
    /// lui demander de rendre un format, ou de lâcher le presse-papiers.
    fn attendre_en_pompant<T>(fil: JoinHandle<T>) -> T {
        let poignee = [HANDLE(fil.as_raw_handle())];
        loop {
            // SAFETY: poignée du fil, valide tant que `fil` vit.
            let reveil =
                unsafe { MsgWaitForMultipleObjects(Some(&poignee), false, 30_000, QS_ALLINPUT) };
            if reveil == WAIT_OBJECT_0 {
                return fil.join().unwrap();
            }
            assert_eq!(reveil.0, WAIT_OBJECT_0.0 + 1, "fil bloqué : rien en 30 s");
            let mut message = MSG::default();
            // SAFETY: file de messages de ce fil.
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                // SAFETY: message tout juste retiré de la file de ce fil.
                unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
    }

    fn chemins() -> Vec<PathBuf> {
        vec![
            PathBuf::from(r"C:\essai récif\a.txt"),
            PathBuf::from(r"D:\autre dossier\b"),
        ]
    }

    /// Ne laisse rien de l'essai sur le presse-papiers de l'utilisateur.
    fn ranger() {
        if le_notre_y_est() {
            // SAFETY: OLE est initialisé sur ce fil, qui a posé l'objet.
            unsafe { OleSetClipboard(None::<&IDataObject>) }.unwrap();
        }
        POSE.with(RefCell::take);
    }

    #[test]
    #[ignore = "touche au vrai presse-papiers de l'utilisateur : à lancer à la main"]
    fn vrai_presse_papiers_aller_retour() {
        // Sans OLE préparé ici : `poser` l'initialise lui-même, comme sur le fil de l'interface.
        poser(donnees_de_fichiers(&chemins(), EffetsDepot::DEPLACEMENT)).unwrap();
        let le_notre = le_notre_y_est();
        let annonce = a_des_fichiers();
        let lus = attendre_en_pompant(thread::spawn(lire_fichiers));
        ranger();
        assert!(le_notre, "l'objet posé est celui du presse-papiers");
        assert!(annonce, "le presse-papiers annonce des fichiers");
        assert_eq!(
            lus,
            Ok(Some(Fichiers {
                chemins: chemins(),
                coupes: true,
                d_ailleurs: false
            }))
        );
    }

    #[test]
    #[ignore = "touche au vrai presse-papiers de l'utilisateur : à lancer à la main"]
    fn vrai_couper_coller_vide_le_presse_papiers() {
        let donnees = donnees_de_fichiers(&chemins(), EffetsDepot::DEPLACEMENT);
        poser(donnees.clone()).unwrap();
        let fait = attendre_en_pompant(thread::spawn(|| collage_fait(&chemins(), true)));
        let encore = le_notre_y_est();
        ranger();
        fait.unwrap();
        assert!(!encore, "vidé après le couper-coller");
        assert_eq!(
            lire_effet(&donnees, FormatEffet::CollageReussi),
            Some(EffetsDepot::DEPLACEMENT)
        );
        assert_eq!(
            lire_effet(&donnees, FormatEffet::Accompli),
            Some(EffetsDepot::AUCUN)
        );
    }
}
