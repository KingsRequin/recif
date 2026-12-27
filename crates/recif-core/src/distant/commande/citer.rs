//! Citer un argument pour le shell d'un hôte : le seul endroit qui le fasse.

/// Un seul mot du shell, au même octet : entre apostrophes, rien d'autre qu'une apostrophe n'a de sens pour lui.
pub(in crate::distant) fn citer(octets: &[u8]) -> Vec<u8> {
    let mut cite = vec![b'\''];
    for &octet in octets {
        match octet {
            // On sort des apostrophes, le temps d'en écrire une.
            b'\'' => cite.extend(br"'\''"),
            _ => cite.push(octet),
        }
    }
    cite.push(b'\'');
    cite
}
