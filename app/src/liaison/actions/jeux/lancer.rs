//! Lancer un jeu : jamais deux fois pour un double clic, et l'échec se dit.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use recif_core::citation::citer;
use recif_core::disposition::Cote;
use recif_core::pages::{ALancer, JeuMontre};

use crate::apercu::horloge;
use crate::contenu::{acces_refuse, disque_muet};
use crate::exterieur::{self, JeuALancer, Programme, Relu, SiEchec};
use crate::incidents::sur_la_boucle;
use crate::liaison::avis::avis_d_un_lancement;
use crate::liaison::regard::Regard;
use crate::liaison::resultats::relire;
use crate::liaison::{Liaison, agir};
use crate::vie;

/// Un magasin met quelques secondes à montrer son jeu : d'ici là, le même ne repart pas.
const EN_ROUTE: Duration = Duration::from_secs(5);

thread_local! {
    /// Les jeux lancés il y a moins d'[`EN_ROUTE`], de n'importe quelle fenêtre, et quand.
    static PARTIS: RefCell<Vec<(ALancer, Duration)>> = const { RefCell::new(Vec::new()) };
}

/// Retient que ce jeu part ; faux s'il est déjà en route.
fn part(jeu: &ALancer) -> bool {
    let maintenant = horloge::maintenant();
    PARTIS.with_borrow_mut(|partis| {
        partis.retain(|(_, depuis)| maintenant.saturating_sub(*depuis) < EN_ROUTE);
        let nouveau = partis.iter().all(|(parti, _)| parti != jeu);
        if nouveau {
            partis.push((jeu.clone(), maintenant));
        }
        nouveau
    })
}

/// Il n'est pas parti : il peut se retenter aussitôt.
fn n_est_pas_parti(jeu: &ALancer) {
    PARTIS.with_borrow_mut(|partis| partis.retain(|(parti, _)| parti != jeu));
}

impl Liaison {
    /// Le jeu que montre la fiche `rang` de ce côté.
    pub(in crate::liaison) fn jeu_de_la_fiche(
        &self,
        cote: Cote,
        rang: usize,
    ) -> Option<Rc<JeuMontre>> {
        let contenu = self.nav.rangee(cote)?.panneau().contenu();
        let entree = contenu.entrees().get(rang)?;
        contenu.fiche(&entree.nom)?.jeu.clone()
    }

    /// Le jeu choisi, s'il est seul.
    pub(super) fn jeu_choisi(&self) -> Option<Rc<JeuMontre>> {
        let choisi = {
            let contenu = self.nav.panneau().contenu();
            contenu.selection.seul_choisi(contenu.entrees())
        };
        self.jeu_de_la_fiche(self.nav.actif(), choisi?)
    }

    /// Vrai, et l'avis dit pourquoi, si `jeu` n'est pas là.
    fn dire_le_jeu_absent(&mut self, jeu: &JeuMontre) -> bool {
        let absent = {
            let contenu = self.nav.panneau().contenu();
            contenu.pourquoi_absent(jeu.chemin.as_os_str())
        };
        let est_absent = absent.is_some();
        if let Some(texte) = absent {
            self.dire(texte);
        }
        est_absent
    }

    /// Va au dossier de `jeu` ; d'un jeu ajouté par son programme, au dossier de celui-ci (R1208).
    pub(in crate::liaison) fn ouvrir_le_dossier_du_jeu(&mut self, jeu: &JeuMontre) {
        if self.dire_le_jeu_absent(jeu) {
            return;
        }
        let dossier = if jeu.est_dossier {
            Some(jeu.chemin.as_path())
        } else {
            jeu.chemin.parent()
        };
        if let Some(dossier) = dossier {
            self.faire(|nav| nav.aller(dossier));
        }
    }

    /// Lance `jeu`, par son magasin ou son programme.
    pub(super) fn lancer_le_jeu(&mut self, jeu: &JeuMontre) {
        if self.dire_le_jeu_absent(jeu) {
            return;
        }
        let Some(a_lancer) = jeu.a_lancer() else {
            return;
        };
        if !part(&a_lancer) {
            return self.dire(format!("{} est déjà en route.", citer(&jeu.nom)));
        }
        self.dire(format!("Lancement de {}…", citer(&jeu.nom)));
        let numero = self.numero;
        let (rate, dire) = (a_lancer.clone(), avis_d_un_lancement(numero));
        let si_echec: SiEchec = Arc::new(move |texte| {
            let rate = rate.clone();
            sur_la_boucle(
                || "l'échec du lancement d'un jeu",
                move || n_est_pas_parti(&rate),
            );
            dire(texte);
        });
        let quoi = Programme::Jeu(JeuALancer {
            dossier: jeu.chemin.clone(),
            jeu: a_lancer,
        });
        exterieur::avec(|e| e.lancer(quoi, vie::hwnd_de(numero), si_echec.into()));
    }

    /// Va au dossier des sauvegardes, s'il est là et que l'utilisateur n'est pas passé à autre chose d'ici à ce que son
    /// disque le dise.
    pub(in crate::liaison) fn ouvrir_les_sauvegardes(&mut self, dossier: PathBuf) {
        let numero = self.numero;
        let regard = Regard::de(&self.nav);
        let demande = dossier.clone();
        let suite = move |liaison: &mut Liaison, relu: Option<Relu>| {
            if !regard.tient(&liaison.nav) {
                return;
            }
            let nom = dossier.file_name().unwrap_or(dossier.as_os_str());
            let nom = citer(&nom.to_string_lossy());
            match relu {
                Some(Relu::La(_)) => liaison.faire(|nav| nav.aller(&dossier)),
                Some(Relu::Absent) => liaison.dire(format!("Le dossier {nom} n'existe plus.")),
                Some(Relu::Refuse) => liaison.dire(acces_refuse(&nom)),
                Some(Relu::Illisible) | None => liaison.dire(disque_muet(&nom)),
            }
        };
        relire(vec![demande], move |relus| {
            let relu = relus.into_iter().next();
            agir(numero, move |liaison| suite(liaison, relu));
        });
    }
}
