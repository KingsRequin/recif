//! Ce qu'un essai dit à l'utilisateur hors des fenêtres de Récif : une petite ligne au-dessus de tout, qui ne prend jamais
//! le premier plan, et un message à fermer.

use std::io;

use recif_core::place::Ecran;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateFontIndirectW, DeleteObject, HFONT};
use windows::Win32::UI::HiDpi::SystemParametersInfoForDpi;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW,
    NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS, SW_SHOWNOACTIVATE, SendMessageW, SetWindowTextW,
    ShowWindow, WINDOW_STYLE, WM_SETFONT, WS_BORDER, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{HSTRING, w};

use crate::erreurs::erreur_io;

/// Sa taille, à 100 %.
const TAILLE: (i32, i32) = (460, 44);
/// `SS_CENTER | SS_CENTERIMAGE` : le texte au milieu, dans les deux sens.
const AU_MILIEU: WINDOW_STYLE = WINDOW_STYLE(0x1 | 0x200);

/// La ligne, en haut et au milieu d'un écran. Elle vit sur le fil qui la crée, dont la boucle la dessine, et disparaît
/// avec sa valeur.
pub struct Affichette {
    fenetre: HWND,
    police: HFONT,
}

impl Affichette {
    pub fn montrer(ecran: &Ecran, texte: &str) -> io::Result<Self> {
        let a_l_echelle = |px: i32| px * ecran.dpi as i32 / 96;
        let (largeur, hauteur) = (a_l_echelle(TAILLE.0), a_l_echelle(TAILLE.1));
        let gauche = (ecran.travail.gauche + ecran.travail.droite - largeur) / 2;
        // SAFETY: classe du système, chaînes vivantes pendant l'appel, ni parent ni menu.
        let fenetre = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                &HSTRING::from(texte),
                WS_POPUP | WS_BORDER | AU_MILIEU,
                gauche,
                ecran.travail.haut + a_l_echelle(12),
                largeur,
                hauteur,
                None,
                None,
                None,
                None,
            )
        }
        .map_err(erreur_io)?;
        let affichette = Self {
            fenetre,
            police: police_des_messages(ecran.dpi),
        };
        let police = WPARAM(affichette.police.0 as usize);
        // SAFETY: notre fenêtre, et une police qui vit autant qu'elle (nulle : celle du système).
        unsafe {
            SendMessageW(fenetre, WM_SETFONT, Some(police), Some(LPARAM(0)));
            let _ = ShowWindow(fenetre, SW_SHOWNOACTIVATE);
        }
        Ok(affichette)
    }

    pub fn dire(&self, texte: &str) {
        // SAFETY: notre fenêtre, sur son fil ; chaîne vivante pendant l'appel.
        let _ = unsafe { SetWindowTextW(self.fenetre, &HSTRING::from(texte)) };
    }
}

impl Drop for Affichette {
    fn drop(&mut self) {
        // SAFETY: notre fenêtre, sur son fil, puis sa police, dont plus rien ne se sert.
        unsafe {
            let _ = DestroyWindow(self.fenetre);
            let _ = DeleteObject(self.police.into());
        }
    }
}

/// Celle que l'utilisateur a choisie pour les messages de Windows ; nulle si elle ne se lit pas.
fn police_des_messages(dpi: u32) -> HFONT {
    let mut mesures = NONCLIENTMETRICSW {
        cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
        ..Default::default()
    };
    // SAFETY: structure locale, de la taille annoncée ; la police rendue est à nous.
    unsafe {
        let lues = SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS.0,
            mesures.cbSize,
            Some((&raw mut mesures).cast()),
            0,
            dpi,
        );
        match lues {
            Ok(()) => {
                let mut police = mesures.lfMessageFont;
                // Lue de loin, d'un coup d'œil.
                police.lfHeight = police.lfHeight * 4 / 3;
                CreateFontIndirectW(&police)
            }
            Err(_) => HFONT::default(),
        }
    }
}

/// Un message devant tout le reste ; rend la main quand l'utilisateur l'a fermé.
pub fn annoncer(titre: &str, texte: &str) {
    if cfg!(any(test, feature = "garde-essais")) {
        panic!("un essai n'ouvre pas de message : {titre}, {texte}");
    }
    // SAFETY: chaînes terminées par 0, vivantes pendant l'appel ; sans fenêtre mère.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(texte),
            &HSTRING::from(titre),
            MB_OK | MB_SETFOREGROUND | MB_TOPMOST,
        );
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextLengthW, IsWindow};

    use super::*;
    use crate::essais::{jamais_au_premier_plan, pomper};
    use crate::place;

    /// Pour la regarder, sur l'écran dont le milieu est le plus à gauche.
    #[test]
    #[ignore = "montre une ligne à l'écran pendant 20 s"]
    fn l_affichette_se_montre_sans_prendre_le_premier_plan() {
        let ecrans = place::ecrans().into_iter();
        let ecran = ecrans.min_by_key(|e| e.rect.gauche + e.rect.droite);
        let texte = "Essai de Win+E en cours : il reste 42 s";
        let ligne = Affichette::montrer(&ecran.unwrap(), texte).unwrap();
        let fin = Instant::now() + Duration::from_secs(20);
        while Instant::now() < fin {
            pomper();
            jamais_au_premier_plan("l'affichette");
        }
        ligne.dire("Essai");
        let fenetre = ligne.fenetre;
        // SAFETY: simple lecture.
        assert_eq!(unsafe { GetWindowTextLengthW(fenetre) }, 5);
        drop(ligne);
        // SAFETY: simple lecture.
        assert!(!unsafe { IsWindow(Some(fenetre)) }.as_bool());
        jamais_au_premier_plan("l'affichette");
    }
}
