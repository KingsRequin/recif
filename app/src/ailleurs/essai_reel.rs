//! Un dossier neuf chez un hôte, pour les essais que les faux hôtes ne remplacent pas : tout s'y passe, et il s'efface en
//! finissant, même raté. Chaque déroulé passe aussi, à chaque essai du projet, chez un faux hôte.
//!
//! Écrire chez un vrai demande l'accord de l'utilisateur, dit par une variable propre à chacun, qui nomme l'hôte ; sans elle,
//! l'essai ne joint personne. L'accord ne vaut que pour cet hôte et ce dossier : un essai qui en ouvre un sur un autre volume en
//! demande un second (`RECIF_ESSAI_AUTRE_VOLUME=1`).

use std::io::Read;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use recif_core::apercu::Jeton;
use recif_core::distant::{CheminDistant, Hote, LieuDistant, NomDistant, Panne, Voulu};
use recif_core::distant::{Etat, nom_provisoire};
use recif_distant::{Annuaire, Faux, HoteDEssai, Lointain, effacer, recenser};
use tempfile::TempDir;

pub fn jeton() -> Jeton {
    Jeton::new(Arc::default(), 0)
}

/// Ce que Récif ne sait pas faire chez un hôte, et qu'un essai prépare.
#[derive(Clone)]
enum Coulisses {
    Faux(Faux),
    /// Et le dossier de ce PC où il garde ce qu'il note.
    Vrai(
        Arc<HoteDEssai>,
        #[expect(dead_code, reason = "tenu : lâché, il s'efface")] Arc<TempDir>,
    ),
}

pub struct DossierDEssai {
    pub lieux: Arc<dyn Annuaire>,
    pub hote: Hote,
    pub dossier: CheminDistant,
    coulisses: Coulisses,
}

impl DossierDEssai {
    fn ouvrir(lieux: Arc<dyn Annuaire>, hote: Hote, ou: &str, coulisses: Coulisses) -> Self {
        let depuis = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let nom = NomDistant::new(format!("recif-essai-{}", depuis.as_nanos())).unwrap();
        let dossier = CheminDistant::new(ou).unwrap().joindre(&nom);
        let mut s = lieux.ouvrir(&hote, &jeton()).unwrap();
        // Avant de le créer : coupé là, on sait lequel effacer.
        println!("dossier de l'essai : {}", dossier.affiche());
        let cree = s.creer_dossier(&dossier, &jeton());
        drop(s);
        // Refusé, il n'est pas à nous : rien ne s'efface.
        assert!(
            cree.map_or_else(Panne::ferme_la_session, |()| true),
            "le dossier ne s'est pas créé : {cree:?}"
        );
        let essai = Self {
            lieux,
            hote,
            dossier,
            coulisses,
        };
        // Coupé, il est peut-être né : l'essai l'efface en se lâchant.
        cree.unwrap();
        essai
    }

    /// Un autre dossier neuf, dans `ou`, chez le même hôte.
    pub fn voisin(&self, ou: &str) -> Self {
        match &self.coulisses {
            Coulisses::Faux(faux) => faux.dossier(&self.hote, ou),
            Coulisses::Vrai(..) => assert!(autre_volume(), "l'accord ne couvre pas {ou}"),
        }
        let lieux = Arc::clone(&self.lieux);
        Self::ouvrir(lieux, self.hote.clone(), ou, self.coulisses.clone())
    }

    pub fn faux_serveur() -> (Self, Faux) {
        let faux = Faux::default();
        let hote = faux.serveur("alpha");
        faux.dossier(&hote, "/tmp");
        let lieux = Arc::new(faux.clone());
        let essai = Self::ouvrir(lieux, hote, "/tmp", Coulisses::Faux(faux.clone()));
        (essai, faux)
    }

    pub fn faux_telephone() -> (Self, Faux) {
        let faux = Faux::default();
        let hote = faux.telephone("SERIE-1", "Téléphone d'essai");
        faux.dossier(&hote, "/sdcard/Download");
        let lieux = Arc::new(faux.clone());
        let essai = Self::ouvrir(
            lieux,
            hote,
            "/sdcard/Download",
            Coulisses::Faux(faux.clone()),
        );
        (essai, faux)
    }

    /// `RECIF_ESSAI_ECRIRE_SERVEUR` : un alias de `~/.ssh/config`.
    pub fn vrai_serveur() -> Option<Self> {
        let alias = accord("RECIF_ESSAI_ECRIRE_SERVEUR")?;
        let ici = tempfile::tempdir().unwrap();
        let vrai = HoteDEssai::serveur(&alias, ici.path()).unwrap();
        Some(Self::vrai(vrai, ici, "/tmp"))
    }

    fn vrai(vrai: HoteDEssai, ici: TempDir, ou: &str) -> Self {
        let (hote, vrai) = (vrai.hote().clone(), Arc::new(vrai));
        let coulisses = Coulisses::Vrai(Arc::clone(&vrai), Arc::new(ici));
        Self::ouvrir(vrai, hote, ou, coulisses)
    }

    /// [`Self::vrai_serveur`], pour un essai qui ouvre aussi un dossier sur un autre volume.
    pub fn vrai_serveur_et_autre_volume() -> Option<Self> {
        autre_volume().then(Self::vrai_serveur)?
    }

    /// [`Self::vrai_telephone`], pour un essai qui ouvre aussi un dossier hors de `Download`.
    pub fn vrai_telephone_et_autre_volume() -> Option<Self> {
        autre_volume().then(Self::vrai_telephone)?
    }

    /// `RECIF_ESSAI_ECRIRE_TELEPHONE` : le numéro de série que dit `adb devices`, tel quel, et aucun autre à sa place.
    pub fn vrai_telephone() -> Option<Self> {
        let voulu = accord("RECIF_ESSAI_ECRIRE_TELEPHONE")?;
        let ici = tempfile::tempdir().unwrap();
        let vrai = HoteDEssai::telephone(&voulu, ici.path()).unwrap();
        Some(Self::vrai(vrai, ici, "/sdcard/Download"))
    }

    /// Le vrai hôte ; `None` chez un faux.
    pub fn vrai_hote(&self) -> Option<Arc<HoteDEssai>> {
        match &self.coulisses {
            Coulisses::Faux(_) => None,
            Coulisses::Vrai(vrai, _) => Some(Arc::clone(vrai)),
        }
    }

    /// Avant d'y écrire `taille` octets : il en garde cinq fois autant, ou l'essai s'arrête. `/tmp` est parfois en mémoire.
    pub fn exiger_la_place(&self, taille: u64) {
        let Some(vrai) = self.vrai_hote() else {
            return;
        };
        let libre = match &self.hote {
            Hote::Serveur(_) => {
                let place = self.session().place(&self.dossier, &jeton()).unwrap();
                place.map(|place| place.libre)
            }
            Hote::Telephone(_) => vrai.place_du_telephone(&self.dossier.affiche()),
            Hote::Multimedia(_) => None,
        };
        let libre = libre.expect("la place libre ne se sait pas : rien ne s'envoie");
        println!("place libre : {} Mo", libre / 1_000_000);
        assert!(libre >= taille.saturating_mul(5), "pas assez de place");
    }

    /// Mène `commande`, qui ne touche qu'au dossier de l'essai, chez ce serveur.
    fn commander(vrai: &HoteDEssai, commande: &str) -> String {
        let dit = vrai.commander(commande);
        dit.unwrap_or_else(|| panic!("le serveur a refusé : {commande}"))
    }

    pub fn session(&self) -> Box<dyn Lointain> {
        self.lieux.ouvrir(&self.hote, &jeton()).unwrap()
    }

    /// `relatif` au dossier de l'essai ; vide, lui-même.
    pub fn chemin(&self, relatif: &str) -> CheminDistant {
        let noms = relatif.split('/').filter(|nom| !nom.is_empty());
        noms.fold(self.dossier.clone(), |ou, nom| {
            ou.joindre(&NomDistant::new(nom).unwrap())
        })
    }

    pub fn lieu(&self, relatif: &str) -> LieuDistant {
        LieuDistant {
            hote: self.hote.clone(),
            chemin: self.chemin(relatif),
        }
    }

    pub fn dossier(&self, relatif: &str) {
        let chemin = self.chemin(relatif);
        self.session().creer_dossier(&chemin, &jeton()).unwrap();
    }

    /// Un fichier neuf, dans un dossier qui est là.
    pub fn fichier(&self, relatif: &str, contenu: &str) {
        let arrivee = self.chemin(relatif);
        let provisoire = arrivee.parent().unwrap().joindre(&nom_provisoire(1));
        let (mut s, j, voulu) = (self.session(), jeton(), Voulu::default());
        let (source, taille) = (&mut contenu.as_bytes() as &mut dyn Read, contenu.len());
        s.ecrire_provisoire(&provisoire, source, taille as u64, &voulu, &j, &mut |_| {})
            .unwrap();
        s.mettre_en_place(&provisoire, &arrivee, &j).unwrap();
    }

    pub fn etat(&self, relatif: &str) -> Result<Etat, Panne> {
        self.session().etat(&self.chemin(relatif), &jeton())
    }

    pub fn contenu(&self, relatif: &str) -> String {
        let mut lus = Vec::new();
        let mut bloc = |octets: &[u8]| {
            lus.extend(octets);
            ControlFlow::Continue(())
        };
        let chemin = self.chemin(relatif);
        (self.session().lire(&chemin, None, &jeton(), &mut bloc)).unwrap();
        String::from_utf8(lus).unwrap()
    }

    /// Les noms que porte ce dossier de l'essai, rangés.
    pub fn noms(&self, relatif: &str) -> Vec<String> {
        let mut noms = Vec::new();
        let mut lot = |entrees: Vec<recif_core::distant::EntreeDistante>| {
            noms.extend(entrees.iter().map(|e| e.nom.affiche()));
            ControlFlow::Continue(())
        };
        let chemin = self.chemin(relatif);
        self.session().lister(&chemin, &jeton(), &mut lot).unwrap();
        noms.sort();
        noms
    }

    /// Combien d'éléments porte ce dossier de l'essai, à toute profondeur, lui compris.
    pub fn combien(&self, relatif: &str) -> usize {
        let (chemin, j) = (self.chemin(relatif), jeton());
        let contenu = recenser(&mut *self.session(), &chemin, &j, &mut |_| {});
        contenu.unwrap().elements().count()
    }

    /// Un lien `relatif` vers `cible`, de l'essai lui aussi ; faux là où il n'y en a pas.
    pub fn lier(&self, relatif: &str, cible: &str) -> bool {
        if self.hote.est_un_telephone() {
            return false;
        }
        let (lien, cible) = (self.chemin(relatif).affiche(), self.chemin(cible).affiche());
        match &self.coulisses {
            Coulisses::Faux(faux) => faux.lien(&self.hote, lien, cible),
            Coulisses::Vrai(vrai, _) => {
                Self::commander(vrai, &format!("ln -s '{cible}' '{lien}'"));
            }
        }
        true
    }

    /// Donne ce fichier à un autre propriétaire, en `0640`. Rend de quoi le comparer : ses droits et ses propriétaires.
    pub fn donner(&self, relatif: &str) -> String {
        let fichier = self.chemin(relatif).affiche();
        match &self.coulisses {
            Coulisses::Faux(faux) => faux.regler(&self.hote, fichier, |e| e.droits = Some(0o640)),
            Coulisses::Vrai(vrai, _) => {
                Self::commander(vrai, &format!("chown 1234:1235 '{fichier}'"));
                Self::commander(vrai, &format!("chmod 640 '{fichier}'"));
            }
        }
        self.a_qui(relatif)
    }

    pub fn a_qui(&self, relatif: &str) -> String {
        let fichier = self.chemin(relatif).affiche();
        match &self.coulisses {
            Coulisses::Vrai(vrai, _) => {
                Self::commander(vrai, &format!("stat -c '%a %u:%g' '{fichier}'"))
            }
            Coulisses::Faux(_) => format!("{:?}", self.etat(relatif).unwrap().droits),
        }
    }
}

impl Drop for DossierDEssai {
    fn drop(&mut self) {
        let j = jeton();
        let fait = self.lieux.ouvrir(&self.hote, &j).and_then(|mut s| {
            let contenu = recenser(&mut *s, &self.dossier, &j, &mut |_| {})?;
            let fait = effacer(&mut *s, &contenu, &j, &mut |_| {});
            fait.panne.map_or(Ok(fait.effaces), Err)
        });
        match fait {
            Ok(effaces) => println!("effacé : {effaces} éléments"),
            Err(Panne::Introuvable) => println!("rien à effacer"),
            Err(panne) => {
                let dossier = self.dossier.affiche();
                let reste = format!("À EFFACER À LA MAIN : {dossier} ({panne:?})");
                println!("{reste}");
                assert!(std::thread::panicking(), "{reste}");
            }
        }
    }
}

/// L'accord de l'utilisateur, et pour quel hôte ; sans lui, l'essai le dit et ne fait rien.
fn accord(variable: &str) -> Option<String> {
    let hote = std::env::var(variable).ok().filter(|hote| !hote.is_empty());
    if hote.is_none() {
        println!("sans {variable}, cet essai ne joint personne et n'écrit rien");
    }
    hote
}

/// Son accord, à part, pour écrire hors du dossier où tout le reste se passe.
fn autre_volume() -> bool {
    let accorde = std::env::var("RECIF_ESSAI_AUTRE_VOLUME").is_ok_and(|dit| dit == "1");
    if !accorde {
        println!("sans RECIF_ESSAI_AUTRE_VOLUME=1, cet essai ne joint personne et n'écrit rien");
    }
    accorde
}
