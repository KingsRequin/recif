//! Un faux hôte : ce qu'il porte, comment il se conduit, et ce qu'il juge avant d'agir.

use recif_core::distant::connus::Identite;
use recif_core::distant::{Alias, CheminDistant, Genre, Hote, Panne, Place};

use super::arbre::{Arbre, Noeud};
use super::docker::FauxDocker;
use super::{EffacesPrevus, Geste, Pendant, SortsPrevus};
use crate::adb::garde;

/// Un hôte : son arbre, et comment il se conduit.
pub(super) struct Maison {
    pub hote: Hote,
    /// Les autres alias d'un serveur.
    pub autres: Vec<Alias>,
    pub identite: Identite,
    /// Le nom montré d'un téléphone.
    pub nom: String,
    pub depart: CheminDistant,
    pub arbre: Arbre,
    pub place: Option<Place>,
    /// Tant qu'elle est posée, personne n'entre ; un téléphone le dit dans la liste des appareils.
    pub ferme: Option<Panne>,
    pub muet: bool,
    pub interdits: Vec<CheminDistant>,
    /// Des dossiers qui se lisent seulement.
    pub proteges: Vec<CheminDistant>,
    /// Des volumes montés à part.
    pub volumes: Vec<CheminDistant>,
    pub proprietaire_refuse: bool,
    pub sans_remplacement: bool,
    /// Combien d'octets passent encore, dans un sens ou dans l'autre, avant que la session ne se coupe.
    pub avant_la_coupure: Option<u64>,
    pub liste_coupee: Option<(usize, Panne)>,
    /// Des dossiers dont la liste ne finit jamais.
    pub sans_fin: Vec<CheminDistant>,
    pub pannes: Vec<(Geste, Panne)>,
    /// Ce que devient le prochain ensemble, au lieu d'un envoi un par un.
    pub ensemble: Option<SortsPrevus>,
    /// De même, de la prochaine suppression de plusieurs fichiers.
    pub suppression: Option<EffacesPrevus>,
    pub pendant: Vec<(Geste, Pendant)>,
    pub docker: FauxDocker,
}

impl Maison {
    pub fn nouvelle(hote: Hote, nom: &str, depart: CheminDistant) -> Self {
        let mut arbre = Arbre::default();
        arbre.poser(&depart, Noeud::dossier());
        Self {
            hote,
            autres: Vec::new(),
            identite: Identite::default(),
            nom: nom.to_owned(),
            depart,
            arbre,
            place: None,
            ferme: None,
            muet: false,
            interdits: Vec::new(),
            proteges: Vec::new(),
            volumes: Vec::new(),
            proprietaire_refuse: false,
            sans_remplacement: false,
            avant_la_coupure: None,
            liste_coupee: None,
            sans_fin: Vec::new(),
            pannes: Vec::new(),
            ensemble: None,
            suppression: None,
            pendant: Vec::new(),
            docker: FauxDocker::default(),
        }
    }
}

/// Ce qu'un hôte juge avant d'agir ; chaque chemin rendu est le vrai.
impl Maison {
    pub fn permis(&self, chemin: CheminDistant) -> Result<CheminDistant, Panne> {
        match self.interdits.iter().any(|i| chemin.est_dans(i)) {
            true => Err(Panne::DroitRefuse),
            false => Ok(chemin),
        }
    }

    /// De même, pour ce qui se crée, se renomme ou s'efface : c'est son dossier qui change.
    pub fn change(&self, chemin: CheminDistant) -> Result<CheminDistant, Panne> {
        let dossier = chemin.parent().unwrap_or_else(CheminDistant::racine);
        match self.proteges.iter().any(|p| dossier.est_dans(p)) {
            true => Err(Panne::DroitRefuse),
            false => self.permis(chemin),
        }
    }

    /// Ôte un élément, dont la place revient.
    pub fn effacer(&mut self, chemin: &CheminDistant) {
        let dedans = self.arbre.tous().filter(|(c, _)| c.est_dans(chemin));
        let etats = dedans.map(|(_, noeud)| noeud.etat());
        let fichiers = etats.filter(|etat| etat.genre == Genre::Fichier);
        let rendus: u64 = fichiers.map(|etat| etat.taille).sum();
        if let Some(place) = &mut self.place {
            place.libre = place.total.min(place.libre + rendus);
        }
        self.arbre.oter(chemin);
    }

    /// Un élément qui est là, lien non suivi.
    pub fn present(&self, chemin: &CheminDistant) -> Result<(CheminDistant, &Noeud), Panne> {
        let chemin = self.permis(self.arbre.situer(chemin)?)?;
        let noeud = self.arbre.noeud(&chemin).ok_or(Panne::Introuvable)?;
        Ok((chemin, noeud))
    }

    /// De même, tous les liens suivis.
    pub fn suivi(&self, chemin: &CheminDistant) -> Result<(CheminDistant, &Noeud), Panne> {
        let chemin = self.permis(self.arbre.suivre(chemin)?)?;
        let noeud = self.arbre.noeud(&chemin).ok_or(Panne::Introuvable)?;
        Ok((chemin, noeud))
    }

    /// Un nom que rien ne porte, et que l'hôte accepte.
    pub fn libre(&self, chemin: &CheminDistant) -> Result<CheminDistant, Panne> {
        chemin.nom().ok_or(Panne::NomPris)?;
        let vrai = self.permis(self.arbre.situer(chemin)?)?;
        if self.arbre.noeud(&vrai).is_some() {
            return Err(Panne::NomPris);
        }
        let vrai = self.change(vrai)?;
        match self.hote.est_un_telephone() && garde::refuse_ce_nom(chemin) {
            true => Err(Panne::NomRefuse),
            false => Ok(vrai),
        }
    }

    /// Le volume monté le plus profond qui porte `chemin`.
    pub fn volume(&self, chemin: &CheminDistant) -> Option<&CheminDistant> {
        let volumes = self.volumes.iter().filter(|v| chemin.est_dans(v));
        volumes.max_by_key(|volume| volume.octets().len())
    }

    /// Un dossier ou un lien de premier niveau ne se change pas, ni n'y arrive (R2216) ; un fichier, si. D'un téléphone, une carte
    /// mémoire entière non plus.
    pub fn proteger(&self, chemin: &CheminDistant, genre: Genre) -> Result<(), Panne> {
        let telephone = self.hote.est_un_telephone();
        let protege = chemin.est_de_premier_niveau()
            || telephone && (garde::est_un_stockage(chemin) || self.depart.est_dans(chemin));
        match protege && !matches!(genre, Genre::Fichier | Genre::Special) {
            true => Err(Panne::PremierNiveau),
            false => Ok(()),
        }
    }

    /// Vrai si ce téléphone n'y laisse rien changer de nom : rien ne s'y envoie.
    pub fn garde(&self, chemin: &CheminDistant) -> bool {
        self.hote.est_un_telephone() && garde::est_garde(chemin)
    }

    /// Vrai chemin contre vrai chemin : le même volume, et aucun dossier gardé d'un téléphone.
    pub fn laisser_passer(&self, de: &CheminDistant, vers: &CheminDistant) -> Result<(), Panne> {
        if self.volume(de) != self.volume(vers) {
            return Err(Panne::AutreVolume);
        }
        match self.hote.est_un_telephone() {
            true => garde::permettre(de, vers),
            false => Ok(()),
        }
    }

    /// Le fichier provisoire à mettre à sa place.
    pub fn provisoire(&self, chemin: &CheminDistant) -> Result<CheminDistant, Panne> {
        if !chemin.est_provisoire() {
            return Err(Panne::Interne);
        }
        self.change(self.present(chemin)?.0)
    }
}
