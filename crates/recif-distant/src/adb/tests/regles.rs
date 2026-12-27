//! Un téléphone qui dit n'importe quoi : une panne au pire.

use essais_par_regles::prelude::*;

use super::*;

proptest! {
    #![proptest_config(reglages(300))]

    #[test]
    fn des_octets_abimes_ne_paniquent_pas(
        liste in any::<bool>(),
        abimes in vec((any::<proptest::sample::Index>(), any::<u8>()), 1..4),
    ) {
        let fichier = etat(0, 0o100_600, 7);
        let mut octets = match liste {
            true => [element(b"a", &fichier), element(b"..", &fichier), fin_de_liste()].concat(),
            false => [&b"STA2"[..], &fichier, b"DATA\x07\0\0\0bonjourDONE\0\0\0\0"].concat(),
        };
        for (place, octet) in abimes {
            let place = place.index(octets.len());
            octets[place] = octet;
        }
        // Puis la connexion se coupe : rien à attendre d'une longueur trop grande.
        let telephone = un_peu_de_tout();
        let mut s = session(&telephone);
        telephone.etat().avant_la_coupure = octets.len();
        telephone.etat().mensonge = Some([&octets[..], b"!"].concat());
        let _ = match liste {
            true => lister(&mut s, "/sdcard").1,
            false => lire(&mut s, "/interne/a.txt", None).1.map(|_| ()),
        };
    }
}
