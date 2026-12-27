//! Où une opération finie a mis les éléments, pour ce qui a été demandé avant sa fin (R675). Viser le mauvais
//! élément est pire que dire « n'existe plus » : seul ce que Windows a confirmé se suit, et dans le doute, le
//! chemin demandé reste.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use recif_core::annulation::{AAnnuler, Faite, Inverse, Journal};
use recif_core::chemin::{CleDeChemin, ClesDesAncetres, rebaser};
use recif_core::distant::DemandeDistante;
use recif_sys::operations::{Bilan, Demande};

use super::corbeille::est_jete;
use super::{Chantier, Nature, Operation};

/// Ce qu'une opération a changé de chemin. Tout vaut en même temps : deux éléments peuvent avoir échangé
/// leurs noms.
#[derive(Debug, Default)]
pub(super) struct Suivi {
    paires: Vec<(PathBuf, PathBuf)>,
    departs: Rangs,
    arrivees: Rangs,
    /// Les chemins quittés où il y a de nouveau quelque chose (`Bilan::repris`) : on ne sait pas si une demande y vise l'élément parti ou le
    /// nouveau venu.
    repris: HashSet<CleDeChemin>,
    /// C'est un renommage, fait ou défait : une suppression aussi le suit.
    renommage: bool,
}

/// Le rang de la paire qui part d'un chemin, ou qui y arrive ; `None` si plus d'une y prétend.
type Rangs = HashMap<CleDeChemin, Option<usize>>;

impl Suivi {
    /// Ce qu'une opération de cette `nature`, finie sur `bilan`, a sûrement changé de chemin.
    pub fn de(nature: &Nature, bilan: &Bilan) -> Self {
        // Un dossier annoncé avant son contenu est encore, en partie, là d'où il part.
        let restes: HashSet<_> = bilan.restes.iter().map(|c| cle(c)).collect();
        let paires: Vec<_> = (paires(bilan).into_iter())
            .filter(|(avant, _)| !restes.contains(&cle(avant)))
            .collect();
        let repris: HashSet<_> = bilan.repris.iter().map(|c| cle(c)).collect();
        if paires.is_empty() && repris.is_empty() {
            return Self::default();
        }
        let mut departs = Rangs::new();
        let mut arrivees = Rangs::new();
        for (rang, (avant, apres)) in paires.iter().enumerate() {
            ranger(&mut departs, avant, rang);
            ranger(&mut arrivees, apres, rang);
        }
        departs.extend(repris.iter().map(|cle| (cle.clone(), None)));
        // Arrivé deux fois au même endroit : un dossier fondu dans l'autre, ou un fichier remplacé.
        let mut vus = HashSet::new();
        let doubles = bilan.crees.iter().map(|c| cle(c));
        let doubles: Vec<_> = doubles.filter(|cle| !vus.insert(cle.clone())).collect();
        let douteux = bilan.douteux.iter().chain(&bilan.fusions).map(|c| cle(c));
        arrivees.extend(douteux.chain(doubles).map(|cle| (cle, None)));
        Self {
            paires,
            departs,
            arrivees,
            repris,
            renommage: est_un_renommage(nature),
        }
    }

    fn est_vide(&self) -> bool {
        self.paires.is_empty()
    }

    /// Vrai si `demande` a le droit de le suivre. Une suppression ne suit qu'un renommage : après un
    /// déplacement, elle est abandonnée (R685).
    pub fn vaut_pour(&self, demande: &Demande) -> bool {
        let suppression = matches!(
            demande,
            Demande::Corbeille { .. } | Demande::Supprimer { .. }
        );
        !self.est_vide() && (self.renommage || !suppression)
    }

    /// Vrai si `chemin`, ou un dossier au-dessus, mène désormais à un autre élément que celui qui en est parti.
    pub fn est_repris(&self, chemin: &Path) -> bool {
        !self.repris.is_empty()
            && (ClesDesAncetres::de(chemin).iter()).any(|cle| self.repris.contains(cle))
    }

    /// Où est maintenant l'élément qui était à `chemin`, si lui ou un dossier au-dessus a sûrement bougé.
    pub fn suivre(&self, chemin: &Path) -> Option<PathBuf> {
        let rang = le_plus_proche(&self.departs, chemin)??;
        let (avant, apres) = &self.paires[rang];
        let suivi = rebaser(chemin, avant, apres)?;
        // Par le chemin inverse, il faut retrouver le même : sinon, un autre y a pris sa place.
        (le_plus_proche(&self.arrivees, &suivi)? == Some(rang)).then_some(suivi)
    }

    /// Fait suivre les chemins de `demande` ; vrai si l'un d'eux a changé. D'un élément qui n'est pas encore
    /// là, seul le dossier suit : le nom demandé reste.
    pub fn rebaser(&self, demande: &mut Demande) -> bool {
        if !self.vaut_pour(demande) {
            return false;
        }
        let mut suivie = demande.clone();
        match &mut suivie {
            Demande::Copier { sources, dossier } | Demande::Deplacer { sources, dossier } => {
                self.deplacer(sources);
                self.deplacer([dossier]);
            }
            Demande::Corbeille { cibles } | Demande::Supprimer { cibles } => self.deplacer(cibles),
            Demande::Renommer { chemin, .. } => self.deplacer([chemin]),
            Demande::Creer { dossier, .. } => self.deplacer([dossier]),
            Demande::RenommerEnLot { paires } => {
                for (avant, apres) in paires {
                    self.renommer_sur_place(avant, apres);
                }
            }
            Demande::Compresser { sources, archive } => {
                self.deplacer(sources);
                self.deplacer_le_dossier(archive);
            }
            Demande::Extraire { archive, dossier } => self.deplacer([archive, dossier]),
            // « Restaurer » peut attendre : l'élément revient dans son dossier, là où il est maintenant.
            Demande::Inverse(Inverse::Restaurer(elements)) => {
                for element in elements {
                    self.deplacer_le_dossier(&mut element.origine);
                }
            }
            Demande::Distante(DemandeDistante::Rapporter { dossier, .. }) => {
                self.deplacer([dossier]);
            }
            Demande::Distante(DemandeDistante::Envoyer { sources, .. }) => self.deplacer(sources),
            // Rien n'en est sur ce PC.
            Demande::Distante(_) | Demande::Inverse(Inverse::RenommageDistant { .. }) => {}
            // Ctrl+Z est refusé tant qu'une opération est en cours : il n'en attend jamais une.
            Demande::Inverse(
                Inverse::Deplacer(_) | Inverse::RenommerEnLot { .. } | Inverse::Corbeille(_),
            ) => {}
        }
        if mele(&suivie) && !mele(demande) {
            return false;
        }
        let change = suivie != *demande;
        *demande = suivie;
        change
    }

    fn deplacer<'a>(&self, chemins: impl IntoIterator<Item = &'a mut PathBuf>) {
        for chemin in chemins {
            if let Some(suivi) = self.suivre(chemin) {
                *chemin = suivi;
            }
        }
    }

    /// `voulu` n'existe pas encore : un autre a pu quitter ce nom, il ne l'emmène pas.
    fn deplacer_le_dossier(&self, voulu: &mut PathBuf) {
        let dossier = voulu.parent().and_then(|dossier| self.suivre(dossier));
        if let (Some(dossier), Some(nom)) = (dossier, voulu.file_name()) {
            *voulu = dossier.join(nom);
        }
    }

    /// Un renommage se fait dans le dossier de l'élément, où qu'il soit : `apres` va avec `avant`, sinon
    /// renommer le ramènerait d'où il vient de partir.
    fn renommer_sur_place(&self, avant: &mut PathBuf, apres: &mut PathBuf) {
        if let (Some(suivi), Some(nom)) = (self.suivre(avant), apres.file_name()) {
            *apres = suivi.with_file_name(nom);
            *avant = suivi;
        }
    }
}

pub(super) fn cle(chemin: &Path) -> CleDeChemin {
    CleDeChemin::des_composants(chemin)
}

fn ranger(rangs: &mut Rangs, chemin: &Path, rang: usize) {
    let deja = rangs.insert(cle(chemin), Some(rang));
    if deja.is_some() {
        rangs.insert(cle(chemin), None);
    }
}

/// Ce que `rangs` dit de `chemin`, ou du plus proche dossier au-dessus dont il parle.
fn le_plus_proche(rangs: &Rangs, chemin: &Path) -> Option<Option<usize>> {
    let cles = ClesDesAncetres::de(chemin);
    cles.iter().find_map(|cle| rangs.get(cle)).copied()
}

/// Vrai si `demande` déplace ensemble des éléments de la corbeille et d'autres : le moteur la refuserait tout
/// entière, pour un seul qui vient d'en sortir.
fn mele(demande: &Demande) -> bool {
    let Demande::Deplacer { sources, .. } = demande else {
        return false;
    };
    let jetes = sources.iter().filter(|source| est_jete(source)).count();
    jetes != 0 && jetes != sources.len()
}

/// Ce que l'opération a fait, avec ce qu'un renommage en lot a laissé sous un nom provisoire : cela se suit, et se
/// défait, comme le reste.
pub(super) fn faite_et_en_route(bilan: &Bilan) -> Option<Cow<'_, Faite>> {
    if bilan.provisoires.is_empty() {
        return bilan.faite.as_ref().map(Cow::Borrowed);
    }
    let mut paires = match &bilan.faite {
        Some(Faite::RenommageEnLot { paires }) => paires.clone(),
        _ => Vec::new(),
    };
    paires.extend(bilan.provisoires.iter().cloned());
    Some(Cow::Owned(Faite::RenommageEnLot { paires }))
}

/// Ce que `bilan` dit avoir changé de chemin, d'où vers où.
pub(super) fn paires(bilan: &Bilan) -> Vec<(PathBuf, PathBuf)> {
    match faite_et_en_route(bilan).as_deref() {
        Some(
            Faite::Deplacement { paires }
            | Faite::RenommageEnLot { paires }
            | Faite::Restauration { paires },
        ) => paires.clone(),
        Some(Faite::Renommage { avant, apres }) => vec![(avant.clone(), apres.clone())],
        Some(
            Faite::Copie { .. }
            | Faite::Archive { .. }
            | Faite::Creation { .. }
            | Faite::Corbeille { .. }
            | Faite::RenommageDistant { .. },
        )
        | None => Vec::new(),
    }
}

impl Chantier {
    /// Garde, pour le jour où l'opération `rang` se défera, les places d'où ses dossiers ne sont qu'en partie partis, ou
    /// revenus (`Bilan::en_deux`) : `origine` dit laquelle des deux d'un couple de `bilan`.
    pub(super) fn retenir_ce_qui_est_en_deux(
        &mut self,
        rang: u64,
        bilan: &Bilan,
        origine: impl Fn(&(PathBuf, PathBuf)) -> &PathBuf,
    ) {
        if bilan.en_deux.is_empty() {
            return;
        }
        let en_deux = (bilan.en_deux.iter()).map(|paire| CleDeChemin::de(origine(paire)));
        let (journal, operations) = (&self.journal, &self.operations);
        (self.en_deux).retain(|&rang, _| se_defera(journal, operations, rang));
        self.en_deux.entry(rang).or_default().extend(en_deux);
    }
}

/// Vrai si l'opération `rang` peut encore se défaire, ou se défait.
pub(super) fn se_defera(journal: &Journal, operations: &[Operation], rang: u64) -> bool {
    let se_defait =
        |o: &Operation| matches!(o.nature, Nature::Inverse { rang: sien, .. } if sien == rang);
    journal.contient(rang) || operations.iter().any(se_defait)
}

/// Vrai pour un renommage, et pour l'annulation d'un renommage.
fn est_un_renommage(nature: &Nature) -> bool {
    matches!(
        nature,
        Nature::Renommage
            | Nature::Inverse {
                a_annuler: AAnnuler {
                    faite: Faite::Renommage { .. } | Faite::RenommageEnLot { .. },
                    ..
                },
                ..
            }
    )
}

#[cfg(test)]
mod tests;
