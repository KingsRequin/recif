//! Ce qui change chez un hôte, mené comme l'appli le mène, chez de faux hôtes et depuis un vrai dossier d'essai.

use std::sync::mpsc;

use recif_core::distant::Defaut;

use super::*;

mod ensemble;
mod envoyer;
mod gestes;
mod liaison;
mod renvoyer;
mod supprimer;

pub(super) struct Loin {
    pub ici: tempfile::TempDir,
    pub faux: Faux,
    pub hote: Hote,
    pub annulation: Annulation,
}

impl Loin {
    /// Chez un serveur, dont le dossier `/srv/app` est vide.
    pub fn serveur() -> Self {
        let faux = Faux::default();
        let hote = faux.serveur("alpha");
        faux.dossier(&hote, "/srv/app");
        Self::chez(faux, hote)
    }

    pub fn telephone() -> Self {
        let faux = Faux::default();
        let hote = faux.telephone("SERIE-1", "Essai");
        faux.dossier(&hote, "/sdcard/DCIM");
        Self::chez(faux, hote)
    }

    fn chez(faux: Faux, hote: Hote) -> Self {
        Self {
            ici: tempfile::tempdir().unwrap(),
            faux,
            hote,
            annulation: Annulation::new(),
        }
    }

    pub fn lieu(&self, ou: &str) -> LieuDistant {
        LieuDistant {
            hote: self.hote.clone(),
            chemin: chemin(ou),
        }
    }

    /// Pose un fichier sur ce PC ; rend l'élément de premier niveau qui le porte.
    pub fn poser(&self, nom: &str, contenu: &str) -> PathBuf {
        let la = self.ici.path().join(nom);
        fs::create_dir_all(la.parent().unwrap()).unwrap();
        fs::write(la, contenu).unwrap();
        let premier = Path::new(nom).components().next().unwrap();
        self.ici.path().join(premier)
    }

    pub fn fichier(&self, ou: &str, contenu: &str) {
        self.faux.fichier(&self.hote, ou, contenu);
    }

    pub fn contenu(&self, ou: &str) -> Option<String> {
        let octets = self.faux.contenu(&self.hote, ou)?;
        Some(String::from_utf8(octets).unwrap())
    }

    pub fn tout(&self) -> Vec<String> {
        self.faux.tout(&self.hote)
    }

    /// Ce que porte ce dossier, provisoires compris.
    pub fn dans(&self, dossier: &str) -> Vec<String> {
        let dossier = format!("{dossier}/");
        let tout = self.tout().into_iter();
        tout.filter_map(|c| Some(c.strip_prefix(&dossier)?.to_owned()))
            .filter(|c| !c.is_empty())
            .collect()
    }

    pub fn mener(&self, demande: Demande) -> Bilan {
        let options = Options {
            racine: Some(self.ici.path().to_owned()),
            sans_fenetre: true,
            ..Options::default()
        };
        let (envoi, fin) = mpsc::channel();
        let rappel = Box::new(move |avancee| {
            if let Avancee::Fin(bilan) = avancee {
                envoi.send(*bilan).unwrap();
            }
        });
        let corbeille = Box::new(|_| panic!("la corbeille de ce PC n'y est pour rien"));
        let lieux = Arc::new(self.faux.clone());
        let annulation = self.annulation.clone();
        operer_avec(lieux, demande, options, annulation, corbeille, rappel).unwrap();
        let bilan = fin.recv().unwrap();
        assert_eq!(self.faux.sessions_ouvertes(), 0);
        bilan
    }

    pub fn distante(&self, demande: DemandeDistante) -> Bilan {
        self.mener(Demande::Distante(demande))
    }

    /// Envoie, la question ayant cité `cites`.
    pub fn envoyer(
        &self,
        sources: Vec<PathBuf>,
        vers: &str,
        si_pris: SiPris,
        cites: &[&str],
    ) -> Bilan {
        self.distante(DemandeDistante::Envoyer {
            sources,
            vers: self.lieu(vers),
            si_pris,
            cites: noms(cites),
            attendus: Vec::new(),
            recreer: false,
            nuage_accepte: false,
        })
    }
}

pub(super) fn noms(noms: &[&str]) -> Vec<NomDistant> {
    let noms = noms.iter();
    noms.map(|nom| NomDistant::new(*nom).unwrap()).collect()
}

/// Les manquants d'un bilan : leur chemin, et leur défaut.
pub(super) fn manques(bilan: &Bilan) -> Vec<(String, Defaut)> {
    let manquants = distant(bilan).manquants.iter();
    manquants.map(|m| (m.chemin.clone(), m.defaut)).collect()
}

pub(super) fn affiches(lieux: &[LieuDistant]) -> Vec<String> {
    lieux.iter().map(|l| l.chemin.affiche()).collect()
}
