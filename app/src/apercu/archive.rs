//! La liste d'une archive (R281, dessin E) : lue sur l'ouvrier par `recif_apercu`, puis donnée à
//! la fenêtre élément par élément, quand la `ListView` les demande.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use recif_apercu::Echec;
use recif_apercu::archives::{EntreeArchive, ListeArchive, lister};
use recif_core::apercu::{Info, Jeton};
use recif_core::famille::{famille_de, picto_de};
use recif_core::format::{accorder, nombre, taille_lisible};
use recif_ui::{ApercuUi, EntreeArchiveVue, FenetrePrincipale, Pictos};
use slint::{ComponentHandle, Image, Model, ModelRc, ModelTracker};

use super::demandes::Lu;
use crate::liste::famille_ui;

/// Lit la liste de l'archive `chemin` ; sans infos, son résumé est au-dessus d'elle.
pub fn lire(chemin: &Path, jeton: &Jeton) -> (Result<Lu, Echec>, Vec<Info>) {
    let lu = lister(chemin, jeton).map(|liste| Lu::Archive(Arc::new(liste)));
    (lu, Vec::new())
}

/// La ligne au-dessus de la liste : « 128 éléments, 45,2 Mo une fois extraits ».
pub(super) fn resume(liste: &ListeArchive) -> String {
    let elements = |n: u64| format!("{} {}", nombre(n), accorder(n, "élément", "éléments"));
    match (liste.total, liste.taille_totale) {
        (Some(0), _) => "Archive vide".to_owned(),
        (Some(total), Some(octets)) => format!(
            "{}, {} une fois {}",
            elements(total),
            taille_lisible(octets),
            accorder(total, "extrait", "extraits")
        ),
        (Some(total), None) => elements(total),
        (None, _) => format!("Au moins {}", elements(liste.entrees.len() as u64)),
    }
}

/// La dernière ligne, qui dit ce qui manque ; vide si tout est là.
pub(super) fn coupe(liste: &ListeArchive) -> String {
    let montres = liste.entrees.len() as u64;
    if liste.total == Some(montres) {
        return String::new();
    }
    let premiers = match montres {
        1 => "Premier élément".to_owned(),
        _ => format!("{} premiers éléments", nombre(montres)),
    };
    match liste.total {
        Some(total) => format!("{premiers} sur {}", nombre(total)),
        None => premiers,
    }
}

/// Pose `liste` dans le panneau de `ui`, ou en retire la précédente, que rien ne garde plus.
pub(super) fn montrer(ui: &FenetrePrincipale, liste: Option<&Arc<ListeArchive>>) {
    let apercu = ui.global::<ApercuUi>();
    let Some(liste) = liste else {
        apercu.set_resume_archive(Default::default());
        apercu.set_entrees_archive(ModelRc::default());
        return;
    };
    let pictos = ui.global::<Pictos>();
    let mut images = HashMap::new();
    for entree in &liste.entrees {
        let picto = picto_de(nom(entree), entree.est_dossier);
        images
            .entry(picto)
            .or_insert_with(|| pictos.invoke_de(picto.into()));
    }
    apercu.set_resume_archive(resume(liste).into());
    apercu.set_entrees_archive(ModelRc::new(ModeleEntrees {
        liste: Arc::clone(liste),
        pictos: images,
    }));
}

/// Le nom d'une entrée : le dernier élément de son chemin, qui dit sa famille.
fn nom(entree: &EntreeArchive) -> &str {
    let chemin = entree.chemin.trim_end_matches('/');
    chemin.rsplit('/').next().unwrap_or(chemin)
}

/// Une extension plus longue, point compris, s'abrège avec le nom.
const EXTENSION_MAX: usize = 12;

/// `chemin` en trois morceaux, pour que son abrégé garde le nom (R412) : son dossier, son nom
/// (« / » devant s'il a un dossier), et l'extension, ou le « / » d'un dossier.
pub(super) fn morceaux(chemin: &str) -> [&str; 3] {
    let (corps, barre) = match chemin.split_at(chemin.len().saturating_sub(1)) {
        (corps, "/") if !corps.is_empty() => (corps, "/"),
        _ => (chemin, ""),
    };
    let (dossier, nom) = corps.split_at(corps.rfind('/').unwrap_or(0));
    if !barre.is_empty() {
        return [dossier, nom, barre];
    }
    // Un nom qui commence par un point n'a pas que son extension ; une phrase n'en est pas une.
    let debut = nom.strip_prefix('/').unwrap_or(nom);
    let extension = debut
        .rfind('.')
        .filter(|&point| point > 0)
        .map(|point| &debut[point..])
        .filter(|e| (2..=EXTENSION_MAX).contains(&e.len()) && !e.contains(' '))
        .unwrap_or_default();
    [dossier, &nom[..nom.len() - extension.len()], extension]
}

/// Les éléments d'une archive, puis la ligne qui dit ce qui manque, au nom vide.
pub(super) struct ModeleEntrees {
    pub(super) liste: Arc<ListeArchive>,
    /// Les pictogrammes de la liste, par leur nom.
    pub(super) pictos: HashMap<&'static str, Image>,
}

impl Model for ModeleEntrees {
    type Data = EntreeArchiveVue;

    fn row_count(&self) -> usize {
        let montres = self.liste.entrees.len();
        montres + usize::from(self.liste.total != Some(montres as u64))
    }

    fn row_data(&self, i: usize) -> Option<EntreeArchiveVue> {
        let Some(entree) = self.liste.entrees.get(i) else {
            return (i < self.row_count()).then(EntreeArchiveVue::default);
        };
        let nom_entier = nom(entree);
        let picto = self.pictos.get(picto_de(nom_entier, entree.est_dossier));
        let [dossier, nom, fin] = morceaux(&entree.chemin);
        Some(EntreeArchiveVue {
            picto: picto.cloned().unwrap_or_default(),
            famille: famille_ui(famille_de(nom_entier, entree.est_dossier)),
            dossier: dossier.into(),
            nom: nom.into(),
            fin: fin.into(),
            taille: entree.taille.map(taille_lisible).unwrap_or_default().into(),
        })
    }

    // Une archive ne change pas : une relecture en fait un autre modèle.
    fn model_tracker(&self) -> &dyn ModelTracker {
        &()
    }
}
