//! Lire un fichier par HTTPS avec WinHTTP : le proxy et les certificats sont ceux de Windows. Rien ne part que l'adresse,
//! « Recif » et sa version : ni témoin, ni compte. Chaque renvoi vers une autre adresse passe par le même contrôle que la
//! première.

use std::ffi::c_void;
use std::io::{self, Write};
use std::ptr;
use std::time::{Duration, Instant};

use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DISABLE_AUTHENTICATION, WINHTTP_DISABLE_COOKIES,
    WINHTTP_DISABLE_REDIRECTS, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_DISABLE_FEATURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts,
};
use windows::core::{HSTRING, PCWSTR, w};

use super::Panne;

/// Le port de HTTPS, le seul.
const PORT: u16 = 443;
const RENVOIS: usize = 5;
/// Pour trouver le serveur, s'y relier, lui parler, et entre deux morceaux de sa réponse.
const DELAIS: [i32; 4] = [10_000, 15_000, 30_000, 30_000];
const MORCEAU: usize = 64 * 1024;
/// Pour toute une réponse : un serveur qui n'en finit pas ne retient pas la recherche.
const EN_TOUT: Duration = Duration::from_secs(60 * 60);

/// Une adresse `https://`, sans nom d'utilisateur ni port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adresse {
    pub hote: String,
    /// Commence par « / ».
    chemin: String,
}

impl Adresse {
    pub fn lire(texte: &str) -> Option<Self> {
        let reste = texte.strip_prefix("https://")?;
        let (hote, chemin) = reste.split_at(reste.find('/')?);
        let simple = |o: u8| o.is_ascii_alphanumeric() || matches!(o, b'-' | b'.');
        let lisible = |o: u8| o.is_ascii_graphic();
        let valable = !hote.is_empty() && hote.bytes().all(simple) && chemin.bytes().all(lisible);
        valable.then(|| Self {
            hote: hote.to_ascii_lowercase(),
            chemin: chemin.to_owned(),
        })
    }
}

/// Une poignée de WinHTTP.
struct Poignee(*mut c_void);

impl Poignee {
    fn de(brute: *mut c_void) -> Result<Self, Panne> {
        if brute.is_null() {
            Err(panne("ouvrir"))
        } else {
            Ok(Self(brute))
        }
    }
}

impl Drop for Poignee {
    fn drop(&mut self) {
        // SAFETY: rendue par WinHTTP, fermée une fois.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn panne(geste: &str) -> Panne {
    Panne::Reseau(format!("{geste}, {}", io::Error::last_os_error()))
}

pub struct Session {
    session: Poignee,
    permise: fn(&Adresse) -> bool,
}

impl Session {
    /// N'ira qu'aux adresses que veut `permise`.
    pub fn ouvrir(version: &str, permise: fn(&Adresse) -> bool) -> Result<Self, Panne> {
        let agent = HSTRING::from(format!("Recif/{version}"));
        // SAFETY: texte vivant pendant l'appel ; le proxy est celui de Windows.
        let session = unsafe {
            WinHttpOpen(
                &agent,
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        };
        let session = Poignee::de(session)?;
        let [nom, liaison, envoi, reponse] = DELAIS;
        // SAFETY: poignée vivante.
        unsafe { WinHttpSetTimeouts(session.0, nom, liaison, envoi, reponse) }
            .map_err(|_| panne("régler les délais"))?;
        Ok(Self { session, permise })
    }

    /// Verse dans `vers` ce que répond `adresse` ; en erreur dès que la réponse dépasse `au_plus` octets, ou si elle n'est pas
    /// entière.
    pub fn lire(&self, adresse: &str, au_plus: u64, vers: &mut dyn Write) -> Result<(), Panne> {
        let mut suivante = adresse.to_owned();
        for _ in 0..=RENVOIS {
            let refusee = || Panne::Reseau("une adresse qui n'est pas permise".into());
            let ici = Adresse::lire(&suivante)
                .filter(self.permise)
                .ok_or_else(refusee)?;
            let reponse = self.demander(&ici)?;
            match reponse.statut()? {
                200 => return reponse.verser(au_plus, vers),
                301 | 302 | 303 | 307 | 308 => suivante = reponse.renvoi()?,
                404 => return Err(Panne::Absent),
                statut => return Err(Panne::Reseau(format!("réponse {statut}"))),
            }
        }
        Err(Panne::Reseau("trop de renvois".into()))
    }

    fn demander(&self, adresse: &Adresse) -> Result<Reponse, Panne> {
        let (hote, chemin) = (HSTRING::from(&adresse.hote), HSTRING::from(&adresse.chemin));
        // SAFETY: poignée et textes vivants pendant l'appel.
        let liaison = Poignee::de(unsafe { WinHttpConnect(self.session.0, &hote, PORT, 0) })?;
        // SAFETY: de même ; ni version, ni page d'où l'on vient, ni types.
        let demande = Poignee::de(unsafe {
            WinHttpOpenRequest(
                liaison.0,
                w!("GET"),
                &chemin,
                PCWSTR::null(),
                PCWSTR::null(),
                ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        })?;
        let sans =
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        // SAFETY: l'option est un nombre de 32 bits.
        unsafe {
            WinHttpSetOption(
                Some(demande.0),
                WINHTTP_OPTION_DISABLE_FEATURE,
                Some(&sans.to_ne_bytes()),
            )
        }
        .map_err(|_| panne("régler la demande"))?;
        // SAFETY: demande vivante, sans en-tête ni corps.
        unsafe { WinHttpSendRequest(demande.0, None, None, 0, 0, 0) }
            .map_err(|_| panne("demander"))?;
        // SAFETY: demande envoyée.
        unsafe { WinHttpReceiveResponse(demande.0, ptr::null_mut()) }
            .map_err(|_| panne("recevoir"))?;
        Ok(Reponse {
            demande,
            _liaison: liaison,
        })
    }
}

struct Reponse {
    demande: Poignee,
    _liaison: Poignee,
}

impl Reponse {
    fn statut(&self) -> Result<u32, Panne> {
        let mut statut = 0u32;
        let mut taille = size_of::<u32>() as u32;
        // SAFETY: sortie locale de la taille annoncée.
        unsafe {
            WinHttpQueryHeaders(
                self.demande.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&raw mut statut).cast()),
                &mut taille,
                ptr::null_mut(),
            )
        }
        .map_err(|_| panne("lire la réponse"))?;
        Ok(statut)
    }

    /// Où elle renvoie : une adresse entière, comme en donne GitHub ; une autre se refusera.
    fn renvoi(&self) -> Result<String, Panne> {
        let mut texte = vec![0u16; 8 * 1024];
        let mut taille = (texte.len() * size_of::<u16>()) as u32;
        // SAFETY: tampon local de la taille annoncée, en octets.
        unsafe {
            WinHttpQueryHeaders(
                self.demande.0,
                WINHTTP_QUERY_LOCATION,
                PCWSTR::null(),
                Some(texte.as_mut_ptr().cast()),
                &mut taille,
                ptr::null_mut(),
            )
        }
        .map_err(|_| panne("lire le renvoi"))?;
        Ok(String::from_utf16_lossy(
            &texte[..taille as usize / size_of::<u16>()],
        ))
    }

    fn verser(&self, au_plus: u64, vers: &mut dyn Write) -> Result<(), Panne> {
        let debut = Instant::now();
        verser(au_plus, vers, &|| debut.elapsed(), &mut |morceau| {
            let mut lus = 0;
            // SAFETY: tampon local de la taille annoncée ; une réponse plus courte que promis est une erreur.
            unsafe {
                WinHttpReadData(
                    self.demande.0,
                    morceau.as_mut_ptr().cast(),
                    MORCEAU as u32,
                    &mut lus,
                )
            }
            .map_err(|_| panne("lire"))?;
            Ok(lus as usize)
        })
    }
}

/// Verse ce que `lire` rend, morceau par morceau, jusqu'à un morceau vide.
fn verser(
    au_plus: u64,
    vers: &mut dyn Write,
    passe: &dyn Fn() -> Duration,
    lire: &mut dyn FnMut(&mut [u8]) -> Result<usize, Panne>,
) -> Result<(), Panne> {
    let mut morceau = vec![0u8; MORCEAU];
    let mut recus = 0;
    loop {
        let lus = lire(&mut morceau)?;
        if lus == 0 {
            return Ok(());
        }
        recus += lus as u64;
        if recus > au_plus {
            return Err(Panne::Reseau("une réponse plus longue que prévu".into()));
        }
        if passe() > EN_TOUT {
            return Err(Panne::Reseau("une réponse qui n'en finit pas".into()));
        }
        vers.write_all(&morceau[..lus])
            .map_err(|erreur| Panne::Reseau(format!("écrire, {erreur}")))?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un octet de temps en temps : chaque lecture revient à l'heure, et le tout n'en finit pas.
    #[test]
    fn une_reponse_sans_fin_s_arrete() {
        let lectures = std::cell::Cell::new(0);
        let passe = || Duration::from_secs(29) * lectures.get();
        let mut lire = |morceau: &mut [u8]| {
            lectures.set(lectures.get() + 1);
            assert!(lectures.get() < 1000);
            morceau[0] = b'x';
            Ok(1)
        };
        let fin = verser(1 << 30, &mut Vec::new(), &passe, &mut lire);
        let sans_fin = Panne::Reseau("une réponse qui n'en finit pas".into());
        assert_eq!((fin, lectures.get()), (Err(sans_fin), 125));
    }

    /// Un petit fichier public, qui ne dépend de personne d'autre que des auteurs de Rust ; une adresse interdite ensuite.
    #[test]
    #[ignore = "lit un fichier public sur Internet : à lancer à la main"]
    fn un_vrai_fichier_se_lit() {
        const FICHIER: &str = "https://static.rust-lang.org/dist/channel-rust-stable-date.txt";
        let permise = |adresse: &Adresse| adresse.hote == "static.rust-lang.org";
        let session = Session::ouvrir("essai", permise).unwrap();
        let mut lu = Vec::new();
        session.lire(FICHIER, 100, &mut lu).unwrap();
        let texte = String::from_utf8(lu).unwrap();
        println!("lu : {texte:?}");
        assert!(texte.starts_with("20") && texte.len() <= 12, "{texte}");
        let trop = session.lire(FICHIER, 3, &mut Vec::new());
        assert_eq!(
            trop,
            Err(Panne::Reseau("une réponse plus longue que prévu".into()))
        );
        assert!(
            session
                .lire("https://www.rust-lang.org/", 100, &mut Vec::new())
                .is_err()
        );
        let absent = session.lire(
            "https://static.rust-lang.org/n-existe-pas",
            100,
            &mut Vec::new(),
        );
        println!("absent : {absent:?}");
        assert!(matches!(absent, Err(Panne::Reseau(_))));
    }
}
