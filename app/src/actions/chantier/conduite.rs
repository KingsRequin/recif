//! La conduite des opérations : les nouvelles des ouvriers, les collages et les dépôts, et la fin de
//! chacune. Leur départ est dans `depart.rs`, ce que leur fin change aux suivantes dans `chaine.rs`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use recif_core::annulation::{Entree, Essai, Retour};
use recif_core::chemin::CleDeChemin;
use recif_core::depot::{EffetsDepot, refus_du_depot};
use recif_core::distant::DemandeDistante;
use recif_sys::donnees::{ErreurPressePapiers, Fichiers};
use recif_sys::operations::{Bilan, Demande, departs, departs_distants};

use super::archives::{EnSuspens, a_son_nom};
use super::avis::distant::est_a_garder;
use super::avis::la_bas::est_la_bas;
use super::avis::{ANNULATION_ABANDONNEE, AvisDArrivee, Fin, PLUS_LA_MEME, avis_de_fin};
use super::copie;
use super::fin::{Effets, FinDOperation, lacher};
use super::la_bas::{self, Laisses};
use super::operation::LectureEnCours;
use super::passage::{Memoire, Passage, rejouer};
use super::{
    AvisDeManque, Chantier, Depot, DesJetes, FinDeDepot, Nature, Nouvelle, Operation, Origine,
    Promesse, RIEN_A_COLLER, SansEffet, Sinon, Suite, avis_des_disparus,
};
use crate::exterieur;
use crate::navigation::nom_du_dossier;

impl Chantier {
    /// Fait `f`, puis dit si le chantier vient de se mettre au travail ou au repos.
    pub(super) fn suivre(&mut self, f: impl FnOnce(&mut Self) -> Vec<Suite>) -> Vec<Suite> {
        let avant = self.occupe();
        let mut suites = f(self);
        if self.occupe() != avant {
            suites.push(Suite::Occupation);
        }
        suites
    }

    pub(super) fn recevoir_sans_suivi(&mut self, nouvelle: Nouvelle) -> Vec<Suite> {
        match nouvelle {
            Nouvelle::Avancee { id, fait, total } => {
                match self.operations.iter_mut().find(|o| o.id == id) {
                    Some(operation) => {
                        operation.part = if total == 0 {
                            0.0
                        } else {
                            (fait as f32 / total as f32).clamp(0.0, 1.0)
                        };
                        let (fenetre, part) = (operation.fenetre, operation.part);
                        let mut suites = vec![Suite::Progression { fenetre }];
                        suites.extend(operation.des_doublons.map(|marque| Suite::Doublons {
                            fenetre,
                            marque,
                            quoi: DesJetes::Avance(part),
                        }));
                        suites
                    }
                    None => Vec::new(),
                }
            }
            Nouvelle::Finie { id, fin } => match self.operations.iter().position(|o| o.id == id) {
                Some(rang) => {
                    let operation = self.operations.remove(rang);
                    let a_attendu = operation.a_attendu;
                    let fenetre = operation.fenetre;
                    let boite = operation.des_doublons.map(|marque| (id, fenetre, marque));
                    let FinDOperation { bilan, effets } = *fin;
                    let nombre = effets.touches.len();
                    let demande = Arc::clone(&operation.demande);
                    self.suivre_les_originaux(&demande, &bilan);
                    let retirees = self.transmettre(&operation, &bilan);
                    let mut suites = self.finir(operation, &bilan, effets);
                    if let Some(boite) = boite {
                        suites.push(Self::fin_des_doublons(boite, bilan, &suites));
                        lacher(nombre, demande);
                    } else {
                        lacher(nombre, (demande, bilan));
                    }
                    // Après l'avis de l'opération : il cacherait le leur.
                    suites.extend(retirees);
                    if a_attendu {
                        suites.push(Suite::Reprise { operation: id });
                    }
                    self.liberer_les_suivantes(id);
                    suites
                }
                None => Vec::new(),
            },
            Nouvelle::PressePapiers {
                id,
                fenetre,
                dossier,
                lecture,
                demandee,
            } => {
                let Some(rang) = self.lectures.iter().position(|l| l.id == id) else {
                    return Vec::new();
                };
                let LectureEnCours {
                    annulation,
                    passages,
                    ..
                } = self.lectures.remove(rang);
                match demande_du_collage(lecture, dossier, &passages) {
                    Ok((demande, nature, memoire)) => {
                        let origine = Origine::sans_liste(fenetre);
                        self.inscrire(Operation {
                            annulation,
                            memoire,
                            ..Operation::nouvelle(id, origine, demande, nature, demandee)
                        });
                        Vec::new()
                    }
                    Err(texte) => {
                        self.refuser_la_lecture(id);
                        vec![Suite::Avis { fenetre, texte }]
                    }
                }
            }
            Nouvelle::Relus {
                id,
                origine,
                demande,
                relus,
                demandee,
            } => self.recevoir_les_relus(id, origine, demande, &relus, demandee),
            Nouvelle::PosesRelues { poses, relus } => self.recevoir_les_poses(poses, &relus),
            Nouvelle::Renoncee { fenetre, texte } => {
                let texte = texte.to_owned();
                vec![
                    Suite::Progression { fenetre },
                    Suite::Avis { fenetre, texte },
                ]
            }
            Nouvelle::Videe { id, issues } => self.recevoir_le_vidage(id, &issues),
            Nouvelle::Temoins { id, temoins } => {
                self.recevoir_les_temoins(id, temoins);
                Vec::new()
            }
        }
    }

    /// Le dépôt `depot`, sans dire l'occupation : refusé d'avance, ou lancé.
    pub(super) fn deposer_sans_suivi(&mut self, depot: Depot) -> Vec<Suite> {
        let Depot {
            origine,
            sources,
            dossier,
            effet,
            fin,
            apres_le_glisse,
            d_ailleurs,
        } = depot;
        let fenetre = origine.fenetre;
        let deplacement = effet == EffetsDepot::DEPLACEMENT;
        if !deplacement && effet != EffetsDepot::COPIE {
            return fin_du_depot(fin, Some(EffetsDepot::AUCUN));
        }
        if let Some(refus) = refus_du_depot(&sources, &dossier, effet) {
            let texte = refus.to_string();
            let mut suites = vec![Suite::Avis { fenetre, texte }];
            suites.extend(fin_du_depot(fin, None));
            return suites;
        }
        let demande = transfert(sources, dossier, deplacement);
        let nature = Nature::Transfert {
            deplacement,
            colles: None,
            fin,
            apres_le_glisse,
            d_ailleurs,
        };
        self.lancer(origine, demande, nature, Instant::now());
        Vec::new()
    }

    /// L'opération est finie : le journal, les coupés, le collage, et ce que la fenêtre montre.
    fn finir(&mut self, mut operation: Operation, bilan: &Bilan, effets: Effets) -> Vec<Suite> {
        if let Some(copie) = operation.copie.take() {
            return copie::finir(operation, &copie, bilan);
        }
        let Operation {
            id,
            fenetre,
            nature,
            genre,
            demandee,
            demande,
            sans_effet,
            a_patiente,
            disparus,
            repris,
            depuis_quoi,
            memoire,
            ..
        } = operation;
        let ailleurs = SansEffet::Abandonnee(PLUS_LA_MEME);
        if let Some(raison) = sans_effet.or_else(|| bilan.autre_element.then_some(ailleurs)) {
            let mut texte = match raison {
                SansEffet::PasCommencee(erreur) => {
                    Some(format!("L'opération n'a pas pu commencer ({erreur})."))
                }
                SansEffet::Abandonnee(avis) => Some(avis.to_owned()),
                SansEffet::DejaFait => None,
            };
            let mut disparus = disparus;
            if let Nature::Archive {
                extraction, geste, ..
            } = &nature
            {
                if let Some(texte) = &texte {
                    geste.rater(&demande, texte);
                }
                texte = geste.a_redire(*extraction);
                disparus += geste.disparus();
            }
            // Rien n'a été fait : ce que l'inverse devait défaire reste à défaire.
            let (fin, abandonne) = match nature {
                Nature::Inverse { rang, a_annuler } => {
                    let essai = Essai {
                        arrete: false,
                        avance: false,
                        restes: &departs(&demande),
                        restes_distants: &departs_distants(&demande),
                    };
                    (None, self.rendre_au_journal(rang, a_annuler.apres(essai)))
                }
                Nature::Transfert { fin, .. } => (fin, false),
                _ => (None, false),
            };
            let abandon = abandonne.then(|| ANNULATION_ABANDONNEE.to_owned());
            let disparus = avis_des_disparus(disparus);
            let phrases: Vec<String> = texte.into_iter().chain(abandon).chain(disparus).collect();
            let texte = phrases.join(" ");
            let avis = (!texte.is_empty()).then(|| match &*demande {
                // Rien n'est arrivé : cela aussi attend d'être lu.
                Demande::Distante(
                    DemandeDistante::Rapporter { .. } | DemandeDistante::Envoyer { .. },
                ) => Suite::Manque {
                    fenetre,
                    manque: AvisDeManque::simple(texte),
                },
                _ => Suite::Avis { fenetre, texte },
            });
            let mut suites: Vec<Suite> = avis.into_iter().collect();
            suites.push(Suite::Progression { fenetre });
            suites.extend(fin_du_depot(fin, None));
            return suites;
        }
        if let Nature::Archive { accords, geste, .. } = &nature
            && let Some(manque) = bilan.archive.as_ref().and_then(|archive| archive.manque)
        {
            let suspens = EnSuspens {
                origine: Origine::de(fenetre, depuis_quoi),
                accords: accords.clone(),
                geste: geste.clone(),
                demande: Arc::unwrap_or_clone(demande),
                manque,
                memoire,
            };
            return self.suspendre(id, suspens);
        }
        let mut suites = Vec::new();
        if let Nature::Transfert {
            deplacement,
            fin: Some(fin),
            ..
        } = &nature
        {
            let effet = if *deplacement {
                EffetsDepot::DEPLACEMENT
            } else {
                EffetsDepot::COPIE
            };
            suites.extend(fin_du_depot(
                Some(fin.clone()),
                depot_reussi(bilan).then_some(effet),
            ));
        }
        // Le journal d'abord : l'avis dit s'il en est la dernière entrée. Un inverse y rend ce qu'il n'a pas
        // fini de défaire (R699, R704) ; le bilan ne porte que ce qui a vraiment été fait (la corbeille : ce
        // qui y est vraiment allé).
        let Effets {
            faite,
            deplaces,
            partis,
            effaces,
            vides,
            touches,
            crees,
        } = effets;
        let a_fait = faite.is_some();
        let (rang, abandonne) = if let Nature::Inverse { rang, a_annuler } = &nature {
            self.suivre_les_rejetes(&a_annuler.faite, faite.as_ref());
            let en_route = bilan.provisoires.iter().map(|(_, ici)| ici);
            let restes: Vec<_> = bilan.restes.iter().chain(en_route).cloned().collect();
            let restes_distants = bilan.distant.as_ref().map_or(&[][..], |d| &d.restes);
            // Rien n'y est resté : sans copier une opération qui peut porter sur des milliers d'éléments.
            let retour = if restes.is_empty() && restes_distants.is_empty() {
                Retour::Fini
            } else {
                let mut a_annuler = a_annuler.clone();
                a_annuler.reprendre_en_route(&bilan.provisoires);
                a_annuler.apres(Essai {
                    arrete: bilan.annulee,
                    avance: bilan.avance,
                    restes: &restes,
                    restes_distants,
                })
            };
            let abandonne = self.rendre_au_journal(*rang, retour);
            self.retenir_ce_qui_est_en_deux(*rang, bilan, |(_, origine)| origine);
            (*rang, abandonne)
        } else {
            if nature.s_inscrit()
                && let Some(faite) = faite
            {
                self.journal.noter(id, a_son_nom(&nature, faite));
                self.retenir_les_empreintes(id, bilan);
                self.retenir_les_venus(id, bilan);
                self.retenir_ce_qui_est_en_deux(id, bilan, |(origine, _)| origine);
            }
            (id, false)
        };
        let deplaces = deplaces.into_iter();
        suites.extend(deplaces.map(|(ancien, nouveau)| Suite::Deplace { ancien, nouveau }));
        // Avant l'avis, de même : la liste perd ce qui est parti.
        self.effaces.extend(vides);
        if !effaces.is_empty() {
            suites.push(Suite::Disparus { chemins: effaces });
        }
        suites.push(Suite::Touches { chemins: touches });
        suites.extend(self.apres_un_depart(&demande, bilan));
        let (a_redire, disparus) = match &nature {
            Nature::Archive {
                extraction, geste, ..
            } => {
                if let Some(erreur) = bilan.erreurs.first().filter(|_| !bilan.annulee) {
                    geste.rater(&demande, erreur);
                }
                let a_redire = geste.a_redire(*extraction);
                // Son propre avis dit déjà ce qui lui manque.
                if let Some(archive) = &bilan.archive {
                    geste.retenir(&demande, archive);
                }
                (a_redire, disparus + geste.disparus())
            }
            _ => (None, disparus),
        };
        if est_la_bas(&demande) {
            let (issue, quand) = ((abandonne, disparus, &repris[..]), (fenetre, demandee));
            suites.extend(la_bas::suites((&demande, bilan), &nature, issue, quand));
            suites.push(Suite::Progression { fenetre });
            return suites;
        }
        let fin = Fin {
            bilan,
            partis,
            abandonne,
            // Sur une clé USB ou un partage, Ctrl+Z effacerait pour de bon ce qui vient d'être restauré.
            ctrl_z: self.ctrl_z_defera(rang) && !bilan.sans_retour,
            a_patiente,
            disparus,
            a_redire: a_redire.as_deref(),
        };
        // Choisis avant l'avis : l'avis tient tant que la sélection ne change pas.
        if !crees.is_empty() {
            suites.push(Suite::Choisir {
                fenetre,
                chemins: crees,
                renommer: a_nommer(&nature),
                lancee: demandee,
            });
        }
        let laisses = Laisses::de(&demande, bilan);
        let a_garder = (bilan.distant.as_ref())
            .filter(|distant| laisses.is_some() || est_a_garder(bilan, distant));
        suites.extend(match &*demande {
            Demande::Distante(DemandeDistante::Rapporter { dossier, .. })
                if let Some(distant) = a_garder =>
            {
                // Lu plus tard, de n'importe où : il nomme son dossier.
                let ou = nom_du_dossier(dossier);
                let texte = avis_de_fin(&nature, genre, &fin, Some(&ou));
                (texte.is_some() || laisses.is_some()).then(|| Suite::Manque {
                    fenetre,
                    manque: AvisDeManque {
                        texte: texte.unwrap_or_default(),
                        manquants: Arc::clone(&distant.manquants),
                        tus: distant.manquants_tus,
                        laisses,
                        copie: None,
                        dossier: None,
                    },
                })
            }
            Demande::Copier { dossier, .. }
            | Demande::Deplacer { dossier, .. }
            | Demande::Distante(DemandeDistante::Rapporter { dossier, .. }) => {
                AvisDArrivee::de(&nature, genre, &fin, dossier.clone()).map(|avis| Suite::Arrivee {
                    fenetre,
                    avis,
                    annulable: None,
                })
            }
            Demande::Extraire { dossier, .. } if a_fait => {
                AvisDArrivee::de(&nature, genre, &fin, dossier.clone()).map(|avis| Suite::Arrivee {
                    fenetre,
                    avis,
                    annulable: Some(id),
                })
            }
            Demande::Compresser { archive, .. } if a_fait => {
                let dossier = archive.parent().map(Path::to_owned).unwrap_or_default();
                AvisDArrivee::de(&nature, genre, &fin, dossier.clone()).map(|avis| Suite::Arrivee {
                    fenetre,
                    avis,
                    annulable: Some(id),
                })
            }
            _ => {
                avis_de_fin(&nature, genre, &fin, None).map(|texte| Suite::Avis { fenetre, texte })
            }
        });
        // Ce que l'avis dirait sans Ctrl+Z : il le dira dès que ce ne sera plus vrai.
        let sans_ctrl_z = Fin {
            ctrl_z: false,
            ..fin
        };
        let sinon = match suites.last() {
            Some(Suite::Avis { texte, .. }) => avis_de_fin(&nature, genre, &sans_ctrl_z, None)
                .filter(|sinon| sinon != texte)
                .map(Sinon::Avis),
            Some(Suite::Arrivee { avis, .. }) => {
                AvisDArrivee::de(&nature, genre, &sans_ctrl_z, avis.dossier().to_path_buf())
                    .filter(|sinon| sinon != avis)
                    .map(Sinon::Arrivee)
            }
            _ => None,
        };
        if let Some(sinon) = sinon {
            suites.push(Suite::Promesse {
                fenetre,
                promesse: Promesse::nouvelle(rang, &nature),
                sinon,
            });
        }
        if let Nature::Transfert {
            deplacement,
            colles: Some(colles),
            ..
        } = &nature
            && collage_reussi(bilan)
        {
            exterieur::avec(|e| e.collage_fait(colles, *deplacement));
            if *deplacement
                && colles.iter().map(CleDeChemin::de).collect::<HashSet<_>>() == self.coupes
            {
                suites.extend(self.oublier_les_coupes());
            }
        }
        suites.push(Suite::Progression { fenetre });
        suites
    }

    /// Vrai si Ctrl+Z défera l'entrée de ce `rang` : elle est la dernière du journal, elle ne jetterait pas que des copies
    /// uniques, et rien de ce qui a été
    /// demandé après elle et court encore ne s'y inscrira (R1369).
    pub(super) fn ctrl_z_defera(&self, rang: u64) -> bool {
        self.journal.est_la_derniere(rang)
            && !self.tout_est_seul(rang)
            && !(self.operations.iter()).any(|o| o.id > rang && o.s_inscrit())
            && !self.lectures.iter().any(|lecture| lecture.id > rang)
    }

    /// Remet au journal, à son `rang`, ce qu'un inverse n'a pas défait ; vrai s'il est abandonné.
    fn rendre_au_journal(&mut self, rang: u64, retour: Retour) -> bool {
        match retour {
            Retour::Fini => false,
            Retour::AReprendre(a_annuler) => {
                self.journal.rendre(rang, Entree::Operation(a_annuler));
                false
            }
            Retour::Abandon => true,
        }
    }

    /// Les fichiers coupés ne le sont plus : les listes se redessinent s'il y en avait.
    pub(super) fn oublier_les_coupes(&mut self) -> Vec<Suite> {
        if self.coupe_la_bas.take().is_none() && self.coupes.is_empty() {
            return Vec::new();
        }
        self.coupes.clear();
        vec![Suite::Coupes]
    }
}

/// Vrai si l'élément créé porte un nom que l'utilisateur n'a pas encore choisi.
fn a_nommer(nature: &Nature) -> bool {
    matches!(
        nature,
        Nature::Creation
            | Nature::Archive {
                extraction: false,
                ..
            }
    )
}

/// Ce qu'un collage dans `dossier` demande, sa lecture du presse-papiers revenue : copier ou déplacer
/// ses fichiers, ou l'avis qui dit pourquoi rien ne se fait. Ils ont été copiés, et le dossier choisi,
/// avant `passages` : ils les suivent. Rend aussi ce que l'opération retiendra du geste.
fn demande_du_collage(
    lecture: Result<Option<Fichiers>, ErreurPressePapiers>,
    dossier: PathBuf,
    passages: &[Rc<Passage>],
) -> Result<(Demande, Nature, Memoire), String> {
    let fichiers = lecture.map_err(|e| e.to_string())?;
    let Some(Fichiers {
        chemins,
        coupes,
        d_ailleurs,
    }) = fichiers.filter(|f| !f.chemins.is_empty())
    else {
        return Err(RIEN_A_COLLER.to_owned());
    };
    let effet = if coupes {
        EffetsDepot::DEPLACEMENT
    } else {
        EffetsDepot::COPIE
    };
    let nature = Nature::Transfert {
        deplacement: coupes,
        colles: Some(chemins.clone()),
        fin: None,
        apres_le_glisse: false,
        d_ailleurs,
    };
    let mut demande = transfert(chemins, dossier, coupes);
    let memoire = rejouer(passages, &mut demande)?;
    if let Demande::Copier { sources, dossier } | Demande::Deplacer { sources, dossier } = &demande
        && let Some(refus) = refus_du_depot(sources, dossier, effet)
    {
        return Err(refus.to_string());
    }
    Ok((demande, nature, memoire))
}

/// Déplacer, ou copier, `sources` vers `dossier` : un collage ou un dépôt.
fn transfert(sources: Vec<PathBuf>, dossier: PathBuf, deplacement: bool) -> Demande {
    if deplacement {
        Demande::Deplacer { sources, dossier }
    } else {
        Demande::Copier { sources, dossier }
    }
}

/// La suite qui dit sa fin à la source d'un dépôt, s'il en attend une.
fn fin_du_depot(fin: Option<FinDeDepot>, effet: Option<EffetsDepot>) -> Vec<Suite> {
    fin.map(|fin| Suite::FinDeDepot { fin, effet })
        .into_iter()
        .collect()
}

/// Un collage réussi : ni arrêté ni en échec, quelque chose a été fait, et rien ne reste à déplacer.
fn collage_reussi(bilan: &Bilan) -> bool {
    !bilan.annulee && bilan.erreurs.is_empty() && bilan.restes.is_empty() && bilan.faite.is_some()
}
/// Tout ce qui a été déposé est arrivé. Une copie chez un hôte ne s'annule pas : rien n'y est `faite`.
fn depot_reussi(bilan: &Bilan) -> bool {
    match &bilan.distant {
        Some(fait) if bilan.faite.is_none() => {
            !bilan.annulee && bilan.erreurs.is_empty() && fait.est_complet()
        }
        _ => collage_reussi(bilan),
    }
}
