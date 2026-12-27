//! Envoyer plusieurs petits fichiers à la fois au téléphone. Seul, chacun paie trois commandes et une dizaine d'allers-retours ; ici, une
//! étape se demande pour tous d'un trait, et un même shell donne leur nom à plusieurs. Ce qui est jugé, et relu, est le même que pour
//! un seul (`ecriture`, `gestes`).

use std::time::Duration;

use recif_core::apercu::Jeton;
use recif_core::distant::adb::{self, BLOC_MAX, CHEMIN_MAX, Geste, marque};
use recif_core::distant::commande::Commande;
use recif_core::distant::{CheminDistant, Etat, Genre, Panne};

use super::commandes::{Fin, GRACE};
use super::ecriture::date;
use super::gestes::verdict_d_un_nom;
use super::poste::ECRITURE;
use super::prise::Prise;
use super::{SessionAdb, Vu, garde, lire_un_etat, lire_une_phrase};
use crate::ensemble::{Envoyes, Petit, Sort};
use crate::provisoire::{DROITS, un_provisoire};

/// Combien de noms se donnent par commande : la relecture suit, et un arrêt attend la fin de celle qui est partie.
const NOMS_A_LA_FOIS: usize = 16;

/// Ce qu'un arrêt laisse en plus à chacun : lancer `mv` prend une dizaine de millisecondes.
const PAR_NOM: Duration = Duration::from_millis(25);

/// La plus longue ligne, si elle porte plusieurs commandes : un service adb n'en prend pas le double.
const LIGNE_MAX: usize = 32 << 10;

/// Ce qui porte un nom ; `None` : rien.
type Relu = Result<Option<Vu>, Panne>;

/// Où en est l'un d'eux.
#[derive(Default)]
struct Un {
    /// Son provisoire est né, ou peut-être, et n'est ni à sa place, ni effacé.
    la_bas: bool,
    /// Le téléphone a répondu à tout son envoi : il n'en écrira plus rien.
    repondu: bool,
    ecrit: Etat,
    /// Une fois décidé, plus rien ne se demande pour lui.
    sort: Option<Sort>,
}

impl Un {
    fn refuser(&mut self, panne: Panne) {
        self.sort.get_or_insert(Sort::Refuse(panne));
    }
}

/// Ceux qui avancent encore.
fn vivants(uns: &[Un]) -> Vec<usize> {
    let rangs = uns.iter().enumerate();
    let rangs = rangs.filter(|(_, un)| un.sort.is_none());
    rangs.map(|(rang, _)| rang).collect()
}

/// Ce qui se juge sans rien demander.
fn juger(petit: &Petit, dossier: Option<&CheminDistant>) -> Result<(), Panne> {
    un_provisoire(&petit.provisoire)?;
    let siens = [&petit.provisoire, &petit.arrivee];
    if siens
        .iter()
        .any(|chemin| chemin.parent().as_ref() != dossier)
    {
        return Err(Panne::Interne);
    }
    adb::envoi(&petit.provisoire, DROITS)?;
    if petit.arrivee.octets().len() > CHEMIN_MAX {
        return Err(Panne::CheminTropLong);
    }
    match garde::refuse_ce_nom(&petit.arrivee) {
        true => Err(Panne::NomRefuse),
        false => Ok(()),
    }
}

/// Tout l'envoi d'un fichier, d'un bloc.
fn paquets(petit: &Petit) -> Result<Vec<u8>, Panne> {
    let droits = petit.voulu.droits.unwrap_or(DROITS);
    let mut paquets = adb::envoi(&petit.provisoire, droits)?;
    for bloc in petit.octets.chunks(BLOC_MAX) {
        paquets.extend(adb::bloc(bloc));
    }
    paquets.extend(adb::fin_d_envoi(date(&petit.voulu)));
    Ok(paquets)
}

/// Ce que le téléphone dit d'un envoi : pris, ou refusé.
fn lire_un_accuse(prise: &mut Prise, jeton: &Jeton) -> Result<Result<(), Panne>, Panne> {
    let marque = prise.fixe(jeton)?;
    let longueur = prise.nombre(jeton)?;
    match marque {
        marque::OUI if longueur == 0 => Ok(Ok(())),
        marque::NON => {
            let phrase = lire_une_phrase(prise, longueur, jeton)?;
            Ok(Err(adb::refus_d_un_geste(&phrase)))
        }
        _ => Err(Panne::ReponseIllisible),
    }
}

/// Des commandes en lignes de [`LIGNE_MAX`] et de `au_plus` commandes : combien dans chacune.
pub(super) fn en_lignes(longueurs: impl Iterator<Item = usize>, au_plus: usize) -> Vec<usize> {
    let mut lignes: Vec<usize> = Vec::new();
    let mut place = 0;
    for longueur in longueurs {
        match lignes.last_mut() {
            Some(combien) if *combien < au_plus && longueur <= place => *combien += 1,
            _ => {
                lignes.push(1);
                place = LIGNE_MAX;
            }
        }
        place = place.saturating_sub(longueur);
    }
    lignes
}

/// La fin de chaque commande d'une suite : `None`, bien ; ou pourquoi mal, autant qu'un code le dise.
fn les_fins(sortie: &[u8], combien: usize) -> Vec<Option<Panne>> {
    let texte = String::from_utf8_lossy(sortie);
    let codes: Vec<&str> = texte.lines().collect();
    match codes.len() == combien {
        true => (codes.iter())
            .map(|code| (*code != "0").then_some(Panne::Autre))
            .collect(),
        false => vec![Some(Panne::Autre); combien],
    }
}

impl SessionAdb {
    pub(super) fn envoyer_tous(&mut self, petits: &[Petit], jeton: &Jeton) -> Envoyes {
        let mut uns: Vec<Un> = petits.iter().map(|_| Un::default()).collect();
        let fait = self.mener(petits, &mut uns, jeton);
        // Coupé : ils restent peut-être là-bas, et leurs notes avec eux.
        if !matches!(fait, Err(panne) if panne.ferme_la_session()) {
            self.nettoyer(petits, &uns, jeton);
        }
        let sorts = uns.iter().map(|un| un.sort.unwrap_or(Sort::PasParti));
        (sorts.collect(), fait)
    }

    fn mener(&mut self, petits: &[Petit], uns: &mut [Un], jeton: &Jeton) -> Result<(), Panne> {
        let Some(premier) = petits.first() else {
            return Ok(());
        };
        let dossier = premier.arrivee.parent();
        for (petit, un) in petits.iter().zip(&mut *uns) {
            if let Err(panne) = juger(petit, dossier.as_ref()) {
                un.refuser(panne);
            }
        }
        if vivants(uns).is_empty() {
            return Ok(());
        }
        let dossier = dossier.unwrap_or_else(CheminDistant::racine);
        let volume = match self.eprouver(&dossier, petits, uns, jeton) {
            Ok(volume) => volume,
            Err(panne) if panne.ferme_la_session() || panne == Panne::Arretee => {
                return Err(panne);
            }
            Err(panne) => {
                uns.iter_mut().for_each(|un| un.refuser(panne));
                return Ok(());
            }
        };
        self.ranger(&dossier, jeton)?;
        self.ecarter_les_pris(petits, uns, jeton)?;
        self.verser_tous(petits, uns, jeton)?;
        self.relire_tous(petits, uns, volume, jeton)?;
        self.nommer_tous(petits, uns, jeton)
    }

    /// Le dossier est là, et rien n'y est gardé par Android : rend son volume. `SEND` créerait un dossier absent.
    fn eprouver(
        &mut self,
        dossier: &CheminDistant,
        petits: &[Petit],
        uns: &mut [Un],
        jeton: &Jeton,
    ) -> Result<u64, Panne> {
        let la = self.suivre(dossier, jeton)?;
        if la.etat.genre != Genre::Dossier {
            return Err(Panne::PasUnDossier);
        }
        let vrai = self.lire_le_vrai(dossier, jeton)?;
        for rang in vivants(uns) {
            let Petit {
                provisoire,
                arrivee,
                ..
            } = &petits[rang];
            let mut noms = [provisoire, arrivee]
                .into_iter()
                .filter_map(CheminDistant::nom);
            if noms.any(|nom| garde::est_garde(&vrai.joindre(&nom))) {
                uns[rang].refuser(Panne::NonPrisEnCharge);
            }
        }
        Ok(la.volume)
    }

    /// Ce qui porte chacun de ces noms ; les demandes partent d'un trait.
    pub(super) fn voir_tous(
        &mut self,
        chemins: &[&CheminDistant],
        jeton: &Jeton,
    ) -> Result<Vec<Relu>, Panne> {
        let demandes = chemins
            .iter()
            .map(|chemin| adb::demande(Geste::Etat, chemin));
        let demandes = demandes.collect::<Result<Vec<_>, _>>()?.concat();
        let mut prise = self.prendre_la_prise(jeton)?;
        prise.envoyer(demandes)?;
        let mut vus = Vec::with_capacity(chemins.len());
        for _ in chemins {
            vus.push(match lire_un_etat(&mut prise, Geste::Etat, jeton)? {
                Ok(vu) => Ok(Some(vu)),
                Err(Panne::Introuvable) => Ok(None),
                Err(panne) => Err(panne),
            });
        }
        self.prise = Some(prise);
        Ok(vus)
    }

    /// Ce qui porte le provisoire de chacun, puis son arrivée.
    fn voir_les_deux(
        &mut self,
        petits: &[Petit],
        rangs: &[usize],
        jeton: &Jeton,
    ) -> Result<Vec<[Relu; 2]>, Panne> {
        let chemins = rangs.iter().map(|&rang| &petits[rang]);
        let chemins: Vec<_> = chemins.flat_map(|p| [&p.provisoire, &p.arrivee]).collect();
        let mut vus = self.voir_tous(&chemins, jeton)?.into_iter();
        let deux = std::iter::from_fn(|| Some([vus.next()?, vus.next()?]));
        Ok(deux.collect())
    }

    /// Une arrivée prise ne s'envoie pas pour rien ; et `SEND` effacerait ce qui porte déjà le nom du provisoire (R2210).
    fn ecarter_les_pris(
        &mut self,
        petits: &[Petit],
        uns: &mut [Un],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let rangs = vivants(uns);
        let vus = self.voir_les_deux(petits, &rangs, jeton)?;
        for (rang, vus) in rangs.into_iter().zip(vus) {
            for vu in vus {
                match vu {
                    Ok(None) => {}
                    Ok(Some(_)) => uns[rang].refuser(Panne::NomPris),
                    Err(panne) => uns[rang].refuser(panne),
                }
            }
        }
        Ok(())
    }

    /// Envoie tout d'un trait, puis lit les réponses. Au premier refus, le téléphone ferme la prise : les suivants n'y sont pas.
    fn verser_tous(
        &mut self,
        petits: &[Petit],
        uns: &mut [Un],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let rangs = vivants(uns);
        if rangs.is_empty() {
            return Ok(());
        }
        let mut prise = self.prendre_la_prise(jeton)?;
        let avant = prise.patience();
        prise.patienter(avant.max(ECRITURE));
        // Notés avant d'exister.
        (self.suivi).noter_tous(rangs.iter().map(|&rang| &petits[rang].provisoire));
        let mut confier = |rang: usize| {
            uns[rang].la_bas = true;
            // Par blocs, comme un gros fichier : ce qui attend de partir reste aussi peu.
            let paquets = paquets(&petits[rang])?;
            let confie =
                (paquets.chunks(BLOC_MAX)).try_for_each(|bloc| prise.confier(bloc.to_vec(), jeton));
            let mut dits = prise.en_attente().chunks(8);
            match confie {
                Ok(()) => Ok(!dits.any(|dit| dit.starts_with(&marque::NON))),
                // La raison est peut-être dans ce qu'il a déjà répondu.
                Err(Panne::Coupee) => Ok(false),
                Err(panne) => Err(panne),
            }
        };
        let mut confies = Ok(true);
        for &rang in &rangs {
            confies = confier(rang);
            if confies != Ok(true) {
                break;
            }
        }
        // Rien n'en est parti : ils ne naîtront pas.
        let jamais_nes = rangs.iter().filter(|&&rang| !uns[rang].la_bas);
        (self.suivi).rayer_tous(jamais_nes.map(|&rang| &petits[rang].provisoire));
        confies?;
        let mut refus = None;
        for &rang in &rangs {
            match lire_un_accuse(&mut prise, jeton)? {
                Ok(()) => uns[rang].repondu = true,
                Err(panne) => {
                    uns[rang].repondu = true;
                    uns[rang].refuser(panne);
                    refus = Some(panne);
                    break;
                }
            }
        }
        if refus.is_none() {
            // Elle ressert à tout le reste, qui n'écrit rien.
            prise.patienter(avant);
            self.prise = Some(prise);
        }
        for &rang in rangs.iter().filter(|_| refus.is_some()) {
            if !uns[rang].repondu {
                uns[rang].refuser(Panne::Autre);
            }
        }
        Ok(())
    }

    /// Chacun est là, entier, sur le volume de son dossier, et son nom est encore libre.
    fn relire_tous(
        &mut self,
        petits: &[Petit],
        uns: &mut [Un],
        volume: u64,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let rangs = vivants(uns);
        let vus = self.voir_les_deux(petits, &rangs, jeton)?;
        for (rang, [ecrit, la]) in rangs.into_iter().zip(vus) {
            let (un, taille) = (&mut uns[rang], petits[rang].octets.len() as u64);
            match ecrit {
                Ok(Some(vu)) if vu.etat.genre == Genre::Fichier && vu.etat.taille == taille => {
                    un.ecrit = vu.etat;
                    if vu.volume != volume {
                        un.refuser(Panne::AutreVolume);
                    }
                }
                Ok(_) => un.refuser(Panne::AChange),
                Err(panne) => un.refuser(panne),
            }
            match la {
                Ok(None) => {}
                Ok(Some(_)) => un.refuser(Panne::NomPris),
                Err(panne) => un.refuser(panne),
            }
        }
        Ok(())
    }

    fn nommer_tous(
        &mut self,
        petits: &[Petit],
        uns: &mut [Un],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let rangs = vivants(uns);
        let commandes = rangs.iter().map(|&rang| Commande::Renommer {
            de: &petits[rang].provisoire,
            vers: &petits[rang].arrivee,
        });
        let commandes: Vec<_> = commandes.collect();
        let longueurs = commandes.iter().map(|commande| commande.ligne().len());
        let (mut rangs, mut commandes) = (&rangs[..], &commandes[..]);
        for combien in en_lignes(longueurs, NOMS_A_LA_FOIS) {
            let (ceux_ci, suite);
            (ceux_ci, rangs) = rangs.split_at(combien);
            (suite, commandes) = commandes.split_at(combien);
            self.nommer_ceux_ci(petits, uns, ceux_ci, suite, jeton)?;
        }
        Ok(())
    }

    /// Une ligne de `mv -n`, puis ce qu'elle a fait : voir [`SessionAdb::deplacer`].
    fn nommer_ceux_ci(
        &mut self,
        petits: &[Petit],
        uns: &mut [Un],
        rangs: &[usize],
        commandes: &[Commande],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let grace = GRACE + PAR_NOM * rangs.len() as u32;
        let (fins, perdue) = match self.lancer(&Commande::Suite(commandes), Some(grace), jeton) {
            Ok(Fin::Bien(sortie)) => (les_fins(&sortie, rangs.len()), None),
            Ok(Fin::Mal(_)) => (vec![Some(Panne::Autre); rangs.len()], None),
            Err(panne) if panne.ferme_la_session() => {
                (vec![Some(Panne::Autre); rangs.len()], Some(panne))
            }
            Err(Panne::Arretee) => return Err(Panne::Arretee),
            // Elle n'est pas partie.
            Err(panne) => {
                rangs.iter().for_each(|&rang| uns[rang].refuser(panne));
                return Ok(());
            }
        };
        // Jusqu'à la relecture, rien ne dit s'ils y sont.
        for &rang in rangs {
            uns[rang].la_bas = false;
            uns[rang].sort = Some(Sort::Incertain(uns[rang].ecrit));
        }
        let vus = match self.relire(jeton, |s, jeton| s.voir_les_deux(petits, rangs, jeton)) {
            Ok(vus) => vus,
            Err(panne) => {
                let relue = Some(panne).filter(|panne| panne.ferme_la_session());
                return Err(perdue.or(relue).unwrap_or(Panne::Incertaine));
            }
        };
        let mut incertain = false;
        for ((&rang, refus), [reste, la]) in rangs.iter().zip(fins).zip(vus) {
            let un = &mut uns[rang];
            let (Ok(reste), Ok(la)) = (reste, la) else {
                incertain = true;
                continue;
            };
            let droits = la.as_ref().and_then(|la| la.etat.droits);
            // Un dossier à l'arrivée n'est pas un reste de `mv` : c'est lui qui l'a fait échouer.
            let un_dossier = matches!(&la, Some(la) if la.etat.genre == Genre::Dossier);
            let refus = refus.map(|panne| match un_dossier {
                true => Panne::PasUnFichier,
                false => panne,
            });
            un.sort = Some(match verdict_d_un_nom(reste, la, &un.ecrit, refus) {
                Ok(()) => Sort::La {
                    ecrit: un.ecrit,
                    droits,
                },
                // Une réponse perdue ne dit pas si ce sera fait : seul « fait » se croit.
                Err(panne) if perdue.is_none() && !panne.ferme_la_session() => Sort::Refuse(panne),
                Err(_) => Sort::Incertain(un.ecrit),
            });
            un.la_bas = matches!(un.sort, Some(Sort::Refuse(_)));
            incertain |= matches!(un.sort, Some(Sort::Incertain(_)));
        }
        let places = rangs
            .iter()
            .filter(|&&rang| matches!(uns[rang].sort, Some(Sort::La { .. })));
        (self.suivi).rayer_tous(places.map(|&rang| &petits[rang].provisoire));
        // Tous relus à leur place : une réponse perdue n'y change rien.
        match incertain {
            true => Err(perdue.unwrap_or(Panne::Incertaine)),
            false => Ok(()),
        }
    }

    /// Efface les provisoires qui ne prendront pas de nom, même après un arrêt. La note de ce qui n'est pas confirmé effacé reste ; de
    /// même si le téléphone peut encore finir de l'écrire.
    fn nettoyer(&mut self, petits: &[Petit], uns: &[Un], jeton: &Jeton) {
        let restes = petits.iter().zip(uns).filter(|(_, un)| un.la_bas);
        let restes: Vec<_> = restes
            .map(|(petit, un)| (&petit.provisoire, un.repondu))
            .collect();
        if restes.is_empty() {
            return;
        }
        let chemins: Vec<_> = restes.iter().map(|(chemin, _)| *chemin).collect();
        let otes = self.relire(jeton, |s, jeton| s.oter_tous(&chemins, jeton));
        let otes = otes.unwrap_or_default();
        let sans_doute = restes
            .iter()
            .zip(otes)
            .filter(|((_, repondu), ote)| *repondu && *ote);
        (self.suivi).rayer_tous(sans_doute.map(|((chemin, _), _)| *chemin));
    }

    /// Efface ces provisoires, et dit lesquels n'y sont plus.
    pub(super) fn oter_tous(
        &mut self,
        chemins: &[&CheminDistant],
        jeton: &Jeton,
    ) -> Result<Vec<bool>, Panne> {
        if chemins.is_empty() {
            return Ok(Vec::new());
        }
        let longueurs = chemins
            .iter()
            .map(|chemin| Commande::Effacer(chemin).ligne().len());
        let mut reste = chemins;
        for combien in en_lignes(longueurs, usize::MAX) {
            let ceux_ci;
            (ceux_ci, reste) = reste.split_at(combien);
            // Bien ou mal finie, c'est ce qui se relit qui compte.
            self.lancer(&Commande::EffacerTous(ceux_ci), Some(GRACE), jeton)?;
        }
        let vus = self.voir_tous(chemins, jeton)?;
        Ok(vus.iter().map(|vu| matches!(vu, Ok(None))).collect())
    }
}
