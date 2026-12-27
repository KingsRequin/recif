//! La recherche sans Everything : le parcours à sa place, ce que l'onglet en dit, et le bouton qui le lance.

use std::io;
use std::sync::Mutex;

use super::*;
use crate::ouvriers::parcours::{Arret, BilanDuParcours};
use crate::ouvriers::recherche::Sans;

pub(super) const ARRETE: Sans = Sans::Arrete { installe: true };

impl Banc {
    /// Un lot du parcours arrive.
    fn lot(&mut self, a: &RechercheRetenue, noms: &[(&str, Endroit)]) -> bool {
        let entree = |(nom, endroit): &(&str, Endroit)| {
            let entree = trouves(&[nom]).remove(0);
            Entree {
                endroit: *endroit,
                ..entree
            }
        };
        a.lot(noms.iter().map(entree).collect());
        self.recevoir()
    }

    pub(super) fn sans(&mut self, a: &RechercheRetenue, sans: Sans) {
        a.sans(sans);
        self.recevoir();
    }

    pub(super) fn finir(&mut self, a: &RechercheRetenue) {
        a.parcouru(BilanDuParcours::default());
        self.recevoir();
    }

    fn resultats(&self) -> &Resultats {
        self.p.resultats().unwrap()
    }

    /// Clique « Lancer Everything » ; ce que dira la barre en cas d'échec.
    pub(super) fn lancer_everything(&mut self) -> Arc<Mutex<Vec<String>>> {
        let avis = Arc::<Mutex<Vec<String>>>::default();
        let dits = Arc::clone(&avis);
        self.p
            .lancer_everything(Arc::new(move |texte| dits.lock().unwrap().push(texte)));
        avis
    }
}

#[test]
fn le_parcours_ajoute_ses_lots_puis_remplace_ce_qui_restait() {
    let mut b = banc(&["rapport.txt"]);
    b.p.filtrer("rap");
    let a = b.demande();
    // Everything rend un étage, puis se tait.
    b.etage(
        &a,
        SousDossiers,
        &[r"sous\rapport.txt", r"sous\rapt.txt"],
        false,
    );
    b.sans(&a, ARRETE);
    assert_eq!(b.resultats().sans(), Some(ARRETE));
    assert!(b.p.cherche_encore());
    let montres = ["rapport.txt", r"sous\rapport.txt", r"sous\rapt.txt"];
    assert_eq!(noms(&b.p), montres, "rien ne s'en va en attendant");

    // Un nom déjà montré ne se double pas ; un dossier technique va sous le sien.
    b.lot(
        &a,
        &[
            (r"sous\rapport.txt", SousDossiers),
            (r"target\rap.o", Technique),
        ],
    );
    b.lot(&a, &[(r"sous\a\rap.txt", SousDossiers)]);
    let titres = [
        (None, 1),
        (Some("Dans les sous-dossiers".into()), 3),
        (Some("Windows, programmes et dossiers techniques".into()), 1),
    ];
    assert_eq!(b.titres(), titres);
    assert_eq!(b.resultats().restants(), 0);
    assert_eq!(b.resultats().parcouru(), None);

    let bilan = BilanDuParcours {
        arret: None,
        illisibles: 2,
    };
    a.parcouru(bilan);
    b.recevoir();
    // Le parcours n'a pas retrouvé « rapt.txt ».
    let attendus = [
        "rapport.txt",
        r"sous\a\rap.txt",
        r"sous\rapport.txt",
        r"target\rap.o",
    ];
    let mut vus = noms(&b.p);
    vus.sort();
    assert_eq!(vus, attendus);
    assert_eq!(b.resultats().etat(), Etat::Finie);
    assert_eq!(b.resultats().parcouru(), Some(bilan));
    assert_eq!(b.resultats().restants(), 0);
}

/// Ce qu'il n'a pas regardé n'a pas disparu.
#[test]
fn un_parcours_arrete_en_route_garde_ce_qu_il_n_a_pas_retrouve() {
    let mut b = banc(&[]);
    b.p.filtrer("rap");
    let a = b.demande();
    b.etage(
        &a,
        SousDossiers,
        &[r"sous\rapport.txt", r"zone\rapt.txt"],
        false,
    );
    b.sans(&a, ARRETE);
    b.lot(&a, &[(r"sous\rapport.txt", SousDossiers)]);
    b.lot(&a, &[(r"a\rap.txt", SousDossiers)]);
    a.parcouru(BilanDuParcours {
        arret: Some(Arret::Regardes(100_000)),
        illisibles: 0,
    });
    b.recevoir();
    let tous = [r"a\rap.txt", r"sous\rapport.txt", r"zone\rapt.txt"];
    let mut vus = noms(&b.p);
    vus.sort();
    assert_eq!(vus, tous);
    assert_eq!(b.resultats().restants(), 0);
    assert_eq!(b.resultats().etat(), Etat::Finie);
    // Une lettre de plus : ce qui ne correspond plus s'en va, le reste attend toujours d'être regardé.
    b.p.filtrer("rapt");
    let a = b.demande();
    b.sans(&a, ARRETE);
    a.parcouru(BilanDuParcours {
        arret: Some(Arret::Regardes(100_000)),
        illisibles: 0,
    });
    b.recevoir();
    assert_eq!(noms(&b.p), [r"zone\rapt.txt"]);
}

/// Un partage coupé garde le fil qui le lit : rouvrir la recherche n'en demande pas un autre.
#[test]
fn l_onglet_garde_son_fil_d_une_recherche_a_l_autre() {
    let mut b = banc(&[]);
    b.p.filtrer("rap");
    let premiere = b.demande().demande;
    b.p.fermer_recherche();
    b.p.filtrer("rap");
    let rouverte = b.demande().demande;
    assert_ne!(rouverte.onglet, premiere.onglet);
    assert_eq!(rouverte.fil, premiere.fil);
    b.p.aller(&b.dossier().join("sous"));
    b.lire();
    b.p.precedent();
    b.lire();
    assert_eq!(b.demande().demande.fil, premiere.fil);
    let mut autre = panneau().0;
    autre.filtrer("rap");
    assert_ne!(b.demande().demande.fil, premiere.fil);
}

#[test]
fn seuls_f5_et_le_bouton_insistent_aupres_d_un_everything_muet() {
    let mut b = banc(&[]);
    b.p.filtrer("rap");
    assert!(!b.demande().demande.insister);
    b.p.actualiser();
    b.lire();
    let a = b.demande();
    assert!(a.demande.insister);
    b.sans(&a, ARRETE);
    b.finir(&a);
    b.lancer_everything();
    let lancement = b.fictif.lancements_d_everything.borrow_mut().remove(0);
    (lancement.retour)(Ok(()));
    b.recevoir();
    assert!(b.demande().demande.insister);
    b.p.relancer();
    assert!(!b.demande().demande.insister);
}

#[test]
fn everything_va_et_vient_entre_deux_lettres_sans_rien_melanger() {
    let mut b = banc(&[]);
    b.p.filtrer("r");
    let premiere = b.demande();
    b.sans(&premiere, ARRETE);
    b.lot(
        &premiere,
        &[
            (r"sous\rue.txt", SousDossiers),
            (r"sous\rat.txt", SousDossiers),
        ],
    );

    // La lettre suivante, au milieu du parcours : ce qu'il a trouvé et qui correspond reste.
    b.p.filtrer("ra");
    let deuxieme = b.demande();
    assert_eq!(noms(&b.p), [r"sous\rat.txt"]);
    assert_eq!(
        b.resultats().sans(),
        Some(ARRETE),
        "la note ne clignote pas"
    );
    // Le parcours d'avant arrive en retard.
    assert!(!b.lot(&premiere, &[(r"sous\rave.txt", SousDossiers)]));
    b.finir(&premiere);
    assert!(b.p.cherche_encore());
    // Everything est revenu.
    b.etage(
        &deuxieme,
        SousDossiers,
        &[r"sous\rat.txt", r"sous\rang.txt"],
        false,
    );
    assert_eq!(b.resultats().sans(), None);
    b.etage(&deuxieme, Technique, &[], true);
    assert_eq!(noms(&b.p), [r"sous\rang.txt", r"sous\rat.txt"]);
    assert_eq!(b.resultats().parcouru(), None);

    // Et repart.
    b.p.filtrer("rat");
    let troisieme = b.demande();
    b.sans(&troisieme, Sans::EnChargement);
    b.lot(&troisieme, &[(r"sous\rat.txt", SousDossiers)]);
    b.finir(&troisieme);
    assert_eq!(noms(&b.p), [r"sous\rat.txt"]);
    assert_eq!(b.resultats().sans(), Some(Sans::EnChargement));

    // Vidée, la recherche ne demande plus rien, et n'a plus rien à en dire.
    b.p.filtrer("");
    assert_eq!(b.resultats().sans(), None);
}

#[test]
fn partout_sans_everything_n_a_rien_a_montrer() {
    let mut b = banc(&["rapport.txt"]);
    b.p.filtrer("rap");
    let ici = b.demande();
    b.sans(&ici, Sans::HorsIndex);
    b.p.porter_la_recherche(Portee::Partout);
    assert_eq!(
        b.resultats().sans(),
        None,
        "ce disque-là ne dit rien des autres"
    );
    let partout = b.demande();
    b.etage(&partout, Courant, &[r"D:\rapport.txt"], true);
    b.p.actualiser();
    let relancee = b.demande();
    b.sans(&relancee, ARRETE);
    assert!(noms(&b.p).is_empty());
    assert_eq!(b.resultats().etat(), Etat::Echouee(Echec::Everything));
    assert_eq!(b.resultats().sans(), Some(ARRETE));
}

/// Ce que Récif supprime ou renomme pendant un parcours ne revient pas sous son ancien nom ; la relance
/// d'après n'en refait qu'un.
#[test]
fn une_operation_pendant_le_parcours_vaut_aussi_pour_ses_lots() {
    let (vieux, neuf, efface) = (r"sous\rap vieux.txt", r"sous\rap neuf.txt", r"sous\rap.txt");
    let mut b = banc(&[neuf]);
    b.p.filtrer("rap");
    let a = b.demande();
    b.sans(&a, ARRETE);
    b.lot(&a, &[(vieux, SousDossiers)]);
    b.deplace(vieux, neuf);
    let chemin = b.dossier().join(efface);
    b.p.perdre_ces_resultats(&[chemin]);
    // Lus avant l'opération, arrivés après elle.
    b.lot(
        &a,
        &[(efface, SousDossiers), (r"sous\rapt.txt", SousDossiers)],
    );
    assert_eq!(noms(&b.p), [neuf, r"sous\rapt.txt"]);
    b.finir(&a);
    assert_eq!(noms(&b.p), [neuf, r"sous\rapt.txt"]);
    assert!(b.demandes().is_empty());

    assert!(b.p.relancer());
    let relance = b.demande();
    b.sans(&relance, ARRETE);
    b.lot(&relance, &[(neuf, SousDossiers)]);
    b.finir(&relance);
    assert_eq!(noms(&b.p), [neuf]);
    assert!(b.demandes().is_empty(), "un seul parcours");
}

#[test]
fn le_bouton_lance_everything_une_fois_et_la_recherche_repart() {
    let mut b = banc(&[]);
    b.p.filtrer("rap");
    let a = b.demande();
    b.lancer_everything();
    assert!(
        b.fictif.lancements_d_everything.borrow().is_empty(),
        "il répond encore"
    );
    b.sans(&a, ARRETE);
    b.finir(&a);

    let avis = b.lancer_everything();
    b.lancer_everything();
    let lancement = b.fictif.lancements_d_everything.borrow_mut().remove(0);
    assert!(
        b.fictif.lancements_d_everything.borrow().is_empty(),
        "un seul lancement"
    );
    assert!(b.resultats().lancement());
    assert!((lancement.attendu)());
    assert!(b.demandes().is_empty(), "rien ne part avant qu'il réponde");
    (lancement.retour)(Ok(()));
    b.recevoir();
    assert!(!b.resultats().lancement());
    let relancee = b.demande();
    b.etage(&relancee, SousDossiers, &[], true);
    assert_eq!(b.resultats().sans(), None);
    assert!(avis.lock().unwrap().is_empty());
}

#[test]
fn un_lancement_depasse_ou_rate_ne_relance_rien() {
    let mut b = banc(&[]);
    b.p.filtrer("rap");
    let a = b.demande();
    b.sans(&a, ARRETE);
    b.finir(&a);
    // Refusé : la barre le dit, la note et son bouton restent.
    let avis = b.lancer_everything();
    let lancement = b.fictif.lancements_d_everything.borrow_mut().remove(0);
    (lancement.retour)(Err(io::Error::from(io::ErrorKind::PermissionDenied)));
    b.recevoir();
    assert!(avis.lock().unwrap()[0].starts_with("Everything ne s'est pas lancé ("));
    assert!(!b.resultats().lancement());
    assert_eq!(b.resultats().sans(), Some(ARRETE));
    assert!(b.demandes().is_empty());

    // Une lettre l'a déjà repris.
    b.lancer_everything();
    let lancement = b.fictif.lancements_d_everything.borrow_mut().remove(0);
    b.p.filtrer("rapp");
    let reprise = b.demande();
    b.etage(&reprise, SousDossiers, &[], true);
    (lancement.retour)(Ok(()));
    b.recevoir();
    assert!(b.demandes().is_empty());

    // La recherche s'est fermée : plus personne n'attend.
    b.p.filtrer("rap");
    let encore = b.demande();
    b.sans(&encore, ARRETE);
    b.lancer_everything();
    let lancement = b.fictif.lancements_d_everything.borrow_mut().remove(0);
    b.p.fermer_recherche();
    assert!(!(lancement.attendu)());
    b.p.filtrer("rap");
    b.demandes();
    (lancement.retour)(Ok(()));
    b.recevoir();
    assert!(b.demandes().is_empty(), "une autre recherche");
}

/// Ce qu'il garde sans l'avoir retrouvé s'ajoute à ce qu'il a regardé, et la liste reste à sa limite.
#[test]
fn un_parcours_arrete_ne_depasse_pas_la_limite_et_compte_juste() {
    let mut b = banc(&[]);
    b.p.filtrer("rap");
    let a = b.demande();
    let vus: Vec<String> = (0..9_999).map(|i| format!(r"sous\rap {i}.txt")).collect();
    let vus: Vec<&str> = vus.iter().map(String::as_str).collect();
    b.etage(&a, SousDossiers, &vus, false);
    b.sans(&a, ARRETE);
    let neufs = [r"a\rap.txt", r"b\rap.txt", r"c\rap.txt"];
    b.lot(&a, &neufs.map(|nom| (nom, SousDossiers)));
    a.parcouru(BilanDuParcours {
        arret: Some(Arret::Regardes(100_000)),
        illisibles: 0,
    });
    b.recevoir();
    let montres = noms(&b.p);
    assert_eq!(montres.len(), 10_000);
    assert!(neufs.iter().all(|nom| montres.iter().any(|m| m == nom)));
    let arret = b.resultats().parcouru().unwrap().arret;
    assert_eq!(arret, Some(Arret::Regardes(109_997)));
}
