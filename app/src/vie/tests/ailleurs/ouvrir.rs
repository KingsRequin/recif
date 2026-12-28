//! Ouvrir un fichier d'ailleurs, et le renvoyer : aucune version ne se perd, ni celle de l'hôte, ni celle de ce PC.

use std::fs;
use std::sync::{Arc, Mutex};

use recif_core::distant::{NomDistant, Panne};
use recif_sys::copie_ouverte::tenir;
use recif_ui::AvisGardeUi;

use super::rapporter::Copie;
use super::*;
use crate::actions::chantier::agir_au_chantier;
use crate::ailleurs::ouverts;
use crate::exterieur::Programme;

const NOTES: &str = "/srv/app/notes.md";

impl Copie {
    /// `/srv/app` porte aussi `nom`, qui dit « abc ».
    pub(super) fn avec(nom: &str) -> Self {
        let c = Self::nouvelle();
        ouverts::tout_oublier();
        c.ajouter(nom, "abc");
        c
    }

    fn ajouter(&self, nom: &str, contenu: &str) {
        let chemin = app().chemin.joindre(&NomDistant::new(nom).unwrap());
        (self.e.fictif.lieux).fichier(&app().hote, chemin.octets(), contenu);
        self.relire();
    }

    fn relire(&self) {
        aller(
            self.e.numero,
            Lieu::ailleurs(lieu(app().hote, "/srv/app/src")),
        );
        self.e.tourner();
        aller(self.e.numero, Lieu::ailleurs(app()));
        self.e.tourner();
    }

    /// Double-clic.
    #[track_caller]
    fn ouvrir(&self, nom: &str) {
        let noms = self.e.noms(Cote::Premier);
        let rang = noms.iter().position(|n| n == nom);
        let rang = rang.unwrap_or_else(|| panic!("{nom} : {noms:?}"));
        self.e.geste(|p| p.invoke_ouvrir_ligne(UN, rang as i32));
        self.tourner();
    }

    /// Fait tourner la boucle jusqu'à ce que `vrai` le soit.
    #[track_caller]
    pub(super) fn jusqu_a(&self, quoi: &str, vrai: impl Fn(&Self) -> bool) {
        self.tourner();
        while !vrai(self) {
            let travail = self.e.boucle.recv_timeout(Duration::from_secs(60));
            travail.unwrap_or_else(|_| panic!("{quoi} : {}", self.dits()))();
            self.tourner();
        }
    }

    fn lances(&self) -> Vec<PathBuf> {
        let lances = self.e.fictif.lances.borrow();
        let ouverts = lances.iter().map(|quoi| match quoi {
            Programme::Ouvrir(chemin) => chemin.clone(),
            autre => panic!("{autre:?}"),
        });
        ouverts.collect()
    }

    /// Ouvre `nom`, et rend sa copie une fois lancée.
    #[track_caller]
    pub(super) fn copie_de(&self, nom: &str) -> PathBuf {
        let avant = self.lances().len();
        self.ouvrir(nom);
        self.jusqu_a("l'ouverture", |c| c.lances().len() > avant);
        self.lances().pop().unwrap()
    }

    fn avis(&self) -> AvisGardeUi {
        self.e.ui.global::<Panneaux>().get_avis_garde()
    }

    #[track_caller]
    pub(super) fn jusqu_a_l_avis(&self) {
        self.jusqu_a("l'avis", |c| c.avis().geste == "Renvoyer");
    }

    pub(super) fn renvoyer(&self) {
        let rang = self.avis().rang;
        self.e.geste(|p| p.invoke_agir_sur_l_avis_garde(rang));
        self.tourner();
    }

    fn ecritures(&self) -> usize {
        self.e.fictif.lieux.compte(Geste::EcrireProvisoire)
    }

    /// Ce que porte le dossier des copies.
    fn gardees(&self) -> usize {
        let racine = self.e.banc.chemin(r"local\Recif\ailleurs");
        fs::read_dir(racine).map_or(0, Iterator::count)
    }
}

#[test]
fn rien_ne_se_renvoie_sans_un_clic() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    assert!(copie.starts_with(c.e.banc.chemin(r"local\Recif\ailleurs")));
    assert_eq!(copie.file_name().unwrap(), "notes.md");
    assert_eq!(fs::read_to_string(&copie).unwrap(), "abc");
    let mut marque = copie.clone().into_os_string();
    marque.push(":Zone.Identifier");
    assert!(fs::read_to_string(marque).unwrap().contains("ZoneId=3"));
    assert_eq!(c.garde(), "");

    fs::write(&copie, "abcd").unwrap();
    c.jusqu_a_l_avis();
    assert_eq!(c.garde(), "« notes.md » a changé. Renvoyer sur « alpha » ?");
    assert_eq!(c.avis().second, "Montrer la copie");
    c.e.banc.vivre(Duration::from_secs(3600));
    c.tourner();
    assert_eq!((c.contenu(NOTES), c.ecritures()), ("abc".into(), 0));

    c.renvoyer();
    c.jusqu_a("le renvoi", |c| c.passager().contains("à jour"));
    assert_eq!(c.passager(), "« notes.md » sur « alpha » est à jour.");
    assert_eq!(c.contenu(NOTES), "abcd");
    assert_eq!(c.garde(), "");
    // Une autre fois : l'état à retrouver est celui du renvoi.
    fs::write(&copie, "abcde").unwrap();
    c.jusqu_a_l_avis();
    c.renvoyer();
    c.jusqu_a("le second renvoi", |c| c.contenu(NOTES) == "abcde");
    assert_eq!(c.chez().iter().filter(|n| n.contains("notes")).count(), 1);
}

#[test]
fn change_des_deux_cotes_rien_n_est_remplace() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    (c.e.fictif.lieux).fichier(&app().hote, NOTES, "là-bas, plus long");
    fs::write(&copie, "ici").unwrap();
    c.jusqu_a_l_avis();
    c.renvoyer();
    c.jusqu_a("la fin", |c| c.garde().contains("n'est pas remplacé"));
    assert_eq!(
        c.garde(),
        "« notes.md » n'est pas remplacé sur « alpha » : il a changé là-bas aussi. Ta version y est à côté, sous le nom \
         « notes (2).md »."
    );
    assert_eq!(c.contenu(NOTES), "là-bas, plus long");
    assert_eq!(c.contenu("/srv/app/notes (2).md"), "ici");
    assert_eq!(fs::read_to_string(&copie).unwrap(), "ici");
}

/// Word écrit à côté, puis échange les deux.
#[test]
fn enregistrer_par_remplacement_se_voit() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    let (neuf, ancien) = (
        copie.with_file_name("~WRD.tmp"),
        copie.with_file_name("~WRL.tmp"),
    );
    fs::write(&neuf, "neuf").unwrap();
    fs::rename(&copie, &ancien).unwrap();
    fs::rename(&neuf, &copie).unwrap();
    fs::remove_file(&ancien).unwrap();
    c.jusqu_a_l_avis();
    c.renvoyer();
    c.jusqu_a("le renvoi", |c| c.contenu(NOTES) == "neuf");
}

#[test]
fn un_programme_ne_se_lance_pas() {
    let c = Copie::avec("notes.md");
    let noms = [
        "setup.exe",
        ".exe",
        ".bat",
        "a.EXE.",
        "a.exe  ",
        "a.txt:b.exe",
        "facture.pdf.scr",
        "lire.lnk",
        "budget.xlsm",
        "script.ps1",
        "notes.ahk",
        "paquet.whl",
    ];
    // « .exe » et « .bat » en sont.
    crate::caches::montrer(true);
    for nom in noms {
        c.ajouter(nom, "abc");
    }
    let montres = c.e.noms(Cote::Premier);
    let mut refuses = 0;
    for montre in &montres {
        if ["src", "Cargo.toml", "notes.md"].contains(&montre.as_str()) {
            continue;
        }
        c.ouvrir(montre);
        let sien = montre.trim_end_matches(['.', ' ']);
        c.jusqu_a(montre, |c| {
            c.passager().contains("Rapporte-le d'abord sur le PC") && c.passager().contains(sien)
        });
        refuses += 1;
    }
    assert_eq!(refuses, noms.len());
    assert!(c.lances().is_empty());
    assert_eq!(c.gardees(), 0);
}

/// Un lien se suit jusqu'au vrai fichier : c'est lui qui se juge, et lui qui se remplace.
#[test]
fn un_lien_mene_au_vrai_fichier() {
    let c = Copie::avec("notes.md");
    c.e.fictif
        .lieux
        .lien(&app().hote, "/srv/app/lien.txt", "/srv/app/notes.md");
    c.e.fictif
        .lieux
        .lien(&app().hote, "/srv/app/ruse.txt", "/srv/app/setup.exe");
    c.ajouter("setup.exe", "abc");
    c.ouvrir("ruse.txt");
    assert!(c.passager().contains("Rapporte-le d'abord"), "{}", c.dits());
    let copie = c.copie_de("lien.txt");
    fs::write(&copie, "suivi").unwrap();
    c.jusqu_a_l_avis();
    c.renvoyer();
    c.jusqu_a("le renvoi", |c| c.contenu(NOTES) == "suivi");
}

/// La croix écarte ce contenu, pas le suivant ; la copie reste, et le lancement d'après la redit.
#[test]
fn une_copie_pas_renvoyee_se_redit_au_lancement() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    fs::write(&copie, "un").unwrap();
    c.jusqu_a_l_avis();
    let rang = c.avis().rang;
    c.e.geste(|p| p.invoke_fermer_l_avis(rang));
    assert_eq!(c.avis().rang, 0);
    fs::write(&copie, "deux").unwrap();
    c.jusqu_a_l_avis();
    let rang = c.avis().rang;
    c.e.geste(|p| p.invoke_fermer_l_avis(rang));

    ouverts::tout_oublier();
    ouverts::reprendre(false);
    c.tourner();
    assert_eq!(c.garde(), "", "une fenêtre d'essai n'y touche pas");
    ouverts::reprendre(true);
    c.jusqu_a_l_avis();
    assert_eq!(fs::read_to_string(&copie).unwrap(), "deux");
    c.renvoyer();
    c.jusqu_a("le renvoi", |c| c.contenu(NOTES) == "deux");
}

/// Modifiée, elle se rouvre telle quelle au lieu de se rapporter à côté.
#[test]
fn rouvrir_ne_fait_pas_deux_versions() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    fs::write(&copie, "ici").unwrap();
    c.jusqu_a_l_avis();
    let lus = c.e.fictif.lieux.compte(Geste::Lire);
    assert_eq!(c.copie_de("notes.md"), copie);
    assert_eq!(c.e.fictif.lieux.compte(Geste::Lire), lus);
    assert_eq!(fs::read_to_string(&copie).unwrap(), "ici");
    c.jusqu_a_l_avis();
}

/// Un envoi raté laisse l'original et la copie, et se repropose en disant pourquoi.
#[test]
fn un_renvoi_rate_se_repropose() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    fs::write(&copie, "ici").unwrap();
    c.jusqu_a_l_avis();
    (c.e.fictif.lieux).rater(&app().hote, Geste::EcrireProvisoire, Panne::DroitRefuse);
    c.renvoyer();
    c.jusqu_a_l_avis();
    assert!(
        c.garde().starts_with("« notes.md » n'est pas parti : "),
        "{}",
        c.garde()
    );
    assert!(
        c.garde().ends_with("Renvoyer sur « alpha » ?"),
        "{}",
        c.garde()
    );
    assert_eq!(c.contenu(NOTES), "abc");
    assert_eq!(fs::read_to_string(&copie).unwrap(), "ici");
    c.renvoyer();
    c.jusqu_a("le renvoi", |c| c.contenu(NOTES) == "ici");
}

/// Enregistrée de nouveau pendant qu'elle part, sans changer de taille, elle se propose encore, et la dernière version finit là-bas.
#[test]
fn enregistree_pendant_l_envoi_elle_se_repropose() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    fs::write(&copie, "un").unwrap();
    c.jusqu_a_l_avis();
    let la_copie = copie.clone();
    (c.e.fictif.lieux).pendant(&app().hote, Geste::Remplacer, move |_| {
        fs::write(la_copie, "de").unwrap();
    });
    c.renvoyer();
    c.jusqu_a_l_avis();
    c.renvoyer();
    c.jusqu_a("le renvoi", |c| c.contenu(NOTES) == "de");
}

/// Un long renvoi ne retient pas l'éditeur : ce qui part est ce que la copie disait au départ, et ce qu'il enregistre ensuite se propose.
#[test]
fn enregistrer_pendant_un_long_renvoi_reste_possible() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    fs::write(&copie, "un").unwrap();
    c.jusqu_a_l_avis();
    let (ecrite, la_copie) = (Arc::new(Mutex::new(None)), copie.clone());
    let ecrit = Arc::clone(&ecrite);
    // Un premier octet est passé.
    c.e.fictif.lieux.par_blocs_de(1);
    (c.e.fictif.lieux).pendant(&app().hote, Geste::EcrireProvisoire, move |_| {
        *ecrit.lock().unwrap() = Some(fs::write(la_copie, "deux").map_err(|e| e.to_string()));
    });
    c.renvoyer();
    c.jusqu_a_l_avis();
    assert_eq!(ecrite.lock().unwrap().take(), Some(Ok(())));
    assert_eq!(c.contenu(NOTES), "un");
    assert_eq!(c.gardees(), 2, "la copie et sa fiche");
    c.renvoyer();
    c.jusqu_a("le renvoi", |c| c.contenu(NOTES) == "deux");
}

/// Sans type, aucune appli ne lui est associée : il va à celle des textes.
#[test]
fn un_fichier_sans_type_s_ouvre_comme_un_texte() {
    let c = Copie::avec("Makefile");
    c.ouvrir("Makefile");
    c.jusqu_a("l'ouverture", |c| !c.e.fictif.lances.borrow().is_empty());
    let lances = format!("{:?}", c.e.fictif.lances.borrow());
    assert!(lances.contains("OuvrirTexte("), "{lances}");
    assert!(lances.contains("Makefile"), "{lances}");
}

/// Ratée ou arrêtée, une ouverture ne laisse rien sur ce PC, et n'ouvre rien.
#[test]
fn une_ouverture_ratee_ne_laisse_rien() {
    let c = Copie::avec("notes.md");
    (c.e.fictif.lieux).rater(&app().hote, Geste::Lire, Panne::DroitRefuse);
    c.ouvrir("notes.md");
    c.jusqu_a("l'avis", |c| c.passager().contains("ne s'est pas ouvert"));
    assert!(c.lances().is_empty());
    assert_eq!(c.gardees(), 0);

    c.e.fictif.retenir.set(true);
    let en_cours = || avec_chantier(|c| c.libelles_en_cours()).unwrap();
    let rang = c.e.noms(Cote::Premier).iter().position(|n| n == "notes.md");
    c.e.geste(|p| p.invoke_ouvrir_ligne(UN, rang.unwrap() as i32));
    while !en_cours().iter().any(|l| l.contains("Ouverture de")) {
        c.e.boucle.recv_timeout(Duration::from_secs(60)).unwrap()();
        c.e.tourner();
    }
    agir_au_chantier(|c| {
        assert_eq!(c.tout_arreter().len(), 1);
        Vec::new()
    });
    c.e.fictif.retenir.set(false);
    c.e.fictif.finir();
    c.jusqu_a("l'arrêt", |c| c.passager().contains("arrêtée"));
    assert_eq!(c.passager(), "Ouverture de « notes.md » arrêtée.");
    assert!(c.lances().is_empty());
    assert_eq!(c.gardees(), 0);
}

/// Au-delà de 1 Go, cela se demande, « Annuler » d'office.
#[test]
fn un_gros_fichier_se_demande() {
    let c = Copie::avec("notes.md");
    (c.e.fictif.lieux).gros_fichier(&app().hote, "/srv/app/gros.log", (1 << 30) + 1);
    c.relire();
    c.ouvrir("gros.log");
    let (titre, boutons) = c.question().expect("une question");
    assert_eq!(
        (titre.as_str(), boutons),
        (
            "Ouvrir « gros.log » ?",
            vec!["Annuler".into(), "Ouvrir".to_owned()]
        )
    );
    c.e.banc.laisser_lire(&c.e.ui);
    c.presser(Key::Return);
    assert_eq!(c.question(), None);
    c.rien_n_est_parti();
    assert!(c.lances().is_empty());
    assert_eq!(c.gardees(), 0);
}

/// Ctrl+Z ne prend pas la copie pour un élément rapporté.
#[test]
fn ctrl_z_ne_touche_pas_la_copie() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    c.ctrl_z();
    assert!(copie.exists());
    assert!(c.e.fictif.corbeille.lock().unwrap().is_empty());
}

#[test]
fn une_copie_multimedia_modifiee_se_montre_sans_proposer_de_renvoi() {
    let c = Copie::nouvelle();
    ouverts::tout_oublier();
    let hote = c.e.fictif.lieux.multimedia("Maison");
    c.e.fictif.lieux.fichier(&hote, "/Fichiers/notes.md", "abc");
    aller(c.e.numero, Lieu::ailleurs(lieu(hote, "/Fichiers")));
    c.tourner();
    let copie = c.copie_de("notes.md");
    fs::write(&copie, "ici").unwrap();
    c.jusqu_a("la copie locale", |c| c.avis().geste == "Montrer la copie");
    assert_eq!(c.avis().second, "");
    assert!(!ouverts::reste_a_renvoyer());
    c.renvoyer();
    assert_eq!(chemins_choisis(c.e.numero), [copie]);
    assert_eq!(c.ecritures(), 0);
}

#[test]
fn montrer_la_copie_ouvre_son_dossier() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    fs::write(&copie, "ici").unwrap();
    c.jusqu_a_l_avis();
    c.e.geste(|p| p.invoke_montrer_les_details());
    c.tourner();
    assert_eq!(chemins_choisis(c.e.numero), [copie]);
}

/// Ce que Récif ne reconnaît pas dans le dossier des copies se dit au lancement, et se montre.
#[test]
fn ce_qui_reste_d_un_autre_lancement_se_dit() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    let provisoire = copie.with_file_name("~WRD.tmp");
    fs::rename(&copie, &provisoire).unwrap();
    ouverts::tout_oublier();
    ouverts::reprendre(true);
    c.jusqu_a("l'avis", |c| c.avis().geste == "Montrer");
    assert!(
        c.garde()
            .starts_with("Des fichiers ouverts d'ailleurs sont restés")
    );
    c.renvoyer();
    c.jusqu_a("le dossier", |c| c.e.noms(Cote::Premier) == ["~WRD.tmp"]);
    assert!(provisoire.exists());
}

/// Cliqué avant que le ménage ait rendu les copies d'avant, le fichier attend : sa copie modifiée se rouvre, sans en rapporter une autre.
#[test]
fn ouvrir_attend_le_menage() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    fs::write(&copie, "ici").unwrap();
    ouverts::tout_oublier();
    let lus = c.e.fictif.lieux.compte(Geste::Lire);
    ouverts::reprendre(true);
    assert_eq!(c.copie_de("notes.md"), copie);
    assert_eq!(c.e.fictif.lieux.compte(Geste::Lire), lus);
}

/// Un antivirus lit ce qui part : l'éditeur n'y est pour rien, et le dire en cours d'écriture le ferait fermer pour rien.
#[test]
fn un_instantane_retenu_ne_passe_pas_pour_l_editeur() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    fs::write(&copie, "ici").unwrap();
    c.jusqu_a_l_avis();
    let antivirus = tenir(&copie.parent().unwrap().with_extension("envoi")).unwrap();
    c.renvoyer();
    c.jusqu_a("le refus", |c| c.garde().contains("réessaie"));
    assert!(!c.garde().contains("en cours d'écriture"), "{}", c.garde());
    assert_eq!(c.ecritures(), 0);
    drop(antivirus);
    c.renvoyer();
    c.jusqu_a("le renvoi", |c| c.contenu(NOTES) == "ici");
}

/// L'éditeur vide le fichier avant de l'écrire : rien ne part tant qu'il n'a pas fini, et l'avis revient.
#[test]
fn un_enregistrement_a_moitie_fait_ne_part_pas() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    fs::write(&copie, "ici").unwrap();
    c.jusqu_a_l_avis();
    let (tenue, la_copie) = (Arc::new(Mutex::new(None)), copie.clone());
    let tient = Arc::clone(&tenue);
    // Le clic l'a relue ; l'envoi se connecte.
    (c.e.fictif.lieux).pendant(&app().hote, Geste::EtatSuivi, move |_| {
        *tient.lock().unwrap() = Some(fs::File::create(la_copie).unwrap());
    });
    c.renvoyer();
    c.jusqu_a_l_avis();
    assert!(c.garde().contains("en cours d'écriture"), "{}", c.garde());
    assert_eq!((c.contenu(NOTES), c.ecritures()), ("abc".into(), 0));
    drop(tenue.lock().unwrap().take());
    // Vide, et plus personne ne la tient : l'original non plus ne se vide pas.
    c.renvoyer();
    c.jusqu_a("le refus", |c| c.garde().contains("vide"));
    assert_eq!((c.contenu(NOTES), c.ecritures()), ("abc".into(), 0));
}

/// Un service récrit son fichier dès qu'il change : le renvoi suivant se pose à côté.
#[test]
fn un_service_qui_recrit_son_fichier_garde_sa_version() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    fs::write(&copie, "ici").unwrap();
    c.jusqu_a_l_avis();
    (c.e.fictif.lieux).pendant(&app().hote, Geste::Remplacer, |lieux| {
        lieux.pendant(&app().hote, Geste::EtatSuivi, |lieux| {
            lieux.fichier(&app().hote, NOTES, "du service");
        });
    });
    c.renvoyer();
    c.jusqu_a("le renvoi", |c| c.passager().contains("à jour"));
    fs::write(&copie, "encore").unwrap();
    c.jusqu_a_l_avis();
    c.renvoyer();
    c.jusqu_a("la fin", |c| c.garde().contains("n'est pas remplacé"));
    assert_eq!(c.contenu(NOTES), "du service");
    assert_eq!(c.contenu("/srv/app/notes (2).md"), "encore");
}

/// Effacé ou renommé là-bas par un autre : rien n'y revient sans qu'on le redemande, et cela se dit.
#[test]
fn disparu_la_bas_son_retour_se_demande() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    fs::write(&copie, "ici").unwrap();
    c.jusqu_a_l_avis();
    c.e.fictif.lieux.oter(&app().hote, NOTES);
    c.renvoyer();
    c.jusqu_a_l_avis();
    assert_eq!(
        c.garde(),
        "« notes.md » n'est plus sur « alpha » : effacé, renommé ou déplacé. Ta version est sur ce PC. L'y remettre ?"
    );
    assert!(!c.a(NOTES));
    // Enregistrée encore, elle le redemande de même.
    fs::write(&copie, "ici encore").unwrap();
    c.jusqu_a_l_avis();
    c.renvoyer();
    c.jusqu_a("le renvoi", |c| {
        c.a(NOTES) && c.passager().contains("n'y était plus")
    });
    assert_eq!(c.contenu(NOTES), "ici encore");
    assert_eq!(
        c.passager(),
        "« notes.md » n'y était plus : le voilà de nouveau sur « alpha »."
    );
}

/// Revenu là-bas depuis, l'original n'est pas à remettre : rien ne s'écrase.
#[test]
fn revenu_entre_temps_l_original_reste() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    fs::write(&copie, "ici").unwrap();
    c.jusqu_a_l_avis();
    c.e.fictif.lieux.oter(&app().hote, NOTES);
    c.renvoyer();
    c.jusqu_a("l'avis", |c| c.garde().contains("L'y remettre ?"));
    (c.e.fictif.lieux).fichier(&app().hote, NOTES, "un autre");
    c.renvoyer();
    c.jusqu_a("la fin", |c| c.garde().contains("n'est pas remplacé"));
    assert_eq!(c.contenu(NOTES), "un autre");
}

/// Le dossier aussi a disparu : la copie reste ici, et l'avis le dit.
#[test]
fn son_dossier_disparu_se_dit() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    fs::write(&copie, "ici").unwrap();
    c.jusqu_a_l_avis();
    c.e.fictif.lieux.oter(&app().hote, "/srv/app");
    c.renvoyer();
    c.jusqu_a_l_avis();
    let garde = c.garde();
    assert!(garde.contains("son dossier n'y est plus"), "{garde}");
    assert_eq!(c.avis().second, "Montrer la copie");
    assert_eq!(fs::read_to_string(&copie).unwrap(), "ici");
    assert!(!c.a("/srv/app"));
}

/// Renommé par Récif, l'original est suivi : le renvoi le remplace sous son nouveau nom, et l'ancien ne renaît pas (I1).
#[test]
fn renomme_par_recif_il_se_renvoie_sous_son_nouveau_nom() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    let rang = c.e.noms(Cote::Premier).iter().position(|n| n == "notes.md");
    c.renommer(rang.unwrap(), "idées.md");
    assert!(c.a("/srv/app/idées.md"), "{:?}", c.chez());
    fs::write(&copie, "ici").unwrap();
    c.jusqu_a_l_avis();
    c.renvoyer();
    c.jusqu_a("le renvoi", |c| c.passager().contains("à jour"));
    assert_eq!(c.contenu("/srv/app/idées.md"), "ici");
    assert!(!c.a(NOTES));
    // Ctrl+Z rend l'ancien nom : la copie y revient aussi.
    c.ctrl_z();
    assert!(c.a(NOTES), "{}", c.dits());
    fs::write(&copie, "ici, encore").unwrap();
    c.jusqu_a_l_avis();
    c.renvoyer();
    c.jusqu_a("le second renvoi", |c| c.contenu(NOTES) == "ici, encore");
    assert!(!c.a("/srv/app/idées.md"));
}

/// Demandé derrière un renommage de Récif qui n'est pas fini, le renvoi part vers l'ancien lieu. L'avis dit pourquoi il n'aboutit pas, sans
/// croire l'original perdu ; le suivant va au bon endroit.
fn renvoyer_derriere_un_renommage(de: &str, vers: &str, la: &str) {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    if de == "app" {
        aller(c.e.numero, Lieu::ailleurs(lieu(app().hote, "/srv")));
        c.e.tourner();
    }
    c.e.fictif.retenir.set(true);
    let rang = c.e.noms(Cote::Premier).iter().position(|n| n == de);
    c.renommer(rang.unwrap(), vers);
    fs::write(&copie, "ici").unwrap();
    c.jusqu_a_l_avis();
    c.renvoyer();
    c.jusqu_a("le départ", |_| {
        ouverts::envoyee(numero_de(&copie)).is_some()
    });
    c.lacher();
    c.jusqu_a_l_avis();
    let garde = c.garde();
    assert!(garde.contains("Récif l'a renommé ou déplacé"), "{garde}");
    assert!(garde.ends_with("Renvoyer sur « alpha » ?"), "{garde}");
    assert_eq!(c.contenu(la), "abc");
    c.renvoyer();
    c.jusqu_a("le renvoi", |c| c.contenu(la) == "ici");
    assert!(!c.a(NOTES));
}

fn numero_de(copie: &std::path::Path) -> u64 {
    let dossier = copie.parent().and_then(|dossier| dossier.file_name());
    dossier.unwrap().to_str().unwrap().parse().unwrap()
}

#[test]
fn un_renvoi_derriere_un_renommage_ne_croit_pas_l_original_perdu() {
    renvoyer_derriere_un_renommage("notes.md", "idées.md", "/srv/app/idées.md");
}

#[test]
fn un_renvoi_derriere_un_dossier_renomme_dit_pourquoi() {
    renvoyer_derriere_un_renommage("app", "projet", "/srv/projet/notes.md");
}

/// Un dossier au-dessus de lui change de nom : la copie le suit, et sa fiche aussi, pour le prochain lancement.
#[test]
fn son_dossier_renomme_se_suit_jusqu_au_prochain_lancement() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    aller(c.e.numero, Lieu::ailleurs(lieu(app().hote, "/srv")));
    c.e.tourner();
    let rang = c.e.noms(Cote::Premier).iter().position(|n| n == "app");
    c.renommer(rang.unwrap(), "projet");
    assert!(c.a("/srv/projet/notes.md"), "{:?}", c.chez());
    let racine = c.e.banc.chemin(r"local\Recif\ailleurs");
    c.jusqu_a("la fiche", |_| {
        let fiches = fs::read_dir(&racine).unwrap().flatten();
        let fiches = fiches.filter(|f| f.path().extension().is_some());
        let mut lues = fiches.map(|f| fs::read_to_string(f.path()).unwrap());
        lues.any(|lue| lue.contains("/srv/projet/notes.md"))
    });
    ouverts::tout_oublier();
    fs::write(&copie, "ici").unwrap();
    ouverts::reprendre(true);
    c.jusqu_a_l_avis();
    c.renvoyer();
    c.jusqu_a("le renvoi", |c| c.contenu("/srv/projet/notes.md") == "ici");
    assert!(!c.a("/srv/app"));
}
