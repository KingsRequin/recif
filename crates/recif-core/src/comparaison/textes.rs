//! Ce que la comparaison en profondeur dit en toutes lettres : après un nom, dans son infobulle, et du tout.

use super::Difference;
use super::caches::Caches;
use super::profonde::{Bilan, Octets, Raison, Source};
use crate::format::{accorder, nombre, taille_lisible};

/// Même taille et même date : rien de plus n'a été vérifié, et cela se dit partout pareil.
const SUPPOSES: &str = "même taille, même date, contenu pas lu";

fn compte(n: usize, un: &str, plusieurs: &str) -> String {
    let n = n as u64;
    format!("{} {}", nombre(n), accorder(n, un, plusieurs))
}

fn differences(n: usize) -> String {
    compte(n, "différence", "différences")
}

fn pas_compares(n: usize) -> String {
    compte(n, "pas comparé", "pas comparés")
}

impl Caches {
    /// « Éléments cachés : 2 différences, 1 pas comparé » ; `None` s'il n'y a rien à en dire.
    pub fn dits(self) -> Option<String> {
        let ecarts = (self.ecarts > 0).then(|| differences(self.ecarts));
        let pas_compares = (self.pas_compares > 0).then(|| pas_compares(self.pas_compares));
        let parts: Vec<_> = [ecarts, pas_compares].into_iter().flatten().collect();
        (!parts.is_empty()).then(|| format!("Éléments cachés : {}", parts.join(", ")))
    }
}

impl Raison {
    /// À la suite de « Pas comparé : ».
    fn dite(self) -> &'static str {
        match self {
            Self::Illisible => "Windows ne le laisse pas lire",
            Self::Nuage => "il n'est pas sur ce PC",
            Self::Lien => "c'est un lien vers un autre endroit",
            Self::Protege => "c'est un élément protégé de Windows",
            Self::NomChange => "son nom finit par un point ou un espace",
            Self::NomCorrige => "Windows refuse le nom qu'il a chez son hôte",
            Self::Homonyme => "deux noms que seule la casse distingue",
            Self::PasUnFichier => "ce n'est pas un vrai fichier, ou son hôte n'en dit rien",
            Self::SansDate => "son hôte n'en dit pas la date",
            Self::Change => "il a changé pendant la lecture",
            Self::TropDeFichiers => "il y a trop de fichiers",
        }
    }
}

impl Difference {
    /// Ce qui se lit après le nom ; vide si la date, la taille ou la marque seule le disent.
    pub fn note(self) -> String {
        let bilan = match self {
            Self::Contenu => return "contenu différent".into(),
            Self::PasCompare(_) => return "pas comparé".into(),
            Self::EnCours => return "en cours…".into(),
            Self::Meme => return "même fichier".into(),
            Self::Dedans(bilan) => bilan,
            _ => return String::new(),
        };
        let memes = |n| compte(n, "même fichier", "mêmes fichiers");
        let mut note = match (bilan.ecarts, bilan.pas_compares) {
            (0, 0) if bilan.memes > 0 => format!("{} dedans", memes(bilan.memes)),
            (0, 0) if bilan.en_cours > 0 => return "en cours…".into(),
            (0, 0) => return String::new(),
            (n, 0) => format!("{} dedans", differences(n)),
            (0, n) => format!("{} dedans", pas_compares(n)),
            (n, p) => format!("{}, {}", differences(n), pas_compares(p)),
        };
        if bilan.en_cours > 0 {
            note.push('…');
        }
        note
    }

    /// La ligne de l'infobulle ; vide si le reste de la ligne le dit déjà.
    pub fn phrase(self) -> String {
        match self {
            Self::Contenu => "Contenu différent".into(),
            Self::PasCompare(raison) => format!("Pas comparé : {}", raison.dite()),
            Self::EnCours => "Comparaison en cours".into(),
            Self::Suppose => format!("Supposé pareil : {SUPPOSES}"),
            Self::Lu(Source::Disque) => "Pareil : contenu lu en entier sur le disque".into(),
            Self::Lu(Source::Windows) => "Pareil : contenu lu en entier".into(),
            Self::Meme => "Pas une copie : c'est le même fichier des deux côtés".into(),
            Self::Dedans(bilan) => format!("Dedans : {}", bilan.detail()),
            _ => String::new(),
        }
    }
}

impl Bilan {
    /// « 3 différences, 2 pas comparés, 12 supposés pareils (…) ».
    fn detail(self) -> String {
        let mut parts = Vec::new();
        if self.en_cours > 0 {
            parts.push("comparaison en cours".to_owned());
        }
        parts.extend(self.trouve());
        if parts.is_empty() {
            return "aucun fichier".into();
        }
        parts.join(", ")
    }

    /// Ce qui a été vu, le plus grave d'abord.
    fn trouve(self) -> Vec<String> {
        let supposes = |n| {
            let supposes = compte(n, "supposé pareil", "supposés pareils");
            format!("{supposes} ({SUPPOSES})")
        };
        let entiers = |n| format!("dont {}", compte(n, "dossier entier", "dossiers entiers"));
        let caches = |n| format!("dont {}", compte(n, "caché", "cachés"));
        let lus = |n| match self.du_disque {
            0 => compte(n, "lu en entier et pareil", "lus en entier et pareils"),
            tous if tous == n => compte(
                n,
                "lu en entier sur le disque et pareil",
                "lus en entier sur le disque et pareils",
            ),
            une_part => {
                let lus = compte(n, "lu en entier et pareil", "lus en entier et pareils");
                format!("{lus}, dont {} sur le disque", nombre(une_part as u64))
            }
        };
        let memes = |n| {
            let qui = compte(n, "qui est", "qui sont");
            format!("{qui} le même fichier des deux côtés")
        };
        let parts: [(usize, &dyn Fn(usize) -> String); 7] = [
            (self.ecarts, &differences),
            (self.entiers, &entiers),
            (self.pas_compares, &pas_compares),
            (self.caches, &caches),
            (self.supposes, &supposes),
            (self.memes, &memes),
            (self.lus, &lus),
        ];
        let dites = parts.into_iter().filter(|&(n, _)| n > 0);
        dites.map(|(n, dire)| dire(n)).collect()
    }

    /// Ce que dit toute la comparaison, `finie` ou non. Rien n'y est dit pareil sans dire comment on le sait, ni avant
    /// la fin.
    pub fn phrase(self, finie: bool, octets: Octets) -> String {
        if !finie || self.en_cours > 0 {
            let lecture = (octets.total > octets.lus).then(|| {
                let [lus, total] = [octets.lus, octets.total].map(taille_lisible);
                format!("{lus} lus sur {total}")
            });
            let parts: Vec<_> = lecture.into_iter().chain(self.trouve()).collect();
            return match parts.is_empty() {
                true => "Comparaison en cours".into(),
                false => format!("Comparaison en cours : {}", parts.join(", ")),
            };
        }
        let detail = self.detail();
        match (self.ecarts, self.pas_compares) {
            (0, 0) if self.lus > 0 && self.supposes + self.memes == 0 => {
                let ou = match self.du_disque {
                    0 => String::new(),
                    tous if tous == self.lus => " sur le disque".into(),
                    une_part => format!(", dont {} sur le disque", nombre(une_part as u64)),
                };
                format!("Tout a été lu{ou} : rien de différent")
            }
            (0, 0) => format!("Rien de différent vu : {detail}"),
            (0, _) => format!("Rien de différent vu, mais {detail}"),
            _ => detail,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIEN: Bilan = Bilan {
        ecarts: 0,
        pas_compares: 0,
        en_cours: 0,
        supposes: 0,
        lus: 0,
        du_disque: 0,
        memes: 0,
        entiers: 0,
        caches: 0,
    };

    #[test]
    fn un_dossier_dit_ce_qu_il_contient() {
        let note = |ecarts, pas_compares, en_cours| {
            Difference::Dedans(Bilan {
                ecarts,
                pas_compares,
                en_cours,
                ..RIEN
            })
            .note()
        };
        assert_eq!(note(3, 0, 0), "3 différences dedans");
        assert_eq!(note(1, 0, 4), "1 différence dedans…");
        assert_eq!(note(0, 2, 0), "2 pas comparés dedans");
        assert_eq!(note(3, 2, 0), "3 différences, 2 pas comparés");
        assert_eq!(note(0, 0, 1), "en cours…");
        assert_eq!(note(0, 0, 0), "");
    }

    #[test]
    fn suppose_pareil_le_dit_partout() {
        let supposes = Bilan {
            supposes: 1_200,
            lus: 2,
            ..RIEN
        };
        let suppose = "1 200 supposés pareils (même taille, même date, contenu pas lu)";
        assert_eq!(
            supposes.phrase(true, Octets::default()),
            format!("Rien de différent vu : {suppose}, 2 lus en entier et pareils")
        );
        assert_eq!(
            Difference::Dedans(supposes).phrase(),
            format!("Dedans : {suppose}, 2 lus en entier et pareils")
        );
        assert!(Difference::Suppose.phrase().contains("contenu pas lu"));
        assert_eq!(
            RIEN.phrase(true, Octets::default()),
            "Rien de différent vu : aucun fichier"
        );
    }

    #[test]
    fn ce_qui_manque_se_dit_avant_tout() {
        let dit = |ecarts, pas_compares, en_cours, caches| {
            Bilan {
                ecarts,
                pas_compares,
                en_cours,
                caches,
                ..RIEN
            }
            .phrase(en_cours == 0, Octets::default())
        };
        assert_eq!(dit(0, 1, 0, 0), "Rien de différent vu, mais 1 pas comparé");
        assert_eq!(
            dit(3, 2, 0, 1),
            "3 différences, 2 pas comparés, dont 1 caché"
        );
        assert_eq!(dit(0, 0, 5, 0), "Comparaison en cours");
        assert_eq!(dit(3, 0, 5, 0), "Comparaison en cours : 3 différences");
        let nuage = Difference::PasCompare(Raison::Nuage).phrase();
        assert_eq!(nuage, "Pas comparé : il n'est pas sur ce PC");
    }

    /// Un changement signalé, et pas encore relu : ce qui a été vu ne vaut plus.
    #[test]
    fn rien_n_est_dit_pareil_avant_la_fin() {
        let supposes = Bilan {
            supposes: 3,
            ..RIEN
        };
        let phrase = supposes.phrase(false, Octets::default());
        assert!(phrase.starts_with("Comparaison en cours : "), "{phrase}");
        assert_eq!(
            RIEN.phrase(false, Octets::default()),
            "Comparaison en cours"
        );
        let octets = Octets {
            lus: 3 << 20,
            total: 5 << 30,
        };
        let en_cours = Bilan {
            en_cours: 2,
            ecarts: 1,
            ..RIEN
        };
        assert_eq!(
            en_cours.phrase(false, octets),
            "Comparaison en cours : 3,0 Mo lus sur 5,0 Go, 1 différence"
        );
    }

    #[test]
    fn tout_lu_ne_se_dit_que_si_tout_l_a_ete() {
        let phrase = |bilan: Bilan| bilan.phrase(true, Octets::default());
        let lus = Bilan { lus: 4, ..RIEN };
        assert_eq!(phrase(lus), "Tout a été lu : rien de différent");
        let sur_le_disque = |du_disque| phrase(Bilan { du_disque, ..lus });
        assert_eq!(
            sur_le_disque(4),
            "Tout a été lu sur le disque : rien de différent"
        );
        assert_eq!(
            sur_le_disque(3),
            "Tout a été lu, dont 3 sur le disque : rien de différent"
        );
        let avec_un_ecart = |du_disque| {
            phrase(Bilan {
                ecarts: 1,
                du_disque,
                ..lus
            })
        };
        assert_eq!(
            avec_un_ecart(4),
            "1 différence, 4 lus en entier sur le disque et pareils"
        );
        assert_eq!(
            avec_un_ecart(3),
            "1 différence, 4 lus en entier et pareils, dont 3 sur le disque"
        );
        for reste in [
            Bilan { supposes: 1, ..lus },
            Bilan {
                pas_compares: 1,
                ..lus
            },
            Bilan { memes: 1, ..lus },
            Bilan { ecarts: 1, ..lus },
            RIEN,
        ] {
            assert!(!phrase(reste).contains("Tout a été lu"), "{reste:?}");
        }
    }

    #[test]
    fn un_dossier_seul_et_un_fichier_a_deux_noms_se_disent() {
        let phrase = |bilan: Bilan| bilan.phrase(true, Octets::default());
        let entier = Bilan {
            ecarts: 3,
            entiers: 1,
            ..RIEN
        };
        assert_eq!(phrase(entier), "3 différences, dont 1 dossier entier");
        let memes = Bilan { memes: 2, ..RIEN };
        assert_eq!(
            phrase(memes),
            "Rien de différent vu : 2 qui sont le même fichier des deux côtés"
        );
        assert_eq!(Difference::Dedans(memes).note(), "2 mêmes fichiers dedans");
        let melee = Bilan { ecarts: 1, ..memes };
        assert_eq!(Difference::Dedans(melee).note(), "1 différence dedans");
        assert_eq!(
            Difference::Meme.phrase(),
            "Pas une copie : c'est le même fichier des deux côtés"
        );
    }
}
