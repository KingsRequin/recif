//! La place de l'aperçu dans la fenêtre, et s'il se voit, côté liaison : la taille de la fenêtre et ce
//! que l'aperçu en prend (R263), la bascule qui l'ouvre et le ferme (R264), la zone de son média, et
//! sa visibilité (R296).

use recif_core::apercu::place::{
    BASCULE_AVEC_LIBELLE, CarteApercu, PlaceApercu, media_en_grand, part_du_media_en_bas,
};
use recif_core::disposition::{Cote, Demande, Disposition, MiseEnPage};
use recif_ui::{ApercuUi, FenetrePrincipale, PlaceVue, Rect};
use slint::ComponentHandle;

use crate::apercu::Visibilite;
use crate::liaison::Liaison;
use crate::vie;

impl Liaison {
    /// La fenêtre a changé de taille, telle qu'elle est maintenant : tout s'y replace.
    pub(super) fn suivre_l_etendue(&mut self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let etendue = ui.get_etendue();
        self.panneau_apercu.taille = Some((etendue.largeur, etendue.hauteur));
        self.poser_la_mise_en_page();
    }

    /// Met l'aperçu à la place que `page` lui donne, avec sa ligne d'origine à deux panneaux (R615),
    /// dans la fenêtre de `demande`, et le libellé des bascules (R264). Sa carte part tout de suite
    /// au pilote, à l'échelle de l'écran : il en tire le cadre de ses lectures avant que Slint ne
    /// pose le média (R332).
    pub(in crate::liaison) fn placer_l_apercu(
        &mut self,
        ui: &FenetrePrincipale,
        demande: &Demande,
        page: &MiseEnPage,
    ) {
        let &Demande {
            largeur,
            hauteur,
            barre,
            ..
        } = demande;
        let place = page.apercu;
        let origine = matches!(page.disposition, Disposition::Double(_));
        let (place_vue, taille) = match place {
            PlaceApercu::Droite(taille) => (PlaceVue::Droite, taille),
            PlaceApercu::Bas(taille) => (PlaceVue::Bas, taille),
            PlaceApercu::Cachee => (PlaceVue::Cachee, 0.0),
        };
        let apercu = ui.global::<ApercuUi>();
        apercu.set_place(place_vue);
        apercu.set_taille(taille);
        apercu.set_part_media_en_bas(part_du_media_en_bas(largeur, barre));
        apercu.set_libelle_bascule(largeur >= BASCULE_AVEC_LIBELLE);
        self.apercu.carte(
            CarteApercu::a_sa_place(place, largeur, hauteur, barre, origine),
            media_en_grand(largeur, hauteur),
            ui.window().scale_factor(),
        );
        self.panneau_apercu.place = place;
    }

    /// La bascule ou Alt+P : l'aperçu s'ouvre ou se ferme, et les fenêtres qui naîtront ou
    /// reserviront le prennent ainsi (`etat.json`, R264). Les autres fenêtres ouvertes gardent
    /// le leur.
    pub(super) fn basculer_apercu(&mut self) {
        let ouvert = !self.panneau_apercu.ouvert;
        self.ouvrir_l_apercu(ouvert);
        vie::retenir_l_apercu(ouvert);
    }

    /// L'aperçu s'ouvre ou se ferme : à la bascule, ou dans la fenêtre qui resert, comme
    /// l'état retenu le dit.
    pub(in crate::liaison) fn ouvrir_l_apercu(&mut self, ouvert: bool) {
        self.panneau_apercu.ouvert = ouvert;
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<ApercuUi>().set_ouvert(ouvert);
        }
        self.poser_la_mise_en_page();
    }

    /// La fenêtre se voit, ou non : réduite ou cachée (R296).
    pub(in crate::liaison) fn voir_la_fenetre(&mut self, oui: bool) {
        self.panneau_apercu.fenetre_visible = oui;
        self.le_dire_aux_listes();
        self.suivre_la_visibilite();
        self.suivre_le_sejour();
    }

    /// Les miniatures d'un téléphone ne se lisent que pour une fenêtre qui se voit.
    pub(in crate::liaison) fn le_dire_aux_listes(&mut self) {
        let visible = self.panneau_apercu.fenetre_visible;
        for cote in Cote::TOUS {
            if let Some(vue) = self.vue_mut(cote) {
                vue.liste.se_voit(visible);
            }
        }
    }

    /// La zone du média, en pixels logiques de la fenêtre : l'image s'y pose. Slint la
    /// réannonce quand l'échelle change : la carte du pilote la prend alors.
    pub(super) fn poser_la_zone_du_media(&mut self, zone: Rect) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let (carte, en_grand) = (self.apercu.etat().carte, self.apercu.etat().media_en_grand);
        self.apercu
            .carte(carte, en_grand, ui.window().scale_factor());
        self.apercu.zone(zone.largeur, zone.hauteur);
        self.panneau_apercu.zone = zone;
        self.peindre_l_apercu();
    }

    /// L'aperçu lit, ou cesse de lire, selon qu'il se voit (R296) ; ce qu'il montre suit.
    pub(in crate::liaison) fn suivre_la_visibilite(&mut self) {
        let visibilite = self.panneau_apercu.visibilite(self.apercu.en_grand());
        self.apercu.voir(visibilite);
        self.avancer_l_apercu_distant();
        if visibilite == Visibilite::Ferme {
            self.quitter_le_texte();
        }
        self.peindre_l_apercu();
    }
}
