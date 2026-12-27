//! Un onglet sur une page : ses éléments dans son ordre, vérifiés disque par disque, sans jamais lire ni
//! surveiller un dossier.

mod jeux;
mod projets;

use std::rc::Rc;

use recif_core::apercu::{Sujet, sujet_de};
use recif_core::historique::Lieu;
use recif_core::noms_suivis::Deplacements;
use recif_core::pages::{Couleur, Element, IdPage, Pages, Picto};
use recif_core::requete::{Endroit, Portee};
use recif_core::vues::GenreVue;

use super::resultats::horloge_posee;
use super::*;
use crate::contenu::EtatDeFiche::{self, Demande, EnAttente, Introuvable, Presente, Refusee};
use crate::pages;
use crate::panneau::page::TENTATIVES;
use crate::panneau::resultats::AVANT_DE_REDEMANDER;

/// Un dossier sur un disque qui ne dit jamais rien au fictif.
const MUET: &str = r"\\muet\partage\jeu";

struct Banc {
    tmp: tempfile::TempDir,
    p: Panneau,
    rx: Receiver<Lecture>,
    fictif: Rc<Fictif>,
}

/// L'onglet montre la page Projets, qui a `z`, `a.txt`, `parti.txt` (qui n'existe pas) et [`MUET`]. Les
/// disques n'ont pas encore répondu.
fn banc() -> Banc {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["z", "autre"], &["a.txt"]);
    let fictif = Rc::new(Fictif::default());
    exterieur::poser(Exterieur::Fictif(fictif.clone()));
    let (p, rx) = panneau();
    let mut b = Banc { tmp, p, rx, fictif };
    let elements = [("z", true), ("a.txt", false), ("parti.txt", false)];
    let elements = elements.map(|(nom, dossier)| Element::nouveau(b.t(nom), dossier));
    b.changer(|p| {
        p.ajouter(&IdPage::projets(), elements);
        p.ajouter(&IdPage::projets(), [Element::nouveau(MUET, true)]);
    });
    b.p.aller_a(Lieu::page(IdPage::projets()));
    b
}

impl Banc {
    fn t(&self, nom: &str) -> PathBuf {
        texte(self.tmp.path()).join(nom)
    }

    /// Change les pages, et le dit à l'onglet.
    fn changer(&mut self, f: impl FnOnce(&mut Pages)) -> bool {
        pages::changer(f).unwrap();
        self.p.pages_changees()
    }

    /// Les disques répondent ; vrai si la liste a changé.
    fn recevoir(&mut self) -> bool {
        let mut change = false;
        while let Ok(lecture) = self.rx.try_recv() {
            change |= self.p.recevoir(lecture);
        }
        change
    }

    /// Le nom et l'état de chaque fiche montrée, dans l'ordre.
    fn fiches(&self) -> Vec<(String, EtatDeFiche)> {
        let contenu = self.p.contenu();
        let fiches = contenu.entrees().iter().map(|e| {
            let fiche = contenu.fiche(&e.nom).expect("une fiche");
            (fiche.nom.clone(), fiche.etat)
        });
        fiches.collect()
    }

    fn etats(&self) -> Vec<EtatDeFiche> {
        self.fiches().into_iter().map(|(_, etat)| etat).collect()
    }

    /// Les éléments dont la vérification a été demandée depuis le dernier appel, une liste par demande.
    fn verifies(&self) -> Vec<Vec<PathBuf>> {
        self.fictif.relectures_demandees.take()
    }

    /// La minuterie sonne : ce qui se redemande, trié.
    fn sonne(&mut self) -> Vec<PathBuf> {
        self.verifies();
        self.p.recevoir(Lecture::RedemanderLesFiches);
        let mut redemandes = self.verifies().concat();
        redemandes.sort();
        redemandes
    }

    /// Tout se vérifie, et aucun disque ne répond à temps.
    fn se_taire(&mut self) {
        self.fictif.retenir_les_relectures.set(true);
        self.p.actualiser();
        self.fictif.finir_les_relectures(false);
        self.fictif.retenir_les_relectures.set(false);
        self.recevoir();
    }

    fn choisir(&mut self, rang: usize) {
        (self.p).choisir(|s, entrees| s.cliquer(entrees, rang, Modificateurs::default()));
    }

    fn choisi(&self) -> Option<PathBuf> {
        let contenu = self.p.contenu();
        let rang = contenu.selection.seul_choisi(contenu.entrees())?;
        Some(PathBuf::from(&contenu.entrees()[rang].nom))
    }
}

#[test]
fn une_page_montre_ses_elements_dans_son_ordre() {
    let mut b = banc();
    let attendus = ["z", "a.txt", "parti.txt"].map(|nom| b.t(nom));
    let chemins: Vec<_> = attendus.iter().cloned().chain([MUET.into()]).collect();
    let montres = |b: &Banc| -> Vec<PathBuf> {
        let contenu = b.p.contenu();
        contenu.entrees().iter().map(|e| (&e.nom).into()).collect()
    };
    // Aussitôt là, avant toute réponse.
    assert_eq!(montres(&b), chemins);
    assert_eq!(b.etats(), [Demande; 4]);
    assert!(b.p.contenu().entrees()[0].est_dossier);
    assert!(!b.p.lit_encore());

    // Un appel par disque : le muet ne retient que les siens.
    let mut verifies = b.verifies();
    verifies.sort_by_key(Vec::len);
    let mut du_disque = attendus.to_vec();
    du_disque.sort();
    assert_eq!(verifies, [vec![PathBuf::from(MUET)], du_disque]);

    assert!(b.recevoir());
    assert_eq!(montres(&b), chemins);
    let fiche = |nom: &str, etat| (nom.to_owned(), etat);
    let fiches = [
        fiche("z", Presente),
        fiche("a.txt", Presente),
        fiche("parti.txt", Introuvable),
        fiche("jeu", EnAttente),
    ];
    assert_eq!(b.fiches(), fiches);
    assert_eq!(b.p.contenu().entrees()[1].taille, 1);

    // Aucun dossier derrière elle.
    assert!(b.fictif.dossiers_lus.borrow().is_empty());
    assert!(!b.p.surveille() && !b.p.mesure_encore());
    assert_eq!(b.p.dossier(), None);
    assert_eq!(b.p.titre(), "Projets");
    assert_eq!(b.p.vue().genre, GenreVue::Fiches);
    // Elle n'en change pas.
    let mut affichage = b.p.affichage();
    affichage.vue.genre = GenreVue::Details;
    b.p.poser_affichage(affichage);
    assert_eq!(b.p.vue().genre, GenreVue::Fiches);
    assert!(!b.p.peut_recevoir() && b.p.dossier_entier().is_none());
    assert!(!b.p.parent());
    b.p.mettre_a_plat(true);
    b.p.trier_par(Colonne::Taille);
    assert!(!b.p.a_plat());
    assert_eq!(montres(&b), chemins);
}

#[test]
fn une_page_vide_dit_comment_la_remplir() {
    let mut b = banc();
    let tous = ["z", "a.txt", "parti.txt"].map(|nom| b.t(nom)).to_vec();
    b.changer(|p| {
        p.retirer(&IdPage::projets(), &[tous, vec![MUET.into()]].concat());
    });
    let phrase = "Cette page est vide. Pour y ajouter un dossier ou un fichier : clic droit, « Ajouter à une \
                  page », ou glisser sur la page dans la barre latérale.";
    assert_eq!(crate::liste::message(&b.p), phrase);
    b.p.filtrer("x");
    let phrase = "Aucun résultat dans cette page";
    assert_eq!(crate::liste::message(&b.p), phrase);
}

#[test]
fn un_element_se_verifie_de_nouveau_et_reste_quand_il_part() {
    let mut b = banc();
    b.recevoir();
    b.choisir(0);
    fs::remove_dir(b.t("z")).unwrap();
    fs::write(b.t("parti.txt"), b"xx").unwrap();
    b.p.relancer_au_retour();
    // Ce qui était connu reste montré jusqu'à la réponse.
    let avant = [Presente, Presente, Introuvable, EnAttente];
    assert_eq!(b.etats(), avant);
    assert!(b.recevoir());
    assert_eq!(b.etats(), [Introuvable, Presente, Presente, EnAttente]);
    assert_eq!(b.choisi(), Some(b.t("z")));

    // Rien de neuf : la liste ne se refait pas.
    b.p.partage().borrow_mut().prendre_ecarts();
    b.p.actualiser();
    assert!(!b.recevoir());
    assert!(b.p.partage().borrow_mut().prendre_ecarts().is_empty());

    // Une opération de Récif : ce qu'elle a touché, et ce qui est dessous, seulement.
    b.verifies();
    fs::create_dir(b.t("z")).unwrap();
    b.p.relire_ces_resultats(&[b.t("z"), b.t("autre")]);
    assert_eq!(b.verifies(), [[b.t("z")]]);
    b.recevoir();
    assert_eq!(b.etats()[0], Presente);
    fs::remove_dir(b.t("z")).unwrap();
    assert!(!b.p.perdre_ces_resultats(&[b.t("z")]), "sa fiche reste");
    b.recevoir();
    assert_eq!(b.etats()[0], Introuvable);
}

/// La réponse à une vérification dépassée ne remplace pas celle de la dernière.
#[test]
fn une_reponse_depassee_est_jetee() {
    let mut b = banc();
    let premieres: Vec<Lecture> = b.rx.try_iter().collect();
    fs::remove_file(b.t("a.txt")).unwrap();
    b.p.actualiser();
    b.recevoir();
    assert_eq!(b.etats()[1], Introuvable);
    for reponse in premieres {
        assert!(!b.p.recevoir(reponse));
    }
    assert_eq!(b.etats()[1], Introuvable);
}

#[test]
fn taper_filtre_les_fiches_par_leur_nom() {
    let mut b = banc();
    b.fictif.retenir_les_recherches.set(true);
    let nomme = Element {
        nom: Some("Mon jeu".into()),
        ..Element::nouveau(b.t("autre"), true)
    };
    b.changer(|p| {
        p.ajouter(&IdPage::projets(), [nomme]);
    });
    b.recevoir();
    let noms = |b: &Banc| -> Vec<String> { b.fiches().into_iter().map(|(nom, _)| nom).collect() };
    b.p.filtrer("jeu");
    assert_eq!(noms(&b), ["jeu", "Mon jeu"]);
    assert_eq!(b.p.total_du_dossier(), Some(5));
    // Ni son vrai nom, ni son dossier.
    b.p.filtrer("autre");
    assert!(noms(&b).is_empty());
    b.p.filtrer("partage");
    assert!(noms(&b).is_empty());
    assert!(b.fictif.recherches.borrow().is_empty());
    b.p.filtrer("mon");
    assert!(b.p.un_seul_resultat());

    // « Partout » marche tel quel, sans aucun dossier.
    b.p.porter_la_recherche(Portee::Partout);
    let demandes = b.fictif.recherches.take();
    assert_eq!(demandes.len(), 1);
    assert_eq!(demandes[0].demande.dossier, None);
    assert!(b.p.contenu().entrees().is_empty() && !b.p.contenu().d_une_page());
    b.p.fermer_recherche();
    assert_eq!(noms(&b), ["z", "a.txt", "parti.txt", "jeu", "Mon jeu"]);
}

#[test]
fn la_page_suit_ce_qui_y_change() {
    let mut b = banc();
    b.recevoir();
    b.choisir(0);
    b.verifies();
    // Renommé : le choix et ce qu'on en savait suivent, et lui seul se vérifie.
    let (ancien, nouveau) = (b.t("z"), b.t("y"));
    fs::rename(&ancien, &nouveau).unwrap();
    let suivis = Deplacements::de(vec![(ancien, nouveau.clone())]);
    assert!(b.changer(|p| {
        p.suivre(&suivis);
    }));
    assert_eq!(b.choisi(), Some(nouveau.clone()));
    assert_eq!(b.etats()[0], Presente);
    assert_eq!(b.verifies(), [[nouveau.clone()]]);
    b.recevoir();

    // Retiré, ajouté, réordonné.
    let (a, autre) = (b.t("a.txt"), b.t("autre"));
    b.changer(|p| {
        p.retirer(&IdPage::projets(), &[a]);
        p.ajouter(&IdPage::projets(), [Element::nouveau(&autre, true)]);
        p.deplacer(&IdPage::projets(), std::slice::from_ref(&autre), 0);
    });
    assert_eq!(b.verifies(), [[autre]]);
    b.recevoir();
    let etats = [Presente, Presente, Introuvable, EnAttente];
    assert_eq!(b.etats(), etats);
    assert_eq!(b.choisi(), Some(nouveau));

    // Une autre page : rien ici ne bouge.
    b.p.partage().borrow_mut().prendre_ecarts();
    b.changer(|p| {
        p.ajouter(&IdPage::jeux(), [Element::nouveau(r"C:\x", true)]);
    });
    assert!(b.verifies().is_empty());
    assert!(b.p.partage().borrow_mut().prendre_ecarts().is_empty());
}

#[test]
fn l_onglet_d_une_page_supprimee_va_au_dossier_de_l_utilisateur() {
    let mut b = banc();
    let creer = |p: &mut Pages| p.creer("Photos", Picto::Photo, Couleur::Ciel).unwrap();
    let [une, deux] = [creer, creer].map(|creer| pages::changer(creer).unwrap());
    let dossier = b.t("autre");
    for lieu in [
        Lieu::page(une.clone()),
        Lieu::sur(dossier.clone()),
        Lieu::page(deux.clone()),
    ] {
        b.p.aller_a(lieu);
    }
    let decrit = b.p.decrire();
    // Celle de l'historique se saute ; l'onglet n'a pas bougé.
    b.changer(|p| {
        p.supprimer(&une);
    });
    assert_eq!(b.p.lieu(), Lieu::page(deux.clone()));
    b.changer(|p| {
        p.supprimer(&deux);
    });
    assert_eq!(b.p.emplacement(), Path::new(r"C:\Users\Essai"));
    assert!(b.p.precedent());
    assert_eq!(b.p.emplacement(), dossier);
    assert!(b.p.precedent());
    assert_eq!(b.p.lieu(), Lieu::page(IdPage::projets()));
    assert!(!b.p.precedent());

    // Y retourner, ou rouvrir un onglet qui y était, mène au même dossier.
    b.p.aller_a(Lieu::page(deux));
    assert_eq!(b.p.emplacement(), Path::new(r"C:\Users\Essai"));
    let rouvert = Panneau::endormi(Arc::new(|_| {}), &decrit);
    assert_eq!(rouvert.emplacement(), Path::new(r"C:\Users\Essai"));
    assert_eq!(rouvert.decrire().pas.len(), 3);
}

/// Au lancement, un autre programme peut tenir `pages.json` : la page n'est pas supprimée pour autant.
#[test]
fn une_page_attend_que_les_pages_se_laissent_lire() {
    let mut b = banc();
    b.p.endormir();
    let mut decrit = b.p.decrire();
    decrit.pas[0].page =
        pages::changer(|p| p.creer("Photos", Picto::Photo, Couleur::Ciel)).unwrap();
    let retour: Retour<Lecture> = Arc::new(|_| {});
    pages::tenues_par_un_autre();
    let mut p = Panneau::endormi(retour, &decrit);
    p.reveiller();
    assert!(p.lit_encore() && p.page_de_l_onglet().is_some());
    assert!(p.contenu().entrees().is_empty() && p.titre().is_empty());

    // Lues : cette page n'en est pas.
    pages::lues(Pages::default());
    assert!(p.pages_changees());
    assert!(!p.montre_une_page());
    assert_eq!(p.emplacement(), Path::new(r"C:\Users\Essai"));

    // Une page qui en est se montre, et son choix d'avant revient.
    let mut decrit = b.p.decrire();
    decrit.pas[0].choix = vec![MUET.into()];
    pages::tenues_par_un_autre();
    let mut p = Panneau::endormi(Arc::new(|_| {}), &decrit);
    p.reveiller();
    let mut neuves = Pages::default();
    neuves.ajouter(&IdPage::projets(), [Element::nouveau(MUET, true)]);
    pages::lues(neuves);
    assert!(p.pages_changees() && !p.lit_encore());
    assert!(p.contenu().selection.est_choisi(OsStr::new(MUET)));
}

#[test]
fn endormi_ou_cache_l_onglet_ne_demande_rien() {
    let mut b = banc();
    b.recevoir();
    b.choisir(1);
    b.verifies();
    b.p.endormir();
    assert!(b.p.contenu().entrees().is_empty());
    b.p.relancer_au_retour();
    b.p.pages_changees();
    b.p.volumes_des_fiches_changes(&|_| false, &['C']);
    assert!(b.verifies().is_empty() && b.p.contenu().entrees().is_empty());
    b.p.reveiller();
    assert_eq!(b.verifies().len(), 2);
    assert_eq!(b.choisi(), Some(b.t("a.txt")));
    b.recevoir();

    // Caché, il attend de se montrer, et ne se vérifie alors qu'une fois.
    b.p.se_montrer(false);
    b.p.relancer_au_retour();
    b.p.actualiser();
    assert!(b.verifies().is_empty());
    b.p.se_montrer(true);
    assert_eq!(b.verifies().len(), 2);
    b.p.se_montrer(true);
    assert!(b.verifies().is_empty());
}

#[test]
fn un_disque_parti_ou_revenu_fait_verifier_ses_fiches() {
    let mut b = banc();
    b.recevoir();
    b.verifies();
    let lettre = recif_core::chemin::lettre_du_chemin(b.tmp.path()).unwrap();
    b.p.volumes_des_fiches_changes(&|_| true, &[]);
    assert!(b.verifies().is_empty());
    // Parti : seuls ses éléments présents ont à le redire.
    b.p.volumes_des_fiches_changes(&|l| l != lettre, &[]);
    assert_eq!(b.verifies().concat().len(), 2);
    b.p.volumes_des_fiches_changes(&|_| true, &[lettre]);
    assert_eq!(b.verifies().concat().len(), 3);
}

/// Un disque dur en veille répond après le délai : ses fiches se redemandent, sans rien perdre d'ici là.
#[test]
fn les_fiches_muettes_se_redemandent_seules() {
    let heure = horloge_posee();
    let mut b = banc();
    b.recevoir();
    let taille = |b: &Banc| b.p.contenu().entrees()[1].taille;
    assert_eq!((b.etats()[1], taille(&b)), (Presente, 1));
    b.se_taire();
    assert_eq!(b.etats(), [EnAttente; 4]);
    assert_eq!(taille(&b), 1, "ce qu'on en savait reste");

    assert!(b.sonne().is_empty(), "trop tôt");
    heure.set(heure.get() + AVANT_DE_REDEMANDER);
    let mut tous = vec![b.t("z"), b.t("a.txt"), b.t("parti.txt"), MUET.into()];
    tous.sort();
    assert_eq!(b.sonne(), tous);
    // La réponse n'est pas encore là : rien ne part en double.
    heure.set(heure.get() + AVANT_DE_REDEMANDER);
    assert!(b.sonne().is_empty());
    b.recevoir();
    assert_eq!(b.etats(), [Presente, Presente, Introuvable, EnAttente]);

    // Seul le muet se redemande encore, et pas sans fin.
    let epuiser = |b: &mut Banc, mut fois| {
        loop {
            heure.set(heure.get() + AVANT_DE_REDEMANDER);
            let redemandes = b.sonne();
            if redemandes.is_empty() {
                break;
            }
            assert_eq!(redemandes, [PathBuf::from(MUET)]);
            fois += 1;
            assert!(fois <= TENTATIVES);
            b.recevoir();
        }
        assert_eq!(fois, TENTATIVES);
    };
    epuiser(&mut b, 1);

    // Revenir sur la fenêtre, ou F5, le redemande aussitôt et lui rend toutes ses chances.
    for relancer in [Panneau::relancer_au_retour, Panneau::actualiser] {
        b.verifies();
        relancer(&mut b.p);
        assert!(b.verifies().contains(&vec![MUET.into()]));
        b.recevoir();
        epuiser(&mut b, 0);
    }
}

#[test]
fn cache_endormi_ou_suspendu_rien_ne_se_redemande() {
    for cacher in [
        (|p: &mut Panneau| p.se_montrer(false)) as fn(&mut Panneau),
        Panneau::endormir,
        Panneau::suspendre,
    ] {
        // La réponse arrive avant, ou après.
        for repondu in [true, false] {
            let heure = horloge_posee();
            let mut b = banc();
            if repondu {
                b.recevoir();
            }
            cacher(&mut b.p);
            b.recevoir();
            heure.set(heure.get() + AVANT_DE_REDEMANDER);
            assert!(b.sonne().is_empty());
        }
    }
}

#[test]
fn remontre_l_onglet_redemande_de_nouveau() {
    let heure = horloge_posee();
    let mut b = banc();
    b.recevoir();
    b.p.se_montrer(false);
    b.p.se_montrer(true);
    b.recevoir();
    heure.set(heure.get() + AVANT_DE_REDEMANDER);
    assert_eq!(b.sonne(), [PathBuf::from(MUET)]);
}

/// Un refus est une réponse : attendre n'y changera rien.
#[test]
fn un_acces_refuse_se_dit_et_ne_se_redemande_pas() {
    let heure = horloge_posee();
    let mut b = banc();
    let refuse = r"C:\System Volume Information\jeu";
    b.changer(|p| {
        p.retirer(&IdPage::projets(), &[MUET.into()]);
        p.ajouter(&IdPage::projets(), [Element::nouveau(refuse, true)]);
    });
    b.recevoir();
    assert_eq!(b.etats()[3], Refusee);
    assert_eq!(Refusee.dit(), "Accès refusé");
    heure.set(heure.get() + AVANT_DE_REDEMANDER);
    assert!(b.sonne().is_empty());
}

/// L'aperçu ne lit un élément que quand son disque l'a dit présent, qu'il soit choisi seul ou non.
#[test]
fn l_apercu_attend_que_l_element_soit_la() {
    let sujet = |b: &Banc| {
        let contenu = b.p.contenu();
        let base = b.p.base_des_noms().unwrap();
        let sujet = sujet_de(base, contenu.entrees(), &contenu.selection);
        contenu.sujet_a_montrer(sujet)
    };
    let absent = |b: &Banc| match sujet(b) {
        Sujet::Absent { etat, .. } => etat,
        autre => panic!("un absent attendu : {autre:?}"),
    };
    let mut b = banc();
    b.choisir(0);
    assert_eq!(absent(&b), "");
    let version = b.p.contenu().version();
    b.recevoir();
    assert!(matches!(sujet(&b), Sujet::Dossier(_)));
    assert_ne!(b.p.contenu().version(), version, "l'aperçu le voit changer");
    b.choisir(2);
    assert_eq!(absent(&b), "Introuvable");
    b.choisir(3);
    assert_eq!(absent(&b), "En attente");

    b.p.choisir(|s, entrees| s.tout(entrees));
    let Sujet::Plusieurs(plusieurs) = sujet(&b) else {
        panic!("plusieurs attendus");
    };
    let presents: Vec<bool> = plusieurs.premiers.iter().map(|e| e.present).collect();
    assert_eq!(presents, [true, true, false, false]);
}

/// « Partout » montre le même élément, sous son chemin : ce que la page fait du sien ne touche pas à son choix.
#[test]
fn partout_le_choix_tient_quand_un_element_de_la_page_change_de_nom() {
    let mut b = banc();
    b.fictif.retenir_les_recherches.set(true);
    b.recevoir();
    b.p.filtrer("z");
    b.p.porter_la_recherche(Portee::Partout);
    let (ancien, nouveau) = (b.t("z"), b.t("y"));
    let trouve = Entree {
        nom: ancien.clone().into(),
        est_dossier: true,
        ..Entree::default()
    };
    let demande = b.fictif.recherches.take().pop().expect("une recherche");
    demande.rendre(Endroit::Courant, 1, vec![trouve], true);
    b.recevoir();
    b.choisir(0);
    assert_eq!(b.choisi(), Some(ancien.clone()));
    fs::rename(&ancien, &nouveau).unwrap();
    let suivis = Deplacements::de(vec![(ancien.clone(), nouveau.clone())]);
    b.changer(|p| {
        p.suivre(&suivis);
    });
    assert_eq!(b.choisi(), Some(ancien), "la liste le montre encore ainsi");
    b.p.suivre_parmi_les_resultats(&suivis);
    assert_eq!(b.choisi(), Some(nouveau));
}

/// Glissée, une fiche emporterait le vrai dossier ; et rien n'arrive dans un dossier qui n'est pas là (R1201).
#[test]
fn une_fiche_absente_ne_glisse_pas_et_ne_recoit_rien() {
    let mut b = banc();
    assert_eq!(b.p.arrivee(Some(0)), None, "son disque n'a pas répondu");
    b.recevoir();
    let z = b.t("z");
    assert_eq!(b.p.arrivee(Some(0)), Some((z.clone(), true)));
    assert_eq!(b.p.arrivee(Some(1)), None, "un fichier");
    assert_eq!(b.p.arrivee(None), None);
    fs::remove_dir(&z).unwrap();
    b.p.relancer_au_retour();
    b.recevoir();
    assert_eq!(b.p.arrivee(Some(0)), None);
    // La fiche se choisit, comme sous tout appui ; ce qui n'est plus là ne part pas.
    assert!(b.p.preparer_glisser(0).is_empty());
    assert_eq!(b.choisi(), Some(z));
    assert_eq!(b.p.preparer_glisser(1), [b.t("a.txt")]);
    assert_eq!(b.choisi(), Some(b.t("a.txt")));
    // De « Partout », tout glisse comme ailleurs.
    b.p.filtrer("x");
    assert!(b.p.montre_une_page());
    b.p.porter_la_recherche(Portee::Partout);
    assert!(!b.p.montre_une_page());
}

/// En « Partout », la fiche de la page derrière ne compte pas : c'est le vrai élément qui se renommait.
#[test]
fn un_resultat_perdu_pendant_son_renommage_le_dit_malgre_sa_fiche() {
    let mut b = banc();
    b.recevoir();
    let a = b.t("a.txt");
    b.fictif.indexes.replace(vec![Entree {
        nom: a.clone().into(),
        ..Entree::default()
    }]);
    b.p.filtrer("a.txt");
    b.p.porter_la_recherche(Portee::Partout);
    b.recevoir();
    b.choisir(0);
    assert_eq!(b.p.commencer_renommage().unwrap().0, "a.txt");
    assert!(b.p.perdre_ces_resultats(&[a]));
    assert_eq!(b.p.renommage(), None);
    assert_eq!(b.p.prendre_renommage_perdu().as_deref(), Some("a.txt"));
}

/// Alt+← depuis un dossier ouvert d'une fiche : la page revient, son choix aussi.
#[test]
fn reculer_ramene_la_page_et_son_choix() {
    let mut b = banc();
    b.recevoir();
    b.choisir(0);
    let z = b.t("z");
    assert_eq!(
        b.p.emplacement_du_choix(),
        Some(Lieu {
            choix: vec!["z".into()],
            ..Lieu::sur(z.parent().unwrap().into())
        })
    );
    b.p.aller(&z);
    assert!(!b.p.contenu().d_une_page());
    attendre(&mut b.p, &b.rx);
    assert!(b.p.precedent());
    assert_eq!(b.choisi(), Some(z));
    assert_eq!(b.fictif.dossiers_lus.borrow().len(), 1);
}
