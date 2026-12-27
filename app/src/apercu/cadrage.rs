//! Le média de l'aperçu et l'image qui s'y pose (R266) : la carte de l'aperçu, d'où vient le
//! cadre de la lecture (une image se relit quand la taille de son décodage y change), et la zone
//! que Slint donne au média ; le zoom à la molette, le glisser et le double-clic ; la région
//! visible, redécodée aux pixels de l'écran quand l'image lue ne suffit plus, une à la fois.
//! Une réponse pour un cadre dépassé est jetée (R298) : l'image montrée reste.

use recif_apercu::Echec;
use recif_core::apercu::cadrage::{
    Region, Vue, deplacer, region_a_decoder, sortie_de_la_region, zoomer,
};
use recif_core::apercu::place::CarteApercu;
use recif_core::apercu::{Genre, Sujet};

use super::animation::Defilement;
use super::demandes::{Echelle, Sorte};
use super::image::depend_du_cadre;
use super::{Apercu, Lu, Quoi, RegionLue, ReponseApercu};

impl Apercu {
    /// La carte de l'aperçu à sa place (`None` caché), le média qu'aurait la vue en grand, et
    /// l'échelle de l'écran, que la liaison connaît avec la taille de la fenêtre : le cadre de la
    /// lecture en vient, avant que Slint ne pose le média. Quand il change, une image se relit si
    /// la taille de son décodage change (celle d'une lecture en route comprise), et sa région
    /// suit.
    pub fn carte(&mut self, carte: Option<CarteApercu>, media_en_grand: (f32, f32), echelle: f32) {
        let echelle = if echelle > 0.0 {
            echelle
        } else {
            self.etat.echelle
        };
        let avant = (self.etat.carte, self.etat.media_en_grand, self.etat.echelle);
        if (carte, media_en_grand, echelle) == avant {
            return;
        }
        self.etat.carte = carte;
        self.etat.media_en_grand = media_en_grand;
        self.etat.echelle = echelle;
        if self.a_relire_pour_le_cadre() {
            self.demander();
        }
        self.suivre_la_vue();
        self.poser_les_pages();
        self.suivre_le_modele();
        self.suivre_les_illustrations();
    }

    /// La zone du média telle que Slint la pose, en pixels logiques : l'image s'y centre, la
    /// région visible en dépend. Elle ne relit rien.
    pub fn zone(&mut self, largeur: f32, hauteur: f32) {
        if (largeur, hauteur) != self.etat.zone {
            self.etat.zone = (largeur, hauteur);
            self.suivre_la_vue();
            self.suivre_les_pages();
        }
    }

    /// `crans` de molette (positifs : on agrandit) au point `point` du média, en pixels
    /// logiques : le point de l'image sous le pointeur y reste ; un modèle 3D, son centre.
    pub fn molette(&mut self, crans: f32, point: (f32, f32)) {
        if self.etat.maillage().is_some() {
            self.agrandir_le_modele(crans);
            return;
        }
        let Some((taille, _)) = self.etat.image() else {
            return;
        };
        self.etat.vue_image = zoomer(
            self.etat.vue_image,
            crans,
            point,
            taille,
            self.etat.cadre(),
            self.etat.echelle,
        );
        self.suivre_la_vue();
    }

    /// Un glisser de `delta` pixels logiques : l'image zoomée suit le pointeur.
    pub fn glisser(&mut self, delta: (f32, f32)) {
        let Some((taille, _)) = self.etat.image() else {
            return;
        };
        self.etat.vue_image = deplacer(self.etat.vue_image, delta, taille, self.etat.cadre());
        self.suivre_la_vue();
    }

    /// Le double-clic : l'image revient à l'ajusté, un modèle 3D à son départ.
    pub fn remettre(&mut self) {
        self.redresser_le_modele();
        self.etat.vue_image = Vue::default();
        self.suivre_la_vue();
    }

    /// Vrai si le contenu se relit pour le nouveau cadre : une image, une animation ou un dessin
    /// dont la lecture n'aurait plus la taille qu'il lui faut, qu'il soit montré ou en route, ou
    /// un contenu qu'aucune lecture n'a demandé faute de cadre. Une lecture en route ne se
    /// compare par la taille de sa lecture que si elle relit le fichier tel que le contenu montré
    /// le voyait (même révision, R314) ; sinon, ses dimensions ne sont pas connues (un contenu
    /// pas encore lu, un fichier changé sur le disque) : elle se relit pour tout autre cadre. La
    /// vignette d'une image trop lourde (R342) se refait pour tout autre cadre ; l'échantillon d'une
    /// police (R282), pour une autre largeur ou une autre échelle ; la pochette d'un son, pour une autre
    /// échelle. Une fiche ou un échec ne
    /// dépendent pas du cadre.
    pub(super) fn a_relire_pour_le_cadre(&self) -> bool {
        let Sujet::Fichier { genre, .. } = &self.etat.sujet else {
            return false;
        };
        if let Some(son) = self.etat.son_lu() {
            return self.son_a_refaire(son.echelle);
        }
        if !depend_du_cadre(*genre) {
            return false;
        }
        let voulu = (self.etat.cadre_px(), self.etat.echelle);
        let image = self.etat.lu_pour_le_cadre();
        let decodee = |(cadre, echelle): ((u32, u32), f32)| {
            image.map(|(taille, _)| self.etat.taille_lue(taille, cadre, echelle))
        };
        let en_route = self
            .voulues
            .en_attente(Sorte::Contenu)
            .and_then(|d| match d.quoi {
                Quoi::Contenu { cadre, echelle } => Some((
                    (cadre.voulu, echelle.valeur()),
                    d.revision == self.etat.revision_lue,
                )),
                _ => None,
            });
        let police = |((largeur, _), echelle): ((u32, u32), f32)| (largeur, echelle);
        match (en_route, &self.etat.lu) {
            (Some((envoye, _)), _) if *genre == Genre::Police => police(envoye) != police(voulu),
            (Some((envoye, true)), _) if image.is_some() => decodee(envoye) != decodee(voulu),
            (Some((envoye, _)), _) => envoye != voulu,
            (None, None) => true,
            (None, Some(Ok(Lu::Image { .. } | Lu::Animation { .. }))) => {
                decodee(voulu) != image.map(|(_, d)| d)
            }
            (None, Some(Ok(Lu::Vignette { cadre, .. }))) => *cadre != voulu.0,
            (None, Some(Ok(Lu::Police { masque, echelle }))) => {
                (masque.width(), *echelle) != police(voulu)
            }
            (None, Some(_)) => false,
        }
    }

    /// Vrai si la pochette d'un son, lue pour l'échelle `lue`, n'est plus à la taille de l'écran, et
    /// que rien ne la refait déjà.
    fn son_a_refaire(&self, lue: Echelle) -> bool {
        let en_route = self.voulues.en_attente(Sorte::Contenu);
        let echelle = match en_route.map(|d| &d.quoi) {
            Some(Quoi::Contenu { echelle, .. }) => *echelle,
            _ => lue,
        };
        echelle.valeur() != self.etat.echelle
    }

    /// Le contenu lu de la révision `revision` devient celui montré. Une image d'une autre
    /// taille (changée sur le disque), la vignette d'une image trop lourde ou une animation, qui
    /// ne se zoomment pas, reviennent à l'ajusté ; une animation commence, à l'heure de
    /// l'horloge de l'aperçu (R297) ; une région d'une révision passée s'en va ; la région que
    /// veut la vue est demandée.
    pub(super) fn prendre_le_contenu(&mut self, revision: u64, lu: Result<Lu, Echec>) {
        let a_l_ajuste = match (&lu, self.etat.image()) {
            (Ok(Lu::Image { taille_reelle, .. }), Some((avant, _))) => *taille_reelle != avant,
            (Ok(Lu::Vignette { .. } | Lu::Animation { .. }), _) => true,
            _ => false,
        };
        if a_l_ajuste {
            self.etat.vue_image = Vue::default();
        }
        self.etat.defilement = matches!(lu, Ok(Lu::Animation { .. })).then(Defilement::maintenant);
        if self
            .etat
            .region
            .as_ref()
            .is_some_and(|r| r.revision != revision)
        {
            self.etat.region = None;
        }
        self.poser_le_contenu(Some(lu));
        self.etat.revision_lue = revision;
        self.suivre_la_vue();
        self.poser_les_pages();
        self.suivre_le_modele();
        self.suivre_les_illustrations();
    }

    /// Une région revenue. Elle se pose si elle est à l'échelle de la vue, même dépassée par un
    /// glisser (elle se place où la vue la met), et de la révision montrée ; pas si la région
    /// montrée est déjà celle que veut la vue. Puis la dernière région voulue part, s'il en
    /// faut une. En échec, l'image reste telle quelle.
    pub(super) fn recevoir_la_region(&mut self, reponse: ReponseApercu) -> bool {
        let deja_montree = self
            .region_voulue()
            .is_some_and(|quoi| self.region_montree(&quoi));
        let prise = match (reponse.lu, &reponse.demande.quoi) {
            (Ok(Lu::Region { image, region }), Quoi::Region { sortie, .. })
                if reponse.demande.revision == self.revision
                    && !deja_montree
                    && self.a_l_echelle_de_la_vue(region, *sortie) =>
            {
                self.etat.region = Some(RegionLue {
                    image,
                    region,
                    sortie: *sortie,
                    revision: reponse.demande.revision,
                });
                true
            }
            _ => false,
        };
        self.suivre_la_vue();
        prise
    }

    /// Vrai si `region`, décodée à `sortie` pixels, a la taille que la vue lui donne à
    /// l'écran : un pixel décodé par pixel de l'écran.
    fn a_l_echelle_de_la_vue(&self, region: Region, sortie: (u32, u32)) -> bool {
        self.etat.image().is_some_and(|(taille, _)| {
            sortie_de_la_region(
                region,
                &self.etat.vue_image,
                taille,
                self.etat.cadre(),
                self.etat.echelle,
            ) == sortie
        })
    }

    /// Vrai si la région montrée est `quoi`, pour le fichier tel qu'il est.
    fn region_montree(&self, quoi: &Quoi) -> bool {
        self.etat.region.as_ref().is_some_and(|r| {
            r.revision == self.revision
                && *quoi
                    == Quoi::Region {
                        region: r.region,
                        sortie: r.sortie,
                    }
        })
    }

    /// La région que veut la vue de l'image, demandée si elle n'est ni montrée ni déjà voulue,
    /// et une à la fois : tant qu'une région est en route, la suivante attend sa réponse (un
    /// glisser ne lance pas une lecture par mouvement, et ce qui revient se montre). Aucune
    /// quand l'image lue suffit : la région montrée s'en va, celle voulue aussi.
    pub(super) fn suivre_la_vue(&mut self) {
        let Some(quoi) = self.region_voulue() else {
            self.etat.region = None;
            if self.voulues.a(Sorte::Vue) {
                self.voulues.retirer(Sorte::Vue);
                self.faire_lire();
            }
            return;
        };
        if self.region_montree(&quoi) || self.voulues.attend(Sorte::Vue) {
            return;
        }
        let Some(demande) = self.demande(quoi) else {
            return;
        };
        if self.est_visible() && !self.voulues.est_voulue(&demande) {
            self.voulues.vouloir(demande);
            self.faire_lire();
        }
    }

    /// La région de l'image montrée que la vue veut nette, et la taille de son décodage ; aucune
    /// à l'ajusté : l'image y est lue à la taille du média (`carte`), une région de l'image
    /// entière la lirait une seconde fois.
    fn region_voulue(&self) -> Option<Quoi> {
        let (taille, decodee) = self.etat.image()?;
        let (vue, cadre, echelle) = (&self.etat.vue_image, self.etat.cadre(), self.etat.echelle);
        if vue.zoom <= 1.0 {
            return None;
        }
        let region = region_a_decoder(vue, taille, decodee, cadre, echelle)?;
        Some(Quoi::Region {
            region,
            sortie: sortie_de_la_region(region, vue, taille, cadre, echelle),
        })
    }
}
