//! Une image d'un fichier par le shell (`IShellItemImageFactory`) : sa vignette ou l'icône d'un
//! programme, dans le cache de Windows ou calculée, puis ses pixels en RGBA prémultiplié.

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HDC,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_ICONONLY,
    SIIGBF_INCACHEONLY, SIIGBF_THUMBNAILONLY,
};
use windows::core::{HRESULT, PCWSTR};

use recif_core::entree::attr;
use recif_core::noms::nom_que_windows_change;

use super::{DemandeImage, GenreImage, ImageRgba, echelle, raccourci};
use crate::com::ComSta;
use crate::liste::{attributs_du_chemin, chemin_etendu, vers_wide};

/// « Les données ne sont pas encore disponibles » (winerror.h).
const E_PENDING: HRESULT = HRESULT(0x8000_000Au32 as i32);
/// Voir [`quand_elle_arrive`].
const ATTENTE_MAX: Duration = Duration::from_secs(2);
const ENTRE_DEUX_DEMANDES: Duration = Duration::from_millis(10);

/// Garde d'un HBITMAP remis par le shell : `DeleteObject` sur toutes les sorties.
struct Bitmap(HBITMAP);

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: le bitmap nous a été remis par `GetImage` et n'est libéré qu'ici.
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}

/// Garde d'un contexte de périphérique mémoire : `DeleteDC` sur toutes les sorties.
struct Contexte(HDC);

impl Drop for Contexte {
    fn drop(&mut self) {
        // SAFETY: le contexte vient de `CreateCompatibleDC` et n'est libéré qu'ici.
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}

/// L'image d'une demande, par le shell : d'abord dans le cache de Windows (instantané), puis
/// par un calcul complet s'il le faut. Appelé sur un fil en COM STA.
pub(super) fn calculer(demande: &DemandeImage) -> Option<ImageRgba> {
    match demande.genre {
        GenreImage::Vignette => vignette(&demande.chemin, demande.taille_px),
        GenreImage::IconeProgramme => {
            let voies = [SIIGBF_ICONONLY | SIIGBF_INCACHEONLY, SIIGBF_ICONONLY];
            image_du_shell(&demande.chemin, demande.taille_px, &voies)
        }
        GenreImage::VignetteCarree => vignette_carree(&demande.chemin, demande.taille_px),
        GenreImage::GrandeIcone => {
            image_du_shell(&demande.chemin, demande.taille_px, &[SIIGBF_ICONONLY])
        }
        GenreImage::Affiche { largeur, hauteur } => affiche(&demande.chemin, (largeur, hauteur)),
        GenreImage::Jaquette { largeur, hauteur } => jaquette(&demande.chemin, (largeur, hauteur)),
        GenreImage::Entiere { largeur, hauteur } => {
            vignette_dans_sur_ce_fil(&demande.chemin, (largeur, hauteur))
        }
    }
}

/// La vignette entière de `chemin` dans un carré de `cote` pixels.
fn vignette(chemin: &Path, cote: u32) -> Option<ImageRgba> {
    vignette_par(
        cote,
        || ne_se_demande_qu_au_cache(chemin),
        |voie| image_du_shell(chemin, cote, &[voie]),
    )
}

/// Celle que rend `demander` : du cache, puis calculée. Le cache peut n'en avoir qu'une plus petite
/// (48 × 32 pour 66 demandés, quand un écran à 100 % vient d'en mettre une de 44 px) : elle se calcule
/// alors, sauf celle d'un fichier `du_nuage`, que cela téléchargerait (R396). Celle d'une petite image en
/// est là aussi, et se calcule à sa propre taille.
fn vignette_par(
    cote: u32,
    du_nuage: impl Fn() -> bool,
    demander: impl Fn(SIIGBF) -> Option<ImageRgba>,
) -> Option<ImageRgba> {
    let en_cache = demander(SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY);
    let suffit = (en_cache.as_ref()).is_some_and(|image| image.largeur.max(image.hauteur) >= cote);
    if suffit || du_nuage() {
        return en_cache;
    }
    demander(SIIGBF_THUMBNAILONLY).or(en_cache)
}

/// Le plus grand côté demandé pour couvrir un carré, en carrés : au-delà, une image très
/// allongée ne le couvre pas en largeur, plutôt que de se calculer immense.
const ALLONGEMENT_MAX: u32 = 8;

/// La vignette qui couvre un carré de `cote` pixels, rognée en son milieu. Le shell ne rend
/// qu'une vignette entière dans un carré : elle se redemande dans celui où son petit côté fait
/// `cote`. Pas d'abord par le cache seul, qui rend une autre taille (voir [`vignette_dans`]).
fn vignette_carree(chemin: &Path, cote: u32) -> Option<ImageRgba> {
    let entiere = image_du_shell(chemin, cote, &[SIIGBF_THUMBNAILONLY])?;
    let (grand, petit) = (
        entiere.largeur.max(entiere.hauteur),
        entiere.largeur.min(entiere.hauteur),
    );
    if petit != cote && ne_se_demande_qu_au_cache(chemin) {
        return remplir(&entiere, cote);
    }
    // Sous `cote`, l'image elle-même est plus petite : le shell ne l'agrandit pas.
    if petit >= cote || grand < cote {
        return Some(rogner_au_carre(entiere, cote));
    }
    // Un pixel de moins : le petit côté rendu est arrondi, la vignette couvrante le serait trop.
    let il_faut = (cote * grand)
        .div_ceil((petit - 1).max(1))
        .min(cote * ALLONGEMENT_MAX);
    let couvrante = image_du_shell(chemin, il_faut, &[SIIGBF_THUMBNAILONLY]);
    Some(rogner_au_carre(couvrante.unwrap_or(entiere), cote))
}

/// La vignette de `chemin` mise à `taille`, sans la déformer : le shell n'en rend pas de plus grande
/// que la vidéo, et le cache seul une plus petite.
fn affiche(chemin: &Path, taille: (u32, u32)) -> Option<ImageRgba> {
    let image = image_du_shell(chemin, taille.0.max(taille.1), &[SIIGBF_THUMBNAILONLY])?;
    let taille = taille_de_l_affiche((image.largeur, image.hauteur), taille);
    if taille == (image.largeur, image.hauteur) {
        return Some(image);
    }
    echelle::mettre_a(&image, taille).ok()
}

/// La taille que prend une affiche de `image` pixels dans `voulue` : `voulue` si elle en a les
/// proportions, à 2 % près (la vignette d'une vidéo est arrondie), sinon la plus grande qui y tienne.
fn taille_de_l_affiche(image: (u32, u32), voulue: (u32, u32)) -> (u32, u32) {
    let [l, h, voulue_l, voulue_h] = [image.0, image.1, voulue.0, voulue.1].map(f64::from);
    let (en_largeur, en_hauteur) = (voulue_l / l, voulue_h / h);
    if (en_largeur / en_hauteur - 1.0).abs() <= 0.02 {
        return voulue;
    }
    let echelle = en_largeur.min(en_hauteur);
    let cote = |n: f64| ((n * echelle).round() as u32).max(1);
    (cote(l), cote(h))
}

/// La vignette de `chemin` pour une jaquette de `cadre` pixels. Le shell n'en rend qu'une entière dans un carré :
/// celle qui doit déborder du cadre se redemande dans un plus grand.
fn jaquette(chemin: &Path, cadre: (u32, u32)) -> Option<ImageRgba> {
    let dans = |cote| image_du_shell(chemin, cote, &[SIIGBF_THUMBNAILONLY]);
    let voulue = |image: &ImageRgba| taille_de_la_jaquette((image.largeur, image.hauteur), cadre);
    let mut image = dans(cadre.0.max(cadre.1))?;
    let (largeur, hauteur) = voulue(&image);
    if largeur > image.largeur && hauteur > image.hauteur {
        image = dans(largeur.max(hauteur)).unwrap_or(image);
    }
    let taille = voulue(&image);
    if taille != (image.largeur, image.hauteur) {
        image = echelle::mettre_a(&image, taille).ok()?;
    }
    Some(rogner(image, cadre))
}

/// La taille que prend une image de `image` pixels pour ce `cadre` : debout, elle le couvre et peut en déborder ;
/// carrée ou couchée, elle y tient. Doublée au plus : au-delà, elle serait trop floue.
fn taille_de_la_jaquette(image: (u32, u32), cadre: (u32, u32)) -> (u32, u32) {
    /// Au-dessus, une image n'est plus debout.
    const DEBOUT: f64 = 0.9;
    let [l, h, cadre_l, cadre_h] = [image.0, image.1, cadre.0, cadre.1].map(f64::from);
    let (en_largeur, en_hauteur) = (cadre_l / l, cadre_h / h);
    let echelle = if l / h < DEBOUT {
        en_largeur.max(en_hauteur)
    } else {
        en_largeur.min(en_hauteur)
    };
    let cote = |n: f64| ((n * echelle.min(2.0)).round() as u32).max(1);
    (cote(l), cote(h))
}

/// `image`, celle que le cache avait d'un fichier du nuage, mise à la taille d'un carré de `cote`
/// pixels ; aucune si elle devrait plus que doubler : trop floue, son pictogramme dit mieux.
fn remplir(image: &ImageRgba, cote: u32) -> Option<ImageRgba> {
    let petit = image.largeur.min(image.hauteur);
    if petit * 2 < cote {
        return None;
    }
    let a_la_taille = |n: u32| (n * cote).div_ceil(petit).min(cote * ALLONGEMENT_MAX);
    let taille = (a_la_taille(image.largeur), a_la_taille(image.hauteur));
    let image = echelle::mettre_a(image, taille).ok()?;
    Some(rogner_au_carre(image, cote))
}

fn rogner_au_carre(image: ImageRgba, cote: u32) -> ImageRgba {
    rogner(image, (cote, cote))
}

/// Le milieu de `image`, de la taille de `cadre` au plus.
fn rogner(image: ImageRgba, cadre: (u32, u32)) -> ImageRgba {
    let (largeur, hauteur) = (image.largeur.min(cadre.0), image.hauteur.min(cadre.1));
    if (largeur, hauteur) == (image.largeur, image.hauteur) {
        return image;
    }
    let (x, y) = ((image.largeur - largeur) / 2, (image.hauteur - hauteur) / 2);
    let ligne = image.largeur as usize * 4;
    let (debut, longueur) = (x as usize * 4, largeur as usize * 4);
    let pixels = image
        .pixels
        .chunks_exact(ligne)
        .skip(y as usize)
        .take(hauteur as usize)
        .flat_map(|l| &l[debut..debut + longueur])
        .copied()
        .collect();
    ImageRgba {
        largeur,
        hauteur,
        pixels,
    }
}

/// La vignette de Windows de `chemin`, qui tient dans `cadre` pixels (ses proportions gardées ;
/// une petite image n'est pas agrandie), ou `None` s'il n'en donne pas. Comme le service, elle
/// appelle le shell en COM STA, l'appartement de ses gestionnaires de vignettes : sur un fil à
/// elle, que l'appelant attend, qui peut donc être en MTA, comme les ouvriers de l'aperçu
/// (R336) ; ils la montrent à la place d'une image trop lourde pour eux (R342). Depuis un fil
/// MTA, l'appel direct rendait aussi la vignette d'un PNG : le fil STA ne répare
/// rien de mesuré, il garde la règle des objets du shell pour tous les formats.
pub fn vignette_dans(chemin: &Path, cadre: (u32, u32)) -> Option<ImageRgba> {
    if cadre.0 == 0 || cadre.1 == 0 {
        return None;
    }
    let chemin = chemin.to_path_buf();
    thread::Builder::new()
        .name("recif-vignette".into())
        .spawn(move || {
            let _com = ComSta::initialiser();
            vignette_dans_sur_ce_fil(&chemin, cadre)
        })
        .ok()?
        .join()
        .ok()
        .flatten()
}

/// [`vignette_dans`], sur un fil déjà en COM STA.
///
/// Sans passer d'abord par le cache seul (`SIIGBF_INCACHEONLY`) : il rendait la vignette que la
/// liste venait d'y mettre, 32 × 16 pour 300 demandés. Demandée seulement à sa
/// taille, une photo trop lourde pour l'aperçu se calcule hors de Récif : un JPEG progressif de
/// 8 192 × 5 464, 343 ms et 147 Mo dans l'hôte `dllhost` du shell, Récif à 50 Mo.
///
/// Le shell ne prend qu'un côté, celui du carré où tient la vignette (64 × 8 demandés rendent
/// une image de 40 × 20 entière) : elle se demande au plus grand côté du cadre, puis, si elle en
/// dépasse, au côté qui l'y fait tenir.
fn vignette_dans_sur_ce_fil(chemin: &Path, (largeur, hauteur): (u32, u32)) -> Option<ImageRgba> {
    let vignette = |cote: u32| image_du_shell(chemin, cote, &[SIIGBF_THUMBNAILONLY]);
    let image = vignette(largeur.max(hauteur))?;
    if image.largeur <= largeur && image.hauteur <= hauteur {
        return Some(image);
    }
    let echelle = (f64::from(largeur) / f64::from(image.largeur))
        .min(f64::from(hauteur) / f64::from(image.hauteur));
    vignette((f64::from(image.largeur.max(image.hauteur)) * echelle).floor() as u32)
}

/// L'image de `chemin` dans un carré de `cote` pixels par le shell, demandée par chacune des
/// `voies` jusqu'à ce qu'il en rende une. Appelé sur un fil en COM STA.
///
/// Un fichier resté dans le nuage, ou un raccourci qui y mène, ne se demande qu'au cache : rien ne le télécharge (R396).
///
/// Le chemin est passé tel quel : le shell refuse le préfixe `\\?\` (E_INVALIDARG), mais lit un
/// chemin de plus de 260 caractères sans lui. Constaté sur Windows 11 (chemins longs
/// permis par `LongPathsEnabled`) : vignettes rendues à 290 et 700 caractères, y compris sur un
/// volume sans noms courts 8.3 (tests `vignette_dans_un_chemin_*`).
fn image_du_shell(chemin: &Path, cote: u32, voies: &[SIIGBF]) -> Option<ImageRgba> {
    // Le shell rendrait l'image d'un autre élément.
    if nom_que_windows_change(chemin).is_some() {
        return None;
    }
    let cote = i32::try_from(cote).ok().filter(|&c| c > 0)?;
    let taille = SIZE { cx: cote, cy: cote };
    let voies = voies_permises(voies, ne_se_demande_qu_au_cache(chemin));
    let chemin = vers_wide(chemin.as_os_str());
    // SAFETY: `chemin` est terminé par 0 et vit pendant l'appel ; sans contexte de liaison.
    let fabrique: IShellItemImageFactory =
        unsafe { SHCreateItemFromParsingName(PCWSTR(chemin.as_ptr()), None) }.ok()?;
    let bitmap = voies.into_iter().find_map(|drapeaux| {
        quand_elle_arrive(|| {
            // SAFETY: `fabrique` est une interface valide ; le HBITMAP rendu nous appartient et
            // passe aussitôt à sa garde.
            unsafe { fabrique.GetImage(taille, drapeaux) }.map(Bitmap)
        })
    })?;
    lire_pixels(&bitmap)
}

/// Ce que rend `demander`, redemandé tant que Windows répond qu'il l'extrait déjà pour un autre
/// fil (`E_PENDING`) : la liste et l'aperçu demandent la même icône en même temps, et le second
/// n'en aurait aucune (mesuré : prête en moins de 100 ms).
fn quand_elle_arrive<T>(demander: impl Fn() -> windows::core::Result<T>) -> Option<T> {
    let debut = Instant::now();
    loop {
        match demander() {
            Ok(rendu) => return Some(rendu),
            Err(e) if e.code() == E_PENDING && debut.elapsed() < ATTENTE_MAX => {
                thread::sleep(ENTRE_DEUX_DEMANDES);
            }
            Err(_) => return None,
        }
    }
}

/// Vrai si dessiner `chemin` ferait lire un fichier du nuage : lui, ou la cible du raccourci.
fn ne_se_demande_qu_au_cache(chemin: &Path) -> bool {
    attributs_du_chemin(&chemin_etendu(chemin)).is_some_and(attr::dans_le_nuage)
        || raccourci::icone_dans_le_nuage(chemin)
}

/// Les `voies` d'un fichier ; pour un fichier du nuage, le cache seul.
fn voies_permises(voies: &[SIIGBF], du_nuage: bool) -> Vec<SIIGBF> {
    if du_nuage {
        return vec![voies[0] | SIIGBF_INCACHEONLY];
    }
    voies.to_vec()
}

/// Les pixels du bitmap, en RGBA prémultiplié, de haut en bas.
fn lire_pixels(bitmap: &Bitmap) -> Option<ImageRgba> {
    let mut infos = BITMAP::default();
    // SAFETY: `infos` est un BITMAP de la taille annoncée, valide pendant l'appel.
    let lus = unsafe {
        GetObjectW(
            bitmap.0.into(),
            size_of::<BITMAP>() as i32,
            Some((&mut infos as *mut BITMAP).cast()),
        )
    };
    if lus == 0 {
        return None;
    }
    let largeur = u32::try_from(infos.bmWidth).ok().filter(|&l| l > 0)?;
    let hauteur = infos.bmHeight.unsigned_abs();
    let octets = (largeur as usize)
        .checked_mul(hauteur as usize)?
        .checked_mul(4)?;
    if octets == 0 {
        return None;
    }
    let mut entete = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: infos.bmWidth,
            // Hauteur négative : les lignes viennent de haut en bas.
            biHeight: -i32::try_from(hauteur).ok()?,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: contexte mémoire compatible avec l'écran, libéré par sa garde.
    let contexte = Contexte(unsafe { CreateCompatibleDC(None) });
    if contexte.0.is_invalid() {
        return None;
    }
    let mut bgra = vec![0u8; octets];
    // SAFETY: `bgra` contient exactement `hauteur` lignes de `largeur` pixels de 32 bits
    // (sans remplissage à 32 bits), le format que décrit `entete` ; le bitmap n'est
    // sélectionné dans aucun contexte.
    let lignes = unsafe {
        GetDIBits(
            contexte.0,
            bitmap.0,
            0,
            hauteur,
            Some(bgra.as_mut_ptr().cast()),
            &mut entete,
            DIB_RGB_COLORS,
        )
    };
    if u32::try_from(lignes).ok()? != hauteur {
        return None;
    }
    Some(ImageRgba {
        largeur,
        hauteur,
        pixels: bgra_vers_rgba_premultiplie(bgra)?,
    })
}

/// Passe des pixels BGRA (l'ordre de `GetDIBits`) en RGBA prémultiplié ; `None` pour une image
/// vide (tous les octets à 0 : un PNG entièrement transparent), que la liste remplace par le
/// pictogramme de famille au lieu d'un rectangle noir.
///
/// Windows ne dit ni si l'alpha est rempli ni s'il est prémultiplié. Si tous les alpha
/// valent 0 mais pas toutes les couleurs, l'image n'a pas de canal alpha et devient opaque ;
/// sinon, si une composante dépasse l'alpha de son pixel, l'image n'est pas prémultipliée et
/// le devient.
fn bgra_vers_rgba_premultiplie(mut octets: Vec<u8>) -> Option<Vec<u8>> {
    if octets.iter().all(|&o| o == 0) {
        return None;
    }
    let (pixels, _) = octets.as_chunks_mut::<4>();
    let sans_alpha = pixels.iter().all(|p| p[3] == 0);
    let a_premultiplier = !sans_alpha && pixels.iter().any(|p| p[0].max(p[1]).max(p[2]) > p[3]);
    for pixel in pixels {
        pixel.swap(0, 2);
        if sans_alpha {
            pixel[3] = 255;
        } else if a_premultiplier {
            let alpha = u16::from(pixel[3]);
            for composante in &mut pixel[..3] {
                // Au plus (255 × 255 + 127) / 255 = 255 : tient dans un octet.
                *composante = ((u16::from(*composante) * alpha + 127) / 255) as u8;
            }
        }
    }
    Some(octets)
}

#[cfg(test)]
mod tests;
