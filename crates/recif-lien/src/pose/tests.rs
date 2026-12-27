//! Tout se défait : sur des registres vides, pleins ou partagés, après un refus à chaque rang, sans sauvegarde.

use std::fs;
use std::path::PathBuf;

use tempfile::TempDir;

use super::*;
use recif_core::assistants::Assistant;

use crate::assistants;
use crate::cles::{Brut, Valeur};
use crate::faux::{Geste, Image, Refus, RegistreFaux};

const PORTE: &str = r"C:\Récif\porte\recif-porte.exe";
const DOSSIERS: &str = r"Directory\shell\Recif.ClaudeCode";
const OUVRIR: &str = r"Folder\shell\open\command";
const COMMANDE: &str = r"Directory\shell\Recif.ClaudeCode\command";

struct Banc {
    registre: RegistreFaux,
    cles: Vec<Cle>,
    dossier: TempDir,
}

impl Banc {
    fn nouveau(cles: Vec<Cle>, avant: Avant) -> Self {
        let registre = RegistreFaux::default();
        avant(&registre);
        let dossier = tempfile::tempdir().unwrap();
        Self {
            registre,
            cles,
            dossier,
        }
    }

    fn sauvegarde(&self) -> PathBuf {
        self.dossier.path().join("porte").join("claude.json")
    }

    fn avec<T>(&self, geste: impl FnOnce(Pose, &RegistreFaux) -> T) -> T {
        let sauvegarde = self.sauvegarde();
        let pose = Pose {
            cles: &self.cles,
            sauvegarde: &sauvegarde,
        };
        geste(pose, &self.registre)
    }

    fn prendre(&self) -> io::Result<()> {
        self.avec(|pose, registre| pose.prendre(registre))
    }

    fn rendre(&self) -> io::Result<()> {
        self.avec(|pose, registre| pose.rendre(registre))
    }

    fn etat(&self) -> Etat {
        self.avec(|pose, registre| pose.etat(registre)).unwrap()
    }

    /// Prend les clés, puis oublie les gestes.
    fn pris(self) -> Self {
        self.prendre().unwrap();
        assert_eq!(self.etat(), Etat::Allume);
        self.registre.gestes();
        self
    }

    fn valeur(&self, cle: &str, nom: &str) -> Option<Brut> {
        self.registre.lire(&Valeur::nouvelle(cle, nom)).unwrap()
    }

    fn refuser(&self, refus: Refus) {
        self.registre.gestes();
        self.registre.refus.set(refus);
    }

    #[track_caller]
    fn est_rendu(&self, avant: &Image, cas: &str) {
        assert_eq!(&self.registre.image(), avant, "{cas}");
        assert_eq!(self.etat(), Etat::Eteint, "{cas}");
        assert!(!self.sauvegarde().exists(), "{cas}");
    }
}

fn entree() -> Vec<Cle> {
    assistants::cles(Assistant::ClaudeCode, Path::new(PORTE))
}

/// Des clés que Windows a déjà, avec leur `DelegateExecute`.
fn dossiers() -> Vec<Cle> {
    let cle = |verbe| Cle {
        chemin: format!(r"Folder\shell\{verbe}\command"),
        valeurs: vec![
            ("", Brut::texte(format!(r#""{PORTE}" "%1""#))),
            ("DelegateExecute", Brut::texte("")),
        ],
        anciennes: Vec::new(),
    };
    vec![cle("open"), cle("explore")]
}

fn vide(_: &RegistreFaux) {}

/// Un autre logiciel dans les mêmes clés, et des clés vides.
fn partage(registre: &RegistreFaux) {
    registre.ailleurs(r"Directory\shell", "", Brut::texte("none"));
    registre.ailleurs(
        r"Directory\shell\Autre\command",
        "",
        Brut::texte("autre.exe"),
    );
    registre.creer(r"Drive\shell");
    registre.creer("Folder");
}

/// Une valeur à chacune de nos places, d'une autre casse, de genres et d'octets qui ne sont pas les nôtres.
fn plein(registre: &RegistreFaux) {
    partage(registre);
    for cle in entree().into_iter().chain(dossiers()) {
        let chemin = cle.chemin.to_uppercase();
        registre.ailleurs(&chemin, "Tierce", Brut::texte("à un autre"));
        for (rang, (nom, _)) in cle.valeurs.iter().enumerate() {
            let brut = Brut {
                genre: 2 + rang as u32,
                octets: vec![b'x'; 3],
            };
            registre.ailleurs(&chemin, &nom.to_uppercase(), brut);
        }
    }
}

/// Ce qu'un registre contient avant nous.
type Avant = fn(&RegistreFaux);

const AVANT: [(&str, Avant); 3] = [("vide", vide), ("partagé", partage), ("plein", plein)];

/// Chaque liste de clés sur chaque registre.
fn cas() -> impl Iterator<Item = (String, Banc)> {
    let listes = [("entrée", entree as fn() -> _), ("dossiers", dossiers)];
    listes.into_iter().flat_map(|(liste, cles)| {
        AVANT.map(|(nom, avant)| (format!("{liste}, {nom}"), Banc::nouveau(cles(), avant)))
    })
}

/// Le banc de ce nom, neuf.
fn refaire(voulu: &str) -> Banc {
    cas().find(|(nom, _)| nom == voulu).unwrap().1
}

#[test]
fn prendre_puis_rendre_laisse_le_registre_identique() {
    for (nom, banc) in cas() {
        let avant = banc.registre.image();
        assert_eq!(banc.etat(), Etat::Eteint, "{nom}");
        let banc = banc.pris();
        assert_ne!(banc.registre.image(), avant, "{nom}");
        for cle in &banc.cles {
            for (valeur, voulue) in &cle.valeurs {
                assert_eq!(banc.valeur(&cle.chemin, valeur).as_ref(), Some(voulue));
            }
        }
        banc.rendre().unwrap();
        banc.est_rendu(&avant, &nom);
        // Une seconde fois : sans effet.
        banc.registre.gestes();
        banc.rendre().unwrap();
        assert_eq!(banc.registre.gestes(), [], "{nom}");
        banc.est_rendu(&avant, &nom);
    }
}

#[test]
fn sans_sauvegarde_ce_qui_n_etait_pas_la_s_en_va_seul() {
    let bon =
        String::from_utf8(fs::read(Banc::nouveau(entree(), vide).pris().sauvegarde()).unwrap());
    let bon = bon.unwrap();
    let sans_version = bon.replace("\"version\":1", "\"version\":2");
    let sans_avant = bon.replacen("\"avant\":\"absente\",", "", 1);
    assert!(sans_version != bon && sans_avant != bon);
    let abimes: [Option<&[u8]>; 7] = [
        None,
        Some(b""),
        Some(&[0; 64]),
        Some(b"{}"),
        Some(&bon.as_bytes()[..bon.len() / 2]),
        Some(sans_version.as_bytes()),
        Some(sans_avant.as_bytes()),
    ];
    for (rang, abime) in abimes.into_iter().enumerate() {
        for (nom, banc) in cas().filter(|(nom, _)| !nom.contains("plein")) {
            let avant = banc.registre.image();
            let banc = banc.pris();
            fs::remove_file(banc.sauvegarde()).unwrap();
            if let Some(octets) = abime {
                fs::write(banc.sauvegarde(), octets).unwrap();
            }
            // Reprendre ne sauvegarde rien : tout est déjà à nous.
            banc.prendre().unwrap();
            assert_eq!(banc.registre.gestes(), []);
            banc.rendre().unwrap();
            banc.est_rendu(&avant, &format!("{nom}, {rang}"));
            // Ce qui reste d'une sauvegarde abîmée se garde à côté.
            let copie = banc.sauvegarde().with_extension("json.bak");
            assert_eq!(fs::read(copie).ok().as_deref(), abime);
        }
    }
}

#[test]
fn sans_sauvegarde_les_valeurs_des_autres_restent() {
    let banc = Banc::nouveau(entree(), plein).pris();
    fs::remove_file(banc.sauvegarde()).unwrap();
    banc.rendre().unwrap();
    // Nos valeurs avaient pris la place des leurs, perdues avec la sauvegarde ; tout le reste est là.
    let attendu = Banc::nouveau(entree(), plein);
    for cle in &attendu.cles {
        for (nom, _) in &cle.valeurs {
            attendu.registre.enlever(&cle.chemin, nom);
        }
    }
    assert_eq!(banc.registre.image(), attendu.registre.image());
}

#[test]
fn une_pose_refusee_a_chaque_rang_laisse_tout_comme_avant() {
    for (nom, neuf) in cas() {
        let avant = neuf.registre.image();
        neuf.prendre().unwrap();
        let gestes = neuf.registre.gestes().len();
        assert!(gestes >= 4, "{nom}");
        for rang in 0..gestes {
            for refus in [Refus::Le(rang), Refus::SansEffet(rang)] {
                let banc = refaire(&nom);
                banc.refuser(refus);
                assert!(banc.prendre().is_err(), "{nom}, {refus:?}");
                banc.est_rendu(&avant, &format!("{nom}, {refus:?}"));
            }
            // Le retour refusé lui aussi : la sauvegarde reste, et tout se rend plus tard.
            let banc = refaire(&nom);
            banc.refuser(Refus::DepuisLe(rang));
            assert!(banc.prendre().is_err());
            banc.refuser(Refus::Aucun);
            banc.rendre().unwrap();
            banc.est_rendu(&avant, &format!("{nom}, coupée au rang {rang}"));
        }
    }
}

#[test]
fn un_retour_refuse_a_chaque_rang_se_finit_la_fois_suivante() {
    for (nom, neuf) in cas() {
        let avant = neuf.registre.image();
        let neuf = neuf.pris();
        neuf.rendre().unwrap();
        for (rang, geste) in neuf.registre.gestes().iter().enumerate() {
            for refus in [
                Refus::Le(rang),
                Refus::DepuisLe(rang),
                Refus::SansEffet(rang),
            ] {
                let sur_une_cle = matches!(geste, Geste::SupprimerCle(_));
                if sur_une_cle && matches!(refus, Refus::SansEffet(_)) {
                    continue;
                }
                let banc = refaire(&nom).pris();
                banc.refuser(refus);
                assert!(banc.rendre().is_err(), "{nom}, {refus:?}");
                assert!(banc.sauvegarde().exists(), "{nom}, {refus:?}");
                banc.refuser(Refus::Aucun);
                banc.rendre().unwrap();
                banc.est_rendu(&avant, &format!("{nom}, {refus:?}"));
            }
        }
    }
}

/// Seul, notre `DelegateExecute` vide empêcherait tout dossier de s'ouvrir.
#[test]
fn une_coupure_ne_laisse_jamais_une_valeur_sans_sa_commande() {
    let sain = |banc: &Banc, cas: &str| {
        for cle in &banc.cles {
            let seul = banc.valeur(&cle.chemin, "DelegateExecute") == Some(Brut::texte(""));
            let commande = banc.valeur(&cle.chemin, "") == Some(cle.valeurs[0].1.clone());
            assert!(commande || !seul, "{cas}, {}", cle.chemin);
        }
    };
    for rang in 0..12 {
        for refus in [Refus::Le(rang), Refus::DepuisLe(rang)] {
            let banc = Banc::nouveau(dossiers(), vide);
            banc.refuser(refus);
            let _ = banc.prendre();
            sain(&banc, &format!("pose, {refus:?}"));
            let banc = Banc::nouveau(dossiers(), vide).pris();
            banc.refuser(refus);
            let _ = banc.rendre();
            sain(&banc, &format!("retour, {refus:?}"));
        }
    }
}

#[test]
fn la_sauvegarde_ne_se_reprend_pas() {
    let banc = Banc::nouveau(entree(), plein);
    let avant = banc.registre.image();
    let mut banc = banc.pris();
    let octets = fs::read(banc.sauvegarde()).unwrap();
    banc.prendre().unwrap();
    assert_eq!(fs::read(banc.sauvegarde()).unwrap(), octets);
    assert_eq!(banc.registre.gestes(), []);

    // Une porte posée ailleurs, un titre d'une autre version : les clés changent, ce qu'elles étaient reste.
    banc.cles = assistants::cles(
        Assistant::ClaudeCode,
        Path::new(r"D:\ailleurs\recif-porte.exe"),
    );
    for cle in &mut banc.cles {
        if let [(_, titre), _] = &mut *cle.valeurs {
            *titre = Brut::texte("Un autre titre");
        }
    }
    assert_eq!(banc.etat(), Etat::EnPartie);
    let mut banc = banc.pris();
    banc.cles = entree();
    let banc = banc.pris();
    banc.rendre().unwrap();
    banc.est_rendu(&avant, "deux portes");
}

#[test]
fn une_mise_a_jour_refusee_garde_la_pose_d_avant() {
    for rang in 0..6 {
        let origine = Banc::nouveau(entree(), plein);
        let avant = origine.registre.image();
        let mut banc = origine.pris();
        let (pris, octets) = (banc.registre.image(), fs::read(banc.sauvegarde()).unwrap());
        banc.cles = assistants::cles(
            Assistant::ClaudeCode,
            Path::new(r"D:\ailleurs\recif-porte.exe"),
        );
        banc.refuser(Refus::Le(rang));
        assert!(banc.prendre().is_err(), "{rang}");
        assert_eq!(banc.registre.image(), pris, "{rang}");
        assert_eq!(fs::read(banc.sauvegarde()).unwrap(), octets, "{rang}");
        banc.refuser(Refus::Aucun);
        banc.rendre().unwrap();
        banc.est_rendu(&avant, "après une mise à jour refusée");
    }
}

#[test]
fn une_valeur_changee_par_un_autre_reste() {
    let banc = Banc::nouveau(entree(), vide).pris();
    let autre = Brut::texte(r#""C:\autre.exe" "%V""#);
    banc.registre.ailleurs(COMMANDE, "", autre.clone());
    // Une valeur de nous qu'il enlève, et deux clés à lui dans les nôtres.
    banc.registre.enlever(DOSSIERS, "Icon");
    banc.registre
        .ailleurs(r"Drive\shell\Autre", "", autre.clone());
    banc.registre.ailleurs(DOSSIERS, "Sienne", autre.clone());
    assert_eq!(banc.etat(), Etat::EnPartie);
    banc.rendre().unwrap();

    let attendu = Banc::nouveau(Vec::new(), vide).registre;
    attendu.ailleurs(COMMANDE, "", autre.clone());
    attendu.ailleurs(DOSSIERS, "Sienne", autre.clone());
    attendu.ailleurs(r"Drive\shell\Autre", "", autre);
    assert_eq!(banc.registre.image(), attendu.image());
    assert!(!banc.sauvegarde().exists());
}

/// Sa commande a remplacé la nôtre : ce qui allait avec elle est à lui.
#[test]
fn les_valeurs_d_une_commande_la_suivent() {
    let banc = Banc::nouveau(dossiers(), vide).pris();
    let explorer = r"Folder\shell\explore\command";
    let autre = Brut::texte(r#""C:\autre.exe" "%1""#);
    banc.registre.ailleurs(OUVRIR, "", autre.clone());
    banc.rendre().unwrap();
    assert_eq!(banc.valeur(OUVRIR, ""), Some(autre));
    assert_eq!(
        banc.valeur(OUVRIR, "DelegateExecute"),
        Some(Brut::texte(""))
    );
    assert_eq!(banc.registre.sous_cles(explorer).unwrap(), None);
    // Notre note sur les clés créées ne reste nulle part.
    let noms = banc.registre.image()[&OUVRIR.to_lowercase()].valeurs.len();
    assert_eq!(noms, 2);
}

/// Un nettoyeur n'enlève que la commande : le `DelegateExecute` vide qui l'accompagnait ne reste pas seul, et ne passe
/// pas ensuite pour une valeur d'avant nous.
#[test]
fn une_commande_enlevee_par_un_autre_ne_laisse_rien_de_nous() {
    for (nom, avant) in AVANT {
        for sauvee in [true, false] {
            if !sauvee && nom == "plein" {
                continue;
            }
            for d_abord_rendre in [true, false] {
                let banc = Banc::nouveau(dossiers(), avant);
                banc.registre.enlever(OUVRIR, "");
                let attendu = banc.registre.image();
                let banc = Banc::nouveau(dossiers(), avant).pris();
                banc.registre.enlever(OUVRIR, "");
                if !sauvee {
                    fs::remove_file(banc.sauvegarde()).unwrap();
                }
                let cas = format!("{nom}, {sauvee}, {d_abord_rendre}");
                assert_eq!(banc.etat(), Etat::EnPartie, "{cas}");
                if d_abord_rendre {
                    banc.rendre().unwrap();
                    banc.est_rendu(&attendu, &cas);
                }
                let banc = banc.pris();
                banc.rendre().unwrap();
                banc.est_rendu(&attendu, &cas);
            }
        }
    }
}

/// Vide avant nous déjà : il reste, que la sauvegarde soit là ou non.
#[test]
fn un_delegate_execute_vide_d_avant_nous_reste() {
    let avant = |registre: &RegistreFaux| {
        registre.ailleurs(OUVRIR, "", Brut::texte("autre.exe"));
        registre.ailleurs(OUVRIR, "DelegateExecute", Brut::texte(""));
    };
    for sauvee in [true, false] {
        let banc = Banc::nouveau(dossiers(), avant).pris();
        banc.registre.enlever(OUVRIR, "");
        if !sauvee {
            fs::remove_file(banc.sauvegarde()).unwrap();
        }
        banc.rendre().unwrap();
        let reste = banc.valeur(OUVRIR, "DelegateExecute");
        assert_eq!(reste, Some(Brut::texte("")), "{sauvee}");
    }
}

/// Les clés de la version suivante, au titre changé ; elle connaît ou non l'ancien.
fn au_titre_change(connu: bool) -> Vec<Cle> {
    let mut cles = entree();
    for cle in &mut cles {
        if let [(_, titre), _] = &mut *cle.valeurs {
            let ancien = std::mem::replace(titre, Brut::texte("Un autre titre"));
            cle.anciennes.extend(connu.then_some(("", ancien)));
        }
    }
    cles
}

#[test]
fn un_ancien_titre_se_reconnait_sans_sauvegarde() {
    for avant in [vide, partage] {
        for d_abord_prendre in [true, false] {
            let origine = Banc::nouveau(entree(), avant);
            let image = origine.registre.image();
            let mut banc = origine.pris();
            fs::remove_file(banc.sauvegarde()).unwrap();
            banc.cles = au_titre_change(true);
            assert_eq!(banc.etat(), Etat::EnPartie);
            if d_abord_prendre {
                banc = banc.pris();
            }
            banc.rendre().unwrap();
            banc.est_rendu(&image, "un ancien titre");
        }
    }
}

/// La sauvegarde de la mise à jour retient aussi ce que Récif avait mis avant elle.
#[test]
fn un_titre_change_puis_coupe_se_rend() {
    for (nom, avant) in AVANT {
        for rang in 0..3 {
            let origine = Banc::nouveau(entree(), avant);
            let image = origine.registre.image();
            let mut banc = origine.pris();
            banc.cles = au_titre_change(false);
            banc.refuser(Refus::DepuisLe(rang));
            assert!(banc.prendre().is_err());
            banc.refuser(Refus::Aucun);
            banc.rendre().unwrap();
            banc.est_rendu(&image, &format!("{nom}, {rang}"));
        }
    }
}

/// Un autre a changé une valeur, puis Récif reprend tout : au retour, c'est la sienne qui revient.
#[test]
fn reprendre_apres_un_autre_garde_les_deux_histoires() {
    let banc = Banc::nouveau(entree(), plein);
    let titre = banc.valeur(DOSSIERS, "");
    let banc = banc.pris();
    let autre = Brut::texte("autre.ico");
    banc.registre.ailleurs(DOSSIERS, "Icon", autre.clone());
    let banc = banc.pris();
    banc.rendre().unwrap();
    assert_eq!(banc.valeur(DOSSIERS, "Icon"), Some(autre));
    assert_eq!(banc.valeur(DOSSIERS, ""), titre);
}

#[test]
fn rien_ne_s_ecrit_hors_de_la_liste() {
    for (nom, banc) in cas() {
        banc.prendre().unwrap();
        banc.rendre().unwrap();
        let gestes = banc.registre.gestes();
        assert!(!gestes.is_empty());
        for geste in gestes {
            let permis = match &geste {
                Geste::Ecrire(v) | Geste::Supprimer(v) => {
                    banc.cles.iter().any(|cle| cle.chemin == v.cle)
                }
                Geste::SupprimerCle(cle) => {
                    let mut niveaux = banc.cles.iter().flat_map(Cle::niveaux);
                    niveaux.any(|niveau| niveau == cle)
                }
            };
            assert!(permis, "{nom} : {geste:?}");
        }
    }
}

/// Une sauvegarde changée à la main ne fait rien écrire ni effacer ailleurs.
#[test]
fn une_sauvegarde_qui_dit_d_autres_cles_n_y_touche_pas() {
    let banc = Banc::nouveau(entree(), vide).pris();
    banc.registre.creer("Ailleurs");
    let texte = fs::read_to_string(banc.sauvegarde()).unwrap();
    let texte = texte.replacen("\"Drive\"", "\"Ailleurs\"", 1);
    fs::write(banc.sauvegarde(), texte).unwrap();
    banc.rendre().unwrap();
    let reste: Vec<_> = banc.registre.image().into_keys().collect();
    assert_eq!(reste, ["ailleurs"]);
}

/// Là, mais illisible : on ne la croit ni absente, ni abîmée.
#[test]
fn une_sauvegarde_illisible_arrete_tout() {
    let banc = Banc::nouveau(entree(), plein).pris();
    let pris = banc.registre.image();
    fs::remove_file(banc.sauvegarde()).unwrap();
    // Un dossier à sa place ne se lit pas.
    fs::create_dir(banc.sauvegarde()).unwrap();
    assert!(banc.prendre().is_err());
    assert!(banc.rendre().is_err());
    assert_eq!(banc.registre.gestes(), []);
    assert_eq!(banc.registre.image(), pris);
}

#[test]
fn sans_place_pour_la_sauvegarde_rien_ne_s_ecrit() {
    let banc = Banc::nouveau(entree(), vide);
    fs::write(banc.dossier.path().join("porte"), "un fichier").unwrap();
    assert!(banc.prendre().is_err());
    assert_eq!(banc.registre.gestes(), []);
}
