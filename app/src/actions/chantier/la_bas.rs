//! Ce que la fin d'une opération change chez un hôte distant, que rien ne surveille (R2222) : c'est elle qui fait relire les
//! listes, et choisir ce qui y est apparu.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use recif_core::annulation::Inverse;
use recif_core::citation::citer;
use recif_core::distant::{
    AEffacer, BilanDistant, CheminDistant, Defaut, DemandeDistante, LieuDistant, Manquant,
    NomDistant, Rapporte, Recense,
};
use recif_core::format::{accorder, elements, nombre};
use recif_sys::operations::{Bilan, Demande};

use super::avis::la_bas::{dire, est_a_garder};
use super::operation::Nature;
use super::{Suite, avis_des_disparus};
use crate::ailleurs::adresse::hote_cite;
use crate::ailleurs::meme_hote::est_le_meme;

/// Un hôte distant a changé, ou a pu changer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HoteChange {
    /// Les dossiers dont la liste n'est peut-être plus la même.
    dossiers: Vec<LieuDistant>,
    /// Ce qui a pu en partir, avec tout ce qu'il contient.
    partis: HashSet<LieuDistant>,
    /// Ils l'ont tous quitté.
    tous: bool,
    /// Ceux qu'une suppression a pris, à coup sûr.
    effaces: Vec<LieuDistant>,
    /// Voir [`BilanDistant::renommes`].
    renommes: Vec<(LieuDistant, LieuDistant)>,
}

impl HoteChange {
    pub(super) fn de(demande: &Demande, bilan: &Bilan) -> Self {
        let mut change = Self {
            tous: !est_a_garder(bilan) && !bilan.annulee,
            ..Self::default()
        };
        match demande {
            Demande::Distante(demande) => {
                let ici = demande.lieu();
                change.dossiers.push(ici.clone());
                match demande {
                    DemandeDistante::Deplacer { de, noms, vers } => {
                        change.dossiers.push(de.avec(vers.clone()));
                        change.partis = noms.iter().map(|nom| de.joindre(nom)).collect();
                    }
                    DemandeDistante::Supprimer { de, noms, .. } => {
                        change.partis = noms.iter().map(|nom| de.joindre(nom)).collect();
                        // Sans bilan de l'hôte, elle n'a pas commencé.
                        if let Some(fait) = bilan.distant.as_ref().filter(|f| f.incertains == 0) {
                            let partis = change.partis.iter().cloned();
                            change.effaces = partis.filter(|l| !fait.restes.contains(l)).collect();
                        }
                    }
                    DemandeDistante::Renommer { dans, nom, .. } => {
                        change.partis = HashSet::from([dans.joindre(nom)]);
                    }
                    DemandeDistante::Rapporter { .. }
                    | DemandeDistante::Envoyer { .. }
                    | DemandeDistante::Creer { .. } => {}
                }
            }
            Demande::Inverse(Inverse::RenommageDistant { paires }) => {
                let lieux = paires.iter().flat_map(|(ici, avant)| [ici, avant]);
                change.dossiers = lieux.filter_map(LieuDistant::parent).collect();
                change.partis = paires.iter().map(|(ici, _)| ici.clone()).collect();
            }
            _ => {}
        }
        if let Some(fait) = &bilan.distant {
            change.dossiers.extend_from_slice(&fait.changes_ailleurs);
            change.renommes.clone_from(&fait.renommes);
        }
        change.dossiers.sort();
        change.dossiers.dedup();
        change
    }

    /// Vrai si `lieu` n'est plus là, sans même relire.
    pub fn est_parti(&self, lieu: &LieuDistant) -> bool {
        self.tous && self.partis.contains(lieu)
    }

    pub fn effaces(&self) -> &[LieuDistant] {
        &self.effaces
    }

    pub fn renommes(&self) -> &[(LieuDistant, LieuDistant)] {
        &self.renommes
    }

    /// Vrai si la liste de `lieu` est à relire.
    pub fn concerne(&self, lieu: &LieuDistant) -> bool {
        let dedans =
            |parti: &LieuDistant| parti.hote == lieu.hote && lieu.chemin.est_dans(&parti.chemin);
        self.dossiers.contains(lieu) || self.partis.iter().any(dedans)
    }
}

/// Les originaux d'un déplacement vers ce PC, dont la copie est arrivée et vérifiée. Rien ne les efface sans une réponse.
#[derive(Clone, Debug, PartialEq)]
pub struct Originaux {
    pub de: LieuDistant,
    /// Ceux des éléments désignés dont quelque chose est arrivé.
    pub noms: Vec<NomDistant>,
    fichiers: Vec<Rapporte>,
    dossiers: Vec<CheminDistant>,
}

impl Originaux {
    /// Ceux de `demande`, si elle en a. Arrêtée, elle n'en propose aucun : l'utilisateur a changé d'avis.
    pub(super) fn de(demande: &Demande, bilan: &Bilan) -> Option<Self> {
        let Demande::Distante(DemandeDistante::Rapporter { de, .. }) = demande else {
            return None;
        };
        let fait = bilan.distant.as_ref().filter(|_| !bilan.annulee)?;
        Self::dans(de.clone(), fait.originaux.clone(), fait.dossiers.clone())
    }

    /// Ceux-là, sous `de` ; `None` s'il n'y en a pas.
    pub fn dans(
        de: LieuDistant,
        fichiers: Vec<Rapporte>,
        dossiers: Vec<CheminDistant>,
    ) -> Option<Self> {
        let chemins = fichiers.iter().map(|f| &f.original.chemin).chain(&dossiers);
        let segments = de.chemin.segments().count();
        let premiers = chemins.filter_map(|c| c.segments().nth(segments));
        let mut vus = HashSet::new();
        let noms: Vec<_> = premiers.filter(|nom| vus.insert(nom.clone())).collect();
        (!noms.is_empty()).then_some(Self {
            de,
            noms,
            fichiers,
            dossiers,
        })
    }

    /// Tout ce qui s'effacera avec eux, le contenu des dossiers compris.
    pub fn elements(&self) -> Vec<Recense> {
        let fichiers = self.fichiers.iter().map(|f| (&f.original.chemin, false));
        let elements = fichiers.chain(self.dossiers.iter().map(|dossier| (dossier, true)));
        let recense = |(chemin, est_un_dossier): (&CheminDistant, _)| Recense {
            chemin: chemin.clone(),
            est_un_dossier,
        };
        elements.map(recense).collect()
    }

    pub fn demande(self) -> DemandeDistante {
        let Self {
            de,
            noms,
            fichiers,
            dossiers,
        } = self;
        let quoi = AEffacer::Originaux { fichiers, dossiers };
        DemandeDistante::Supprimer { de, noms, quoi }
    }
}

/// L'avis d'un manque, et ce qui manque, un par un.
#[derive(Clone, Debug, PartialEq)]
pub struct AvisDeManque {
    pub texte: String,
    pub manquants: Arc<[Manquant]>,
    /// Combien d'autres n'y tiennent pas.
    pub tus: usize,
    /// Ce qu'un déplacement vers ce PC a laissé chez l'hôte ; son bouton propose d'en effacer les originaux (R2212).
    pub laisses: Option<Laisses>,
    /// Il propose de renvoyer cette copie ouverte (`ailleurs::ouverts`).
    pub copie: Option<u64>,
    /// Il propose de montrer ce dossier de ce PC.
    pub dossier: Option<PathBuf>,
}

impl AvisDeManque {
    /// Une phrase, sans rien à lister.
    pub fn simple(texte: String) -> Self {
        Self {
            texte,
            manquants: Arc::default(),
            tus: 0,
            laisses: None,
            copie: None,
            dossier: None,
        }
    }

    /// Ce qu'il dit, avec ce qui est encore là-bas.
    pub fn dit(&self) -> String {
        let laisses = self.laisses.as_ref().and_then(Laisses::dire);
        let phrases = [Some(self.texte.clone()), laisses].into_iter().flatten();
        let phrases = phrases.filter(|phrase| !phrase.is_empty());
        phrases.collect::<Vec<_>>().join(" ")
    }

    /// Les originaux qu'il propose d'effacer.
    pub fn originaux(&self) -> Option<&Originaux> {
        self.laisses.as_ref()?.originaux.as_ref()
    }

    /// `partis` ont quitté leur hôte. Faux s'il n'a plus rien à dire : tout ce qu'il proposait est parti, et rien ne manque.
    pub fn suivre_les_partis(&mut self, partis: &[LieuDistant]) -> bool {
        let Some(laisses) = &mut self.laisses else {
            return true;
        };
        let proposait = laisses.originaux.is_some();
        laisses.oublier(partis);
        !proposait || laisses.originaux.is_some() || !self.manquants.is_empty() || self.tus > 0
    }
}

/// Ce qu'un F8 vers ce PC n'a pas enlevé de là-bas : tout ce qu'il désignait.
#[derive(Clone, Debug, PartialEq)]
pub struct Laisses {
    de: LieuDistant,
    noms: Vec<NomDistant>,
    /// Ceux dont la copie est arrivée, que l'avis propose d'effacer.
    pub originaux: Option<Originaux>,
}

impl Laisses {
    /// Ceux de `demande`, si c'est un F8.
    pub(super) fn de(demande: &Demande, bilan: &Bilan) -> Option<Self> {
        let Demande::Distante(DemandeDistante::Rapporter {
            de,
            noms,
            pour_deplacer: true,
            ..
        }) = demande
        else {
            return None;
        };
        Some(Self {
            de: de.clone(),
            noms: noms.clone(),
            originaux: Originaux::de(demande, bilan),
        })
    }

    /// `originaux`, et ces autres, qui ne sont pas arrivés.
    pub fn avec(originaux: Originaux, autres: impl IntoIterator<Item = NomDistant>) -> Self {
        Self {
            de: originaux.de.clone(),
            noms: originaux.noms.iter().cloned().chain(autres).collect(),
            originaux: Some(originaux),
        }
    }

    /// Où ils sont encore, ceux que rien ne propose d'effacer compris.
    pub fn dire(&self) -> Option<String> {
        let ou = citer(&hote_cite(&self.de.hote)).to_string();
        let copies = (self.originaux.as_ref()).map_or(0, |originaux| originaux.noms.len());
        Some(match self.noms.len() {
            0 => return None,
            1 => format!("L'original est encore sur {ou}."),
            n => {
                let dont = match copies {
                    0 => String::new(),
                    _ if copies == n => String::new(),
                    _ => format!(
                        ", dont {} {} sur ce PC",
                        nombre(copies as u64),
                        accorder(copies as u64, "copié", "copiés")
                    ),
                };
                format!(
                    "Les {} originaux sont encore sur {ou}{dont}.",
                    nombre(n as u64)
                )
            }
        })
    }

    /// `partis` ont quitté leur hôte, avec tout ce qu'ils contenaient.
    fn oublier(&mut self, partis: &[LieuDistant]) {
        let de = &self.de;
        let reste = |chemin: &CheminDistant| {
            let parti =
                |p: &LieuDistant| est_le_meme(&p.hote, &de.hote) && chemin.est_dans(&p.chemin);
            !partis.iter().any(parti)
        };
        self.noms.retain(|nom| reste(&de.chemin.joindre(nom)));
        self.originaux = self.originaux.take().and_then(|originaux| {
            let Originaux {
                de,
                mut fichiers,
                mut dossiers,
                ..
            } = originaux;
            fichiers.retain(|fichier| reste(&fichier.original.chemin));
            dossiers.retain(|dossier| reste(dossier));
            Originaux::dans(de, fichiers, dossiers)
        });
    }
}

/// Ce que dit et fait la fin de `demande`, qui change un hôte. `disparus` : combien d'éléments de ce PC l'ont
/// quittée ; `repris` : ceux qu'une autre appli a retirés avant leur copie.
pub(super) fn suites(
    (demande, bilan): (&Demande, &Bilan),
    nature: &Nature,
    (abandonne, disparus, repris): (bool, usize, &[String]),
    (fenetre, lancee): (u64, Instant),
) -> Vec<Suite> {
    let vide = BilanDistant::default();
    let fait = bilan.distant.as_ref().unwrap_or(&vide);
    let mut suites = Vec::new();
    // Choisis avant l'avis : il tient tant que la sélection ne change pas.
    if !fait.crees.is_empty() {
        suites.push(Suite::ChoisirAilleurs {
            fenetre,
            lieux: fait.crees.clone(),
            renommer: matches!(nature, Nature::Creation),
            lancee,
        });
    }
    suites.push(Suite::HoteChange(HoteChange::de(demande, bilan)));
    let phrases = [
        dire(demande, bilan, abandonne),
        avis_des_disparus(disparus),
        avis_des_repris(repris),
    ];
    let texte = phrases.into_iter().flatten().collect::<Vec<_>>().join(" ");
    if texte.is_empty() {
        return suites;
    }
    suites.push(match est_a_garder(bilan) || !repris.is_empty() {
        true => Suite::Manque {
            fenetre,
            manque: AvisDeManque {
                texte,
                manquants: avec_les_repris(&fait.manquants, repris),
                tus: fait.manquants_tus,
                laisses: None,
                copie: None,
                dossier: None,
            },
        },
        false => Suite::Avis { fenetre, texte },
    });
    suites
}

/// « L'autre appli a retiré « a.txt » avant sa copie. » ; plusieurs, la liste de l'avis les nomme.
fn avis_des_repris(repris: &[String]) -> Option<String> {
    match repris {
        [] => None,
        [seul] => Some(format!(
            "L'autre appli a retiré {} avant sa copie.",
            citer(seul)
        )),
        _ => Some(format!(
            "L'autre appli a retiré {} avant leur copie.",
            elements(repris.len())
        )),
    }
}

/// Ce qui manque, avec ceux que l'autre appli a repris.
fn avec_les_repris(manquants: &Arc<[Manquant]>, repris: &[String]) -> Arc<[Manquant]> {
    if repris.is_empty() {
        return Arc::clone(manquants);
    }
    let repris = repris.iter().map(|nom| Manquant {
        chemin: nom.clone(),
        defaut: Defaut::Rate,
        raison: "L'autre appli l'a retiré avant sa copie.".into(),
    });
    repris.chain(manquants.iter().cloned()).collect()
}

#[cfg(test)]
mod tests {
    use recif_core::distant::{Alias, Hote};

    use super::*;

    /// Un F8 de `noms` dossiers de `/srv`, dont les premiers sont arrivés.
    fn laisses(noms: usize, arrives: usize) -> Laisses {
        let de = LieuDistant {
            hote: Hote::Serveur(Alias::new("alpha").unwrap()),
            chemin: CheminDistant::new("/srv").unwrap(),
        };
        let noms = (0..noms).map(|n| NomDistant::new(format!("d{n}")).unwrap());
        let noms: Vec<_> = noms.collect();
        let dossiers = noms[..arrives].iter().map(|nom| de.chemin.joindre(nom));
        let originaux = Originaux::dans(de.clone(), Vec::new(), dossiers.collect());
        Laisses {
            de,
            noms,
            originaux,
        }
    }

    fn dit(noms: usize, arrives: usize) -> String {
        let dit = laisses(noms, arrives).dire().unwrap_or_default();
        dit.replace(['\u{2068}', '\u{2069}'], "")
            .replace(['\u{a0}', '\u{202f}'], " ")
    }

    #[test]
    fn tous_se_comptent_et_les_arrives_a_part() {
        assert_eq!(dit(0, 0), "");
        assert_eq!(dit(1, 1), "L'original est encore sur « alpha ».");
        assert_eq!(dit(1, 0), "L'original est encore sur « alpha ».");
        assert_eq!(
            dit(2000, 2000),
            "Les 2 000 originaux sont encore sur « alpha »."
        );
        assert_eq!(dit(3, 0), "Les 3 originaux sont encore sur « alpha ».");
        let partiel = "Les 3 originaux sont encore sur « alpha », dont 1 copié sur ce PC.";
        assert_eq!(dit(3, 1), partiel);
        let partiel = "Les 2 001 originaux sont encore sur « alpha », dont 2 000 copiés sur ce PC.";
        assert_eq!(dit(2001, 2000), partiel);
    }

    /// Tant qu'il en reste, ou que des noms manquent, l'avis reste ; un voisin au nom proche n'y change rien.
    #[test]
    fn l_avis_dure_autant_que_ce_qu_il_propose() {
        let parti = |chemin: &str| LieuDistant {
            hote: Hote::Serveur(Alias::new("alpha").unwrap()),
            chemin: CheminDistant::new(chemin).unwrap(),
        };
        let mut avis = AvisDeManque {
            texte: String::new(),
            manquants: [].into(),
            tus: 0,
            laisses: Some(laisses(12, 2)),
            copie: None,
            dossier: None,
        };
        assert!(avis.suivre_les_partis(&[parti("/srv/d10"), parti("/autre/d1")]));
        assert_eq!(avis.originaux().unwrap().noms.len(), 2);
        assert!(avis.suivre_les_partis(&[parti("/srv/d1")]));
        assert_eq!(avis.originaux().unwrap().noms.len(), 1);
        let mut incomplet = avis.clone();
        incomplet.tus = 1;
        assert!(incomplet.suivre_les_partis(&[parti("/srv/d0")]));
        assert_eq!(incomplet.originaux(), None);
        assert!(!avis.suivre_les_partis(&[parti("/srv")]));
    }
}
