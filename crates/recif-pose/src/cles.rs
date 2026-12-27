//! Les clés publiques qui font croire une version (R3015) : l'usuelle et celle de secours, à égalité.
//!
//! Tant que les vraies ne sont pas là, une version publiée ne se compile pas. Celles d'essai, dont les clés privées sont dans
//! le dépôt (`outils/essai-maj/signer.py`), n'y sont jamais.

/// Une version publiée est compilée avec `RECIF_PUBLIE` ; elle seule cherche sur GitHub (R3000).
pub const PUBLIE: bool = option_env!("RECIF_PUBLIE").is_some();

/// Une clé publique de minisign : la seconde ligne de son fichier `.pub`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cle(pub &'static str);

/// L'usuelle, puis celle de secours. Une fois l'une
/// d'elles changée, chaque version porte une seconde signature, d'une clé que tous les Récif installés connaissent (R3196).
const VRAIES: [Cle; 2] = [
    Cle("RWRdWxdVoFGnbVI0uvpISjIaxiDr77mtISHqZBm/Th3B5YvuhkBFeuSN"),
    Cle("RWSWijHYgogmbcS0hxPHUPSlW1NYuQQmsRlrSIODKeHm0/mL1mlrxT/X"),
];

/// Celles de `outils/essai-maj/signer.py`.
const D_ESSAI: [Cle; 2] = [
    Cle("RWSPlEX1OGXdy11mic3b2RIjSMhJWliSdKBhwdUcY1YiGI2Qksoeoarm"),
    Cle("RWSxT22Hhd/47QBLG2kwalyNeMVK4u4NiOorX4CebhEhL1ITJg/bk53B"),
];

/// Celles que croit ce Récif.
pub const CLES: [Cle; 2] = if PUBLIE { VRAIES } else { D_ESSAI };

const _: () = assert!(
    !PUBLIE || sont_vraies(&VRAIES),
    "RECIF_PUBLIE sans les deux vraies clés publiques : voir crates/recif-pose/src/cles.rs"
);

/// Deux clés différentes, bien formées, et aucune d'essai.
const fn sont_vraies(cles: &[Cle; 2]) -> bool {
    let [usuelle, secours] = cles;
    bien_formee(usuelle)
        && bien_formee(secours)
        && !egales(usuelle, secours)
        && !d_essai(usuelle)
        && !d_essai(secours)
}

/// Une clé publique de minisign : 42 octets en base 64, qui commencent par « Ed », l'algorithme. Les deux premières lettres
/// en disent douze bits, la troisième les quatre derniers. Seule une signature vérifiée dit qu'elle est la bonne.
const fn bien_formee(cle: &Cle) -> bool {
    let octets = cle.0.as_bytes();
    if octets.len() != 56 || octets[0] != b'R' || octets[1] != b'W' {
        return false;
    }
    if !matches!(octets[2], b'Q'..=b'T') {
        return false;
    }
    let mut i = 0;
    while i < octets.len() {
        if !matches!(octets[i], b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'+' | b'/') {
            return false;
        }
        i += 1;
    }
    true
}

const fn d_essai(cle: &Cle) -> bool {
    egales(cle, &D_ESSAI[0]) || egales(cle, &D_ESSAI[1])
}

const fn egales(a: &Cle, b: &Cle) -> bool {
    let (a, b) = (a.0.as_bytes(), b.0.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_version_publiee_refuse_l_absence_de_cle_et_celles_d_essai() {
        const A: Cle = Cle("RWQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
        const B: Cle = Cle("RWTBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB");
        assert!(sont_vraies(&[A, B]));
        // Un autre algorithme, une lettre étrangère, une clé coupée, un commentaire collé à sa place.
        for fausse in [
            "RWUAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "RUQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "RWQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA =",
            "RWQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "untrusted comment: minisign public key 0123456789ABCDEF0",
        ] {
            assert!(!sont_vraies(&[Cle(fausse), B]), "{fausse}");
            assert!(!sont_vraies(&[A, Cle(fausse)]), "{fausse}");
        }
        for fausses in [
            [Cle(""), Cle("")],
            [A, Cle("")],
            [Cle(""), B],
            [A, A],
            [A, D_ESSAI[0]],
            [D_ESSAI[1], B],
            D_ESSAI,
        ] {
            assert!(!sont_vraies(&fausses), "{fausses:?}");
        }
    }
}
