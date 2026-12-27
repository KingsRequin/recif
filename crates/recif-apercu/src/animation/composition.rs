//! La composition des images d'un GIF sur sa toile (R267), sans Windows : une image se pose
//! ligne à ligne sur la part de la toile qu'elle couvre (ses pixels transparents laissent ce qui
//! est dessous), puis sa disposition dit ce que devient cette part avant l'image suivante.
//!
//! La toile est en RGBA prémultiplié, comme ce que Slint montre. Un pixel de GIF est opaque ou
//! transparent : opaque, ses composantes prémultipliées sont les siennes ; transparent, il vaut
//! zéro partout.

use recif_core::apercu::cadrage::Region;

/// La part `rect` d'une toile, vue par son verrou : `octets` commence à son premier pixel, ses
/// lignes sont espacées de `pas` octets (celles de la toile entière).
pub(super) struct Zone<'a> {
    pub octets: &'a mut [u8],
    pub pas: usize,
    pub rect: Region,
}

impl Zone<'_> {
    /// Les `rect.largeur` pixels de la ligne `y` de la zone (0 : sa première).
    fn ligne(&mut self, y: u32) -> &mut [u8] {
        let debut = y as usize * self.pas;
        &mut self.octets[debut..debut + self.rect.largeur as usize * 4]
    }

    /// Rend la zone transparente : la disposition « fond » (les navigateurs ignorent la couleur
    /// de fond du GIF).
    pub fn effacer(&mut self) {
        for y in 0..self.rect.hauteur {
            self.ligne(y).fill(0);
        }
    }

    /// Les pixels de la zone, lignes mises bout à bout : ce que la disposition « précédente »
    /// remettra.
    pub fn copie(&mut self) -> Vec<u8> {
        let mut copie =
            Vec::with_capacity(self.rect.largeur as usize * 4 * self.rect.hauteur as usize);
        for y in 0..self.rect.hauteur {
            copie.extend_from_slice(self.ligne(y));
        }
        copie
    }

    /// Remet les pixels d'une [`Zone::copie`] de la même zone.
    pub fn remettre(&mut self, copie: &[u8]) {
        let largeur = self.rect.largeur as usize * 4;
        for (y, ligne) in copie.chunks_exact(largeur).enumerate() {
            self.ligne(y as u32).copy_from_slice(ligne);
        }
    }
}

/// Une image du GIF : `rect`, sa place sur la toile (elle peut en déborder), sa palette (RGB) et
/// l'indice de sa couleur transparente.
pub(super) struct Calque<'a> {
    pub rect: Region,
    pub palette: &'a [u8],
    pub transparent: Option<u8>,
}

/// Pose la ligne `y` de l'image `calque` (ses indices de palette, toute sa largeur) sur `zone`,
/// la part de la toile qu'elle couvre : ce qui déborde de la toile est laissé, un pixel
/// transparent ou hors de la palette laisse ce qui est dessous.
pub(super) fn poser_la_ligne(zone: &mut Zone, calque: &Calque, y: u32, indices: &[u8]) {
    let ligne_toile = calque.rect.y + y;
    if ligne_toile < zone.rect.y || ligne_toile >= zone.rect.y + zone.rect.hauteur {
        return;
    }
    // Les colonnes de l'image qui tombent dans la zone.
    let premiere = (zone.rect.x - calque.rect.x) as usize;
    let indices = indices
        .iter()
        .skip(premiere)
        .take(zone.rect.largeur as usize);
    let sortie = zone.ligne(ligne_toile - zone.rect.y);
    for (pixel, &indice) in sortie.as_chunks_mut::<4>().0.iter_mut().zip(indices) {
        if Some(indice) == calque.transparent {
            continue;
        }
        let debut = usize::from(indice) * 3;
        if let Some(rgb) = calque.palette.get(debut..debut + 3) {
            *pixel = [rgb[0], rgb[1], rgb[2], 255];
        }
    }
}

/// La part de la toile de `toile` pixels que couvre `image` ; aucune si elle tombe dehors.
pub(super) fn dans_la_toile(image: Region, toile: (u32, u32)) -> Option<Region> {
    let fin_x = (image.x + image.largeur).min(toile.0);
    let fin_y = (image.y + image.hauteur).min(toile.1);
    (image.x < fin_x && image.y < fin_y).then(|| Region {
        x: image.x,
        y: image.y,
        largeur: fin_x - image.x,
        hauteur: fin_y - image.y,
    })
}

/// La ligne de l'image que porte la `rang`-ième ligne décodée d'une image entrelacée de
/// `hauteur` lignes : d'abord une ligne sur 8 depuis 0, puis une sur 8 depuis 4, une sur 4
/// depuis 2, enfin une sur 2 depuis 1.
pub(super) fn ligne_entrelacee(rang: u32, hauteur: u32) -> u32 {
    let mut rang = rang;
    for (depart, pas) in [(0, 8), (4, 8), (2, 4), (1, 2)] {
        let lignes = hauteur.saturating_sub(depart).div_ceil(pas);
        if rang < lignes {
            return depart + rang * pas;
        }
        rang -= lignes;
    }
    // Au-delà de l'image : une ligne hors de la toile, laissée.
    hauteur + rang
}

#[cfg(test)]
mod tests;
