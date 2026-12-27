//! Les favoris des réglages, tels que la barre latérale les montre.

use std::path::Path;

use recif_core::chemin::{lettre_du_chemin, memes_composants, normaliser_saisie};
use recif_core::disque::{couleur_de_la_famille, famille_du_favori};
use recif_core::famille::{Famille as FamilleCore, picto_du_favori};
use recif_core::pages::{Couleur, Pages};
use recif_core::reglages::{Favori, FavoriVise, Reglages};
use recif_ui::FavoriVue;

use super::BarreLaterale;
use super::pages::couleur_du_favori;
use crate::liste::famille_ui;

/// Le chemin d'un favori de la barre.
pub struct FavoriMontre {
    /// Ce qui le désigne pour en changer.
    pub vise: FavoriVise,
    /// Développé comme une saisie (`%USERPROFILE%`, `/`, guillemets).
    pub chemin: String,
}

impl FavoriMontre {
    pub(super) fn de(f: &Favori, variable: &dyn Fn(&str) -> Option<String>) -> Self {
        Self {
            vise: f.chemin.clone().into(),
            chemin: normaliser_saisie(&f.chemin, variable),
        }
    }

    /// Dans l'ordre des réglages.
    pub fn tous(favoris: &[Favori], variable: &dyn Fn(&str) -> Option<String>) -> Vec<Self> {
        let montre = |(rang, f)| {
            let montre = Self::de(f, variable);
            Self {
                vise: FavoriVise::de(favoris, rang).unwrap_or(montre.vise),
                ..montre
            }
        };
        favoris.iter().enumerate().map(montre).collect()
    }
}

impl BarreLaterale {
    /// Dans l'ordre des réglages.
    pub fn favoris(&self) -> &[FavoriMontre] {
        &self.favoris
    }

    /// Le chemin du favori de rang `i`.
    pub fn chemin_du_favori(&self, i: usize) -> Option<&str> {
        self.favoris.get(i).map(|f| f.chemin.as_str())
    }

    /// Ceux qui mènent à ce dossier : un, sauf dans une liste écrite à la main.
    pub fn favoris_du_dossier(&self, dossier: &Path) -> Vec<FavoriVise> {
        let mene = |f: &&FavoriMontre| memes_composants(Path::new(&f.chemin), dossier);
        let siens = self.favoris.iter().filter(mene);
        siens.map(|f| f.vise.clone()).collect()
    }
}

/// Sa famille vient de son pictogramme, sinon du rôle du disque qui le porte (PROJETS sur « Projets »).
fn famille_montree(f: &Favori, montre: &FavoriMontre, reglages: &Reglages) -> Option<FamilleCore> {
    let disque = lettre_du_chemin(&montre.chemin).and_then(|lettre| {
        let role = reglages.role_du_disque(lettre)?;
        Some((role, reglages.couleur_du_disque(lettre)))
    });
    famille_du_favori(&f.nom, &f.picto, disque)
}

/// La page qui porte son nom lui donne sa couleur ; `pages` : `None` tant qu'elles ne se sont pas laissé lire.
fn couleur_de_sa_page(f: &Favori, pages: Option<&Pages>) -> Option<Couleur> {
    pages.and_then(|pages| couleur_du_favori(&f.nom, pages))
}

/// La couleur sous laquelle la barre le montre, parmi celles des pages.
pub fn couleur_montree(
    f: &Favori,
    montre: &FavoriMontre,
    reglages: &Reglages,
    pages: Option<&Pages>,
) -> Option<Couleur> {
    couleur_de_sa_page(f, pages)
        .or_else(|| couleur_de_la_famille(famille_montree(f, montre, reglages)?))
}

/// Ce que Slint montre d'un favori.
pub(super) fn vue_favori(
    f: &Favori,
    montre: &FavoriMontre,
    reglages: &Reglages,
    pages: Option<&Pages>,
) -> FavoriVue {
    let couleur_de_page = couleur_de_sa_page(f, pages);
    let famille = famille_montree(f, montre, reglages);
    FavoriVue {
        nom: f.nom.as_str().into(),
        chemin: montre.chemin.as_str().into(),
        picto: picto_du_favori(&f.picto).into(),
        famille: famille_ui(famille.unwrap_or(FamilleCore::Dossier)),
        colore: famille.is_some(),
        couleur_de_page: couleur_de_page.map(Couleur::nom).unwrap_or_default().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use recif_core::famille::pictos_des_favoris;
    use recif_ui::Famille;

    fn communs() -> Reglages {
        crate::reglages::poser_les_communs();
        crate::reglages::avec(Clone::clone)
    }

    #[test]
    fn des_favoris_colores_comme_la_maquette() {
        let reglages = communs();
        let profil = |v: &str| (v == "USERPROFILE").then(|| r"C:\Users\Moi".to_owned());
        let vues: Vec<FavoriVue> = reglages
            .favoris
            .iter()
            .map(|f| vue_favori(f, &FavoriMontre::de(f, &profil), &reglages, None))
            .collect();
        let resume: Vec<(&str, &str, Option<Famille>)> = vues
            .iter()
            .map(|v| {
                (
                    v.nom.as_str(),
                    v.picto.as_str(),
                    v.colore.then_some(v.famille),
                )
            })
            .collect();
        assert_eq!(
            resume,
            [
                ("Bureau", "monitor", None),
                ("Téléchargements", "download", None),
                ("Documents", "file-text", Some(Famille::Document)),
                ("Images", "image", Some(Famille::Image)),
                ("Musique", "audio-lines", Some(Famille::Son)),
                // Sur D:, le disque « Projets » : son vert.
                ("Projets", "folder", Some(Famille::Code)),
            ]
        );
        assert_eq!(vues[0].chemin, r"C:\Users\Moi\Desktop", "l'infobulle");
    }

    #[test]
    fn une_couleur_choisie_passe_avant_le_role() {
        let reglages = Reglages {
            couleurs_disques: [('D', Couleur::Ciel)].into(),
            ..communs()
        };
        let projets = reglages.favoris.last().unwrap();
        let montre = FavoriMontre::de(projets, &|_| None);
        let vue = vue_favori(projets, &montre, &reglages, None);
        assert_eq!(vue.famille, Famille::Archive);
    }

    #[test]
    fn picto_d_un_favori_inconnu_devient_un_dossier() {
        let f = Favori {
            nom: "Fusées".into(),
            chemin: r"E:\Fusées".into(),
            picto: "rocket".into(),
        };
        let montre = FavoriMontre::de(&f, &|_| None);
        let v = vue_favori(&f, &montre, &Reglages::default(), Some(&Pages::default()));
        assert_eq!(v.picto, "folder");
        assert!(!v.colore);
    }

    /// Les noms que `PictosFavoris.de` (app/ui/barre-laterale.slint) reconnaît, dans l'ordre.
    fn noms_connus_de_slint() -> Vec<&'static str> {
        include_str!("../../ui/barre-laterale.slint")
            .split(r#"nom == ""#)
            .skip(1)
            .filter_map(|reste| reste.split('"').next())
            .collect()
    }

    #[test]
    fn chaque_picto_des_favoris_est_connu_de_slint_et_inversement() {
        let slint = include_str!("../../ui/barre-laterale.slint");
        let connus = noms_connus_de_slint();
        assert_eq!(connus, pictos_des_favoris());
        for nom in connus {
            let image = format!(r#"nom == "{nom}" ? @image-url("../icones/lucide/{nom}.svg")"#);
            assert!(slint.contains(&image), "{nom} ne montre pas {nom}.svg");
        }
        assert!(
            slint.contains(": Pictos.de(nom);"),
            "les autres viennent de Pictos.de (familles)"
        );
    }
}
