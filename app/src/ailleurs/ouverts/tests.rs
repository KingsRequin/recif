use std::fs;
use std::path::PathBuf;

use recif_core::distant::{Alias, CheminDistant, Hote, LieuDistant, Original};
use tempfile::TempDir;

use super::disque::{Copies, conseil};
use super::*;

const JOUR: i64 = 86_400;

/// `jours` après les copies de l'essai, dans une session de Windows ouverte à l'instant.
fn dans(jours: i64) -> Moment {
    let maintenant = maintenant() + jours * JOUR;
    Moment {
        session: Some(maintenant),
        maintenant,
    }
}

struct Essai {
    copies: Copies,
    _ici: TempDir,
}

fn lieu(chemin: &str) -> LieuDistant {
    LieuDistant {
        hote: Hote::Serveur(Alias::new("alpha").unwrap()),
        chemin: CheminDistant::new(chemin).unwrap(),
    }
}

impl Essai {
    fn nouveau() -> Self {
        let _ici = tempfile::tempdir().unwrap();
        let copies = Copies::dans(_ici.path().join("ailleurs"));
        Self { copies, _ici }
    }

    /// Une copie de « abc », ouverte.
    fn ouverte(&self, nom: &str) -> (u64, Fiche, PathBuf) {
        let lieu = lieu("/srv/notes.md");
        let vu = Original {
            chemin: lieu.chemin.clone(),
            taille: 3,
            modifie: Some(1_700_000_000),
        };
        let (numero, fiche) = self.copies.reserver(lieu, nom.to_owned()).unwrap();
        let copie = self.copies.copie(numero, &fiche);
        fs::write(&copie, "abc").unwrap();
        let fiche = self
            .copies
            .accueillir(numero, &fiche, &copie, &vu, &conseil());
        (numero, fiche.unwrap(), copie)
    }

    /// Celui d'un lancement suivant.
    fn menage(&self, moment: Moment) -> Reste {
        self.copies.oublier_ce_recif();
        self.copies.faire_le_menage(moment)
    }

    /// Celles qu'il garde encore sur le disque.
    fn gardees(&self, moment: Moment) -> Vec<(u64, Fiche)> {
        let Reste { suivies, inconnus } = self.menage(moment);
        assert!(inconnus.is_empty(), "{inconnus:?}");
        (suivies.into_iter())
            .filter(|(_, f)| f.effacee.is_none())
            .collect()
    }

    fn reste(&self) -> usize {
        fs::read_dir(self.copies.racine()).unwrap().count()
    }
}

/// Deux copies ouvertes dans la même seconde ont chacune leur dossier.
#[test]
fn chaque_copie_a_son_dossier() {
    let e = Essai::nouveau();
    let (un, _, copie) = e.ouverte("notes.md");
    let (deux, ..) = e.ouverte("notes.md");
    assert_ne!(un, deux);
    assert!(copie.exists());
}

#[test]
fn une_copie_inchangee_et_delaissee_s_efface() {
    let e = Essai::nouveau();
    let (_, _, copie) = e.ouverte("notes.md");
    assert!(e.gardees(dans(8)).is_empty());
    assert!(!copie.exists());
    // Sa fiche reste un mois, puis s'en va.
    assert_eq!(e.reste(), 1);
    assert_eq!(e.menage(dans(20)).suivies.len(), 1);
    assert!(e.menage(dans(40)).suivies.is_empty());
    assert_eq!(e.reste(), 0);
}

/// Son éditeur la montre peut-être encore : ouverte il y a peu, ou depuis le début de la session de Windows, ou si l'on n'en sait rien,
/// elle reste.
#[test]
fn une_copie_qu_un_editeur_montre_peut_etre_reste() {
    let e = Essai::nouveau();
    let (numero, _, copie) = e.ouverte("notes.md");
    let de_session = |session| Moment { session, ..dans(8) };
    for moment in [dans(6), de_session(Some(0)), de_session(None)] {
        let gardees = e.gardees(moment);
        assert_eq!(gardees.len(), 1);
        assert_eq!(gardees[0].0, numero);
        assert!(copie.exists());
    }
}

/// Lundi, elle s'ouvre ; une semaine après, elle se rouvre, et Récif redémarre.
#[test]
fn rouverte_elle_repart_pour_un_temps() {
    let e = Essai::nouveau();
    let (numero, mut fiche, copie) = e.ouverte("notes.md");
    fiche.ouverte -= 9 * JOUR;
    e.copies.noter(numero, &fiche).unwrap();
    let rouverte = e.copies.rouvrir(numero, &fiche, &conseil()).ok().unwrap();
    assert!(rouverte.ouverte > fiche.ouverte);
    assert_eq!(e.gardees(dans(0)).len(), 1);
    assert!(copie.exists());
}

/// VS Code la montrait encore, et recrée le dossier en l'enregistrant : elle se propose.
#[test]
fn effacee_puis_enregistree_elle_se_reconnait() {
    let e = Essai::nouveau();
    let (_, _, copie) = e.ouverte("notes.md");
    assert!(e.gardees(dans(8)).is_empty());
    fs::create_dir(copie.parent().unwrap()).unwrap();
    fs::write(&copie, "abd").unwrap();
    let gardees = e.gardees(dans(9));
    assert!(gardees.len() == 1 && gardees[0].1.lieu == lieu("/srv/notes.md"));
    assert_eq!(fs::read_to_string(&copie).unwrap(), "abd");
}

#[test]
fn une_copie_modifiee_survit_au_menage() {
    let e = Essai::nouveau();
    let (_, fiche, copie) = e.ouverte("notes.md");
    fs::write(&copie, "abd").unwrap();
    for jours in [8, 400] {
        let gardees = e.gardees(dans(jours));
        assert!(gardees.len() == 1 && gardees[0].1 == fiche);
        assert_eq!(fs::read_to_string(&copie).unwrap(), "abd");
    }
}

/// Renvoyée sans qu'on sache ce qui est parti, elle compte pour modifiée, même si rien n'y a changé.
#[test]
fn une_copie_au_renvoi_douteux_survit_au_menage() {
    let e = Essai::nouveau();
    let (numero, mut fiche, copie) = e.ouverte("notes.md");
    fiche.empreinte = None;
    e.copies.noter(numero, &fiche).unwrap();
    assert_eq!(e.gardees(dans(8)).len(), 1);
    assert!(copie.exists());
}

#[test]
fn une_copie_tenue_survit_au_menage() {
    let e = Essai::nouveau();
    let (_, _, copie) = e.ouverte("notes.md");
    let _ecrivain = fs::OpenOptions::new().append(true).open(&copie).unwrap();
    assert_eq!(e.gardees(dans(8)).len(), 1);
    assert!(copie.exists());
}

#[test]
fn une_copie_restee_en_route_s_efface() {
    let e = Essai::nouveau();
    let (numero, fiche) = e.copies.reserver(lieu("/srv/a.md"), "a.md".into()).unwrap();
    fs::write(e.copies.copie(numero, &fiche), "ab").unwrap();
    assert!(e.gardees(dans(0)).is_empty());
    assert_eq!(e.reste(), 0);
}

/// Récif tué pendant une ouverture : ce que l'envoi écrivait est à lui, pas à l'utilisateur.
#[test]
fn le_provisoire_d_une_ouverture_coupee_ne_se_dit_pas() {
    let e = Essai::nouveau();
    let (numero, _) = e.copies.reserver(lieu("/srv/a.md"), "a.md".into()).unwrap();
    let provisoire = e.copies.dossier(numero);
    let provisoire = provisoire.join("~recif-0123456789abcdef0123456789abcdef");
    fs::create_dir(&provisoire).unwrap();
    assert!(e.menage(dans(0)).inconnus.is_empty());
    // À côté d'une copie ouverte, ou avec autre chose, le dossier se dit.
    fs::write(e.copies.dossier(numero).join("à moi.txt"), "").unwrap();
    assert_eq!(e.menage(dans(0)).inconnus, [e.copies.dossier(numero)]);
}

/// Le PC s'est éteint pendant un renvoi : l'instantané s'efface, la copie reste.
#[test]
fn un_instantane_oublie_s_efface() {
    let e = Essai::nouveau();
    let (numero, _, copie) = e.ouverte("notes.md");
    let oublie = e.copies.racine().join(format!("{numero}.envoi"));
    fs::write(&oublie, "abc").unwrap();
    // Celui d'un renvoi de ce Récif sert encore.
    e.copies.faire_le_menage(dans(0));
    assert!(oublie.exists());
    assert_eq!(e.gardees(dans(0)).len(), 1);
    assert!(!oublie.exists() && copie.exists());
}

/// Ouverte par ce Récif pendant que son ménage se fait, elle est encore en route : ce n'est pas un reste.
#[test]
fn le_menage_laisse_les_copies_de_ce_recif() {
    let e = Essai::nouveau();
    let (numero, fiche) = e.copies.reserver(lieu("/srv/a.md"), "a.md".into()).unwrap();
    let copie = e.copies.copie(numero, &fiche);
    fs::write(&copie, "ab").unwrap();
    let reste = e.copies.faire_le_menage(dans(8));
    assert!(reste.suivies.is_empty() && reste.inconnus.is_empty());
    assert!(copie.exists());
}

/// Une fiche illisible ou perdue, un brouillon à côté, une coupure pendant un enregistrement par remplacement : tout reste, et se dit.
#[test]
fn ce_qui_n_est_pas_connu_reste_et_se_dit() {
    let e = Essai::nouveau();
    let (_, _, seule) = e.ouverte("notes.md");
    let (abimee, _, illisible) = e.ouverte("notes.md");
    fs::write(e.copies.racine().join(format!("{abimee}.json")), "{").unwrap();
    let (perdue, _, orpheline) = e.ouverte("notes.md");
    fs::remove_file(e.copies.racine().join(format!("{perdue}.json"))).unwrap();
    let (_, _, voisine) = e.ouverte("notes.md");
    let brouillon = voisine.with_file_name("brouillon.md");
    fs::write(&brouillon, "à moi").unwrap();
    let (_, _, coupee) = e.ouverte("notes.md");
    let provisoire = coupee.with_file_name("~WRD.tmp");
    fs::rename(&coupee, &provisoire).unwrap();

    let restees = [&illisible, &orpheline, &brouillon, &provisoire];
    let dossiers = restees.map(|copie| copie.parent().unwrap().to_owned());
    for jours in [8, 400] {
        assert_eq!(e.menage(dans(jours)).inconnus, dossiers);
        assert!(restees.iter().all(|copie| copie.exists()));
    }
    assert!(!seule.exists());
}

/// Le nom jugé est celui que la copie porte vraiment, et ce que ce PC lancerait : rien ne reste de ce qui ne s'ouvre pas.
#[test]
fn seul_un_document_s_accueille() {
    let trop_long = format!("{}.md", "a".repeat(240));
    for (nom, raison) in [
        (".exe", "n'est pas connu"),
        ("a.txt_b.exe", "n'est pas connu"),
        ("a.Docm", "n'est pas connu"),
        ("notes.ahk", "n'est pas connu"),
        ("a.ps1", "peut l'exécuter"),
        ("a.js", "aucun éditeur connu"),
        ("a.ts", "aucun éditeur connu"),
        ("a.csv", "peut l'exécuter"),
        (&trop_long, "trop long"),
    ] {
        let e = Essai::nouveau();
        let lieu = lieu("/srv/notes.md");
        let vu = Original {
            chemin: lieu.chemin.clone(),
            taille: 3,
            modifie: None,
        };
        let (numero, fiche) = e.copies.reserver(lieu, nom.to_owned()).unwrap();
        let copie = e.copies.copie(numero, &fiche);
        let _ = fs::write(&copie, "abc");
        let refus = e
            .copies
            .accueillir(numero, &fiche, &copie, &vu, &conseil())
            .err();
        let refus = refus.unwrap();
        assert!(
            refus.contains(raison) && refus.contains("Rapporte-le d'abord"),
            "{refus}"
        );
        assert_eq!(e.reste(), 0, "{nom}");
    }
    Essai::nouveau().ouverte("script.py");
}

/// Un ancien document d'Office porte peut-être des macros : sans la marque qui les retient, il ne s'ouvre pas, ni la première fois ni
/// ensuite.
#[test]
fn un_ancien_document_d_office_ne_s_ouvre_que_marque() {
    let e = Essai::nouveau();
    let (numero, fiche, copie) = e.ouverte("budget.xls");
    let mut marque = copie.clone().into_os_string();
    marque.push(":Zone.Identifier");
    assert!(fs::read_to_string(&marque).unwrap().contains("ZoneId=3"));
    // Un éditeur a pu l'enregistrer sans elle : elle revient.
    fs::remove_file(&marque).unwrap();
    assert!(e.copies.rouvrir(numero, &fiche, &conseil()).is_ok());
    assert!(fs::read_to_string(&marque).unwrap().contains("ZoneId=3"));
    // Rien ne s'y écrit plus.
    fs::remove_file(&marque).unwrap();
    let lecture_seule = |oui| {
        let mut droits = fs::metadata(&copie).unwrap().permissions();
        droits.set_readonly(oui);
        fs::set_permissions(&copie, droits).unwrap();
    };
    lecture_seule(true);
    let refus = e.copies.rouvrir(numero, &fiche, &conseil()).err();
    lecture_seule(false);
    let refus = refus.expect("un refus");
    assert!(refus.contains("macros"), "{refus}");
}

/// Word pose « ~$budget.docx » à côté de ce qu'il montre : ce n'est le travail de personne.
#[test]
fn le_verrou_de_word_n_est_pas_un_reste() {
    let e = Essai::nouveau();
    let (_, _, copie) = e.ouverte("budget.docx");
    fs::write(copie.with_file_name("~$budget.docx"), "moi").unwrap();
    assert_eq!(e.gardees(dans(0)).len(), 1);
}

/// Word a planté : son verrou reste. Il part avec la vieille copie, sauf si le dossier porte autre chose.
#[test]
fn le_verrou_de_word_part_avec_la_copie() {
    let e = Essai::nouveau();
    let [seul, accompagne] = [(), ()].map(|()| e.ouverte("budget.docx").2);
    for copie in [&seul, &accompagne] {
        fs::write(copie.with_file_name("~$budget.docx"), "moi").unwrap();
    }
    fs::write(accompagne.with_file_name("notes.txt"), "à moi").unwrap();
    e.menage(dans(8));
    assert!(!seul.parent().unwrap().exists());
    assert!(!accompagne.exists());
    let restes = fs::read_dir(accompagne.parent().unwrap()).unwrap();
    assert_eq!(restes.count(), 2);
}

/// Changée sur ce PC entre-temps, l'association se juge encore à la réouverture.
#[test]
fn une_copie_se_rejuge_a_la_reouverture() {
    let e = Essai::nouveau();
    let (numero, mut fiche, _) = e.ouverte("notes.md");
    fiche.nom = "notes.ps1".into();
    let refus = e.copies.rouvrir(numero, &fiche, &conseil()).err().unwrap();
    assert!(refus.contains("peut l'exécuter"), "{refus}");
}

/// Récif se désinstalle : ce que l'hôte a aussi, ce qui était en route et les vieilles fiches partent, même ouverts à l'instant.
#[test]
fn tout_part_quand_rien_n_a_change() {
    let e = Essai::nouveau();
    let (_, _, copie) = e.ouverte("notes.md");
    fs::write(copie.with_file_name("~$notes.md"), "moi").unwrap();
    let (partie, _, disparue) = e.ouverte("notes.md");
    fs::remove_dir_all(disparue.parent().unwrap()).unwrap();
    let (en_route, fiche) = e.copies.reserver(lieu("/srv/a.md"), "a.md".into()).unwrap();
    fs::write(e.copies.copie(en_route, &fiche), "ab").unwrap();
    let provisoire = e.copies.dossier(en_route);
    fs::create_dir(provisoire.join("~recif-0123456789abcdef0123456789abcdef")).unwrap();
    fs::write(e.copies.racine().join(format!("{partie}.envoi")), "abc").unwrap();
    e.copies.oublier_ce_recif();
    assert_eq!(e.copies.tout_retirer(), 0);
    assert!(!e.copies.racine().exists());
    // Sans dossier, rien à faire.
    assert_eq!(e.copies.tout_retirer(), 0);
}

/// Changée, douteuse, tenue, sans fiche lisible, ou accompagnée d'un fichier inconnu : elle reste, et sa fiche avec elle, qu'un Récif
/// réinstallé retrouvera.
#[test]
fn ce_que_l_hote_n_a_pas_reste_a_la_desinstallation() {
    let e = Essai::nouveau();
    let (_, _, inchangee) = e.ouverte("notes.md");
    let (_, _, changee) = e.ouverte("notes.md");
    fs::write(&changee, "abd").unwrap();
    let (numero, mut fiche, douteuse) = e.ouverte("notes.md");
    fiche.empreinte = None;
    e.copies.noter(numero, &fiche).unwrap();
    let (_, _, tenue) = e.ouverte("notes.md");
    let ecrivain = fs::OpenOptions::new().append(true).open(&tenue).unwrap();
    let (abimee, _, illisible) = e.ouverte("notes.md");
    fs::write(e.copies.racine().join(format!("{abimee}.json")), "{").unwrap();
    let (_, _, voisine) = e.ouverte("notes.md");
    let brouillon = voisine.with_file_name("brouillon.md");
    fs::write(&brouillon, "à moi").unwrap();
    e.copies.oublier_ce_recif();

    assert_eq!(e.copies.tout_retirer(), 5);
    assert!(!inchangee.parent().unwrap().exists());
    assert_eq!(fs::read_to_string(&changee).unwrap(), "abd");
    let restees = [&changee, &douteuse, &tenue, &illisible, &brouillon];
    for restee in restees {
        assert!(restee.exists());
        assert!(restee.parent().unwrap().with_extension("json").exists());
    }
    // Lâchée, et rien n'y a changé : elle part aussi.
    drop(ecrivain);
    assert_eq!(e.copies.tout_retirer(), 4);
    assert!(!tenue.exists());
}
