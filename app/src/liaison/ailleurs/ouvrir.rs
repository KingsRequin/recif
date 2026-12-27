//! Ouvrir sur ce PC un fichier d'ailleurs, avec son appli, et le renvoyer s'il a changé. Il se copie d'abord dans un dossier à lui
//! ([`ouverts`]) ; seul un type connu comme sans danger s'ouvre d'ici.

use std::path::PathBuf;

use recif_core::citation::{citer, minuscule, sans_delimiteurs};
use recif_core::distant::arrivee::noms_d_arrivee;
use recif_core::distant::copie::Fiche;
use recif_core::distant::ouvrable::genre_ouvrable;
use recif_core::distant::{
    DemandeDistante, Etat as EtatDistant, Genre, LieuDistant, NomDistant, Panne, SiPris,
};
use recif_core::format::taille_lisible;
use recif_core::historique::Lieu;
use recif_core::noms::type_de_windows;
use recif_sys::copie_ouverte::{Etat, examiner, maintenant};

use super::nom_et_hote;
use super::preparer::Place;
use crate::actions::Montre;
use crate::actions::chantier::{AvisDeManque, FinDeCopie, Origine};
use crate::ailleurs::adresse::hote_cite;
use crate::ailleurs::ouverts::disque::{Copies, conseil, refus_du_type};
use crate::ailleurs::ouverts::{self, Deja, Ecriture, FinDuRenvoi};
use crate::exterieur::{self, Programme};
use crate::incidents::sur_la_boucle;
use crate::liaison::Liaison;
use crate::liaison::avis::{avis_d_un_lancement, dire_a, gardes};
use crate::liaison::boites::conflit::Question;
use crate::ouvriers::{Retour, lancer, situer};
use crate::vie;

/// Plus gros, un fichier se demande avant de se copier.
const GROS: u64 = 1 << 30;
const SANS_DOSSIER: &str =
    "Windows ne dit pas où garder la copie : le fichier ne s'est pas ouvert.";

/// Le nom qu'il prend sur ce PC.
pub(in crate::liaison) fn nom_sur_ce_pc(nom: &NomDistant) -> String {
    let arrivants = noms_d_arrivee(&[(nom.clone(), false)]);
    let arrivant = arrivants.into_iter().next();
    arrivant.map_or_else(String::new, |a| a.nom.to_string_lossy().into_owned())
}

fn question_du_poids(nom: &str, taille: u64) -> Question {
    let taille = taille_lisible(taille).replace(' ', "\u{a0}");
    Question {
        titre: sans_delimiteurs(&format!("Ouvrir {} ?", citer(nom))),
        message: format!("Il pèse {taille}, et se copie d'abord sur ce PC."),
        boutons: vec![("Annuler", None), ("Ouvrir", Some(SiPris::GarderLesDeux))],
        office: 0,
        prudent: true,
        danger: None,
    }
}

/// Fait `travail` sur un ouvrier, et rend ce qu'il trouve ; `a_defaut` si l'ouvrier ne naît pas.
fn sur_un_ouvrier<T: Send + 'static>(
    retour: &Retour<T>,
    travail: impl FnOnce() -> T + Send + 'static,
    a_defaut: impl FnOnce(std::io::Error) -> T,
) {
    let rendre = retour.clone();
    if let Err(e) = lancer("recif-copie-ouverte", move || rendre(travail())) {
        retour(a_defaut(e));
    }
}

/// Ouvre la copie avec son appli, celle des textes si elle n'a pas de type. Elle n'entre pas dans les Récents : ce n'est pas elle que l'utilisateur a ouverte.
fn lancer_la_copie(fenetre: u64, copie: PathBuf) {
    let issue = avis_d_un_lancement(fenetre).into();
    let nom = copie.file_name().unwrap_or_default().to_string_lossy();
    let quoi = match type_de_windows(&nom) {
        Some(_) => Programme::Ouvrir(copie),
        None => Programme::OuvrirTexte(copie),
    };
    exterieur::avec(|e| e.lancer(quoi, vie::hwnd_de(fenetre), issue));
}

/// Une copie dont l'opération n'est pas encore partie : perdue en route, quelle qu'en soit la raison, `defaire` la reprend. Partie, c'est
/// [`finir`] qui apprend sa fin.
struct PasPartie {
    numero: u64,
    defaire: Option<fn(u64)>,
}

impl PasPartie {
    /// L'arrivée de la copie `numero` : il n'en restera rien.
    fn arrivee(numero: u64) -> Self {
        let defaire = Some(abandonner_l_arrivee as fn(u64));
        Self { numero, defaire }
    }

    /// Son renvoi : elle se propose de nouveau.
    fn renvoi(numero: u64) -> Self {
        let defaire =
            Some((|numero| ouverts::finir_un_renvoi(numero, FinDuRenvoi::Rate(None))) as fn(u64));
        Self { numero, defaire }
    }

    fn est_partie(mut self) {
        self.defaire = None;
    }
}

impl Drop for PasPartie {
    fn drop(&mut self) {
        if let Some(defaire) = self.defaire.take() {
            let numero = self.numero;
            sur_la_boucle(
                || "une copie ouverte qui n'est pas partie",
                move || defaire(numero),
            );
        }
    }
}

fn abandonner_l_arrivee(numero: u64) {
    if let (Some(copies), Some(fiche)) = (Copies::du_fil(), ouverts::fiche(numero)) {
        // Sinon, le ménage du prochain lancement s'en charge.
        let _ = lancer("recif-copie-ouverte", move || {
            copies.effacer(numero, &fiche)
        });
    }
    ouverts::oublier(numero);
}

impl Liaison {
    /// Double-clic, Entrée ou « Ouvrir » sur le fichier distant de la ligne `i`.
    pub(super) fn ouvrir_le_fichier_distant(&mut self, i: usize) {
        let panneau = self.nav.panneau();
        let element = (panneau.contenu().entrees().get(i)).and_then(|e| e.ailleurs.clone());
        let (Some(element), Some(ici)) = (element, panneau.lieu_distant()) else {
            return;
        };
        let (nom, lieu) = (element.nom.affiche().to_string(), ici.joindre(&element.nom));
        let genre = match element.etat.genre {
            Genre::Lien => element.cible,
            genre => Some(genre),
        };
        let refus = match genre {
            None => Some(format!(
                "{} est un lien qui ne mène nulle part.",
                citer(&nom)
            )),
            Some(Genre::Fichier | Genre::Lien) => {
                let ici = genre_ouvrable(&nom_sur_ce_pc(&element.nom));
                ici.is_none().then(|| refus_du_type(&nom, &conseil()))
            }
            Some(_) => Some(format!("{} n'est pas un fichier qui s'ouvre.", citer(&nom))),
        };
        if let Some(refus) = refus {
            return self.dire(refus);
        }
        let Some(copies) = Copies::du_fil() else {
            return self.dire(SANS_DOSSIER.to_owned());
        };
        let visee = rapporter(&lieu, copies.racine().to_owned());
        let origine = Origine::de(self.numero, Montre::Ailleurs);
        self.preparer(origine, visee, move |liaison, place| {
            // Une copie modifiée d'un lancement précédent se rouvre : il faut la connaître.
            liaison.chercher_puis(
                place,
                |_, retour| sur_un_ouvrier(&retour, ouverts::attendre_le_menage, drop),
                move |liaison, place, ()| {
                    liaison.chercher_puis(
                        place,
                        |jeton, retour| situer(lieu, jeton, retour),
                        move |liaison, place, trouve| {
                            liaison.ouvrir_ce_qui_est_la(place, trouve, copies, &nom)
                        },
                    );
                },
            );
        });
    }

    /// `trouve` : le vrai fichier, aucun lien suivi, et son état.
    fn ouvrir_ce_qui_est_la(
        &mut self,
        place: Place,
        trouve: Result<(LieuDistant, EtatDistant), Panne>,
        copies: Copies,
        clique: &str,
    ) {
        let (lieu, etat) = match trouve {
            Ok(trouve) => trouve,
            Err(panne) => {
                let panne = minuscule(panne.phrase());
                return self.dire(format!("{} ne s'est pas ouvert : {panne}", citer(clique)));
            }
        };
        let nom = lieu
            .chemin
            .nom()
            .map(|nom| nom_sur_ce_pc(&nom))
            .unwrap_or_default();
        if etat.genre != Genre::Fichier || nom.is_empty() {
            return self.dire(format!(
                "{} n'est pas un fichier qui s'ouvre.",
                citer(clique)
            ));
        }
        if genre_ouvrable(&nom).is_none() {
            return self.dire(refus_du_type(&nom, &conseil()));
        }
        match ouverts::deja(&lieu, &etat) {
            Some(Deja::EnRoute) => return,
            Some(Deja::Ouverte(numero, fiche)) => {
                return self.rouvrir_la_copie(place, numero, fiche, copies);
            }
            None => {}
        }
        if etat.taille <= GROS {
            return self.copier_pour_ouvrir(place, lieu, nom, copies);
        }
        let question = question_du_poids(&nom, etat.taille);
        self.poser_la_question(place, question, move |liaison, place, _| {
            liaison.copier_pour_ouvrir(place, lieu, nom, copies);
        });
    }

    fn rouvrir_la_copie(&mut self, place: Place, numero: u64, fiche: Fiche, copies: Copies) {
        let (siennes, conseil) = (copies.clone(), conseil());
        self.chercher_puis(
            place,
            move |_, retour| {
                sur_un_ouvrier(
                    &retour,
                    move || siennes.rouvrir(numero, &fiche, &conseil),
                    |e| Err(format!("Le fichier ne s'est pas ouvert : {e}")),
                );
            },
            move |liaison, _, rouverte| {
                let fiche = match rouverte {
                    Ok(fiche) => fiche,
                    Err(raison) => return liaison.dire(raison),
                };
                ouverts::dater(numero, &fiche);
                lancer_la_copie(liaison.numero, copies.copie(numero, &fiche));
                // Hors de l'emprunt de cette fenêtre.
                sur_la_boucle(
                    || "l'avis d'une copie rouverte",
                    move || ouverts::redire(numero),
                );
            },
        );
    }

    fn copier_pour_ouvrir(&mut self, place: Place, lieu: LieuDistant, nom: String, copies: Copies) {
        let (reservees, reserve) = (copies.clone(), (lieu.clone(), nom.clone()));
        self.chercher_puis(
            place,
            move |_, retour| {
                let (lieu, nom) = reserve;
                sur_un_ouvrier(&retour, move || reservees.reserver(lieu, nom), Err);
            },
            move |liaison, place, reservee| {
                let (numero, fiche) = match reservee {
                    Ok(reservee) => reservee,
                    Err(e) => {
                        return liaison.dire(format!("{} ne s'est pas ouvert : {e}", citer(&nom)));
                    }
                };
                ouverts::inscrire(numero, fiche);
                let pas_partie = PasPartie::arrivee(numero);
                let dossier = copies.dossier(numero);
                let libelle = format!("Ouverture de {}", citer(&nom));
                liaison.laisser_partir_la_copie(place, numero, libelle, move |demande| {
                    pas_partie.est_partie();
                    *demande = rapporter(&lieu, dossier);
                });
            },
        );
    }

    /// « Renvoyer », sur l'avis de cette copie. Elle se relit d'abord : ce qui part est ce qu'elle contient au clic.
    pub(in crate::liaison) fn renvoyer_la_copie(&mut self, numero: u64) {
        let Some((copie, fiche, recreer)) = ouverts::commencer_un_renvoi(numero) else {
            return;
        };
        let pas_partie = PasPartie::renvoi(numero);
        let (Some(attendu), Some(vers)) = (fiche.attendu(), fiche.lieu.parent()) else {
            return;
        };
        let visee = DemandeDistante::Envoyer {
            sources: vec![copie.clone()],
            vers,
            si_pris: SiPris::Remplacer,
            cites: attendu.chemin.nom().into_iter().collect(),
            attendus: vec![attendu],
            recreer,
            nuage_accepte: false,
        };
        let origine = Origine::de(self.numero, Montre::Ailleurs);
        self.preparer(origine, visee, move |liaison, place| {
            liaison.chercher_puis(
                place,
                move |_, retour| sur_un_ouvrier(&retour, move || examiner(&copie), Err),
                move |liaison, place, etat| {
                    let nom = citer(&fiche.nom).to_string();
                    match etat {
                        Ok(Etat::Lue(empreinte)) => {
                            ouverts::noter_l_envoi(numero, empreinte);
                            let libelle = format!("Renvoi de {nom}");
                            liaison.laisser_partir_la_copie(place, numero, libelle, move |_| {
                                pas_partie.est_partie();
                            });
                        }
                        Ok(Etat::Tenue) => liaison.dire(format!(
                            "{nom} est encore en cours d'écriture : ferme-le dans son programme, puis renvoie-le."
                        )),
                        Ok(Etat::Absente) => {
                            liaison.dire(format!("{nom} n'est plus sur ce PC : rien n'est parti."));
                        }
                        Err(e) => liaison.dire(format!("{nom} n'est pas parti : {e}")),
                    }
                },
            );
        });
    }

    /// « Montrer la copie » : son dossier, dans un nouvel onglet, où elle est choisie.
    pub(in crate::liaison) fn montrer_la_copie(&mut self, numero: u64) {
        if let (Some(copies), Some(fiche)) = (Copies::du_fil(), ouverts::fiche(numero)) {
            let lieu = Lieu {
                choix: vec![fiche.nom.into()],
                ..Lieu::sur(copies.dossier(numero))
            };
            self.ouvrir_le_lieu(lieu, true);
        }
    }
}

/// Copier le seul `lieu` dans `dossier`, qui est à lui.
fn rapporter(lieu: &LieuDistant, dossier: PathBuf) -> DemandeDistante {
    DemandeDistante::Rapporter {
        de: lieu.parent().unwrap_or_else(|| lieu.clone()),
        noms: lieu.chemin.nom().into_iter().collect(),
        dossier,
        si_pris: SiPris::GarderLesDeux,
        cites: Vec::new(),
        liste_incomplete: false,
        pour_deplacer: false,
    }
}

/// L'opération de la copie `numero` est finie. À appeler hors de tout emprunt d'une fenêtre.
pub(in crate::liaison) fn finir(fenetre: u64, numero: u64, fin: FinDeCopie) {
    match fin.renvoi {
        true => finir_le_renvoi(fenetre, numero, fin),
        false => finir_l_arrivee(fenetre, numero, fin),
    }
}

/// Arrivée entière, elle s'ouvre ; sinon il n'en reste rien.
fn finir_l_arrivee(fenetre: u64, numero: u64, fin: FinDeCopie) {
    let (Some(copies), Some(fiche)) = (Copies::du_fil(), ouverts::fiche(numero)) else {
        return;
    };
    let nom = citer(&fiche.nom).to_string();
    let conseil = conseil();
    let travail = move || {
        let bilan = &fin.bilan;
        let arrivee = match (&bilan.venus[..], &bilan.vus[..]) {
            ([venu], [vu]) => copies
                .accueillir(numero, &fiche, &venu.copie, vu, &conseil)
                .map(|fiche| (fiche, venu.copie.clone())),
            _ => {
                copies.effacer(numero, &fiche);
                let raison = fin
                    .raison
                    .unwrap_or_else(|| "la copie n'est pas arrivée.".to_owned());
                Err(match fin.arretee {
                    true => format!("Ouverture de {nom} arrêtée."),
                    false => format!("{nom} ne s'est pas ouvert : {}", minuscule(&raison)),
                })
            }
        };
        sur_la_boucle(
            || "l'ouverture d'un fichier d'ailleurs",
            move || match arrivee {
                Ok((fiche, copie)) => {
                    ouverts::inscrire(numero, fiche);
                    lancer_la_copie(fenetre, copie);
                }
                Err(raison) => {
                    ouverts::oublier(numero);
                    dire_a(fenetre, raison);
                }
            },
        );
    };
    if let Err(e) = lancer("recif-copie-ouverte", travail) {
        ouverts::oublier(numero);
        dire_a(fenetre, format!("Le fichier ne s'est pas ouvert : {e}"));
    }
}

fn finir_le_renvoi(fenetre: u64, numero: u64, fin: FinDeCopie) {
    let (Some(copies), Some(mut fiche)) = (Copies::du_fil(), ouverts::fiche(numero)) else {
        return;
    };
    let bilan = fin.bilan;
    let en_doute = bilan.incertains > 0 || bilan.ancien_en_doute;
    let vu = match &bilan.vus[..] {
        [vu] if !en_doute => vu.clone(),
        _ if bilan.original_disparu => {
            return ouverts::finir_un_renvoi(numero, FinDuRenvoi::Disparu);
        }
        _ => {
            let raison = match fin.arretee && !en_doute {
                true => "l'envoi est arrêté.".to_owned(),
                false => minuscule(
                    &fin.raison
                        .unwrap_or_else(|| "rien n'est arrivé.".to_owned()),
                ),
            };
            return ouverts::finir_un_renvoi(numero, FinDuRenvoi::Rate(Some(raison)));
        }
    };
    let ancien = fiche.lieu.clone();
    let envoyee = ouverts::envoyee(numero);
    let ecriture = Ecriture::commencer();
    let travail = move || {
        // Relire une grosse copie prend du temps : ce que l'hôte porte se note d'abord. Sans cela, Récif arrêté entre-temps prendrait
        // son propre renvoi pour un changement fait là-bas.
        fiche.suivre(&vu, None);
        let _ = copies.noter(numero, &fiche);
        drop(ecriture);
        // Ce qui est parti est ce qu'elle contenait juste avant, si rien n'a bougé jusqu'ici ; sinon on ne sait pas, et elle se
        // propose encore.
        let ici = examiner(&copies.copie(numero, &fiche)).ok();
        let partie = envoyee.filter(|e| ici == Some(Etat::Lue(e.clone())));
        fiche.suivre(&vu, partie.filter(|e| e.taille == vu.taille));
        // L'éditeur la montre encore.
        fiche.ouverte = maintenant();
        let notee = copies.noter(numero, &fiche);
        sur_la_boucle(
            || "la fin d'un renvoi",
            move || {
                if let Err(e) = notee {
                    crate::incidents::signaler(format_args!(
                        "La fiche d'une copie renvoyée ne s'est pas écrite : {e}"
                    ));
                }
                let dit = dire_le_renvoi(
                    &ancien,
                    &fiche.lieu,
                    bilan.remplaces > 0,
                    fin.raison.as_deref(),
                );
                ouverts::finir_un_renvoi(numero, FinDuRenvoi::Fait(fiche));
                match bilan.est_sans_defaut() {
                    true => dire_a(fenetre, dit),
                    // Il attend d'être lu.
                    false => gardes::garder(fenetre, AvisDeManque::simple(dit)),
                }
            },
        );
    };
    if let Err(e) = lancer("recif-copie-ouverte", travail) {
        let raison = format!("on ne sait pas ce qui est arrivé ({e}).");
        ouverts::finir_un_renvoi(numero, FinDuRenvoi::Rate(Some(raison)));
    }
}

/// `la` : où il est arrivé ; ailleurs que l'`ancien`, sa `raison` dit pourquoi. Au même endroit sans l'avoir `remplace`, il n'y était
/// plus.
fn dire_le_renvoi(
    ancien: &LieuDistant,
    la: &LieuDistant,
    remplace: bool,
    raison: Option<&str>,
) -> String {
    let nom = |lieu: &LieuDistant| {
        let nom = lieu.chemin.nom().map(|nom| nom.affiche().to_string());
        citer(&nom.unwrap_or_default()).to_string()
    };
    if ancien.chemin == la.chemin {
        let dit = match remplace {
            true => format!("{} est à jour.", nom_et_hote(la)),
            false => format!(
                "{} n'y était plus : le voilà de nouveau sur {}.",
                nom(la),
                citer(&hote_cite(&la.hote))
            ),
        };
        return match raison {
            Some(raison) => format!("{dit} {raison}"),
            None => dit,
        };
    }
    // « Envoyé sous le nom « … » : il a changé là-bas aussi. »
    let pourquoi = raison
        .and_then(|raison| raison.rsplit_once(" : "))
        .map(|(_, reste)| reste);
    format!(
        "{} n'est pas remplacé sur {} : {} Ta version y est à côté, sous le nom {}.",
        nom(ancien),
        citer(&hote_cite(&la.hote)),
        pourquoi.unwrap_or("rien n'est écrasé."),
        nom(la)
    )
}
