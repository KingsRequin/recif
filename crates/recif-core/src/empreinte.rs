//! L'empreinte d'un contenu, dans un nom de fichier : deux versions vivent côte à côte, chacune sous le sien.

use sha2::{Digest, Sha256};

/// Les douze premiers chiffres de son SHA-256.
pub fn courte(contenu: &[u8]) -> String {
    let debut = Sha256::digest(contenu).into_iter().take(6);
    debut.map(|octet| format!("{octet:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_douze_premiers_chiffres() {
        assert_eq!(courte(b""), "e3b0c44298fc");
        assert_eq!(courte(b"abc"), "ba7816bf8f01");
    }
}
