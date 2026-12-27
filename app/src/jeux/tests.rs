use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::Receiver;

use recif_core::magasins::releve::{Inconnu, Jaquette, JeuTrouve, Trouvaille};
use recif_core::magasins::{Jeu, Lancement, Magasin, NumeroSteam, Presence, Raison};
use recif_sys::magasins::Cause;
use tempfile::TempDir;

use super::Quand::{SiVieux, Toujours};
use super::*;
use crate::exterieur::{Exterieur, Fictif};
use crate::incidents::boucle_d_essai::{self, Travail};

mod en_deux_fois;
mod fichier;

/// L'extérieur fictif, une horloge et une boucle tenues par l'essai.
struct Banc {
    fictif: Rc<Fictif>,
    heure: Rc<Cell<Duration>>,
    boucle: Receiver<Travail>,
    recus: Rc<RefCell<Vec<Avis>>>,
    dossier: TempDir,
}

impl Drop for Banc {
    fn drop(&mut self) {
        lacher();
    }
}

impl Banc {
    fn nouveau() -> Self {
        let fictif = Rc::new(Fictif::default());
        exterieur::poser(Exterieur::Fictif(fictif.clone()));
        let heure = Rc::new(Cell::new(Duration::ZERO));
        let lue = heure.clone();
        horloge::poser(Rc::new(move || lue.get()));
        Self {
            fictif,
            heure,
            boucle: boucle_d_essai::tenir(),
            recus: Rc::default(),
            dossier: tempfile::tempdir().unwrap(),
        }
    }

    fn fichier(&self) -> PathBuf {
        self.dossier.path().join("jeux.json")
    }

    /// Ces jeux sont sur le PC.
    fn poser(&self, ids: &[&str]) {
        *self.fictif.jeux.resultat.borrow_mut() = Resultat {
            trouvaille: Trouvaille {
                jeux: ids.iter().map(|id| present(id)).collect(),
                heure: 1000,
                ..Trouvaille::default()
            },
            ecarts: Vec::new(),
        };
    }

    fn demander(&self, quand: Quand) -> Option<u64> {
        let recus = self.recus.clone();
        demander(quand, Rc::new(move |avis| recus.borrow_mut().push(avis)))
    }

    /// Le disque `D:` tarde : ces jeux, d'autres disques, arrivent sans lui.
    fn tarder(&self, ids: &[&str]) {
        self.poser(ids);
        let inconnu = Inconnu {
            magasin: Magasin::Steam,
            sous: Some(r"D:\".into()),
        };
        let mut resultat = self.fictif.jeux.resultat.take();
        resultat.trouvaille.inconnus.push(inconnu);
        self.fictif.jeux.resultat.replace(resultat);
        self.fictif.jeux.tarder();
        self.tourner();
    }

    /// La boucle fait ce qui lui a été remis.
    fn tourner(&self) {
        self.boucle.try_iter().for_each(|travail| travail());
    }

    /// Les recherches retenues finissent.
    fn finir(&self, reussies: bool) {
        self.fictif.jeux.finir(reussies);
        self.tourner();
    }

    /// Le numéro des derniers avis reçus depuis l'appel d'avant, et s'ils changent les jeux.
    fn finis(&self) -> Vec<(u64, bool)> {
        let recus = self.recus.take().into_iter();
        let finis = recus.filter(|avis| avis.fini);
        finis.map(|avis| (avis.numero, avis.change)).collect()
    }

    fn demandes(&self) -> usize {
        self.fictif.jeux.demandes.get()
    }
}

fn present(id: &str) -> JeuTrouve {
    JeuTrouve {
        jeu: Jeu {
            source: Magasin::Steam,
            id: id.into(),
            nom: format!("Phare {id}"),
            dossier: format!(r"D:\Jeux\{id}").into(),
            lancement: Lancement::Steam(NumeroSteam::lire(id).unwrap()),
            programme: None,
            a_mettre_a_jour: false,
        },
        presence: Presence::Presente,
        jaquette: Jaquette::Connue(None),
    }
}

fn ids() -> Vec<String> {
    avec(|releve| releve.jeux.iter().map(|r| r.jeu.id.clone()).collect())
}

fn presences() -> Vec<(String, Presence)> {
    let lire = |r: &recif_core::magasins::releve::JeuReleve| (r.jeu.id.clone(), r.presence);
    avec(|releve| releve.jeux.iter().map(lire).collect())
}

#[test]
fn un_releve_se_demande_puis_se_lit() {
    let b = Banc::nouveau();
    b.poser(&["1", "2"]);
    assert!(est_vieux());
    let numero = b.demander(SiVieux).unwrap();
    assert!(ids().is_empty(), "rien avant que la boucle ne tourne");
    b.tourner();
    assert_eq!(b.finis(), [(numero, true)]);
    assert_eq!(ids(), ["1", "2"]);
    assert!(!est_vieux());
    assert_eq!(avec(|releve| releve.heure), 1000);
}

#[test]
fn un_releve_de_moins_d_une_minute_suffit_sauf_a_f5() {
    let b = Banc::nouveau();
    b.demander(SiVieux).unwrap();
    b.tourner();
    b.heure.set(Duration::from_secs(60));
    assert_eq!(b.demander(SiVieux), None);
    assert_eq!(b.demandes(), 1);
    let f5 = b.demander(Toujours).unwrap();
    b.tourner();
    assert_eq!(b.finis().last(), Some(&(f5, false)), "les mêmes jeux");
    b.heure.set(Duration::from_secs(121));
    assert!(est_vieux());
    assert!(b.demander(SiVieux).is_some());
    assert_eq!(b.demandes(), 3);
}

/// Deux fenêtres montrent la page Jeux : une seule recherche, et chacune est prévenue.
#[test]
fn un_seul_releve_a_la_fois() {
    let b = Banc::nouveau();
    b.fictif.jeux.retenir.set(true);
    let un = b.demander(SiVieux).unwrap();
    assert_eq!(b.demander(SiVieux), Some(un));
    // F5 pendant une recherche : elle a pu lire trop tôt, une autre la suivra ; une seule.
    let deux = b.demander(Toujours).unwrap();
    assert_ne!(deux, un);
    assert_eq!(b.demander(Toujours), Some(deux));
    assert_eq!(b.demandes(), 1);
    b.poser(&["1"]);
    b.finir(true);
    assert_eq!(b.finis(), [(un, true), (un, true)]);
    assert_eq!(b.demandes(), 2);
    b.poser(&["1", "2"]);
    b.finir(true);
    assert_eq!(b.finis(), [(deux, true), (deux, true)]);
    assert_eq!(ids(), ["1", "2"]);
    assert_eq!(b.demandes(), 2);
}

#[test]
fn une_reponse_perimee_est_jetee() {
    let b = Banc::nouveau();
    b.poser(&["1"]);
    let numero = b.demander(SiVieux).unwrap();
    // La recherche a répondu, mais sa réponse attend encore la boucle.
    lacher();
    b.tourner();
    assert!(ids().is_empty());
    assert!(b.finis().is_empty());
    let autre = b.demander(SiVieux).unwrap();
    let vide = || Resultat::default();
    accueillir(numero, Reponse::Derniere(Some(vide())));
    accueillir(numero, Reponse::Premiere(vide()));
    assert!(est_vieux(), "la réponse d'une autre demande");
    b.tourner();
    assert_eq!(b.finis(), [(autre, true)]);
    accueillir(autre, Reponse::Premiere(vide()));
    accueillir(autre, Reponse::Derniere(Some(vide())));
    assert_eq!(ids(), ["1"], "rien ne suit la dernière réponse");
}

#[test]
fn un_disque_muet_garde_ses_jeux() {
    let b = Banc::nouveau();
    b.poser(&["1"]);
    b.demander(Toujours).unwrap();
    b.tourner();
    b.finis();
    b.poser(&[]);
    let inconnu = Inconnu {
        magasin: Magasin::Steam,
        sous: None,
    };
    let mut resultat = b.fictif.jeux.resultat.borrow().clone();
    resultat.trouvaille.inconnus.push(inconnu);
    b.fictif.jeux.resultat.replace(resultat);
    let numero = b.demander(Toujours).unwrap();
    b.tourner();
    assert_eq!(b.finis(), [(numero, true)], "retenu n'est plus présent");
    assert_eq!(avec(|releve| releve.jeux[0].presence), Presence::Retenue);
}

/// Un rappel redemande souvent un relevé, ou lit celui-ci.
#[test]
fn un_rappel_peut_lire_et_redemander() {
    let b = Banc::nouveau();
    b.poser(&["1"]);
    let lu = Rc::new(Cell::new(0));
    let vu = lu.clone();
    let rappel = move |_: Avis| {
        vu.set(ids().len());
        assert!(demander(Toujours, Rc::new(|_| {})).is_some());
    };
    demander(SiVieux, Rc::new(rappel)).unwrap();
    b.tourner();
    assert_eq!(lu.get(), 1);
    assert_eq!(b.demandes(), 2);
}

/// Un manifeste abîmé l'est à chaque relevé : le journal ne le dit que s'il apparaît.
#[test]
fn le_journal_ne_redit_pas_les_memes_ecarts() {
    let ecart = |raison| Ecart {
        magasin: Magasin::Steam,
        cause: Cause::Raison(raison),
    };
    let mut tenu = Tenu::vide();
    let deux = [ecart(Raison::Illisible), ecart(Raison::TropGros)];
    assert_eq!(tenu.ecarts_neufs(deux.to_vec()), deux);
    assert_eq!(tenu.ecarts_neufs(vec![deux[1], deux[0]]), []);
    assert_eq!(tenu.ecarts_neufs(vec![deux[0]]), []);
    assert_eq!(tenu.ecarts_neufs(deux.to_vec()), [deux[1]]);
}
