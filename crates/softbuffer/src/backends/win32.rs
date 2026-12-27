//! Implementation of software buffering for Windows.
//!
//! This module converts the input buffer into a bitmap and then stretches it to the window.

use crate::backend_interface::*;
use crate::{Rect, SoftBufferError};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawWindowHandle};

use std::io;
use std::marker::PhantomData;
use std::mem;
use std::num::{NonZeroI32, NonZeroU32};
use std::ptr::{self, NonNull};
use std::slice;
use std::sync::{mpsc, Mutex, OnceLock};
use std::thread;

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Gdi;

mod reprise;
pub use reprise::signaler_les_copies_ratees;

const ZERO_QUAD: Gdi::RGBQUAD = Gdi::RGBQUAD {
    rgbBlue: 0,
    rgbGreen: 0,
    rgbRed: 0,
    rgbReserved: 0,
};

#[derive(Debug)]
struct Buffer {
    dc: Gdi::HDC,
    bitmap: Gdi::HBITMAP,
    pixels: NonNull<u32>,
    width: NonZeroI32,
    height: NonZeroI32,
    presented: bool,
}

unsafe impl Send for Buffer {}

impl Drop for Buffer {
    fn drop(&mut self) {
        Allocator::get().deallocate(self.dc, self.bitmap);
    }
}

impl Buffer {
    fn new(width: NonZeroI32, height: NonZeroI32) -> Self {
        let dc = Allocator::get().allocate();
        assert!(!dc.is_null());

        // Create a new bitmap info struct.
        let bitmap_info = BitmapInfo {
            bmi_header: Gdi::BITMAPINFOHEADER {
                biSize: mem::size_of::<Gdi::BITMAPINFOHEADER>() as u32,
                biWidth: width.get(),
                biHeight: -height.get(),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: Gdi::BI_BITFIELDS,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmi_colors: [
                Gdi::RGBQUAD {
                    rgbRed: 0xff,
                    ..ZERO_QUAD
                },
                Gdi::RGBQUAD {
                    rgbGreen: 0xff,
                    ..ZERO_QUAD
                },
                Gdi::RGBQUAD {
                    rgbBlue: 0xff,
                    ..ZERO_QUAD
                },
            ],
        };

        // XXX alignment?
        // XXX better to use CreateFileMapping, and pass hSection?
        // XXX test return value?
        let mut pixels: *mut u32 = ptr::null_mut();
        let bitmap = unsafe {
            Gdi::CreateDIBSection(
                dc,
                &bitmap_info as *const BitmapInfo as *const _,
                Gdi::DIB_RGB_COLORS,
                &mut pixels as *mut *mut u32 as _,
                ptr::null_mut(),
                0,
            )
        };
        assert!(!bitmap.is_null());
        let pixels = NonNull::new(pixels).unwrap();

        unsafe {
            Gdi::SelectObject(dc, bitmap);
        }

        Self {
            dc,
            bitmap,
            width,
            height,
            pixels,
            presented: false,
        }
    }

    #[inline]
    fn pixels(&self) -> &[u32] {
        unsafe {
            slice::from_raw_parts(
                self.pixels.as_ptr(),
                i32::from(self.width) as usize * i32::from(self.height) as usize,
            )
        }
    }

    #[inline]
    fn pixels_mut(&mut self) -> &mut [u32] {
        unsafe {
            slice::from_raw_parts_mut(
                self.pixels.as_ptr(),
                i32::from(self.width) as usize * i32::from(self.height) as usize,
            )
        }
    }
}

/// The handle to a window for software buffering.
#[derive(Debug)]
pub struct Win32Impl<D: ?Sized, W> {
    /// The window handle.
    window: OnlyUsedFromOrigin<HWND>,

    /// The buffer used to hold the image.
    buffer: Option<Buffer>,

    /// The handle for the window.
    ///
    /// This should be kept alive in order to keep `window` valid.
    handle: W,

    /// The display handle.
    ///
    /// We don't use this, but other code might.
    _display: PhantomData<D>,
}

/// Un rectangle de l'image, en pixels : gauche, haut, largeur, hauteur.
type Zone = (i32, i32, i32, i32);

/// Combien de fois une image se copie au plus.
const ESSAIS: usize = 3;

/// Copie `zones` à l'écran. `copier` rend faux si la copie a pu tomber à côté, sur des pixels que personne ne
/// redessinera : toute l'image se copie alors. Faux si aucune copie n'est sûre.
fn poser(zones: &[Zone], image: Zone, mut copier: impl FnMut(&[Zone]) -> bool) -> bool {
    copier(zones) || (1..ESSAIS).any(|_| copier(slice::from_ref(&image)))
}

/// Le contexte de dessin d'une fenêtre, le temps d'une copie. Windows demande de le prendre à chaque dessin
/// et de le rendre aussitôt. Gardé, comme le fait softbuffer 0.4.8, il a été vu avec l'origine de la fenêtre
/// au lieu de celle de son client pendant un changement de la couleur d'accent : 8 pixels trop à gauche.
struct Ecran {
    fenetre: HWND,
    dc: Gdi::HDC,
}

impl Ecran {
    fn prendre(fenetre: HWND) -> Option<Self> {
        let dc = unsafe { Gdi::GetDC(fenetre) };
        (!dc.is_null()).then_some(Self { fenetre, dc })
    }

    /// Faux si l'origine du contexte n'est pas celle du client ; illisible, elle ne dit rien.
    fn en_place(&self) -> bool {
        let mut origine = POINT { x: 0, y: 0 };
        let mut client = POINT { x: 0, y: 0 };
        let lues = unsafe {
            Gdi::GetDCOrgEx(self.dc, &mut origine) != 0
                && Gdi::ClientToScreen(self.fenetre, &mut client) != 0
        };
        !lues || (origine.x, origine.y) == (client.x, client.y)
    }
}

impl Drop for Ecran {
    fn drop(&mut self) {
        unsafe {
            Gdi::ReleaseDC(self.fenetre, self.dc);
        }
    }
}

impl<D: ?Sized, W> Drop for Win32Impl<D, W> {
    fn drop(&mut self) {
        reprise::oublier(self.window.0);
    }
}

/// The Win32-compatible bitmap information.
#[repr(C)]
struct BitmapInfo {
    bmi_header: Gdi::BITMAPINFOHEADER,
    bmi_colors: [Gdi::RGBQUAD; 3],
}

impl<D: HasDisplayHandle, W: HasWindowHandle> Win32Impl<D, W> {
    fn present_with_damage(&mut self, damage: &[Rect]) -> Result<(), SoftBufferError> {
        let buffer = self.buffer.as_mut().unwrap();
        let zones = damage
            .iter()
            .copied()
            .map(|rect| {
                (|| {
                    Some((
                        i32::try_from(rect.x).ok()?,
                        i32::try_from(rect.y).ok()?,
                        i32::try_from(rect.width.get()).ok()?,
                        i32::try_from(rect.height.get()).ok()?,
                    ))
                })()
                .ok_or(SoftBufferError::DamageOutOfRange { rect })
            })
            .collect::<Result<Vec<Zone>, _>>()?;
        let image = (0, 0, buffer.width.get(), buffer.height.get());
        let fenetre = self.window.0;
        let sure = poser(&zones, image, |zones| {
            let Some(ecran) = Ecran::prendre(fenetre) else {
                return false;
            };
            let mut sure = ecran.en_place();
            for &(x, y, width, height) in zones {
                sure &= unsafe {
                    Gdi::BitBlt(ecran.dc, x, y, width, height, buffer.dc, x, y, Gdi::SRCCOPY) != 0
                };
            }
            // La copie se fait vraiment ici, avant de relire l'origine.
            unsafe { Gdi::GdiFlush() };
            sure && ecran.en_place()
        });

        // Même ratée : une fenêtre laissée à repeindre le redemanderait sans fin.
        unsafe { Gdi::ValidateRect(fenetre, ptr::null_mut()) };
        // Aucune copie sûre : l'image se refait en entier (`age` rend 0), un peu plus tard.
        buffer.presented = sure;
        reprise::copiee(fenetre, sure);

        Ok(())
    }
}

impl<D: HasDisplayHandle, W: HasWindowHandle> SurfaceInterface<D, W> for Win32Impl<D, W> {
    type Context = D;
    type Buffer<'a>
        = BufferImpl<'a, D, W>
    where
        Self: 'a;

    /// Create a new `Win32Impl` from a `Win32WindowHandle`.
    fn new(window: W, _display: &D) -> Result<Self, crate::error::InitError<W>> {
        let raw = window.window_handle()?.as_raw();
        let RawWindowHandle::Win32(handle) = raw else {
            return Err(crate::InitError::Unsupported(window));
        };

        // Get the handle to the device context.
        // SAFETY: We have confirmed that the window handle is valid.
        let hwnd = handle.hwnd.get() as HWND;

        // GetDC returns null if there is a platform error.
        if Ecran::prendre(hwnd).is_none() {
            return Err(SoftBufferError::PlatformError(
                Some("Device Context is null".into()),
                Some(Box::new(io::Error::last_os_error())),
            )
            .into());
        }

        Ok(Self {
            window: hwnd.into(),
            buffer: None,
            handle: window,
            _display: PhantomData,
        })
    }

    #[inline]
    fn window(&self) -> &W {
        &self.handle
    }

    fn resize(&mut self, width: NonZeroU32, height: NonZeroU32) -> Result<(), SoftBufferError> {
        let (width, height) = (|| {
            let width = NonZeroI32::try_from(width).ok()?;
            let height = NonZeroI32::try_from(height).ok()?;
            Some((width, height))
        })()
        .ok_or(SoftBufferError::SizeOutOfRange { width, height })?;

        if let Some(buffer) = self.buffer.as_ref() {
            if buffer.width == width && buffer.height == height {
                return Ok(());
            }
        }

        self.buffer = Some(Buffer::new(width, height));

        Ok(())
    }

    fn buffer_mut(&mut self) -> Result<BufferImpl<'_, D, W>, SoftBufferError> {
        if self.buffer.is_none() {
            panic!("Must set size of surface before calling `buffer_mut()`");
        }

        Ok(BufferImpl(self))
    }

    /// Fetch the buffer from the window.
    fn fetch(&mut self) -> Result<Vec<u32>, SoftBufferError> {
        Err(SoftBufferError::Unimplemented)
    }
}

#[derive(Debug)]
pub struct BufferImpl<'a, D, W>(&'a mut Win32Impl<D, W>);

impl<D: HasDisplayHandle, W: HasWindowHandle> BufferInterface for BufferImpl<'_, D, W> {
    fn width(&self) -> NonZeroU32 {
        self.0.buffer.as_ref().unwrap().width.try_into().unwrap()
    }

    fn height(&self) -> NonZeroU32 {
        self.0.buffer.as_ref().unwrap().height.try_into().unwrap()
    }

    #[inline]
    fn pixels(&self) -> &[u32] {
        self.0.buffer.as_ref().unwrap().pixels()
    }

    #[inline]
    fn pixels_mut(&mut self) -> &mut [u32] {
        self.0.buffer.as_mut().unwrap().pixels_mut()
    }

    fn age(&self) -> u8 {
        match self.0.buffer.as_ref() {
            Some(buffer) if buffer.presented => 1,
            _ => 0,
        }
    }

    fn present(self) -> Result<(), SoftBufferError> {
        let imp = self.0;
        let buffer = imp.buffer.as_ref().unwrap();
        imp.present_with_damage(&[Rect {
            x: 0,
            y: 0,
            // We know width/height will be non-negative
            width: buffer.width.try_into().unwrap(),
            height: buffer.height.try_into().unwrap(),
        }])
    }

    fn present_with_damage(self, damage: &[Rect]) -> Result<(), SoftBufferError> {
        let imp = self.0;
        imp.present_with_damage(damage)
    }
}

/// Allocator for device contexts.
///
/// Device contexts can only be allocated or freed on the thread that originated them.
/// So we spawn a thread specifically for allocating and freeing device contexts.
/// This is the interface to that thread.
struct Allocator {
    /// The channel for sending commands.
    sender: Mutex<mpsc::Sender<Command>>,
}

impl Allocator {
    /// Get the global instance of the allocator.
    fn get() -> &'static Allocator {
        static ALLOCATOR: OnceLock<Allocator> = OnceLock::new();
        ALLOCATOR.get_or_init(|| {
            let (sender, receiver) = mpsc::channel::<Command>();

            // Create a thread responsible for DC handling.
            thread::Builder::new()
                .name(concat!("softbuffer_", env!("CARGO_PKG_VERSION"), "_dc_allocator").into())
                .spawn(move || {
                    while let Ok(command) = receiver.recv() {
                        command.handle();
                    }
                })
                .expect("failed to spawn the DC allocator thread");

            Allocator {
                sender: Mutex::new(sender),
            }
        })
    }

    /// Send a command to the allocator thread.
    fn send_command(&self, cmd: Command) {
        self.sender.lock().unwrap().send(cmd).unwrap();
    }

    /// Allocate a new device context.
    fn allocate(&self) -> Gdi::HDC {
        let (callback, waiter) = mpsc::sync_channel(1);

        // Send command to the allocator.
        self.send_command(Command::Allocate { callback });

        // Wait for the response back.
        waiter.recv().unwrap()
    }

    /// Deallocate a device context, then the bitmap selected into it.
    fn deallocate(&self, dc: Gdi::HDC, bitmap: Gdi::HBITMAP) {
        self.send_command(Command::Deallocate(dc, bitmap));
    }
}

/// Commands to be sent to the allocator.
enum Command {
    /// Allocate a new device context using `GetCompatibleDc`.
    Allocate {
        /// Send back the device context.
        callback: mpsc::SyncSender<Gdi::HDC>,
    },

    /// Deallocate a device context, then the bitmap selected into it.
    Deallocate(Gdi::HDC, Gdi::HBITMAP),
}

unsafe impl Send for Command {}

impl Command {
    /// Handle this command.
    ///
    /// This should be called on the allocator thread.
    fn handle(self) {
        match self {
            Self::Allocate { callback } => {
                // Allocate a DC, compatible with the screen, and send it back.
                let dc = unsafe { Gdi::CreateCompatibleDC(ptr::null_mut()) };
                callback.send(dc).ok();
            }

            Self::Deallocate(dc, bitmap) => {
                // Dans cet ordre : une image encore choisie dans un contexte ne se supprime pas.
                unsafe {
                    Gdi::DeleteDC(dc);
                    Gdi::DeleteObject(bitmap);
                }
            }
        }
    }
}

#[derive(Debug)]
struct OnlyUsedFromOrigin<T>(T);
unsafe impl<T> Send for OnlyUsedFromOrigin<T> {}

impl<T> From<T> for OnlyUsedFromOrigin<T> {
    fn from(t: T) -> Self {
        Self(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: Zone = (0, 0, 1398, 849);
    const ZONES: [Zone; 2] = [(603, 60, 400, 30), (1000, 100, 390, 700)];

    /// Les zones de chaque copie, `justes` disant lesquelles tombent en place ; puis ce que rend [`poser`].
    fn copies(justes: &[bool]) -> (Vec<Vec<Zone>>, bool) {
        let mut faites = Vec::new();
        let sure = poser(&ZONES, IMAGE, |zones| {
            faites.push(zones.to_vec());
            justes[faites.len() - 1]
        });
        (faites, sure)
    }

    #[test]
    fn en_place_seul_ce_qui_change_se_copie() {
        assert_eq!(copies(&[true]), (vec![ZONES.to_vec()], true));
    }

    #[test]
    fn une_copie_tombee_a_cote_se_recouvre_de_toute_l_image() {
        let toute = vec![IMAGE];
        assert_eq!(
            copies(&[false, true]),
            (vec![ZONES.to_vec(), toute.clone()], true)
        );
        assert_eq!(
            copies(&[false, false, false]),
            (vec![ZONES.to_vec(), toute.clone(), toute], false)
        );
    }

    use raw_window_handle::{DisplayHandle, WindowsDisplayHandle};
    use raw_window_handle::{HandleError, Win32WindowHandle, WindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_OVERLAPPEDWINDOW,
    };

    /// Une fenêtre avec son cadre, jamais montrée ni activée.
    #[derive(Debug)]
    struct Cachee(HWND);

    impl Cachee {
        fn nouvelle() -> Self {
            let classe: Vec<u16> = "STATIC\0".encode_utf16().collect();
            // SAFETY: une classe de Windows, sans parent ni paramètre.
            let fenetre = unsafe {
                CreateWindowExW(
                    WS_EX_NOACTIVATE,
                    classe.as_ptr(),
                    ptr::null(),
                    WS_OVERLAPPEDWINDOW,
                    120,
                    140,
                    400,
                    300,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null(),
                )
            };
            assert!(!fenetre.is_null());
            Self(fenetre)
        }
    }

    impl Drop for Cachee {
        fn drop(&mut self) {
            // SAFETY: créée par ce fil.
            unsafe { DestroyWindow(self.0) };
        }
    }

    impl HasWindowHandle for &Cachee {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let fenetre = std::num::NonZeroIsize::new(self.0 as isize).unwrap();
            // SAFETY: la fenêtre vit autant que `self`.
            Ok(unsafe { WindowHandle::borrow_raw(Win32WindowHandle::new(fenetre).into()) })
        }
    }

    struct Bureau;

    impl HasDisplayHandle for Bureau {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            // SAFETY: rien à tenir.
            Ok(unsafe { DisplayHandle::borrow_raw(WindowsDisplayHandle::new().into()) })
        }
    }

    fn surface(fenetre: &Cachee) -> Win32Impl<Bureau, &Cachee> {
        let mut surface = Win32Impl::new(fenetre, &Bureau).ok().unwrap();
        let cote = |n| NonZeroU32::new(n).unwrap();
        surface.resize(cote(300), cote(200)).unwrap();
        surface
    }

    #[test]
    fn l_origine_d_une_fenetre_jamais_montree_est_juste() {
        let fenetre = Cachee::nouvelle();
        assert!(Ecran::prendre(fenetre.0).unwrap().en_place());
        // Celle du cadre, celle d'un contexte resté faux, ne l'est pas.
        // SAFETY: rendu par `Ecran`.
        let dc = unsafe { Gdi::GetWindowDC(fenetre.0) };
        assert!(!Ecran {
            fenetre: fenetre.0,
            dc
        }
        .en_place());
        let mut surface = surface(&fenetre);
        surface.buffer_mut().unwrap().present().unwrap();
        assert_eq!(surface.buffer_mut().unwrap().age(), 1);
        assert_eq!(reprise::essais::redessins(fenetre.0), 0);
    }

    #[test]
    fn une_image_mal_copiee_se_redessine_plus_tard_un_nombre_borne_de_fois() {
        let fenetre = Cachee::nouvelle();
        let mut surface = surface(&fenetre);
        // Sans contexte source, `BitBlt` échoue.
        let source = mem::replace(&mut surface.buffer.as_mut().unwrap().dc, ptr::null_mut());
        surface.buffer_mut().unwrap().present().unwrap();
        assert_eq!(
            surface.buffer_mut().unwrap().age(),
            0,
            "à refaire en entier"
        );
        assert_eq!(
            reprise::essais::redessins(fenetre.0),
            reprise::essais::AU_PLUS
        );
        // Toujours ratée : plus rien ne se redemande.
        surface.buffer_mut().unwrap().present().unwrap();
        surface.buffer_mut().unwrap().present().unwrap();
        assert_eq!(reprise::essais::redessins(fenetre.0), 0);
        // Réussie : le compte repart, et la minuterie d'un échec s'arrête à la réussite suivante.
        surface.buffer.as_mut().unwrap().dc = source;
        surface.buffer_mut().unwrap().present().unwrap();
        assert_eq!(surface.buffer_mut().unwrap().age(), 1);
        surface.buffer.as_mut().unwrap().dc = ptr::null_mut();
        surface.buffer_mut().unwrap().present().unwrap();
        surface.buffer.as_mut().unwrap().dc = source;
        surface.buffer_mut().unwrap().present().unwrap();
        assert_eq!(reprise::essais::redessins(fenetre.0), 0);
        // Lâchée sur un échec, la surface ne laisse pas de minuterie.
        surface.buffer.as_mut().unwrap().dc = ptr::null_mut();
        surface.buffer_mut().unwrap().present().unwrap();
        surface.buffer.as_mut().unwrap().dc = source;
        drop(surface);
        assert_eq!(reprise::essais::redessins(fenetre.0), 0);
    }

    #[test]
    fn cachee_ou_reduite_les_redessins_ne_se_comptent_pas() {
        let fenetre = Cachee::nouvelle();
        let mut surface = surface(&fenetre);
        let source = mem::replace(&mut surface.buffer.as_mut().unwrap().dc, ptr::null_mut());
        surface.buffer_mut().unwrap().present().unwrap();
        for _ in 0..5 {
            assert!(reprise::essais::sonner(fenetre.0));
        }
        // La minuterie s'arrête : rien ne tourne derrière une fenêtre que personne ne voit.
        reprise::essais::montrer(false);
        assert!(reprise::essais::sonner(fenetre.0));
        assert!(!reprise::essais::sonner(fenetre.0));
        // Remontrée, Windows la fait redessiner ; ratée encore, elle a tous ses redessins.
        reprise::essais::montrer(true);
        surface.buffer_mut().unwrap().present().unwrap();
        assert_eq!(
            reprise::essais::redessins(fenetre.0),
            reprise::essais::AU_PLUS
        );
        surface.buffer.as_mut().unwrap().dc = source;
    }

    #[test]
    fn sans_minuterie_l_echec_suivant_en_redemande_une() {
        // Une fenêtre qui n'existe pas : Windows refuse la minuterie.
        let absente = usize::MAX as HWND;
        reprise::copiee(absente, false);
        assert!(!reprise::essais::est_ratee(absente));
    }

    #[test]
    fn sans_contexte_l_image_reste_a_refaire() {
        let fenetre = Cachee::nouvelle();
        let mut surface = surface(&fenetre);
        // Une fenêtre qui n'existe plus : `GetDC` ne rend rien.
        let vraie = mem::replace(&mut surface.window, OnlyUsedFromOrigin(usize::MAX as HWND));
        surface.buffer_mut().unwrap().present().unwrap();
        assert_eq!(surface.buffer_mut().unwrap().age(), 0);
        surface.window = vraie;
    }
}
