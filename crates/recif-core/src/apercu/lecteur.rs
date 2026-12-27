//! Quand le lecteur de vidéo et de son se libère (R276).

/// Le temps gardé après le dernier arrêt : passer d'une vidéo à l'autre ne repaie pas le démarrage
/// de mpv, et parcourir autre chose ne retient pas longtemps son décodeur.
pub const INACTIVITE_AVANT_LIBERATION_MS: u64 = 30_000;

/// Vrai si un lecteur arrêté depuis `inactif_depuis_ms` se libère.
pub fn liberer_le_lecteur(inactif_depuis_ms: u64) -> bool {
    inactif_depuis_ms >= INACTIVITE_AVANT_LIBERATION_MS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lecteur_libere_apres_30_s() {
        assert!(!liberer_le_lecteur(29_999));
        assert!(liberer_le_lecteur(30_000));
    }
}
