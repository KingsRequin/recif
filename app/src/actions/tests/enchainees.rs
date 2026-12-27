//! Les opérations qui s'enchaînent, sur de vrais fichiers factices : la première est tenue ouverte par
//! l'essai pendant que les suivantes se demandent, et c'est le disque qui est lu à la fin.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;

use super::*;
use crate::chemins_reels;

/// Des opérations réelles, toutes tenues jusqu'à [`Tenu::finir`].
pub(super) struct Tenu {
    pub(super) t: SurDisque,
}

pub(super) fn tenu() -> Tenu {
    let t = sur_disque();
    t.banc.fictif.retenir.set(true);
    Tenu { t }
}

impl Tenu {
    pub(super) fn deposer(&mut self, source: &Path, dossier: &Path, effet: EffetsDepot) {
        let envoi = depot(vec![source.to_owned()], dossier.to_owned(), effet);
        assert!(avis(&self.t.chantier().deposer(envoi)).is_empty());
    }

    pub(super) fn copier(&mut self, source: &Path, dossier: &Path) {
        self.deposer(source, dossier, EffetsDepot::COPIE);
    }

    pub(super) fn deplacer(&mut self, source: &Path, dossier: &Path) {
        self.deposer(source, dossier, EffetsDepot::DEPLACEMENT);
    }

    pub(super) fn renommer(&mut self, chemin: &Path, nom: &str) {
        let _ = self
            .t
            .chantier()
            .renommer(FENETRE, chemin.to_owned(), nom.into());
    }

    pub(super) fn supprimer(&mut self, chemin: &Path, definitif: bool) {
        let cibles = vec![chemin.to_owned()];
        let _ = self.t.chantier().supprimer(FENETRE, cibles, definitif);
    }

    /// Le nombre d'opérations parties, tenues par l'essai.
    pub(super) fn parties(&self) -> usize {
        self.t.banc.fictif.tenues.borrow().len()
    }

    /// Laisse agir celles qui sont tenues, et toutes les suivantes ; rend les avis.
    pub(super) fn finir(&mut self) -> Vec<String> {
        self.t.banc.fictif.retenir.set(false);
        self.t.banc.fictif.finir();
        avis(&self.t.banc.au_repos())
    }

    /// Laisse agir celles qui sont tenues, jusqu'à la première fin ; rend les avis.
    pub(super) fn la_premiere(&mut self) -> Vec<String> {
        self.t.banc.fictif.finir();
        let en_cours = self.t.chantier().libelles_en_cours().len();
        let mut suites = Vec::new();
        while self.t.chantier().libelles_en_cours().len() == en_cours {
            let nouvelle = self.t.banc.reception.recv_timeout(GARDE_FOU).unwrap();
            suites.extend(self.t.banc.chantier.recevoir(nouvelle));
        }
        avis(&suites)
    }

    pub(super) fn lire(&self, relatif: &str) -> String {
        fs::read_to_string(self.t.chemin(relatif)).unwrap_or_else(|e| panic!("{relatif} : {e}"))
    }
}

/// Ouvre `chemin` sans le partager : Windows ne peut ni le lire ni le déplacer.
pub(super) fn verrou(chemin: &Path) -> File {
    let mut options = OpenOptions::new();
    options.read(true).share_mode(0).open(chemin).unwrap()
}

/// Le début de l'avis d'une suppression qui ne se fait pas.
const ABANDON: &str = "Suppression abandonnée";

pub(super) fn abandons(avis: &[String]) -> usize {
    avis.iter().filter(|a| a.starts_with(ABANDON)).count()
}

// --- Un dépôt a toujours sa place dans l'ordre (C1) ---

#[test]
fn une_copie_demandee_pendant_un_renommage_passe_avant_la_suppression() {
    for definitif in [true, false] {
        let mut e = tenu();
        let film = e.t.fichier(r"a\film.mkv", "film");
        let notes = e.t.fichier(r"a\notes.txt", "notes");
        let d = e.t.dossier("d");
        e.copier(&film, &d);
        // Le renommage attend la copie ; la seconde copie, sans lien, n'attend personne.
        e.renommer(&film, "cinéma.mkv");
        e.copier(&notes, &d);
        assert_eq!(e.parties(), 2, "les deux copies");
        e.supprimer(&notes, definitif);
        let dits = e.finir();
        assert_eq!(abandons(&dits), 0, "{dits:?}");
        assert_eq!(e.lire(r"d\notes.txt"), "notes");
        assert_eq!(e.lire(r"d\film.mkv"), "film");
        assert_eq!(noms(&e.t.chemin("a")), ensemble(["cinéma.mkv"]));
    }
}

#[test]
fn un_depot_qui_attend_a_sa_ligne_et_s_arrete() {
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    let d = e.t.dossier("d");
    e.renommer(&x, "y.txt");
    e.copier(&x, &d);
    assert_eq!(e.parties(), 1);
    assert_eq!(e.t.chantier().en_cours(FENETRE).unwrap().autres, 1);
    e.t.chantier().arreter(2);
    let _ = e.t.banc.deja_la();
    assert_eq!(e.t.chantier().en_cours(FENETRE).unwrap().autres, 0);
    e.finir();
    assert!(noms(&d).is_empty());
    assert_eq!(e.lire(r"a\y.txt"), "x");
}

#[test]
fn un_collage_encore_en_lecture_passe_avant_la_suppression() {
    // Ctrl+V, puis Suppr avant que le presse-papiers ne soit lu.
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    let d = e.t.dossier("d");
    let _ = e.t.chantier().copier(FENETRE, vec![x.clone()]);
    let _ = e.t.chantier().coller(FENETRE, d);
    e.supprimer(&x, true);
    assert_eq!(e.parties(), 0, "la lecture d'abord");
    e.finir();
    assert_eq!(e.lire(r"d\x.txt"), "x");
    assert!(!x.exists());
}

// --- Ce qui attend suit un renommage (I1) ---

#[test]
fn un_collage_suit_le_renommage_de_son_dossier() {
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    let d = e.t.dossier("d");
    e.renommer(&d, "e");
    let _ = e.t.chantier().copier(FENETRE, vec![x]);
    let _ = e.t.chantier().coller(FENETRE, d);
    let _ = e.t.banc.deja_la();
    assert_eq!(e.parties(), 1);
    e.finir();
    assert_eq!(e.lire(r"e\x.txt"), "x");
    assert_eq!(noms(&e.t.racine), ensemble(["a", "e"]));
}

#[test]
fn une_suppression_et_un_autre_renommage_suivent_le_renommage() {
    let mut e = tenu();
    let x = e.t.fichier(r"d\x.txt", "x");
    let y = e.t.fichier(r"d\y.txt", "y");
    let d = e.t.chemin("d");
    e.renommer(&d, "e");
    e.supprimer(&x, true);
    e.renommer(&y, "z.txt");
    let racine = e.t.chemin("d");
    let _ =
        e.t.chantier()
            .creer(FENETRE, racine, Genre::FichierTexte, "neuf.txt".into());
    assert_eq!(e.parties(), 1);
    let dits = e.finir();
    assert_eq!(dits, ["1 élément supprimé définitivement."]);
    assert_eq!(noms(&e.t.racine), ensemble(["e"]));
    assert_eq!(noms(&e.t.chemin("e")), ensemble(["neuf.txt", "z.txt"]));
    assert_eq!(e.lire(r"e\z.txt"), "y");
}

#[test]
fn l_envoi_d_une_autre_fenetre_suit_le_renommage_et_son_libelle_aussi() {
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    let d = e.t.dossier("d");
    e.renommer(&x, "y.txt");
    let mut envoi = depot(vec![x.clone()], d, EffetsDepot::DEPLACEMENT);
    envoi.origine = (FENETRE + 1).into();
    let _ = e.t.chantier().deposer(envoi);
    let _ = e.t.chantier().renommer(FENETRE, x, "w.txt".into());
    assert_eq!(e.parties(), 1);
    // Le renommage seul finit : ce qui le suit a pris le nouveau nom, et sa ligne aussi.
    e.la_premiere();
    let libelles = e.t.chantier().libelles_en_cours();
    let attendu = format!("En attente : renommage de {}", citer("y.txt"));
    assert!(libelles[1] == attendu, "{libelles:?}");
    e.t.banc.fictif.retenir.set(false);
    e.t.banc.fictif.finir();
    e.t.banc.au_repos_de_toutes();
    // Le second renommage, demandé après l'envoi, trouve le fichier là où il est arrivé.
    assert_eq!(e.lire(r"d\w.txt"), "x");
    assert!(noms(&e.t.chemin("a")).is_empty());
}

#[test]
fn le_renommage_defait_est_suivi_aussi() {
    let mut e = tenu();
    e.t.banc.fictif.retenir.set(false);
    let x = e.t.fichier(r"a\x.txt", "x");
    let d = e.t.dossier("d");
    e.renommer(&x, "y.txt");
    e.finir();
    e.t.banc.fictif.retenir.set(true);
    let _ = e.t.chantier().annuler(FENETRE);
    e.copier(&e.t.chemin(r"a\y.txt"), &d);
    e.finir();
    assert_eq!(e.lire(r"d\x.txt"), "x");
    assert_eq!(e.lire(r"a\x.txt"), "x");
}

#[test]
fn une_demande_faite_apres_le_renommage_garde_son_nom() {
    // Un autre élément a pris l'ancien nom : c'est lui que vise la demande suivante.
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "premier");
    e.renommer(&x, "y.txt");
    e.finir();
    e.t.fichier(r"a\x.txt", "second");
    e.supprimer(&x, true);
    e.finir();
    assert_eq!(noms(&e.t.chemin("a")), ensemble(["y.txt"]));
    assert_eq!(e.lire(r"a\y.txt"), "premier");
}

#[test]
fn deux_demandes_que_le_renommage_met_sur_le_meme_fichier_se_suivent() {
    // La copie vise l'ancien nom, le second renommage le nouveau : le premier en fait le même fichier.
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    let d = e.t.dossier("d");
    e.renommer(&x, "y.txt");
    e.copier(&x, &d);
    e.renommer(&e.t.chemin(r"a\y.txt"), "z.txt");
    e.la_premiere();
    assert_eq!(e.parties(), 1, "la copie, sans le second renommage");
    e.finir();
    assert_eq!(e.lire(r"d\y.txt"), "x");
    assert_eq!(noms(&e.t.chemin("a")), ensemble(["z.txt"]));
}

// --- Une suppression ne suit pas une opération qui n'a pas tout fait (I2) ---

#[test]
fn la_copie_arretee_la_suppression_ne_se_fait_pas() {
    for definitif in [true, false] {
        for effet in [EffetsDepot::COPIE, EffetsDepot::DEPLACEMENT] {
            let mut e = tenu();
            let x = e.t.fichier(r"a\x.txt", "x");
            let d = e.t.dossier("d");
            e.deposer(&x, &d, effet);
            e.supprimer(&x, definitif);
            e.t.chantier().arreter(1);
            let dits = e.finir();
            assert_eq!(abandons(&dits), 1, "{dits:?}");
            assert_eq!(e.lire(r"a\x.txt"), "x");
            assert!(noms(&d).is_empty());
            assert!(e.t.dans_la_corbeille().is_empty());
        }
    }
}

#[test]
fn la_copie_ratee_la_suppression_du_dossier_au_dessus_ne_se_fait_pas() {
    let mut e = tenu();
    let x = e.t.fichier(r"a\sous\x.txt", "x");
    let d = e.t.dossier("d");
    let tenue = verrou(&x);
    e.copier(&e.t.chemin(r"a\sous"), &d);
    // Le verrou tombe avant la suppression : elle réussirait.
    e.supprimer(&e.t.chemin("a"), true);
    let mut dits = e.la_premiere();
    drop(tenue);
    dits.extend(e.finir());
    assert_eq!(abandons(&dits), 1, "{dits:?}");
    assert_eq!(e.lire(r"a\sous\x.txt"), "x");
}

#[test]
fn des_elements_sautes_retiennent_la_suppression() {
    // « Ignorer » dans la boîte de Windows : ni erreur ni arrêt, seul le compte le dit.
    un_bilan_retient_la_suppression(Bilan {
        sautes: 1,
        ..Bilan::default()
    });
}

#[test]
fn des_elements_dont_windows_ne_dit_rien_retiennent_la_suppression() {
    un_bilan_retient_la_suppression(Bilan {
        tus: 1,
        ..Bilan::default()
    });
}

#[test]
fn la_source_sous_un_autre_nom_attend_aussi_la_copie() {
    let arretee = || Bilan {
        annulee: true,
        ..Bilan::default()
    };
    // La jonction et le lecteur réseau ont été montrés : leur chemin réel est connu.
    for (montre, reel) in [(r"C:\lien", r"C:\a"), (r"Z:\", r"\\serveur\partage")] {
        chemins_reels::retenir(Path::new(montre), Path::new(reel));
        let [ici, la_bas] = [montre, reel].map(|d| Path::new(d).join(r"sous\x.txt"));
        for (source, cible) in [(&ici, &la_bas), (&la_bas, &ici)] {
            copie_ratee_puis_suppression(source, cible, arretee());
        }
    }
    // Le même, écrit avec `\\?\`.
    let (source, cible) = (r"C:\a\x.txt", r"\\?\C:\a\x.txt");
    copie_ratee_puis_suppression(source.as_ref(), cible.as_ref(), arretee());
}

/// Une copie finit sur `bilan` : la suppression de sa source, demandée ensuite, ne se fait pas.
fn un_bilan_retient_la_suppression(bilan: Bilan) {
    let x = Path::new(r"C:\a\x.txt");
    copie_ratee_puis_suppression(x, x, bilan);
}

fn copie_ratee_puis_suppression(source: &Path, cible: &Path, bilan: Bilan) {
    let mut b = simule();
    b.fictif.retenir.set(true);
    b.fictif.bilans.borrow_mut().push_back(bilan);
    let envoi = depot(
        vec![source.to_owned()],
        PathBuf::from(r"C:\d"),
        EffetsDepot::COPIE,
    );
    let _ = b.chantier.deposer(envoi);
    let _ = b.chantier.supprimer(FENETRE, vec![cible.to_owned()], true);
    b.fictif.retenir.set(false);
    b.fictif.finir();
    let dits = avis(&b.au_repos());
    assert_eq!(abandons(&dits), 1, "{dits:?}");
    assert_eq!(b.fictif.demandes.borrow().len(), 1, "la copie seule");
}

#[test]
fn le_deplacement_part_meme_apres_une_copie_arretee() {
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    let (d, f) = (e.t.dossier("d"), e.t.dossier("f"));
    e.copier(&x, &d);
    e.deplacer(&x, &f);
    e.t.chantier().arreter(1);
    let dits = e.finir();
    assert_eq!(abandons(&dits), 0, "{dits:?}");
    assert_eq!(e.lire(r"f\x.txt"), "x");
    assert!(noms(&d).is_empty() && !x.exists());
}

#[test]
fn copie_ratee_suppression_abandonnee_puis_la_suite() {
    // Ce qui attendait la suppression part : le nom resté pris refuse le renommage.
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    let z = e.t.fichier(r"a\z.txt", "z");
    let d = e.t.dossier("d");
    e.copier(&x, &d);
    e.supprimer(&x, true);
    e.renommer(&z, "x.txt");
    // Et une seconde suppression du même fichier ne passe pas non plus.
    e.supprimer(&x, false);
    e.t.chantier().arreter(1);
    let dits = e.finir();
    assert_eq!(abandons(&dits), 2, "{dits:?}");
    let refus = "1 élément n'a pas pu être renommé : Un élément porte déjà ce nom.";
    assert!(dits.iter().any(|dit| dit == refus), "{dits:?}");
    assert_eq!(noms(&e.t.chemin("a")), ensemble(["x.txt", "z.txt"]));
    assert_eq!(e.lire(r"a\x.txt"), "x");
    assert_eq!(e.lire(r"a\z.txt"), "z");
}

#[test]
fn une_suppression_ne_touche_pas_ce_qui_a_pris_le_nom_entre_temps() {
    // La seconde suppression vise le `x.txt` qu'on voit, déjà en train de partir ; `z.txt` qui prend
    // son nom ensuite n'a jamais été demandé.
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    let z = e.t.fichier(r"a\z.txt", "z");
    e.supprimer(&x, true);
    e.renommer(&z, "x.txt");
    e.supprimer(&x, true);
    let dits = e.finir();
    assert_eq!(abandons(&dits), 1, "{dits:?}");
    assert_eq!(e.lire(r"a\x.txt"), "z");
}
