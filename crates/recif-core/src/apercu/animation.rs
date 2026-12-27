//! Le temps d'une animation (R267) : l'image montrée se calcule depuis le temps écoulé depuis son
//! début, sur l'horloge de l'aperçu (R297). Un saut d'horloge (une fenêtre longtemps occupée)
//! tombe ainsi sur la bonne image, sans rattraper celles d'entre-temps.

/// Le rang de l'image montrée `ecoule_ms` après le début d'une animation dont chaque image dure
/// `delais_ms` (l'animation boucle), et le temps qui reste jusqu'à l'image suivante. Sans délai
/// (aucune image, ou des délais tous nuls), la première image, sans suite : `(0, 0)`.
pub fn rang_a_l_instant(delais_ms: &[u32], ecoule_ms: u64) -> (usize, u32) {
    let tour: u64 = delais_ms.iter().map(|&d| u64::from(d)).sum();
    if tour == 0 {
        return (0, 0);
    }
    let mut dans_le_tour = ecoule_ms % tour;
    for (rang, &delai) in delais_ms.iter().enumerate() {
        let delai = u64::from(delai);
        if dans_le_tour < delai {
            // Moins qu'un délai, qui tient dans un `u32`.
            return (rang, (delai - dans_le_tour) as u32);
        }
        dans_le_tour -= delai;
    }
    unreachable!("le reste d'un tour tombe dans l'une de ses images")
}
