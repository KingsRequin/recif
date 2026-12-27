//! Un document dans la fenêtre enfant : son gestionnaire, du premier appel au dernier.

use std::ffi::c_void;
use std::path::Path;
use std::time::Duration;

use windows::Win32::Foundation::{
    COLORREF, HWND, RECT, REGDB_E_CLASSNOTREG, RPC_E_CALL_CANCELED, S_FALSE,
};
use windows::Win32::System::Com::{
    CLSCTX, CLSCTX_ACTIVATE_64_BIT_SERVER, CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER,
    CoCreateInstance, CoGetClassObject, IClassFactory, STGM_READ, STGM_SHARE_DENY_NONE,
};
use windows::Win32::System::Ole::IObjectWithSite;
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithFile, IInitializeWithStream};
use windows::Win32::UI::Shell::{
    IInitializeWithItem, IPreviewHandler, IPreviewHandlerFrame, IPreviewHandlerFrame_Impl,
    IPreviewHandlerVisuals, IShellItem, PREVIEWHANDLERFRAMEINFO, SHCreateItemFromParsingName,
    SHCreateStreamOnFileEx,
};
use windows::Win32::UI::WindowsAndMessaging::MSG;
use windows::core::{Error, GUID, HRESULT, HSTRING, Interface, implement};

use super::garde::{Garde, Programme};
use super::processus::maintenant;
use super::registre::Service;
use super::serveurs::{self, Monte};
use super::{Dire, RectPx, Teintes, hotes, registre, touches};

/// Ce que le document suivant laisse à un programme pour finir : un Word congédié met 2,5 s.
const DEPART: Duration = Duration::from_secs(4);

/// `RPC_S_CALL_CANCELLED` : l'autre façon dont COM dit qu'un appel a été annulé.
pub(super) const APPEL_ANNULE: HRESULT = HRESULT::from_win32(1818);

/// Le document à montrer, et où.
pub(super) struct Commande<'a> {
    pub chemin: &'a Path,
    pub hwnd: isize,
    pub rect: RectPx,
    pub teintes: Teintes,
}

/// Un document montré ; lâché, il s'en va, et son fichier avec lui.
pub(super) struct Montage {
    gestionnaire: IPreviewHandler,
    pub hwnd: isize,
    /// L'hôte de Windows qui le sert, s'il en a un : coincé, même quand le document s'en va, il s'arrête.
    pub hote: Option<Programme>,
    _monte: Monte,
}

impl Montage {
    /// Montre le document de `commande` par le gestionnaire `clsid`. Ses appels peuvent durer : `garde`
    /// veille, et sait quel programme les sert.
    pub fn nouveau(
        clsid: GUID,
        commande: &Commande,
        garde: &Garde,
        dire: &Dire,
    ) -> windows::core::Result<Self> {
        let service = registre::service_de(&clsid);
        let programme = service.as_ref().map(|service| {
            let (nom, depuis, hote_dans) = match service {
                Service::Programme(nom) => {
                    serveurs::attendre_le_depart(nom, DEPART);
                    (nom, maintenant(), None)
                }
                Service::Hote(nom) => {
                    hotes::attendre_le_depart(nom, DEPART);
                    (nom, hotes::demander(nom, maintenant()), Some(commande.hwnd))
                }
            };
            Programme {
                nom: nom.clone(),
                depuis,
                hote_dans,
            }
        });
        garde.servi_par(programme.clone());
        // Inscrit d'abord : une autre fenêtre ne congédie pas ce qui va le servir.
        let monte = Monte::nouveau(programme.as_ref(), commande.hwnd, dire);
        let gestionnaire = creer_gestionnaire(clsid, service.as_ref())?;
        // Dès maintenant, tout échec retire ce qui est fait.
        let montage = Self {
            gestionnaire,
            hwnd: commande.hwnd,
            hote: programme.clone().filter(|p| p.hote_dans.is_some()),
            _monte: monte,
        };
        if let Some(programme) = &programme {
            serveurs::reperer(programme);
        }
        let pose = montage.poser(commande, dire);
        if let (Err(_), Some(programme)) = (&pose, &programme) {
            serveurs::un_document_a_echoue(&programme.nom);
        }
        if let Some(hote) = &montage.hote {
            hotes::reperer(hote);
        }
        pose.map(|()| montage)
    }

    fn poser(&self, commande: &Commande, dire: &Dire) -> windows::core::Result<()> {
        let gestionnaire = &self.gestionnaire;
        if let Ok(site) = gestionnaire.cast::<IObjectWithSite>() {
            let cadre: IPreviewHandlerFrame = Cadre {
                dire: Dire::clone(dire),
            }
            .into();
            // SAFETY: interface vivante ; le gestionnaire compte sa propre référence.
            unsafe { site.SetSite(&cadre) }?;
        }
        ouvrir(gestionnaire, commande.chemin)?;
        let rect = dans_l_enfant(commande.rect);
        // SAFETY: rectangle local ; la fenêtre vit jusqu'à `Libere`.
        unsafe { gestionnaire.SetWindow(HWND(commande.hwnd as *mut c_void), &rect) }?;
        self.teindre(commande.teintes);
        // SAFETY: interface vivante.
        unsafe { gestionnaire.DoPreview() }
    }

    /// Lui propose ces couleurs : libre à lui de garder les siennes.
    pub fn teindre(&self, teintes: Teintes) {
        if let Ok(vue) = self.gestionnaire.cast::<IPreviewHandlerVisuals>() {
            // SAFETY: interface vivante ; des valeurs seulement.
            unsafe {
                let _ = vue.SetBackgroundColor(couleur(teintes.fond));
                let _ = vue.SetTextColor(couleur(teintes.texte));
            }
        }
    }

    pub fn deplacer(&self, rect: RectPx) {
        // SAFETY: rectangle local ; interface vivante. Un refus laisse la place d'avant.
        let _ = unsafe { self.gestionnaire.SetRect(&dans_l_enfant(rect)) };
    }
}

impl Drop for Montage {
    fn drop(&mut self) {
        // SAFETY: interface vivante, rendue juste après ; son programme a pu mourir, tant pis.
        unsafe {
            let _ = self.gestionnaire.Unload();
            if let Ok(site) = self.gestionnaire.cast::<IObjectWithSite>() {
                let _ = site.SetSite(None);
            }
        }
    }
}

/// Où créer un gestionnaire, dans l'ordre, selon ce qui le sert. Celui qui a un programme ou un hôte ne se
/// charge jamais dans Récif : coincé, il y resterait.
pub(super) fn contextes(service: Option<&Service>) -> &'static [CLSCTX] {
    match service {
        Some(Service::Programme(_)) => &[CLSCTX_LOCAL_SERVER],
        // Le registre veut un hôte de 32 bits pour les messages d'Outlook ; leur DLL y échoue quand Office est
        // de 64 bits.
        Some(Service::Hote(_)) => &[
            CLSCTX_LOCAL_SERVER,
            CLSCTX(CLSCTX_LOCAL_SERVER.0 | CLSCTX_ACTIVATE_64_BIT_SERVER.0),
        ],
        None => &[CLSCTX_LOCAL_SERVER, CLSCTX_INPROC_SERVER],
    }
}

/// Le gestionnaire `clsid`, dans le premier de ses [`contextes`] qui répond.
pub(super) fn creer_gestionnaire(
    clsid: GUID,
    service: Option<&Service>,
) -> windows::core::Result<IPreviewHandler> {
    #[cfg(any(test, feature = "garde-essais"))]
    assert!(
        std::env::var_os("RECIF_ESSAI_REEL").is_some_and(|v| v == "1"),
        "un essai lancerait un vrai gestionnaire d'aperçu : {clsid:?}"
    );
    essayer(contextes(service), |contexte| match service {
        Some(Service::Hote(_)) => creer_dans_un_hote(&clsid, contexte),
        // SAFETY: CLSID local ; COM rend une interface comptée.
        _ => unsafe { CoCreateInstance(&clsid, None, contexte) },
    })
}

/// Crée le gestionnaire en tenant la fabrique de son hôte. Sans elle, celui des messages finissait une fois sur
/// trois pendant les 0,25 s où il charge Outlook, et rendait un objet déjà perdu (`E_NOINTERFACE`) : déduit de
/// ces mesures, rien ne le retenait.
fn creer_dans_un_hote(clsid: &GUID, contexte: CLSCTX) -> windows::core::Result<IPreviewHandler> {
    // SAFETY: CLSID local ; interfaces comptées, vivantes pendant les appels.
    unsafe {
        let fabrique: IClassFactory = CoGetClassObject(clsid, contexte, None)?;
        fabrique.CreateInstance(None)
    }
}

/// Le premier de ces `contextes` où `creer` réussit. Annulé par la garde, on en reste là : le suivant se
/// coincerait à son tour.
pub(super) fn essayer<T>(
    contextes: &[CLSCTX],
    mut creer: impl FnMut(CLSCTX) -> windows::core::Result<T>,
) -> windows::core::Result<T> {
    let mut rendu = Err(REGDB_E_CLASSNOTREG.into());
    for contexte in contextes {
        rendu = creer(*contexte);
        let annule = |e: &Error| [RPC_E_CALL_CANCELED, APPEL_ANNULE].contains(&e.code());
        if rendu.as_ref().err().is_none_or(annule) {
            break;
        }
    }
    rendu
}

/// Donne `chemin` au gestionnaire, en lecture seule : par un flux que Récif ouvre, sinon par son nom
/// (Word, Excel et PowerPoint ne prennent que celui-ci).
fn ouvrir(gestionnaire: &IPreviewHandler, chemin: &Path) -> windows::core::Result<()> {
    let nom = HSTRING::from(chemin);
    let lecture = STGM_READ.0;
    // SAFETY: chaîne et interfaces locales, vivantes pendant les appels.
    unsafe {
        if let Ok(par_flux) = gestionnaire.cast::<IInitializeWithStream>() {
            let partage = (STGM_READ | STGM_SHARE_DENY_NONE).0;
            let flux = SHCreateStreamOnFileEx(&nom, partage, 0, false, None)?;
            if par_flux.Initialize(&flux, lecture).is_ok() {
                return Ok(());
            }
        }
        if let Ok(par_nom) = gestionnaire.cast::<IInitializeWithFile>() {
            return par_nom.Initialize(&nom, lecture);
        }
        let par_element = gestionnaire.cast::<IInitializeWithItem>()?;
        let element: IShellItem = SHCreateItemFromParsingName(&nom, None)?;
        par_element.Initialize(&element, lecture)
    }
}

fn dans_l_enfant((x, y, largeur, hauteur): RectPx) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + largeur,
        bottom: y + hauteur,
    }
}

/// `0xRRVVBB`, tel que GDI le veut.
fn couleur(teinte: u32) -> COLORREF {
    let [_, rouge, vert, bleu] = teinte.to_be_bytes();
    COLORREF(u32::from_le_bytes([rouge, vert, bleu, 0]))
}

/// Le site donné au gestionnaire : il lui rend les touches de Récif. Non agile : il vit et meurt sur le
/// fil « recif-office ».
#[implement(IPreviewHandlerFrame, Agile = false)]
struct Cadre {
    dire: Dire,
}

impl IPreviewHandlerFrame_Impl for Cadre_Impl {
    /// Aucune table d'accélérateurs : chaque touche passe par `TranslateAccelerator`.
    fn GetWindowContext(&self) -> windows::core::Result<PREVIEWHANDLERFRAMEINFO> {
        Ok(PREVIEWHANDLERFRAMEINFO::default())
    }

    fn TranslateAccelerator(&self, message: *const MSG) -> windows::core::Result<()> {
        let pas_pour_nous = || Error::from_hresult(S_FALSE);
        // SAFETY: nul, ou le message que le gestionnaire tient pendant l'appel.
        let message = unsafe { message.as_ref() }.ok_or_else(pas_pour_nous)?;
        let evenement = touches::de_recif(message).ok_or_else(pas_pour_nous)?;
        // Tenue, elle reste prise à Récif, sans rien refaire.
        if !touches::repetee(message) {
            (self.dire)(evenement);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
    use windows::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;

    use super::*;

    #[test]
    fn une_touche_tenue_ne_part_qu_une_fois() {
        let recus = Arc::new(Mutex::new(Vec::new()));
        let copie = recus.clone();
        let dire: Dire = Arc::new(move |evenement| copie.lock().unwrap().push(evenement));
        let cadre: IPreviewHandlerFrame = Cadre { dire }.into();
        // Le bit 30 : elle était déjà enfoncée.
        for deja in [0, 1 << 30, 1 << 30] {
            let message = MSG {
                message: WM_KEYDOWN,
                wParam: WPARAM(VK_ESCAPE.0.into()),
                lParam: LPARAM(1 | deja),
                ..Default::default()
            };
            // SAFETY: un message local, tenu pendant l'appel. Répétée, elle reste prise à Récif.
            unsafe { cadre.TranslateAccelerator(&message) }.unwrap();
        }
        assert_eq!(recus.lock().unwrap().len(), 1);
    }
}
