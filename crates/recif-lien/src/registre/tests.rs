//! Le vrai registre : le garde-fou, et, à la main, une pose et un retour sous une racine d'essai.

use std::collections::BTreeMap;
use std::path::Path;

use super::*;
use recif_core::assistants::Assistant;

use crate::assistants;
use crate::essais::RacineDEssai;
use crate::pose::{Etat, Pose};

#[test]
fn un_essai_n_ecrit_jamais_dans_les_cles_de_windows() {
    let registre = RegistreDeWindows::des_classes();
    let valeur = Valeur::nouvelle(r"Recif.Essai\shell", "");
    let gestes: [&dyn Fn() -> io::Result<()>; 3] = [
        &|| registre.ecrire(&valeur, &Brut::texte("x")),
        &|| registre.supprimer(&valeur),
        &|| registre.supprimer_cle_vide(&valeur.cle),
    ];
    for geste in gestes {
        let panique = std::panic::catch_unwind(std::panic::AssertUnwindSafe(geste));
        let panique = panique.expect_err("le garde-fou panique");
        let message = panique.downcast_ref::<String>().unwrap();
        assert!(message.contains("garde-fou du registre"), "{message}");
    }
    assert_eq!(registre.lire(&valeur).unwrap(), None);
    assert_eq!(registre.sous_cles(&valeur.cle).unwrap(), None);
}

#[test]
fn le_vrai_registre_se_lit() {
    let registre = RegistreDeWindows::des_classes();
    assert!(!registre.sous_cles("").unwrap().unwrap().is_empty());
    let sans = Valeur::nouvelle("", "Recif.Essai");
    assert_eq!(registre.lire(&sans).unwrap(), None);
}

struct Racine(RacineDEssai);

impl Racine {
    fn valeur(&self, cle: &str, nom: &str) -> Option<Brut> {
        self.0.0.lire(&Valeur::nouvelle(cle, nom)).unwrap()
    }

    /// Les clés sous `cle`, avec les valeurs de ces `noms`.
    fn image(&self, cle: &str, noms: &[&str]) -> BTreeMap<String, Vec<Option<Brut>>> {
        let Some(filles) = self.0.0.sous_cles(cle).unwrap() else {
            return BTreeMap::new();
        };
        let ici = noms.iter().map(|nom| self.valeur(cle, nom)).collect();
        let mut image = BTreeMap::from([(cle.to_owned(), ici)]);
        for fille in filles {
            image.extend(self.image(&format!(r"{cle}\{fille}"), noms));
        }
        image
    }
}

#[test]
#[ignore = "écrit au registre, sous Software\\Recif-Essais"]
fn essai_au_vrai_registre() {
    let racine = Racine(RacineDEssai::nouvelle());
    let registre = &racine.0.0;
    let dossier = tempfile::tempdir().unwrap();
    let ecrire = |cle, nom, genre, octets: &[u8]| {
        let octets = octets.to_vec();
        let brut = Brut { genre, octets };
        let valeur = Valeur::nouvelle(cle, nom);
        registre.ecrire(&valeur, &brut).unwrap();
        assert_eq!(registre.lire(&valeur).unwrap(), Some(brut), "{cle} {nom}");
    };
    // Un voisin, une clé vide, et à notre place des octets qu'aucun logiciel sage n'écrit : un texte sans zéro final
    // ou aux octets impairs, une valeur vide, un genre inconnu, une valeur plus longue que le premier tampon.
    let entree = r"Directory\shell\Recif.ClaudeCode";
    ecrire(r"Directory\shell\Autre", "", 1, b"a\0u\0t\0r\0e\0");
    ecrire(entree, "", 1, b"a\0b\0c");
    ecrire(entree, "Icon", 2, b"");
    ecrire(
        r"Directory\shell\Recif.ClaudeCode\command",
        "",
        77,
        &[7; 5000],
    );
    ecrire(r"Drive\shell", "x", 1, b"\0\0");
    registre
        .supprimer(&Valeur::nouvelle(r"Drive\shell", "x"))
        .unwrap();
    let noms = ["", "Icon", "Recif.ClesCreees"];
    let avant = racine.image("Directory", &noms);
    let disques = racine.image("Drive", &noms);
    assert_eq!((avant.len(), disques.len()), (5, 2));

    let cles = assistants::cles(Assistant::ClaudeCode, Path::new(r"C:\a b\recif-porte.exe"));
    let sauvegarde = dossier
        .path()
        .join(assistants::lots(Assistant::ClaudeCode)[0].sauvegarde);
    let pose = Pose {
        cles: &cles,
        sauvegarde: &sauvegarde,
    };
    pose.prendre(registre).unwrap();
    assert_eq!(pose.etat(registre).unwrap(), Etat::Allume);
    assert_eq!(
        racine.valeur(entree, ""),
        Some(Brut::texte("Ouvrir dans Claude Code"))
    );
    pose.rendre(registre).unwrap();
    assert_eq!(racine.image("Directory", &noms), avant);
    assert_eq!(racine.image("Drive", &noms), disques);

    // Une clé qui en porte une autre, ou garde une valeur, ne part pas.
    registre.supprimer_cle_vide("Directory").unwrap();
    registre
        .supprimer_cle_vide(r"Directory\shell\Autre")
        .unwrap();
    assert_eq!(racine.image("Directory", &noms), avant);
    drop(racine);
    let reste = Racine(RacineDEssai::nouvelle());
    assert_eq!(reste.0.0.sous_cles("").unwrap(), None);
}
