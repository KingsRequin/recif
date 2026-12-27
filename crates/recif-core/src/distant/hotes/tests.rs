use super::*;

/// Chaque serveur, ses autres alias derrière lui.
fn lus(texte: &str, inclure: &mut dyn FnMut(&str) -> Vec<String>) -> Vec<String> {
    let mut inclure = |motif: &str| -> Inclus { Box::new(inclure(motif).into_iter().map(Some)) };
    let serveurs = serveurs(texte, &mut inclure);
    let ligne = |s: &Nomme| {
        let tous = std::iter::once(&s.alias).chain(&s.autres);
        tous.map(Alias::texte).collect::<Vec<_>>().join("+")
    };
    serveurs.iter().map(ligne).collect()
}

fn simples(texte: &str) -> Vec<String> {
    lus(texte, &mut |_| panic!("rien à inclure"))
}

/// Les noms sont ceux du plan ; les adresses, celles réservées aux exemples.
#[test]
fn vitrine_et_miroir_ne_font_qu_une_ligne() {
    let texte = "Host vitrine\n  HostName 192.0.2.7\n  User root\n  IdentityFile ~/.ssh/a\n\n\
                 Host miroir\n  HostName 192.0.2.7\n  User root\n  Port 22\n  IdentityFile ~/.ssh/b\n\n\
                 Host autre\n  HostName 192.0.2.8\n  User root\n";
    assert_eq!(simples(texte), ["vitrine+miroir", "autre"]);
}

#[test]
fn un_autre_port_ou_un_autre_compte_est_un_autre_serveur() {
    let texte = "Host a\nHostName x\nUser u\nHost b\nHostName X\nUser u\nHost c\nHostName x\nUser v\n\
                 Host d\nHostName x\nUser u\nPort 2222\nHost e\nHostName x\n";
    assert_eq!(simples(texte), ["a+b", "c", "d", "e"]);
}

/// La première valeur obtenue gagne, et un bloc à motif compte pour tous ceux qu'il désigne.
#[test]
fn les_motifs_reglent_sans_se_montrer() {
    let texte = "Host * !seul\n User commun\nHost un deux\n HostName h\n User ignore\n\
                 Host seul\n HostName h\n User commun\nHost web-? *.lan !non\n Port 7\n\
                 Host web-1\n HostName h\nMatch host trois\n HostName h\nMatch all\n Port 22\n\
                 Host trois\n";
    assert_eq!(simples(texte), ["un+deux+seul", "web-1", "trois"]);
}

#[test]
fn l_ecriture_d_openssh() {
    let texte = "\u{FEFF}# Host commente\r\n  hOsT = \"un\" 'deux' # la suite\r\nHostName=%h.lan\r\n\
                 host\ttrois\r\nHost\r\n=\r\nHost un\r\nHost -oProxyCommand=x a;b \"\u{202E}x\" c\u{FFFD}\r\n";
    assert_eq!(simples(texte), ["un", "deux", "trois"]);
    assert_eq!(
        mots(r#"Include "C:\Mes serveurs\a" C:\b\c a\ b"#),
        ["Include", r"C:\Mes serveurs\a", r"C:\b\c", "a b"]
    );
}

#[test]
fn un_fichier_inclus_compte_a_sa_place() {
    let texte = "Include debut\nHost un\n HostName h\n Include dedans\n User u\nHost deux\n HostName h\n User u\n";
    let mut demandes = Vec::new();
    let vus = lus(texte, &mut |motif| {
        demandes.push(motif.to_owned());
        match motif {
            // Deux fichiers pour un motif.
            "debut" => vec!["Host zero".into(), "Host zero2\nUser z".into()],
            // Inclus dans le bloc de « un » : « perdu » ne vaudrait jamais, et la suite de « un » reprend après.
            "dedans" => vec!["Port 22\nHost perdu\nPort 9\nHost un\nPort 5".into()],
            _ => Vec::new(),
        }
    });
    assert_eq!(vus, ["zero", "zero2", "un+deux"]);
    assert_eq!(demandes, ["debut", "dedans"]);
}

#[test]
fn les_inclusions_s_arretent() {
    // Un fichier qui s'inclut lui-même : huit niveaux.
    let mut lectures = 0;
    let vus = lus("Include x\nHost a", &mut |_| {
        lectures += 1;
        vec![format!("Include x\nHost n{lectures}")]
    });
    assert_eq!((lectures, vus.len()), (8, 9));
    // Dix fois lui-même à chaque niveau : cent millions de lectures, sans borne.
    let mut lectures = 0;
    lus("Include x", &mut |_| {
        lectures += 1;
        vec!["Include x x x x x x x x x x".into()]
    });
    assert!(lectures <= INCLUS_MAX, "{lectures}");
}

/// Un motif qui désigne tout un disque : rien ne se lit au-delà du plafond, que les fichiers se lisent ou non.
#[test]
fn les_fichiers_inclus_se_lisent_un_par_un() {
    for contenu in [None, Some(String::new())] {
        let lectures = Rc::new(std::cell::Cell::new(0));
        let compte = lectures.clone();
        let mut inclure = |_: &str| -> Inclus {
            let (compte, contenu) = (compte.clone(), contenu.clone());
            Box::new(std::iter::repeat_with(move || {
                compte.set(compte.get() + 1);
                contenu.clone()
            }))
        };
        serveurs("Include *\nInclude *", &mut inclure);
        assert_eq!(lectures.get(), INCLUS_MAX - 1);
    }
}

#[test]
fn rien_ou_n_importe_quoi_ne_nomme_personne() {
    for texte in [
        "",
        "\n\n",
        "Host",
        "Host *",
        "Host \"",
        "\0\u{1}\u{2}",
        "HostName x\nPort 3",
    ] {
        assert!(simples(texte).is_empty(), "{texte:?}");
    }
}

/// La même adresse derrière deux rebonds est deux machines.
#[test]
fn deux_rebonds_font_deux_serveurs() {
    let texte = "Host a b c d e f\nHostName localhost\nHost a b\nProxyJump un\nHost c\nProxyJump deux\n\
                 Host d\nProxyCommand relais --vers x\nHost e\nProxyCommand relais --vers y\n\
                 Host f g\nProxyJump none\nHostName localhost\n";
    assert_eq!(simples(texte), ["a+b", "c", "d", "e", "f+g"]);
}
