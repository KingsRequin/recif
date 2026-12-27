//! Ce qu'une archive créée ou extraite a de plus à dire que les autres opérations. Le travail se fait dans l'appli ; ici, ses mots.

/// Des éléments à nommer : tous comptés, les premiers nommés.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cites {
    pub nombre: u64,
    pub premiers: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BilanDArchive {
    /// Les fichiers mis dans l'archive, ou sortis d'elle.
    pub fichiers: u64,
    /// Les liens laissés de côté : ils manquent à l'arrivée.
    pub liens_sautes: u64,
    /// Les fichiers que l'archive ne donne que comme copies d'un autre, qu'elle n'a pas donné : ils manquent aussi.
    pub copies_manquantes: u64,
    /// Les noms un peu changés.
    pub noms_corriges: u64,
    /// Ce qui n'a pas pu se lire, et manque à l'archive créée.
    pub illisibles: Cites,
    /// Ce qui se lit, mais dont le nom n'entre pas dans l'archive créée : il y manque aussi.
    pub refuses: Cites,
    /// Les fichiers extraits qui n'ont pas reçu la marque « venu d'Internet » de l'archive : Windows n'avertira pas.
    pub marques_perdues: u64,
    /// Ce qui a changé pendant sa lecture.
    pub changes: Cites,
    /// L'archive s'arrête sans dire qu'elle est finie : il en manque peut-être.
    pub fin_incertaine: bool,
    /// Récif ne saura pas extraire cette archive : trop d'éléments, ou de dossiers emboîtés.
    pub trop_grande: bool,
    /// Rien n'est fait : il faut d'abord une réponse.
    pub manque: Option<Manque>,
}

impl BilanDArchive {
    /// Les entrées de l'archive qui ne sont pas arrivées.
    pub fn manquants(&self) -> u64 {
        self.liens_sautes + self.copies_manquantes
    }

    /// Vrai si rien ne manque à l'arrivée, ni n'y est douteux.
    pub fn est_complet(&self) -> bool {
        let cites = [&self.illisibles, &self.refuses, &self.changes];
        let cites: u64 = cites.iter().map(|cites| cites.nombre).sum();
        let douteux = self.manquants() + self.marques_perdues + cites;
        douteux == 0 && !self.fin_incertaine && self.manque.is_none()
    }
}

/// Ce qu'il faut demander à l'utilisateur avant d'aller plus loin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manque {
    MotDePasse(recif_core::extraction::Mot),
    /// Le contenu est démesuré pour la taille de l'archive (R1707).
    Taux,
    /// Ces fichiers à compresser sont dans le nuage : les lire les télécharge.
    Nuage {
        fichiers: u64,
        octets: u64,
    },
}
