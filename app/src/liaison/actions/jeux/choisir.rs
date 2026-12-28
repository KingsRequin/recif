//! Ce qui se choisit dans une boîte de Windows : un jeu à ajouter, son programme, le dossier de ses sauvegardes, son
//! image ; et, pour la page des réglages, un dossier. Une boîte fermée sans rien choisir ne change rien.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use recif_core::chemin::meme_chemin;
use recif_core::citation::citer;
use recif_core::magasins::ProgrammeChoisi;
use recif_core::pages::{Element, GesteDePage, IdPage, JeuMontre, Reglage};
use recif_sys::coquille::{AChoisir, Boite};

use crate::incidents::sur_la_boucle;
use crate::liaison::actions::ajout::ajouter;
use crate::liaison::actions::page::Change;
use crate::liaison::avis::dire_a;
use crate::liaison::boites::page::PAGE_PARTIE;
use crate::liaison::{Liaison, agir};
use crate::{exterieur, jeux, pages, vie};

const JEU_PARTI: &str = "Ce jeu a quitté la page entre-temps : rien n'a changé.";

fn nom_de(chemin: &Path) -> String {
    let nom: &OsStr = chemin.file_name().unwrap_or(chemin.as_os_str());
    citer(&nom.to_string_lossy())
}

/// Les jeux de la page, masqués compris, d'après le dernier relevé.
fn connu(chemin: &Path) -> Result<bool, &'static str> {
    pages::avec(|pages| {
        pages.page(&IdPage::jeux()).ok_or(PAGE_PARTIE)?;
        let jeux = jeux::avec(|releve| pages.jeux(releve));
        Ok(jeux.iter().any(|jeu| meme_chemin(&jeu.chemin, chemin)))
    })
    .unwrap_or(Err(pages::PAS_ENCORE_LUES))
}

impl Liaison {
    /// Ouvre `boite`, puis fait `suite` de ce qui y est choisi.
    pub(in crate::liaison) fn choisir_dans(
        &self,
        boite: Boite,
        suite: impl FnOnce(&mut Liaison, PathBuf) + Send + 'static,
    ) {
        let numero = self.numero;
        let choisi = move |choix: std::io::Result<Option<PathBuf>>| {
            let suivre = move || match choix {
                Ok(Some(chemin)) => agir(numero, move |liaison| suite(liaison, chemin)),
                Ok(None) => {}
                Err(e) => dire_a(numero, format!("La boîte ne s'est pas ouverte ({e}).")),
            };
            sur_la_boucle(|| "le choix fait dans une boîte", suivre);
        };
        exterieur::avec(|e| e.choisir(boite, vie::hwnd_de(numero), Box::new(choisi)));
    }

    /// Demande un `.exe` ; un autre fichier, tapé dans la boîte, est refusé.
    fn choisir_un_programme(
        &self,
        titre: String,
        depart: PathBuf,
        suite: impl FnOnce(&mut Liaison, ProgrammeChoisi) + Send + 'static,
    ) {
        let boite = Boite {
            quoi: AChoisir::Programme,
            titre,
            depart: Some(depart),
        };
        self.choisir_dans(boite, |liaison, fichier| {
            match ProgrammeChoisi::lire(&fichier) {
                Some(programme) => suite(liaison, programme),
                None => {
                    let nom = nom_de(&fichier);
                    liaison.dire(format!("{nom} n'est pas un programme (.exe)."));
                }
            }
        });
    }

    /// « Ajouter un jeu… » : son dossier, puis son programme. Un jeu que Récif connaît déjà n'a rien à choisir de plus.
    pub(in crate::liaison) fn ajouter_un_jeu(&mut self) {
        fn poser(liaison: &mut Liaison, element: Element) {
            liaison.changer_la_page(|pages| ajouter(pages, &IdPage::jeux(), vec![element]));
        }
        let boite = Boite {
            quoi: AChoisir::Dossier,
            titre: "Choisir le dossier du jeu".into(),
            depart: None,
        };
        self.choisir_dans(boite, |liaison, dossier| {
            let mut element = Element::nouveau(dossier.clone(), true);
            match connu(&dossier) {
                Err(avis) => return liaison.dire(avis.into()),
                Ok(true) => return poser(liaison, element),
                Ok(false) => {}
            }
            let titre = format!("Choisir le programme de {}", nom_de(&dossier));
            liaison.choisir_un_programme(titre, dossier, |liaison, programme| {
                element.jeu.programme = Some(programme);
                poser(liaison, element);
            });
        });
    }

    fn regler_le_jeu(&mut self, chemin: &Path, nom: &str, quoi: &str, reglage: Reglage) {
        match connu(chemin) {
            Err(avis) => return self.dire(avis.into()),
            Ok(false) => return self.dire(JEU_PARTI.into()),
            Ok(true) => {}
        }
        self.changer_la_page(|pages| {
            let geste = jeux::avec(|releve| pages.regler_un_jeu(releve, chemin, reglage));
            let avis = format!("{quoi} pour {}.", citer(nom));
            Change::dit(geste.map(GesteDePage::Jeux), avis)
        });
    }

    pub(in crate::liaison) fn choisir_le_programme(&mut self, jeu: &JeuMontre) {
        let (chemin, nom) = (jeu.chemin.clone(), jeu.nom.clone());
        let titre = format!("Choisir le programme de {}", citer(&nom));
        self.choisir_un_programme(titre, chemin.clone(), move |liaison, programme| {
            let reglage = Reglage::Programme(Some(programme));
            liaison.regler_le_jeu(&chemin, &nom, "Programme choisi", reglage);
        });
    }

    pub(in crate::liaison) fn choisir_les_sauvegardes(&mut self, jeu: &JeuMontre) {
        let (chemin, nom) = (jeu.chemin.clone(), jeu.nom.clone());
        let boite = Boite {
            quoi: AChoisir::Dossier,
            titre: format!("Choisir le dossier des sauvegardes de {}", citer(&nom)),
            depart: jeu.reglages.sauvegardes.clone(),
        };
        self.choisir_dans(boite, move |liaison, dossier| {
            let (quoi, reglage) = ("Dossier des sauvegardes choisi", Some(dossier));
            liaison.regler_le_jeu(&chemin, &nom, quoi, Reglage::Sauvegardes(reglage));
        });
    }

    pub(in crate::liaison) fn choisir_une_image(&mut self, jeu: &JeuMontre) {
        let (chemin, nom) = (jeu.chemin.clone(), jeu.nom.clone());
        let boite = Boite {
            quoi: AChoisir::Image,
            titre: format!("Choisir l'image de {}", citer(&nom)),
            depart: None,
        };
        self.choisir_dans(boite, move |liaison, image| {
            liaison.regler_le_jeu(&chemin, &nom, "Image choisie", Reglage::Image(Some(image)));
        });
    }
}
