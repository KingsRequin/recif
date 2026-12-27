//! Après un signe composé, ce qui se choisit est ce qui se dessine : le mot visé se cherche dans l'image.

use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::*;

/// Chacune finit par « fin », après des signes de plusieurs caractères.
const LIGNES: [&str; 7] = [
    "famille 👨\u{200D}👩\u{200D}👧 et pouce 👍🏿 fin",
    "touches 1\u{FE0F}\u{20E3} et 2\u{FE0F}\u{20E3} fin",
    "drapeaux 🇫🇷 et 🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F} fin",
    "coréen \u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF} fin",
    "thaï ท\u{E35}\u{E48}น\u{E35}\u{E48} fin",
    "accent e\u{301}te\u{301}, ⚠\u{FE0F} et 🦈 fin",
    "\ttabulation 👍🏿 fin",
];

/// La bande de pixels d'une ligne du texte, à l'échelle de l'image.
struct Bande {
    image: SharedPixelBuffer<Rgba8Pixel>,
    echelle: f32,
    ligne: usize,
}

impl Bande {
    fn pixel(&self, x: u32, y: u32) -> Rgba8Pixel {
        self.image.as_slice()[(y * self.image.width() + x) as usize]
    }

    /// Une hauteur dans la ligne, de 0 à 20.
    fn y(&self, y: f32) -> u32 {
        ((HAUT + self.ligne as f32 * SIGNE.1 + y) * self.echelle).round() as u32
    }

    fn colonnes(&self) -> std::ops::Range<u32> {
        (GAUCHE * self.echelle) as u32..(1890.0 * self.echelle) as u32
    }

    /// Les abscisses du dernier mot dessiné : son encre, jusqu'à un blanc de 5 px.
    fn dernier_mot(&self) -> (f32, f32) {
        let fond = self.pixel(self.colonnes().end, self.y(10.0));
        let encre = |x: u32| (self.y(2.0)..self.y(18.0)).any(|y| self.pixel(x, y) != fond);
        let fin = self.colonnes().rev().find(|&x| encre(x)).unwrap();
        let (mut debut, blanc) = (fin, (5.0 * self.echelle) as u32);
        while let Some(x) = (debut - blanc..debut).find(|&x| encre(x)) {
            debut = x;
        }
        (debut as f32 / self.echelle, fin as f32 / self.echelle)
    }

    /// Les abscisses du fond du choix, dans le haut de la ligne, que l'encre ne touche pas.
    fn choisi(&self) -> (f32, f32) {
        let y = self.y(1.0);
        let fond = self.pixel(self.colonnes().end, y);
        let choisis: Vec<u32> = (self.colonnes())
            .filter(|&x| self.pixel(x, y) != fond)
            .collect();
        let (debut, fin) = (choisis[0], choisis[choisis.len() - 1]);
        assert_eq!(choisis.len() as u32, fin - debut + 1, "d'un seul tenant");
        (debut as f32 / self.echelle, fin as f32 / self.echelle)
    }
}

#[test]
fn un_double_clic_prend_le_mot_dessine_apres_un_signe_compose() {
    let mut rates = Vec::new();
    let e = Essai::nouveau();
    std::fs::write(e.dossier.join("b.txt"), LIGNES.join("\n")).unwrap();
    relire(e.numero, recif_core::disposition::Cote::Premier);
    e.tourner();
    e.choisir("b.txt");
    let window = e.ui.window();
    for echelle in [1.0, 1.5] {
        window.dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: echelle,
        });
        let taille = |v: f32| (v * echelle) as u32;
        window.set_size(PhysicalSize::new(taille(1920.0), taille(1030.0)));
        e.tourner();
        for ligne in 0..LIGNES.len() {
            let bande = || Bande {
                image: window.take_snapshot().unwrap(),
                echelle,
                ligne,
            };
            let (debut, fin) = bande().dernier_mot();
            let milieu = ((debut + fin) / 2.0, HAUT + (ligne as f32 + 0.5) * SIGNE.1);
            e.cliquer(milieu, PointerEventButton::Left);
            e.cliquer(milieu, PointerEventButton::Left);
            let copie = e.copier();
            let (de, a) = bande().choisi();
            // L'encre ne remplit pas ses cases, ou en déborde d'un pixel.
            let pixel = 1.0 / echelle + 0.01;
            let dessous =
                (-pixel..5.0).contains(&(debut - de)) && (-pixel..5.0).contains(&(a - fin));
            if copie != Copie::Texte("fin".into()) || !dessous {
                rates.push(format!(
                    "{ligne} à {echelle} : {copie:?}, encre {debut}..{fin}, fond {de}..{a}"
                ));
            }
        }
    }
    assert!(rates.is_empty(), "{rates:#?}");
}
