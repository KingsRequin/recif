//! Le presse-papiers et les lieux distants : copier et couper là-bas, coller de là-bas ici, d'ici là-bas, et déplacer sur place.
//! Ce qui vient du presse-papiers a pu être écrit par n'importe quel programme, ou il y a longtemps : rien n'en part sans que
//! l'hôte soit un de ceux de l'utilisateur, et rien ne se déplace que Récif n'ait coupé lui-même.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::Arc;

use recif_core::corbeille::passe_par_elle;
use recif_core::distant::{LieuDistant, Poses};

use super::rapporter::Distants;
use crate::actions::Montre;
use crate::actions::ailleurs::{D_UN_LIEU_A_L_AUTRE, DE_LA_CORBEILLE};
use crate::actions::chantier::{Origine, RIEN_A_COLLER, agir_au_chantier, avec_chantier};
use crate::ailleurs::meme_hote::est_connu;
use crate::exterieur::{self, LectureDAilleurs, LectureDuPressePapiers, Relues};
use crate::incidents::sur_la_boucle;
use crate::liaison::{Liaison, agir};

const INCONNUES: &str =
    "Rien n'a été collé : ce qui a été copié là-bas vient d'un autre Récif. Copie-le à nouveau.";
const PLUS_COUPES: &str = "Rien n'a été collé : ces éléments ont été coupés avant le redémarrage de Récif. Coupe-les à nouveau.";
const DEJA_EN_ROUTE: &str = "Rien de plus n'a été collé : ces éléments sont déjà en route.";
const SERVEUR_RETIRE: &str =
    "Rien n'a été collé : ce serveur n'est plus dans ta configuration SSH.";
const PAS_ENCORE_LUE: &str =
    "Rien n'a été collé : ta configuration SSH n'est pas encore lue. Réessaie dans un instant.";
const COPIE_PLUTOT: &str = "Rien n'a été collé : rien ne quitte ce PC pour un lieu sans corbeille. Copie-les plutôt (Ctrl+C).";
const DEJA_LA: &str = "Rien n'a été collé : ces éléments sont déjà dans ce dossier.";
const PAS_SUR_PLACE: &str = "Rien n'a été collé : un lieu distant ne copie rien chez lui. Coupe pour déplacer, ou passe par ce PC.";
const PAS_DES_CHEMINS: &str =
    "Rien n'a été collé : l'autre appli n'a pas dit où sont ces fichiers.";
const CHEMIN_PAS_DU_TEXTE: &str =
    "Rien n'a été copié : un de ces noms porte un signe qu'un texte ne garde pas.";

/// Où va un collage.
#[derive(Clone)]
enum Vers {
    Ici(PathBuf),
    LaBas(LieuDistant),
}

impl Liaison {
    /// Ctrl+C et Ctrl+X dans un lieu distant.
    pub(in crate::liaison) fn poser_les_distants(&self, coupes: bool) {
        let Some(distants) = self.distants_choisis() else {
            return;
        };
        let numero = self.numero;
        let poses = Poses {
            de: distants.de,
            elements: distants.elements,
            incomplets: distants.incomplets,
            coupes,
        };
        agir_au_chantier(move |c| c.poser_d_ailleurs(numero, poses));
    }

    /// L'adresse de chaque élément choisi, ou celle du dossier montré : telle qu'elle se colle dans un terminal, sans guillemets.
    pub(in crate::liaison) fn copier_le_chemin_distant(&mut self) {
        let lieux = match self.distants_choisis() {
            Some(choisis) => {
                let noms = choisis.elements.iter();
                noms.map(|(nom, _)| choisis.de.joindre(nom)).collect()
            }
            None => Vec::from_iter(self.nav.panneau().lieu_distant().cloned()),
        };
        let chemins: Option<Vec<String>> = lieux.iter().map(LieuDistant::a_copier).collect();
        let Some(chemins) = chemins else {
            return self.dire(CHEMIN_PAS_DU_TEXTE.to_owned());
        };
        let numero = self.numero;
        agir_au_chantier(move |c| {
            let texte = chemins.join("\r\n");
            c.copier_les_adresses(numero, chemins.len(), OsStr::new(&texte))
        });
    }

    /// Colle dans `dossier`, de ce PC, les éléments distants du presse-papiers.
    pub(in crate::liaison) fn coller_d_ailleurs(&self, dossier: PathBuf) {
        self.lire_les_poses(Vers::Ici(dossier));
    }

    /// Colle dans `vers` ce que porte le presse-papiers : des fichiers de ce PC s'y copient, ce qui a été coupé là-bas s'y déplace.
    pub(in crate::liaison) fn coller_la_bas(&self, vers: LieuDistant) {
        if que_du_distant() {
            return self.lire_les_poses(Vers::LaBas(vers));
        }
        let numero = self.numero;
        let retour = Arc::new(move |lecture| {
            let vers = vers.clone();
            sur_la_boucle(
                || "la lecture du presse-papiers pour un lieu distant",
                move || agir(numero, move |l| l.coller_ces_fichiers(lecture, vers)),
            );
        });
        exterieur::avec(|e| e.lire_fichiers(retour));
    }

    fn lire_les_poses(&self, vers: Vers) {
        let numero = self.numero;
        let retour = Arc::new(move |lecture| {
            let vers = vers.clone();
            sur_la_boucle(
                || "la lecture de ce qui a été copié dans un lieu distant",
                move || agir(numero, move |l| l.coller_ces_poses(lecture, vers)),
            );
        });
        exterieur::avec(|e| e.lire_d_ailleurs(retour));
    }

    fn coller_ces_fichiers(&mut self, lecture: LectureDuPressePapiers, vers: LieuDistant) {
        let (chemins, coupes) = match lecture {
            Err(e) => return self.dire(e.to_string()),
            Ok(fichiers) => fichiers.map(|f| (f.chemins, f.coupes)).unwrap_or_default(),
        };
        let refus = if chemins.is_empty() {
            RIEN_A_COLLER.to_owned()
        } else if chemins.iter().any(|chemin| passe_par_elle(chemin)) {
            format!("{DE_LA_CORBEILLE}.")
        } else if coupes {
            COPIE_PLUTOT.to_owned()
        } else if chemins.iter().any(|chemin| !chemin.is_absolute()) {
            PAS_DES_CHEMINS.to_owned()
        } else {
            let origine = Origine::de(self.numero, Montre::Dossier);
            return self.envoyer(chemins, vers, origine);
        };
        self.dire(refus);
    }

    fn coller_ces_poses(&mut self, lecture: LectureDAilleurs, vers: Vers) {
        let poses = match lecture {
            Err(e) => return self.dire(e.to_string()),
            Ok(None) => return self.dire(RIEN_A_COLLER.to_owned()),
            Ok(Some(Relues::Inconnues)) => return self.dire(INCONNUES.to_owned()),
            Ok(Some(Relues::Poses(poses))) => poses,
        };
        match est_connu(&poses.de.hote) {
            Some(true) => {}
            Some(false) => return self.dire(SERVEUR_RETIRE.to_owned()),
            None => {
                // Sa lecture a pu rater : sans une autre, « dans un instant » ne viendrait jamais.
                self.barre.relire_les_hotes();
                return self.dire(PAS_ENCORE_LUE.to_owned());
            }
        }
        if poses.coupes && !avec_chantier(|c| c.a_coupe(&poses)).unwrap_or_default() {
            return self.dire(PLUS_COUPES.to_owned());
        }
        if poses.coupes && avec_chantier(|c| c.colle_deja(&poses)).unwrap_or(true) {
            return self.dire(DEJA_EN_ROUTE.to_owned());
        }
        let coupes = poses.coupes;
        let distants = Distants {
            de: poses.de,
            elements: poses.elements,
            annonces: true,
            incomplets: poses.incomplets,
            pour_deplacer: false,
        };
        let vers = match vers {
            Vers::Ici(dossier) if coupes => return self.rapporter_pour_deplacer(distants, dossier),
            Vers::Ici(dossier) => return self.rapporter(distants, dossier),
            Vers::LaBas(vers) => vers,
        };
        let meme_hote = distants.de.hote == vers.hote;
        let refus = match coupes {
            true if distants.de == vers => DEJA_LA.to_owned(),
            true if meme_hote => return self.deplacer_la_bas(distants, vers),
            false if meme_hote => PAS_SUR_PLACE.to_owned(),
            _ => format!("{D_UN_LIEU_A_L_AUTRE}."),
        };
        self.dire(refus);
    }
}

/// Vrai si le presse-papiers ne porte que des éléments distants : un autre programme peut y mettre aussi des fichiers, et ceux-là
/// se collent comme partout.
pub(in crate::liaison) fn que_du_distant() -> bool {
    exterieur::avec(|e| e.a_du_distant() && !e.a_des_fichiers())
}
