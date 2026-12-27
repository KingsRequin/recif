//! Les Récents d'un onglet, sur des fichiers d'un dossier temporaire et un historique posé.

use std::cell::Cell;
use std::fs;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use recif_core::format::etat_selection;
use recif_core::historique::Lieu;
use recif_core::noms_suivis::Deplacements;
use recif_core::pages::IdPage;
use recif_core::session::OngletRetenu;

use super::*;
use crate::exterieur::{Exterieur, Fictif};
use crate::navigation::decrit::RangeeDecrite;
use crate::ouvriers::Retour;

/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(30);
/// Il est toujours cette heure-là : le 14 novembre 2023, à midi UTC.
const MIDI: i64 = 1_699_963_200_000;

struct Essai {
    racine: tempfile::TempDir,
    fictif: Rc<Fictif>,
    panneau: Panneau,
    recues: Receiver<Lecture>,
    heure: Cell<i64>,
}

fn retour() -> (Retour<Lecture>, Receiver<Lecture>) {
    let (envoi, recues) = mpsc::channel();
    let retour = move |lecture| {
        let _ = envoi.send(lecture);
    };
    (Arc::new(retour), recues)
}

impl Drop for Essai {
    fn drop(&mut self) {
        recents::lacher();
    }
}

impl Essai {
    fn nouveau() -> Self {
        let racine = tempfile::tempdir().unwrap();
        let fictif = Rc::new(Fictif::default());
        exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
        recents::charger_pour_un_essai(racine.path().join("recents.json"), Vec::new());
        let (retour, recues) = retour();
        Self {
            racine,
            fictif,
            panneau: Panneau::new(retour),
            recues,
            heure: Cell::new(MIDI),
        }
    }

    /// Un élément qui n'est nulle part sur le disque sert, une minute après le précédent.
    fn noter(&self, chemin: impl AsRef<Path>) -> PathBuf {
        self.heure.set(self.heure.get() + 60_000);
        recents::fixer_l_heure(self.heure.get());
        recents::noter(recents::maintenant(), chemin.as_ref(), false);
        chemin.as_ref().to_path_buf()
    }

    /// De même, pour un vrai fichier.
    fn creer(&self, nom: &str) -> PathBuf {
        let chemin = self.racine.path().join(nom);
        fs::write(&chemin, nom).unwrap();
        self.noter(chemin)
    }

    fn ouvrir(&mut self) {
        self.panneau.aller_a(Lieu::page(IdPage::recents()));
    }

    /// Applique les réponses jusqu'à ce que plus aucun disque ne doive la sienne.
    fn finir(&mut self) {
        while en_route(&self.panneau) {
            let lecture = self.recues.recv_timeout(GARDE_FOU).expect("une réponse");
            self.panneau.recevoir(lecture);
        }
    }

    fn montres(&self) -> Vec<PathBuf> {
        let contenu = self.panneau.contenu();
        (contenu.entrees().iter().map(|e| (&e.nom).into())).collect()
    }

    fn etat(&self, chemin: &Path) -> EtatDeFiche {
        let montres = self.panneau.recents_montres().unwrap();
        montres.vus[chemin.as_os_str()].etat
    }

    fn demandes(&self) -> Vec<PathBuf> {
        let demandees = self.fictif.relectures_demandees.take();
        demandees.into_iter().flatten().collect()
    }
}

fn en_route(panneau: &Panneau) -> bool {
    let montres = panneau.recents_montres();
    montres.is_some_and(|r| r.vus.values().any(|vu| vu.en_route))
}

fn choisir(panneau: &mut Panneau, chemin: &Path) {
    let rang = (panneau.contenu().entrees().iter()).position(|e| Path::new(&e.nom) == chemin);
    panneau.choisir(|selection, entrees| selection.choisir_ces(entrees, &[rang.unwrap()]));
}

#[test]
fn tout_se_montre_aussitot_puis_ce_qui_a_disparu_se_cache_et_reste_dans_l_historique() {
    let mut essai = Essai::nouveau();
    let la = essai.creer("la.txt");
    let parti = essai.noter(essai.racine.path().join("parti.txt"));
    essai.fictif.retenir_les_relectures.set(true);
    essai.ouvrir();
    // Aucun disque n'a répondu.
    assert_eq!(essai.montres(), [parti.clone(), la.clone()]);
    assert_eq!(essai.etat(&la), EtatDeFiche::TelQuel);
    assert!(!essai.panneau.lit_encore());

    essai.fictif.retenir_les_relectures.set(false);
    essai.fictif.finir_les_relectures(true);
    essai.finir();
    assert_eq!(essai.montres(), std::slice::from_ref(&la));
    assert_eq!(essai.etat(&la), EtatDeFiche::Presente);
    assert_eq!(recents::avec(|r| r.elements().len()), 2);

    // Son disque revient : F5, ou la fenêtre redevenue active, le remontre.
    fs::write(&parti, "revenu").unwrap();
    essai.panneau.verifier_les_recents();
    essai.finir();
    assert_eq!(essai.montres(), [parti, la]);
    // Ni dossier, ni page de l'utilisateur, ni corbeille.
    let p = &essai.panneau;
    assert!(p.dossier_de_l_onglet().is_none() && p.dossier().is_none());
    assert!(p.montre_les_recents() && !p.montre_une_page() && !p.montre_la_corbeille());
    assert_eq!(p.titre(), NOM);
}

/// Un partage ne se demande jamais, un disque endormi non plus : ce qu'ils portent se montre, non vérifié.
#[test]
fn ni_un_partage_ni_un_disque_endormi_ne_se_reveillent() {
    let mut essai = Essai::nouveau();
    let partage = essai.noter(r"\\serveur\partage\loin.txt");
    let dort = essai.noter(r"Q:\dort.txt");
    let la = essai.creer("la.txt");
    (essai.fictif.endormis.borrow_mut()).insert(volume_de(&dort));
    essai.ouvrir();
    essai.finir();
    essai.panneau.verifier_les_recents();
    essai.finir();
    essai
        .panneau
        .verifier_les_recents_touches(std::slice::from_ref(&partage));
    essai.finir();
    let demandes = essai.demandes();
    assert_eq!(demandes, [la.clone(), la.clone()]);
    assert_eq!(essai.montres(), [la.clone(), dort.clone(), partage.clone()]);
    for (chemin, etat) in [
        (&la, EtatDeFiche::Presente),
        (&dort, EtatDeFiche::TelQuel),
        (&partage, EtatDeFiche::TelQuel),
    ] {
        assert_eq!(essai.etat(chemin), etat, "{chemin:?}");
    }
    // De ce qui n'a pas été lu, aucune taille : « 0 o » serait faux.
    let contenu = essai.panneau.contenu();
    let tailles: Vec<_> = (contenu.entrees().iter())
        .map(Entree::taille_connue)
        .collect();
    assert_eq!(tailles, [Some(6), None, None]);
    drop(contenu);
    // La barre du bas non plus, ni de lui seul, ni du total où il manque.
    let mut dit = |rangs: &[usize]| {
        (essai.panneau).choisir(|selection, entrees| selection.choisir_ces(entrees, rangs));
        let (nombre, taille) = essai.panneau.contenu().selection.bilan();
        etat_selection(nombre, taille)
    };
    assert_eq!(dit(&[1]), "1 sélectionné");
    assert_eq!(dit(&[0, 1]), "2 sélectionnés");
    assert_eq!(dit(&[0]), "1 sélectionné (6 o)");
}

/// Un disque muet ne retient que ses lignes : les autres se vérifient sans l'attendre.
#[test]
fn chaque_disque_a_sa_demande() {
    let mut essai = Essai::nouveau();
    let la = essai.creer("la.txt");
    let ailleurs = essai.noter(r"Q:\a.txt");
    essai.noter(r"Q:\b.txt");
    essai.ouvrir();
    let demandees = essai.fictif.relectures_demandees.take();
    assert_eq!(demandees.len(), 2, "{demandees:?}");
    assert!(demandees.contains(&vec![la]));
    assert!(demandees.contains(&vec![ailleurs, PathBuf::from(r"Q:\b.txt")]));
}

#[test]
fn un_ajout_se_montre_en_tete_et_seul_se_verifie() {
    let mut essai = Essai::nouveau();
    let premier = essai.creer("premier.txt");
    essai.ouvrir();
    essai.finir();
    choisir(&mut essai.panneau, &premier);
    essai.demandes();
    let second = essai.creer("second.txt");
    assert!(essai.panneau.recents_changes());
    essai.finir();
    assert_eq!(essai.montres(), [second.clone(), premier.clone()]);
    assert_eq!(essai.demandes(), [second]);
    // Le choix reste à son élément.
    assert_eq!(essai.panneau.choix_garde(), [premier.into_os_string()]);
    assert!(!essai.panneau.recents_changes(), "rien n'a bougé");
}

/// L'horloge avait des heures d'avance, puis s'est remise : le dernier ouvert reste le premier.
#[test]
fn l_ordre_est_celui_des_ouvertures_pas_des_heures() {
    let mut essai = Essai::nouveau();
    let premier = essai.creer("premier.txt");
    essai.heure.set(MIDI + 3 * 3_600_000);
    let en_avance = essai.creer("en avance.txt");
    essai.heure.set(MIDI + 600_000);
    let dernier = essai.creer("dernier.txt");
    essai.ouvrir();
    essai.finir();
    assert_eq!(essai.montres(), [dernier, en_avance, premier]);
}

/// Caché, puis recréé et ouvert d'un autre panneau : il est là, et son disque le redit. Ouvert pendant une
/// vérification, il n'écoute plus celle-ci, demandée quand il n'y était pas.
#[test]
fn un_disparu_recree_et_rouvert_ailleurs_se_remontre() {
    let mut essai = Essai::nouveau();
    let voisin = essai.creer("voisin.txt");
    let revenu = essai.noter(essai.racine.path().join("revenu.txt"));
    essai.ouvrir();
    essai.finir();
    assert_eq!(essai.montres(), std::slice::from_ref(&voisin));
    essai.demandes();
    fs::write(&revenu, "revenu").unwrap();
    essai.noter(&revenu);
    essai.panneau.recents_changes();
    essai.finir();
    assert_eq!(essai.montres(), [revenu.clone(), voisin.clone()]);
    assert_eq!(essai.demandes(), std::slice::from_ref(&revenu));

    fs::remove_file(&revenu).unwrap();
    essai.fictif.retenir_les_relectures.set(true);
    essai.panneau.verifier_les_recents();
    essai.fictif.finir_les_relectures(true);
    fs::write(&revenu, "encore").unwrap();
    essai.noter(&revenu);
    essai.fictif.retenir_les_relectures.set(false);
    essai.panneau.recents_changes();
    essai.finir();
    assert_eq!(essai.montres(), [revenu, voisin]);
}

#[test]
fn un_renommage_garde_le_choix() {
    let mut essai = Essai::nouveau();
    let ancien = essai.creer("ancien.txt");
    essai.creer("autre.txt");
    essai.ouvrir();
    essai.finir();
    choisir(&mut essai.panneau, &ancien);
    let nouveau = essai.racine.path().join("nouveau.txt");
    fs::rename(&ancien, &nouveau).unwrap();
    let paires = [(ancien.clone(), nouveau.clone())];
    recents::chemins_deplaces(&Deplacements::de(&paires[..]));
    essai.panneau.recents_changes();
    essai.finir();
    assert!(essai.montres().contains(&nouveau) && !essai.montres().contains(&ancien));
    assert_eq!(essai.panneau.choix_garde(), [nouveau.into_os_string()]);
}

/// La réponse d'une demande remplacée est jetée.
#[test]
fn une_reponse_perimee_ne_cache_rien() {
    let mut essai = Essai::nouveau();
    let chemin = essai.noter(essai.racine.path().join("tardif.txt"));
    essai.fictif.retenir_les_relectures.set(true);
    essai.ouvrir();
    fs::write(&chemin, "là").unwrap();
    essai.panneau.verifier_les_recents();
    essai.fictif.retenir_les_relectures.set(false);
    essai.fictif.finir_les_relectures(true);
    // La première dit « absent », la seconde « là ».
    let premiere = essai.recues.recv_timeout(GARDE_FOU).unwrap();
    assert!(!essai.panneau.recevoir(premiere));
    assert_eq!(essai.montres(), std::slice::from_ref(&chemin));
    essai.finir();
    assert_eq!(essai.etat(&chemin), EtatDeFiche::Presente);
}

#[test]
fn derriere_un_autre_rien_ne_se_verifie_avant_qu_il_se_montre() {
    let mut essai = Essai::nouveau();
    essai.panneau.se_montrer(false);
    let la = essai.creer("la.txt");
    essai.ouvrir();
    essai.panneau.verifier_les_recents();
    assert!(essai.demandes().is_empty());
    essai.panneau.se_montrer(true);
    essai.finir();
    assert_eq!(essai.demandes(), [la]);
}

#[test]
fn endormis_ils_ne_gardent_rien_et_reviennent_comme_avant() {
    let mut essai = Essai::nouveau();
    let choisi = essai.creer("choisi.txt");
    essai.creer("autre.txt");
    essai.ouvrir();
    essai.finir();
    choisir(&mut essai.panneau, &choisi);
    essai.panneau.endormir();
    assert!(essai.montres().is_empty());
    let tard = essai.creer("tard.txt");
    assert!(!essai.panneau.recents_changes());
    essai.panneau.reveiller();
    essai.finir();
    assert_eq!(essai.montres()[0], tard);
    assert_eq!(essai.montres().len(), 3);
    assert_eq!(essai.panneau.choix_garde(), [choisi.into_os_string()]);

    // La session les retient par leur identifiant, et les rouvre.
    let retenue = RangeeDecrite::seul(essai.panneau.decrire()).retenue();
    let page = IdPage::recents();
    assert_eq!(retenue.onglets, [OngletRetenu::Page { page }]);
    let (retour, recues) = retour();
    essai.recues = recues;
    essai.panneau = Panneau::endormi(retour, &RangeeDecrite::depuis(&retenue).onglets[0]);
    assert!(essai.panneau.montre_les_recents());
    essai.panneau.reveiller();
    essai.finir();
    assert_eq!(essai.montres().len(), 3);
}

#[test]
fn les_details_et_leur_tri_que_l_onglet_garde() {
    let mut essai = Essai::nouveau();
    essai.creer("b.txt");
    essai.creer("a.md");
    essai.ouvrir();
    essai.finir();
    essai.panneau.trier_par(Colonne::Nom);
    assert!(essai.montres()[0].ends_with("a.md"));
    essai.panneau.mettre_a_plat(true);
    assert!(!essai.panneau.a_plat());
    essai.panneau.filtrer("b.t");
    assert_eq!(essai.montres().len(), 1);
    assert_eq!(essai.panneau.nombre_de_recents(), 2);
    essai.panneau.fermer_recherche();
    let ailleurs = essai.racine.path().to_path_buf();
    essai.panneau.aller_a(Lieu::sur(ailleurs));
    essai.ouvrir();
    let mut attendu = affichage_des_recents();
    attendu.tri = attendu.tri.par(Colonne::Nom);
    assert_eq!(essai.panneau.affichage(), attendu);
}

#[test]
fn vide_ou_tout_disparu_ils_le_disent() {
    let mut essai = Essai::nouveau();
    essai.ouvrir();
    assert!((essai.panneau.message_des_recents()).starts_with("Rien de récent"));
    essai.noter(essai.racine.path().join("parti.txt"));
    essai.panneau.recents_changes();
    essai.finir();
    assert!(essai.montres().is_empty());
    assert!((essai.panneau.message_des_recents()).ends_with("à sa place."));
}

/// 300 éléments, avant qu'aucun disque n'ait rien dit : moins d'une image. Le temps se lit avec `--nocapture`.
#[test]
#[ignore = "mesure, à lancer seule en release"]
fn mesure_trois_cents_elements() {
    let elements = (0..300).map(|n| {
        let chemin = format!(r"Q:\Un dossier assez long\Projet {n}\document {n}.txt");
        Recent::nouveau(chemin, n % 3 == 0, MIDI - n * 3_600_000)
    });
    let mut essai = Essai::nouveau();
    recents::poser(elements.collect());
    essai.fictif.retenir_les_relectures.set(true);
    let depart = std::time::Instant::now();
    essai.ouvrir();
    println!("300 éléments en {:?}", depart.elapsed());
    assert_eq!(essai.montres().len(), 300);
}
