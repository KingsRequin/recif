//! Les touches d'un raccourci telles que Windows les dit à un document Office : par leur code virtuel.

use recif_apercu::office::Tapee;
use recif_core::raccourcis::{Code, Commande, Nommee, Touche};
use recif_sys::clavier::place_du_signe;

const PAVE_0: u16 = 0x60;
const F1: u16 = 0x70;
/// Les signes du pavé numérique, qui s'y écrivent sans Maj.
const DU_PAVE: [(char, u16); 5] = [
    ('*', 0x6A),
    ('+', 0x6B),
    ('-', 0x6D),
    ('.', 0x6E),
    ('/', 0x6F),
];

/// Celles de `commande`, dans la disposition du clavier en cours.
pub fn de(commande: Commande) -> Vec<Tapee> {
    let raccourcis = super::en_cours();
    (raccourcis.touches(commande))
        .flat_map(|touche| d_une_touche(touche, place_du_signe))
        .collect()
}

/// `place_du_signe` : voir [`recif_sys::clavier::place_du_signe`].
fn d_une_touche(touche: Touche, place_du_signe: impl Fn(char) -> Option<(u8, bool)>) -> Vec<Tapee> {
    let du_clavier = |signe| {
        let (code, avec_maj) = place_du_signe(signe)?;
        (avec_maj == touche.maj).then_some(u16::from(code))
    };
    let du_pave = |code: u16| (!touche.maj).then_some(code);
    let codes = match touche.code {
        // Le code d'une lettre sans accent ou d'un chiffre est son caractère, dans toute disposition.
        Code::Lettre(c) if c.is_ascii() => [Some(u32::from(c.to_ascii_uppercase()) as u16), None],
        Code::Lettre(c) => [place_du_signe(c).map(|(code, _)| code.into()), None],
        Code::Chiffre(n) => [Some(u16::from(b'0' + n)), du_pave(PAVE_0 + u16::from(n))],
        Code::Signe(c) => {
            let pave = DU_PAVE.iter().find(|(signe, _)| *signe == c);
            [du_clavier(c), pave.and_then(|(_, code)| du_pave(*code))]
        }
        Code::F(n) => [Some(F1 + u16::from(n) - 1), None],
        // Les autres touches nommées ont un sens fixe : aucun raccourci ne les prend (R2820).
        Code::Nommee(nommee) => [
            match nommee {
                Nommee::PagePrec => Some(0x21),
                Nommee::PageSuiv => Some(0x22),
                Nommee::Inser => Some(0x2D),
                Nommee::Suppr => Some(0x2E),
                _ => None,
            },
            None,
        ],
    };
    let tapee = |code| Tapee {
        code,
        ctrl: touche.ctrl,
        maj: touche.maj,
        alt: touche.alt,
    };
    codes.into_iter().flatten().map(tapee).collect()
}

#[cfg(test)]
mod tests {
    use super::super::nommees;
    use super::super::tests::place;
    use super::*;

    #[test]
    fn chaque_touche_a_son_code_virtuel() {
        for (azerty, ecrite, codes) in [
            (false, "Alt+P", &[0x50][..]),
            (false, "Ctrl+8", &[0x38, 0x68]),
            (false, "Ctrl+Maj+8", &[0x38]),
            (false, "F8", &[0x77]),
            (false, "Maj+Suppr", &[0x2E]),
            (false, "Ctrl+Page suiv.", &[0x22]),
            (false, "Ctrl+virgule", &[0xBC]),
            // Le « + » du pavé, puis celui de la touche « = », avec Maj.
            (false, "Ctrl+plus", &[0x6B, 0xBB]),
            (true, "Ctrl+2", &[0x32, 0x62]),
            (true, "Ctrl+?", &[0xBC]),
        ] {
            let touches = nommees(Touche::lire(ecrite).unwrap(), place(azerty));
            let tapees = (touches.into_iter()).flat_map(|t| d_une_touche(t, place(azerty)));
            let trouves: Vec<_> = tapees.map(|t| t.code).collect();
            assert_eq!(trouves, codes, "{ecrite}, azerty : {azerty}");
        }
        let [tapee] = d_une_touche(Touche::lire("Ctrl+Maj+E").unwrap(), place(false))[..] else {
            panic!("une seule touche");
        };
        assert_eq!((tapee.ctrl, tapee.maj, tapee.alt), (true, true, false));
    }
}
