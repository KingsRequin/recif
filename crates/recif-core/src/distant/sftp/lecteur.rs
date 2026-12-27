//! Lire un corps de paquet, champ par champ, sans jamais croire une longueur.

use super::Illisible;

/// Ce qui reste à lire.
pub(super) struct Lecteur<'a>(pub &'a [u8]);

impl<'a> Lecteur<'a> {
    fn prendre(&mut self, combien: usize) -> Result<&'a [u8], Illisible> {
        let (pris, reste) = self.0.split_at_checked(combien).ok_or(Illisible)?;
        self.0 = reste;
        Ok(pris)
    }

    fn fixe<const N: usize>(&mut self) -> Result<[u8; N], Illisible> {
        self.prendre(N)?.try_into().map_err(|_| Illisible)
    }

    pub fn octet(&mut self) -> Result<u8, Illisible> {
        self.fixe().map(u8::from_be_bytes)
    }

    pub fn nombre(&mut self) -> Result<u32, Illisible> {
        self.fixe().map(u32::from_be_bytes)
    }

    pub fn grand(&mut self) -> Result<u64, Illisible> {
        self.fixe().map(u64::from_be_bytes)
    }

    pub fn texte(&mut self) -> Result<&'a [u8], Illisible> {
        let longueur = self.nombre()?;
        self.prendre(longueur as usize)
    }
}
