//! Un modèle en texte, ligne après ligne, sans jamais en tenir plus d'une.

use std::io::{ErrorKind, Read, Seek, SeekFrom};

use super::TEXTE_MAX;
use crate::Echec;
use crate::source::{Source, TAMPON};

/// Une ligne au plus : un polygone de cent mille sommets y tient.
const LIGNE_MAX: usize = 1 << 20;

pub(super) struct Lignes {
    source: Source,
    tampon: Vec<u8>,
    /// Ce qui n'est pas encore lu du tampon.
    debut: usize,
    ligne: Vec<u8>,
    /// Une ligne finie par « \ » continue sur la suivante.
    se_prolongent: bool,
}

impl Lignes {
    /// Les lignes de `source`, depuis son début.
    pub fn de(mut source: Source, se_prolongent: bool) -> Result<Self, Echec> {
        if source.longueur() > TEXTE_MAX {
            return Err(Echec::TropGros);
        }
        source
            .seek(SeekFrom::Start(0))
            .map_err(|_| Echec::Illisible)?;
        Ok(Self {
            source,
            tampon: Vec::with_capacity(TAMPON),
            debut: 0,
            ligne: Vec::new(),
            se_prolongent,
        })
    }

    /// Lit la suite du fichier ; faux à sa fin.
    fn remplir(&mut self) -> Result<bool, Echec> {
        self.tampon.resize(TAMPON, 0);
        self.debut = 0;
        let lus = loop {
            match self.source.read(&mut self.tampon) {
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                lus => break lus.map_err(|_| Echec::Illisible)?,
            }
        };
        self.tampon.truncate(lus);
        Ok(lus > 0)
    }

    /// La ligne suivante, sans sa fin (`\n`, `\r\n` ou `\r`) ; elle peut être vide.
    pub fn suivante(&mut self) -> Result<Option<&[u8]>, Echec> {
        self.ligne.clear();
        loop {
            if self.debut == self.tampon.len() && !self.remplir()? {
                return Ok((!self.ligne.is_empty()).then_some(&self.ligne));
            }
            let reste = &self.tampon[self.debut..];
            let fin = reste.iter().position(|&o| o == b'\n' || o == b'\r');
            let prise = &reste[..fin.unwrap_or(reste.len())];
            if self.ligne.len() + prise.len() > LIGNE_MAX {
                return Err(Echec::TropGros);
            }
            self.ligne.extend_from_slice(prise);
            self.debut += prise.len() + usize::from(fin.is_some());
            if fin.is_none() {
                continue;
            }
            if self.se_prolongent && self.ligne.last() == Some(&b'\\') {
                *self.ligne.last_mut().expect("elle a une fin") = b' ';
                // Le « \n » d'un « \r\n » n'est pas la ligne suivante.
                if reste.get(prise.len()) == Some(&b'\r') {
                    if self.debut == self.tampon.len() && !self.remplir()? {
                        return Ok(Some(&self.ligne));
                    }
                    self.debut += usize::from(self.tampon[self.debut] == b'\n');
                }
                continue;
            }
            return Ok(Some(&self.ligne));
        }
    }
}

/// Les mots de `ligne`.
pub(super) fn mots(ligne: &[u8]) -> impl Iterator<Item = &[u8]> {
    ligne
        .split(u8::is_ascii_whitespace)
        .filter(|mot| !mot.is_empty())
}

/// Les trois premiers nombres de `mots` ; ce qui manque ou ne se lit pas n'est pas un nombre (`NAN`),
/// et le sommet se perd.
pub(super) fn point<'a>(mut mots: impl Iterator<Item = &'a [u8]>) -> [f64; 3] {
    [(); 3].map(|()| mots.next().and_then(reel).unwrap_or(f64::NAN))
}

pub(super) fn reel(mot: &[u8]) -> Option<f64> {
    std::str::from_utf8(mot).ok()?.trim().parse().ok()
}

/// Les `combien` premiers octets de `source`, ou tous si elle est plus courte ; la lecture reprend juste
/// après.
pub(super) fn debut(source: &mut Source, combien: usize) -> Result<Vec<u8>, Echec> {
    let mut octets = Vec::with_capacity(combien);
    let lus = source
        .by_ref()
        .take(combien as u64)
        .read_to_end(&mut octets);
    lus.map_err(|_| Echec::Illisible)?;
    Ok(octets)
}

/// Vrai si `debut` ne peut pas être celui d'un texte.
pub(super) fn est_binaire(debut: &[u8]) -> bool {
    debut.contains(&0)
}
