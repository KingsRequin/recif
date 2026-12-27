//! Ce qu'un programme demande à Windows avant de démarrer, lu dans sa table des imports. Repris tel quel par les
//! essais de `recif-porte` et de `recif-menu`.

use std::path::Path;

const IMPORTS: usize = 1;
const IMPORTS_DIFFERES: usize = 13;
const CONFIGURATION: usize = 10;

/// Un programme 64 bits (PE32+), et où ses sections se rangent une fois chargées.
struct Programme {
    octets: Vec<u8>,
    /// Pour chacune : son adresse, sa taille dans le fichier, sa place dans le fichier.
    sections: Vec<[usize; 3]>,
    repertoires: usize,
}

impl Programme {
    fn lire(chemin: &Path) -> Self {
        let octets = std::fs::read(chemin).unwrap();
        let mut programme = Self {
            octets,
            sections: Vec::new(),
            repertoires: 0,
        };
        let entete = programme.u32(0x3c);
        assert_eq!(&programme.octets[entete..entete + 4], b"PE\0\0");
        let optionnel = entete + 24;
        assert_eq!(programme.u16(optionnel), 0x20b, "PE32+ attendu");
        programme.repertoires = optionnel + 112;
        let table = optionnel + programme.u16(entete + 20);
        programme.sections = (0..programme.u16(entete + 6))
            .map(|n| table + 40 * n)
            .map(|s| [12, 16, 20].map(|champ| programme.u32(s + champ)))
            .collect();
        programme
    }

    fn u16(&self, place: usize) -> usize {
        u16::from_le_bytes(self.octets[place..place + 2].try_into().unwrap()).into()
    }

    fn u32(&self, place: usize) -> usize {
        u32::from_le_bytes(self.octets[place..place + 4].try_into().unwrap()) as usize
    }

    /// La place dans le fichier de ce qui sera chargé à `adresse`.
    fn place(&self, adresse: usize) -> usize {
        let dedans = |s: &&[usize; 3]| (s[0]..s[0] + s[1]).contains(&adresse);
        let [debut, _, fichier] = self.sections.iter().find(dedans).expect("hors sections");
        adresse - debut + fichier
    }

    /// Les noms de la table `repertoire`, dont chaque ligne fait `pas` octets et nomme sa bibliothèque à `nom`.
    fn noms(&self, repertoire: usize, pas: usize, nom: usize) -> Vec<String> {
        let table = self.u32(self.repertoires + 8 * repertoire);
        if table == 0 {
            return Vec::new();
        }
        (self.place(table)..)
            .step_by(pas)
            .map(|ligne| self.u32(ligne + nom))
            .take_while(|adresse| *adresse != 0)
            .map(|adresse| {
                let texte = &self.octets[self.place(adresse)..];
                let fin = texte.iter().position(|o| *o == 0).unwrap();
                String::from_utf8_lossy(&texte[..fin]).to_lowercase()
            })
            .collect()
    }
}

/// Échoue si Windows cherche les bibliothèques de `chemin` ailleurs que dans System32 : une DLL déposée à côté de lui
/// prendrait la place d'une des siennes.
#[allow(
    dead_code,
    reason = "la DLL du menu, que l'Explorateur charge, ne le dit pas"
)]
pub fn verifier_les_dll_du_systeme(chemin: &Path) {
    const LOAD_LIBRARY_SEARCH_SYSTEM32: usize = 0x800;
    /// `DependentLoadFlags`, dans `IMAGE_LOAD_CONFIG_DIRECTORY64`.
    const DRAPEAUX: usize = 78;
    let programme = Programme::lire(chemin);
    let configuration = programme.u32(programme.repertoires + 8 * CONFIGURATION);
    let drapeaux = programme.u16(programme.place(configuration) + DRAPEAUX);
    assert_eq!(drapeaux, LOAD_LIBRARY_SEARCH_SYSTEM32);
}

/// Les bibliothèques que `chemin` demande, au lancement ou plus tard, en minuscules.
pub fn bibliotheques(chemin: &Path) -> Vec<String> {
    let programme = Programme::lire(chemin);
    let mut noms = programme.noms(IMPORTS, 20, 12);
    noms.extend(programme.noms(IMPORTS_DIFFERES, 32, 4));
    noms
}

/// Échoue si `chemin` demande une bibliothèque de Visual C++, qu'un Windows neuf n'a pas, ou celle de C, que
/// `+crt-static` (`.cargo/config.toml`) met aussi dans le programme.
pub fn verifier_sans_visual_cpp(chemin: &Path) {
    let noms = bibliotheques(chemin);
    // La lecture elle-même : tout programme demande `kernel32.dll`.
    assert!(noms.iter().any(|nom| nom == "kernel32.dll"), "{noms:?}");
    let visual_cpp = [
        "msvc",
        "vcruntime",
        "ucrtbase",
        "concrt",
        "vcomp",
        "api-ms-win-crt-",
    ];
    let de_trop = |nom: &&String| visual_cpp.iter().any(|debut| nom.starts_with(debut));
    let de_trop: Vec<_> = noms.iter().filter(de_trop).collect();
    assert!(de_trop.is_empty(), "{de_trop:?}");
}
