//! Le glisser sortant : les éléments choisis partent d'une ligne vers une autre appli, ou un autre
//! dossier.

use std::path::{Path, PathBuf};

use recif_core::depot::EffetsDepot;
use recif_core::disposition::Cote;
use recif_core::noms::raison_du_nom_change;
use recif_core::raccourcis::Commande;
use recif_sys::glisser::{Depart, ImageDuGlisser, IssueDuGlisser};
use recif_sys::ouvrir::nom_change;
use recif_ui::FenetrePrincipale;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition};

use super::possibles::{est_muette, montre_de};
use crate::actions::Montre;
use crate::exterieur::{self, Exterieur};
use crate::fenetre::appuis;
use crate::incidents::{signaler, sur_la_boucle};
use crate::journal;
use crate::liaison::avis::dire_a;
use crate::liaison::depot::{nom_de_l_effet, ordre};
use crate::liaison::lignes::rang_retrouve;
use crate::liaison::{Liaison, agir};
use crate::noms_jetes;
use crate::ouvriers::corbeille::donner;
use crate::raccourcis;

fn hors_de_recif() -> &'static str {
    raccourcis::dire(Commande::CopierEnFace, |touche| {
        let ou = touche.map(|t| format!("{t}, ou ")).unwrap_or_default();
        format!(
            "Rien ne sort d'un lieu distant vers une autre appli : copie-le d'abord dans un dossier de ce PC ({ou}Ctrl+C \
             puis Ctrl+V)."
        )
    })
}

impl Liaison {
    /// Le glisser part de la ligne `i` de ce côté : le pointeur s'est éloigné de son appui de plus que le
    /// seuil, bouton gauche (ou droit, si `droit`) tenu. Le renommage en cours se valide d'abord
    /// (R150) : refusé, rien ne part et la bulle reste. Une ligne qui n'est pas choisie est
    /// choisie seule, puis les éléments choisis glissent par l'extérieur, sauf s'ils comptent
    /// l'élément qui était en renommage : son nom change, le glisser ne part pas cette fois
    /// (R227). Rien ne part sous la boîte de confirmation. L'effet que la cible annonce ne fait
    /// rien ici : Récif, source, n'efface jamais rien (R224). Des résultats se relisent avant de
    /// partir : ils ne partent que de l'appui numéro `appui`, encore tenu, et de la même liste (R1072). D'une
    /// page ou des Récents, aucune cible ne peut les déplacer : Windows n'en propose pas l'effet (R1201). D'un lieu distant,
    /// au bouton gauche seulement : il n'y a que la copie à choisir.
    pub(in crate::liaison) fn glisser_ligne(
        &mut self,
        cote: Cote,
        i: usize,
        droit: bool,
        appui: u64,
    ) {
        if self.boite.is_some() {
            return;
        }
        let panneau = self.nav.panneau();
        // Sur une page, seul le nom affiché change : le chemin qui glisse reste bon.
        let vrai_nom = panneau.renommage().filter(|_| !panneau.montre_une_page());
        let renomme = vrai_nom.and_then(|nom| panneau.chemin_de(nom));
        let Some(i) = self.prendre_la_ligne(cote, i) else {
            return;
        };
        let Some(tenu) = self.nom_de_la_ligne(cote, i) else {
            return;
        };
        let mut chemins = Vec::new();
        self.faire(|nav| chemins = nav.panneau_mut().preparer_glisser(i));
        if renomme.is_some_and(|renomme| chemins.contains(&renomme)) {
            journal::info(format_args!(
                "Glisser laissé : un élément glissé était en renommage, son nouveau nom passe \
                 d'abord"
            ));
            return;
        }
        if self.nav.panneau().ailleurs().is_some() {
            if !droit {
                self.glisser_les_distants(cote, i);
            }
            return;
        }
        if chemins.is_empty() {
            self.dire_l_absent(i);
            return;
        }
        let Some(tenu) = self.nav.panneau().chemin_de(&tenu) else {
            return;
        };
        // Retenu maintenant : la liste peut changer pendant la relecture.
        let permis = match montre_de(self.nav.panneau()) {
            // Copier depuis la liste d'un partage muet reste permis, pas en ôter ce qu'elle ne verrait pas partir.
            Montre::Dossier if est_muette(Some(self.nav.panneau())) => EffetsDepot::SANS_DEPLACER,
            Montre::Page | Montre::Recents => EffetsDepot::SANS_DEPLACER,
            Montre::Dossier | Montre::Partout | Montre::Corbeille => EffetsDepot::TOUS,
            // Voir `glisser_les_distants`.
            Montre::Ailleurs | Montre::Docker => return,
        };
        self.relire_puis(chemins, move |liaison, relecture| {
            let chemins = relecture.restants;
            let encore = appuis::numero() == appui && relecture.a_l_identique;
            if chemins.is_empty() || !encore {
                return;
            }
            let image = liaison.image_du_glisser(cote, (i, &tenu), &chemins);
            liaison.noter_le_glisser(tenu);
            let numero = liaison.numero;
            let apres = apres_le_glisser(numero, liaison.ui.clone(), droit, chemins.len());
            let noms = liaison.nav.panneau().noms_perdus(&chemins);
            noms_jetes::retenir(&chemins, &noms);
            let depart = Depart {
                noms,
                chemins,
                droit,
                permis,
                image,
            };
            donner(&depart.chemins);
            exterieur::avec(|e| e.glisser(numero, depart, apres));
        });
    }

    /// Les éléments distants choisis glissent, sans chemin que les données porteraient : hors de Récif, ils ne se posent nulle
    /// part, et rien ne se lit chez l'hôte avant le dépôt.
    fn glisser_les_distants(&mut self, cote: Cote, i: usize) {
        let Some(distants) = self.distants_choisis() else {
            return;
        };
        let combien = distants.elements.len();
        let image = self.ui.upgrade().zip(self.vue(cote)).and_then(|(ui, vue)| {
            vue.liste
                .image_du_glisser(&ui, Some(i), Path::new(""), combien)
        });
        let noms = distants
            .elements
            .iter()
            .map(|(nom, _)| nom.affiche().into());
        let depart = Depart {
            chemins: Vec::new(),
            noms: noms.collect(),
            droit: false,
            permis: EffetsDepot::COPIE,
            image,
        };
        ordre::noter_les_distants(distants);
        let apres = apres_le_glisser(self.numero, self.ui.clone(), false, combien);
        exterieur::avec(|e| e.glisser(self.numero, depart, apres));
    }

    /// Ce qui suit la souris quand `chemins` glissent : l'icône de `tenu`, reconnu à son chemin puisque la relecture
    /// a pu changer son rang ; s'il n'est plus là, celle du premier qui glisse.
    fn image_du_glisser(
        &self,
        cote: Cote,
        (rang, tenu): (usize, &Path),
        chemins: &[PathBuf],
    ) -> Option<ImageDuGlisser> {
        let ui = self.ui.upgrade()?;
        let premier = chemins.first()?;
        let panneau = self.nav.panneau();
        let contenu = panneau.contenu();
        let rang_de = |chemin: &Path| {
            rang_retrouve(contenu.entrees(), rang, |entree| {
                panneau.chemin_de(&entree.nom).as_deref() == Some(chemin)
            })
        };
        let rang = rang_de(tenu).or_else(|| rang_de(premier));
        let liste = &self.vue(cote)?.liste;
        liste.image_du_glisser(&ui, rang, premier, chemins.len())
    }
}

/// Ce qui suit le glisser de `combien` éléments parti de la fenêtre `numero`, quand il finit ou
/// qu'il n'est pas parti, son bouton relâché (R228) : son issue va au journal, un échec aussi
/// dans la barre d'état. Puis, au tour suivant de la boucle, la fenêtre voit le bouton se
/// relâcher et la souris sortir ([`relacher_apres_le_glisser`]) : la ligne qui croyait son
/// bouton tenu repart de zéro. Rien n'y est emprunté ni écrit dans Slint directement : le réel
/// l'appelle depuis la procédure de la fenêtre.
fn apres_le_glisser(
    numero: u64,
    ui: slint::Weak<FenetrePrincipale>,
    droit: bool,
    combien: usize,
) -> Box<dyn FnOnce(IssueDuGlisser)> {
    // Relevé maintenant : après le glisser, plus rien ne dit que c'étaient des éléments distants.
    let distants = ordre::distants().is_some();
    Box::new(move |issue| {
        let avis = match issue {
            Ok(Some(effet)) => {
                journal::info(format_args!(
                    "Glisser de {combien} élément(s) fini : {} ; Récif, source, n'efface rien",
                    nom_de_l_effet(effet)
                ));
                // Une autre appli dit parfois avoir copié ce qu'elle n'a pas reçu : son effet ne prouve rien.
                let refuse = distants && exterieur::avec(Exterieur::lache_dehors);
                refuse.then(|| hors_de_recif().to_owned())
            }
            Ok(None) => {
                journal::info(format_args!(
                    "Glisser de {combien} élément(s) laissé : son bouton n'est plus tenu (relâché \
                     perdu)"
                ));
                None
            }
            Err(e) => Some(match nom_change(&e).and_then(raison_du_nom_change) {
                Some(raison) => {
                    journal::info(format_args!("Glisser de {combien} élément(s) refusé : {e}"));
                    format!("Rien n'a été glissé : {raison}.")
                }
                None => {
                    signaler(format_args!(
                        "Glisser de {combien} élément(s) impossible : {e}"
                    ));
                    format!("Les éléments n'ont pas pu être glissés ({e}).")
                }
            }),
        };
        sur_la_boucle(
            move || format!("la fin du glisser de la fenêtre {numero}"),
            move || {
                ordre::oublier();
                agir(numero, Liaison::oublier_le_glisser);
                if let Some(ui) = ui.upgrade() {
                    relacher_apres_le_glisser(&ui, droit);
                }
                if let Some(avis) = avis {
                    dire_a(numero, avis);
                }
            },
        );
    })
}

/// La boucle d'OLE a tenu la souris pendant le glisser : Slint n'a vu ni le bouton se relâcher
/// ni la souris sortir. Il les voit maintenant, le relâché hors de toute ligne (aucun clic, aucun
/// double-clic, aucun menu ne part), puis la souris sortie : aucune ligne ne reste enfoncée ni
/// survolée. Puis le clavier revient à la liste s'il n'est à personne (R164) ; le choix reste.
fn relacher_apres_le_glisser(ui: &FenetrePrincipale, droit: bool) {
    let fenetre = ui.window();
    let button = if droit {
        PointerEventButton::Right
    } else {
        PointerEventButton::Left
    };
    fenetre.dispatch_event(WindowEvent::PointerReleased {
        position: LogicalPosition::new(-1.0, -1.0),
        button,
    });
    fenetre.dispatch_event(WindowEvent::PointerExited);
    ui.invoke_reprendre_le_clavier();
}
