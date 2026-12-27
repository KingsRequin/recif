//! Ce que l'aperçu montre, tel que le modèle du panneau le lit.

use std::fmt;

use recif_apercu::Echec;
use recif_core::apercu::cadrage::{
    Cadre, CadreDeLecture, Region, Vue, taille_decodee, taille_dessinee,
};
use recif_core::apercu::place::CarteApercu;
use recif_core::apercu::{Genre, Info, LIGNES_D_UN_DOSSIER, Sujet, lignes_au_plus};
use recif_core::etiquettes::Couleur;
use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::Lu;
use super::animation::{Defilement, Suite};
use super::illustrations::Illustration;
use super::jeu::JeuIllustre;
use super::modele3d::ModeleMontre;
use super::office::Office;
use super::pages::PagesMontrees;
use super::son::Pics;
use super::video::Lecture;

/// Si l'aperçu se voit (R296).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibilite {
    Vu,
    /// Fermé, ou sans place (R263), et sans vue en grand ; la fenêtre, elle, se voit.
    Ferme,
    /// La fenêtre est réduite ou cachée.
    FenetreCachee,
}

/// Ce que l'aperçu montre : le sujet, ses infos (celles de la lecture, puis celles de la liste)
/// et ce que la lecture a rendu (`None` tant qu'elle n'est pas revenue) ; pour une image, comment
/// elle est vue, la région décodée au zoom, et le média où elle se pose : la carte de l'aperçu,
/// connue avec sa place, et la zone que Slint lui donne.
#[derive(Debug)]
pub struct EtatApercu {
    pub sujet: Sujet,
    /// Le sujet est un jeu : ses images tiennent lieu de contenu.
    pub jeu: Option<JeuIllustre>,
    /// L'onglet montre des conteneurs : rien n'y a d'aperçu.
    pub sans_apercu: bool,
    /// Change à chaque nouveau sujet, pas quand le même se relit (R314) : ses infos défilent
    /// alors depuis leur haut.
    pub numero_du_sujet: u32,
    pub infos: Vec<Info>,
    /// L'étiquette du sujet, que la liste montre : la dernière ligne de ses infos.
    pub etiquette: Option<Couleur>,
    pub lu: Option<Result<Lu, Echec>>,
    /// Rien à montrer encore, depuis assez longtemps pour le dire (R820).
    pub lecture_longue: bool,
    /// La révision du fichier (R314) dont vient `lu`.
    pub revision_lue: u64,
    /// Le zoom et le centre de l'image (R266) : l'ajusté à chaque sujet.
    pub vue_image: Vue,
    /// Au zoom, la partie visible de l'image, décodée aux pixels de l'écran, posée par-dessus.
    pub region: Option<RegionLue>,
    /// Où en est l'animation montrée (R267) ; `None` sans animation.
    pub defilement: Option<Defilement>,
    /// Les pages du PDF montré (R280), et où l'on en est.
    pub pages: PagesMontrees,
    /// L'angle du modèle 3D montré, et son image.
    pub modele: ModeleMontre,
    /// L'onde du son montré, ou pourquoi il n'en a pas ; `None` tant qu'elle n'est pas réduite.
    pub onde: Option<Result<Pics, Echec>>,
    /// Le lecteur n'a pas trouvé d'image dans la vidéo montrée : elle se présente comme un son.
    pub sans_image: bool,
    /// Où en est la lecture de la vidéo ou du son montré.
    pub lecture: Lecture,
    /// Où en est le document Office montré.
    pub office: Office,
    /// Les images que Windows dessine pour le sujet (R397) : les cases d'un dossier ou de
    /// plusieurs éléments, l'icône d'un programme, l'affiche d'une vidéo ou d'un
    /// document.
    pub illustrations: Vec<Illustration>,
    /// La carte de l'aperçu à sa place (`None` cachée), en pixels logiques, et l'échelle de
    /// l'écran.
    pub carte: Option<CarteApercu>,
    pub echelle: f32,
    /// La vue en grand est ouverte (R286) : le contenu s'y lit et s'y pose, pas dans la carte.
    pub en_grand: bool,
    /// Le média de la vue en grand dans cette fenêtre, ouverte ou non, en pixels logiques.
    pub media_en_grand: (f32, f32),
    /// Le média tel que Slint le pose, dans la vue ouverte ou dans la carte, en pixels
    /// logiques : dans la carte, sa hauteur suit les infos montrées.
    pub zone: (f32, f32),
}

impl Default for EtatApercu {
    fn default() -> Self {
        Self {
            sujet: Sujet::Rien,
            jeu: None,
            sans_apercu: false,
            numero_du_sujet: 0,
            infos: Vec::new(),
            etiquette: None,
            lu: None,
            lecture_longue: false,
            revision_lue: 0,
            vue_image: Vue::default(),
            region: None,
            defilement: None,
            pages: PagesMontrees::default(),
            modele: ModeleMontre::default(),
            onde: None,
            sans_image: false,
            lecture: Lecture::default(),
            office: Office::default(),
            illustrations: Vec::new(),
            carte: None,
            echelle: 1.0,
            en_grand: false,
            media_en_grand: (0.0, 0.0),
            zone: (0.0, 0.0),
        }
    }
}

impl EtatApercu {
    /// Comment se lit le fichier montré : selon son genre, ou comme un son pour une vidéo sans image.
    pub fn genre(&self) -> Option<Genre> {
        match &self.sujet {
            Sujet::Fichier { .. } if self.sans_image => Some(Genre::Son),
            Sujet::Fichier { genre, .. } => Some(*genre),
            _ => None,
        }
    }

    /// Le média où le contenu du sujet s'ajuste, en pixels logiques, connu avant sa lecture :
    /// celui de la vue en grand ouverte, sinon celui de la carte.
    fn ajuste(&self) -> Option<(f32, f32)> {
        if self.en_grand {
            Some(self.media_en_grand)
        } else {
            self.media_de_la_carte()
        }
    }

    /// Le média de la carte où le contenu du sujet s'ajuste : celui que laissent les lignes
    /// d'infos que son genre peut avoir (R332), pas celles qu'il a. Il ne rapetisse donc pas
    /// quand les infos lues arrivent, et l'image n'est pas relue.
    fn media_de_la_carte(&self) -> Option<(f32, f32)> {
        let lignes = match &self.sujet {
            Sujet::Fichier { genre, element } => lignes_au_plus(*genre, element.ailleurs.is_some()),
            Sujet::Dossier(_) => LIGNES_D_UN_DOSSIER,
            _ => self.infos.len(),
        };
        Some(self.carte?.media(lignes))
    }

    /// Le cadre de la lecture, en pixels physiques : [`Self::ajuste`] à l'échelle de l'écran ;
    /// 0 × 0 tant que l'aperçu n'a pas de place.
    pub fn cadre_px(&self) -> (u32, u32) {
        self.en_pixels(self.ajuste())
    }

    /// Le cadre que demande la lecture : [`Self::cadre_px`], et, en grand, celui de la carte
    /// au-dessous duquel un contenu trop lourd ne se réduit pas (R379).
    pub fn cadre_de_lecture(&self) -> CadreDeLecture {
        let voulu = self.cadre_px();
        if self.en_grand {
            CadreDeLecture {
                voulu,
                au_moins: self.en_pixels(self.media_de_la_carte()),
            }
        } else {
            CadreDeLecture::seul(voulu)
        }
    }

    /// `media`, en pixels logiques, en pixels physiques ; 0 × 0 sans média.
    fn en_pixels(&self, media: Option<(f32, f32)>) -> (u32, u32) {
        let px = |l: f32| (l * self.echelle).round().max(0.0) as u32;
        media.map_or((0, 0), |(l, h)| (px(l), px(h)))
    }

    /// Le cadre de l'image : elle s'ajuste dans [`Self::ajuste`] et se centre dans la zone du
    /// média, qui est plus haute quand le sujet a moins d'infos. Avant que Slint ne la donne,
    /// la zone est celle où elle s'ajuste.
    pub fn cadre(&self) -> Cadre {
        let ajuste = self.ajuste().unwrap_or(self.zone);
        let zone = if self.zone.0 > 0.0 && self.zone.1 > 0.0 {
            self.zone
        } else {
            ajuste
        };
        Cadre {
            zone,
            ajuste,
            agrandit: self.vectoriel(),
        }
    }

    /// Vrai si le sujet est un dessin vectoriel : il remplit son cadre, redessiné net (R349).
    fn vectoriel(&self) -> bool {
        matches!(
            self.sujet,
            Sujet::Fichier {
                genre: Genre::Vectoriel,
                ..
            }
        )
    }

    /// La taille à laquelle se lit un contenu de `taille` pixels réels (ou unités d'un dessin)
    /// pour un cadre de `cadre_px` pixels physiques à `echelle` : un dessin vectoriel le remplit,
    /// une image ou une animation s'y ajuste, une petite à `echelle` pixels par pixel réel.
    pub fn taille_lue(&self, taille: (u32, u32), cadre_px: (u32, u32), echelle: f32) -> (u32, u32) {
        if self.vectoriel() {
            taille_dessinee(taille, cadre_px)
        } else {
            taille_decodee(taille, cadre_px, echelle)
        }
    }

    /// L'image montrée, qui se zoome : sa taille réelle et celle de son décodage.
    pub fn image(&self) -> Option<((u32, u32), (u32, u32))> {
        match &self.lu {
            Some(Ok(Lu::Image {
                taille_reelle,
                decodee,
                ..
            })) => Some((*taille_reelle, *decodee)),
            _ => None,
        }
    }

    /// Le contenu montré lu à la taille du cadre, image ou animation : sa taille réelle et
    /// celle que son cadre voulait. Une animation ou un dessin réduits (R379) n'ont pas à se
    /// relire tant que la taille voulue ne change pas.
    pub fn lu_pour_le_cadre(&self) -> Option<((u32, u32), (u32, u32))> {
        match &self.lu {
            Some(
                Ok(Lu::Animation {
                    taille_reelle,
                    voulue,
                    ..
                })
                | Ok(Lu::Image {
                    taille_reelle,
                    voulue,
                    ..
                }),
            ) => Some((*taille_reelle, *voulue)),
            _ => None,
        }
    }

    /// L'animation montrée : sa taille réelle et l'image posée (R267).
    pub fn animation(&self) -> Option<((u32, u32), &SharedPixelBuffer<Rgba8Pixel>)> {
        let Some(Ok(Lu::Animation {
            images,
            taille_reelle,
            suite,
            ..
        })) = &self.lu
        else {
            return None;
        };
        let rang = self.defilement.map_or(0, |d| d.rang);
        let de_la_suite = suite.as_ref().and_then(Suite::montree);
        let posee = de_la_suite.or(images.get(rang)).or(images.first())?;
        Some((*taille_reelle, posee))
    }

    /// La vignette de Windows montrée à la place d'une image trop lourde (R342) : sa taille en
    /// pixels. Elle ne se zoome pas : [`Self::image`] ne la donne pas.
    pub fn vignette(&self) -> Option<(u32, u32)> {
        match &self.lu {
            Some(Ok(Lu::Vignette { image, .. })) => Some((image.width(), image.height())),
            _ => None,
        }
    }
}

/// Une région de l'image décodée au zoom : `region` en pixels réels, à `sortie` pixels
/// physiques, de la révision `revision` du fichier (R314).
pub struct RegionLue {
    pub image: SharedPixelBuffer<Rgba8Pixel>,
    pub region: Region,
    pub sortie: (u32, u32),
    pub(super) revision: u64,
}

/// Les pixels ne s'écrivent pas.
impl fmt::Debug for RegionLue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "RegionLue({:?} en {} × {}, révision {})",
            self.region, self.sortie.0, self.sortie.1, self.revision
        )
    }
}
