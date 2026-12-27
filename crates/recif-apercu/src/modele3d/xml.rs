//! Les balises d'un XML, l'une après l'autre, sans arbre : celui d'un 3MF de deux millions de triangles
//! prendrait plus d'un gigaoctet. Le texte entre les balises est passé ; une DTD est refusée.

use std::io::{BufRead, BufReader, Read};

use crate::Echec;

/// Ce qui se garde d'une balise, et de chaque valeur de ses attributs : la peinture d'un triangle
/// (`paint_color`) peut être bien plus longue, et ne sert pas.
const BALISE_MAX: usize = 64 << 10;
const VALEUR_MAX: usize = 4 << 10;

pub(super) struct Balises<R> {
    flux: BufReader<R>,
    balise: Vec<u8>,
}

/// Ce qui suit un « < ».
enum Suite {
    Balise,
    /// Un commentaire, un texte brut ou une instruction, à passer jusqu'à ces octets puis « > ».
    Jusqu(&'static [u8]),
}

impl<R: Read> Balises<R> {
    pub fn de(flux: R) -> Self {
        Self {
            flux: BufReader::with_capacity(64 << 10, flux),
            balise: Vec::new(),
        }
    }

    pub fn flux(&self) -> &R {
        self.flux.get_ref()
    }

    /// La balise suivante, ou `None` à la fin.
    pub fn suivante(&mut self) -> Result<Option<Balise<'_>>, Echec> {
        loop {
            self.flux.skip_until(b'<').map_err(|_| Echec::Illisible)?;
            if self.a_la_fin()? {
                return Ok(None);
            }
            match self.lire()? {
                Suite::Balise => return Ok(Some(Balise(&self.balise))),
                Suite::Jusqu(fin) => self.passer(fin)?,
            }
        }
    }

    fn a_la_fin(&mut self) -> Result<bool, Echec> {
        let reste = self.flux.fill_buf().map_err(|_| Echec::Illisible)?;
        Ok(reste.is_empty())
    }

    /// Donne les octets suivants à `suivre`, jusqu'au premier dont il rend quelque chose.
    fn chercher<T>(
        &mut self,
        mut suivre: impl FnMut(&mut Vec<u8>, u8) -> Option<Result<T, Echec>>,
    ) -> Result<T, Echec> {
        loop {
            let octets = self.flux.fill_buf().map_err(|_| Echec::Illisible)?;
            if octets.is_empty() {
                return Err(Echec::Illisible);
            }
            for (i, &octet) in octets.iter().enumerate() {
                if let Some(trouve) = suivre(&mut self.balise, octet) {
                    self.flux.consume(i + 1);
                    return trouve;
                }
            }
            let lus = octets.len();
            self.flux.consume(lus);
        }
    }

    /// Lit une balise, son « > » compris ; ou s'arrête dès qu'il est clair que ce n'en est pas une.
    fn lire(&mut self) -> Result<Suite, Echec> {
        self.balise.clear();
        // Le guillemet qui finira la valeur en cours, où un « > » ne finit rien, et sa longueur.
        let mut valeur: Option<(u8, usize)> = None;
        self.chercher(|balise, octet| {
            if let Some((guillemet, longueur)) = &mut valeur {
                if octet == *guillemet {
                    valeur = None;
                } else if *longueur == VALEUR_MAX {
                    return None;
                } else {
                    *longueur += 1;
                }
            } else if octet == b'>' {
                // Une DTD, ou ce qui n'a pas de sens.
                let refusee = balise.starts_with(b"!");
                return Some(if refusee {
                    Err(Echec::Illisible)
                } else {
                    Ok(Suite::Balise)
                });
            } else if octet == b'"' || octet == b'\'' {
                valeur = Some((octet, 0));
            }
            if balise.len() == BALISE_MAX {
                return Some(Err(Echec::TropGros));
            }
            balise.push(octet);
            match &balise[..] {
                b"!--" => Some(Ok(Suite::Jusqu(b"--"))),
                b"![CDATA[" => Some(Ok(Suite::Jusqu(b"]]"))),
                b"?" => Some(Ok(Suite::Jusqu(b"?"))),
                _ => None,
            }
        })
    }

    /// Passe ce qui finit par `fin` puis « > ». Seuls ses derniers octets se gardent.
    fn passer(&mut self, fin: &[u8]) -> Result<(), Echec> {
        self.balise.clear();
        self.chercher(|derniers, octet| {
            if octet == b'>' && derniers == fin {
                return Some(Ok(()));
            }
            if derniers.len() == fin.len() {
                derniers.remove(0);
            }
            derniers.push(octet);
            None
        })
    }
}

/// Ce qu'il y a entre « < » et « > ».
pub(super) struct Balise<'a>(&'a [u8]);

impl<'a> Balise<'a> {
    pub fn ferme(&self) -> bool {
        self.0.starts_with(b"/")
    }

    /// Elle s'ouvre et se ferme d'un coup (« <a/> »).
    pub fn est_seule(&self) -> bool {
        self.0.ends_with(b"/")
    }

    /// Son nom, sans préfixe d'espace de noms.
    pub fn nom(&self) -> &'a [u8] {
        let nom = self.0.strip_prefix(b"/").unwrap_or(self.0);
        let fin = nom
            .iter()
            .position(|o| o.is_ascii_whitespace() || *o == b'/');
        sans_prefixe(&nom[..fin.unwrap_or(nom.len())])
    }

    /// Ses attributs : leur nom sans préfixe, et leur valeur telle qu'elle est écrite.
    pub fn attributs(&self) -> impl Iterator<Item = (&'a [u8], &'a [u8])> {
        let nom = self.0.iter().position(u8::is_ascii_whitespace);
        let mut reste = nom.map_or(&[][..], |fin| &self.0[fin..]);
        std::iter::from_fn(move || {
            let egal = reste.iter().position(|&o| o == b'=')?;
            let nom = reste[..egal].trim_ascii();
            let valeur = reste[egal + 1..].trim_ascii_start();
            let (&guillemet, valeur) = valeur.split_first()?;
            if guillemet != b'"' && guillemet != b'\'' {
                return None;
            }
            let fin = valeur.iter().position(|&o| o == guillemet)?;
            reste = &valeur[fin + 1..];
            Some((sans_prefixe(nom), &valeur[..fin]))
        })
    }

    pub fn attribut(&self, voulu: &[u8]) -> Option<&'a [u8]> {
        self.attributs()
            .find_map(|(nom, valeur)| (nom == voulu).then_some(valeur))
    }
}

fn sans_prefixe(nom: &[u8]) -> &[u8] {
    let deux_points = nom.iter().position(|&o| o == b':');
    deux_points.map_or(nom, |i| &nom[i + 1..])
}
