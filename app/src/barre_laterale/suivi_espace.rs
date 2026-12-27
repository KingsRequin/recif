//! Quand relire l'espace du disque que montre chaque panneau.

use std::path::{Path, PathBuf};

use recif_core::chemin::{lettre_du_chemin, meme_chemin};
use recif_core::disposition::Cote;

/// Quand relire l'espace du disque du dossier montré de chaque côté : à chaque autre dossier ou
/// onglet, et après chaque salve de la surveillance ; pas à chaque touche qui ne fait que bouger
/// le curseur, ni en passant d'un panneau à l'autre. Une seule lecture à la fois ; celle qu'un côté
/// attend n'efface pas celle de l'autre, qui est peut-être d'un autre disque.
#[derive(Debug, Default)]
pub(super) struct SuiviEspace {
    /// Le dernier dossier vu de chaque côté : (numéro de l'onglet, chemin).
    dossiers: [Option<(u64, PathBuf)>; 2],
    en_cours: bool,
    /// Le disque que chaque côté a demandé en dernier pendant la lecture en cours.
    suivantes: [Option<char>; 2],
}

impl SuiviEspace {
    /// Rend la lettre du disque à lire tout de suite, s'il le faut.
    pub(super) fn demander(
        &mut self,
        cote: Cote,
        onglet: u64,
        chemin: &Path,
        salve: bool,
    ) -> Option<char> {
        let dossier = &mut self.dossiers[cote.rang()];
        let autre = dossier
            .as_ref()
            .is_none_or(|(o, c)| *o != onglet || !meme_chemin(c, chemin));
        if !autre && !salve {
            return None;
        }
        if autre {
            *dossier = Some((onglet, chemin.to_path_buf()));
        }
        let lettre = lettre_du_chemin(chemin)?;
        if self.en_cours {
            self.suivantes[cote.rang()] = Some(lettre);
            return None;
        }
        self.en_cours = true;
        Some(lettre)
    }

    /// Ce côté ne montre plus rien : son dossier et sa demande partent.
    pub(super) fn oublier(&mut self, cote: Cote) {
        self.dossiers[cote.rang()] = None;
        self.suivantes[cote.rang()] = None;
    }

    /// La lecture en cours est finie ; rend la suivante à lancer, s'il y en a une.
    pub(super) fn finie(&mut self) -> Option<char> {
        let suivante = self.suivantes.iter().flatten().next().copied();
        for attendue in &mut self.suivantes {
            attendue.take_if(|lettre| Some(*lettre) == suivante);
        }
        self.en_cours = suivante.is_some();
        suivante
    }

    /// Vrai pendant une lecture.
    pub(super) fn occupee(&self) -> bool {
        self.en_cours
    }

    /// La lecture n'a pas pu partir : la demande suivante la relancera.
    pub(super) fn abandonner(&mut self) {
        self.en_cours = false;
        self.suivantes = [None; 2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn espace_relu_a_chaque_dossier_ou_onglet_et_apres_une_salve() {
        let mut s = SuiviEspace::default();
        assert_eq!(
            s.demander(Cote::Premier, 1, Path::new(r"E:\Visuels"), false),
            Some('E')
        );
        s.finie();
        assert_eq!(
            s.demander(Cote::Premier, 1, Path::new(r"e:\visuels"), false),
            None,
            "même dossier, même onglet : la touche suivante ne relit rien"
        );
        assert_eq!(
            s.demander(Cote::Premier, 1, Path::new(r"E:\Visuels\Logo"), false),
            Some('E')
        );
        s.finie();
        assert_eq!(
            s.demander(Cote::Premier, 2, Path::new(r"E:\Visuels\Logo"), false),
            Some('E'),
            "autre onglet"
        );
        s.finie();
        assert_eq!(
            s.demander(Cote::Premier, 2, Path::new(r"E:\Visuels\Logo"), true),
            Some('E'),
            "salve"
        );
        // Pendant une lecture : la suivante attend sa fin.
        assert_eq!(s.demander(Cote::Premier, 2, Path::new(r"C:\"), false), None);
        assert_eq!(s.finie(), Some('C'));
        assert_eq!(s.finie(), None);
    }

    #[test]
    fn chaque_panneau_fait_relire_son_disque() {
        use Cote::{Premier, Second};
        let mut s = SuiviEspace::default();
        assert_eq!(s.demander(Premier, 1, Path::new(r"E:\a"), false), Some('E'));
        // Pendant cette lecture, les deux côtés demandent : aucun n'efface l'autre.
        assert_eq!(s.demander(Second, 2, Path::new(r"C:\b"), false), None);
        assert_eq!(s.demander(Premier, 1, Path::new(r"D:\"), false), None);
        assert_eq!(s.finie(), Some('D'));
        assert_eq!(s.finie(), Some('C'));
        assert_eq!(s.finie(), None);
        // Passer de l'un à l'autre ne relit rien : chacun garde son dossier.
        assert_eq!(s.demander(Premier, 1, Path::new(r"D:\"), false), None);
        assert_eq!(s.demander(Second, 2, Path::new(r"C:\b"), false), None);
        assert!(!s.occupee());
        // Le même disque des deux côtés ne se lit qu'une fois.
        assert_eq!(s.demander(Premier, 1, Path::new(r"E:\"), false), Some('E'));
        assert_eq!(s.demander(Premier, 1, Path::new(r"C:\"), false), None);
        assert_eq!(s.demander(Second, 2, Path::new(r"C:\b"), true), None);
        assert_eq!(s.finie(), Some('C'));
        assert_eq!(s.finie(), None);
    }

    #[test]
    fn partage_reseau_sans_lettre_ne_relit_rien() {
        let mut s = SuiviEspace::default();
        assert_eq!(
            s.demander(Cote::Premier, 1, Path::new(r"\\serveur\partage"), false),
            None
        );
        assert_eq!(s.finie(), None);
        assert_eq!(
            s.demander(Cote::Premier, 1, Path::new(r"D:\"), false),
            Some('D')
        );
    }
}
