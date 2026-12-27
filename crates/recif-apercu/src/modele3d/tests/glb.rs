//! Les glTF, binaires ou en texte.

use serde_json::{Value, json};

use super::*;

/// Un GLB : son JSON et ses octets.
fn glb(json: &Value, octets: &[u8]) -> Vec<u8> {
    let mut json = json.to_string().into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut sortie = b"glTF".to_vec();
    let total = 12 + 8 + json.len() + 8 + octets.len();
    sortie.extend([2, total as u32].iter().flat_map(|n| n.to_le_bytes()));
    for (genre, morceau) in [(b"JSON", &json[..]), (b"BIN\0", octets)] {
        sortie.extend((morceau.len() as u32).to_le_bytes());
        sortie.extend(genre);
        sortie.extend(morceau);
    }
    sortie
}

fn flottants(points: &[[f32; 3]]) -> Vec<u8> {
    points
        .iter()
        .flatten()
        .flat_map(|c| c.to_le_bytes())
        .collect()
}

const TRIANGLE: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

/// Un triangle indicé en 16 bits, que chaque test abîme ou place à sa façon.
fn un_triangle() -> (Value, Vec<u8>) {
    let mut octets = flottants(&TRIANGLE);
    octets.extend([0, 0, 1, 0, 2, 0, 0, 0]);
    let json = json!({
        "asset": { "version": "2.0" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0 }],
        "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "indices": 1 }] }],
        "accessors": [
            { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" },
            { "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR" },
        ],
        "bufferViews": [
            { "buffer": 0, "byteLength": 36 },
            { "buffer": 0, "byteOffset": 36, "byteLength": 6 },
        ],
        "buffers": [{ "byteLength": 44 }],
    });
    (json, octets)
}

/// [`un_triangle`], dont la valeur à `chemin` (un pointeur JSON) devient `valeur`.
fn avec(chemin: &str, valeur: Value) -> Value {
    let (mut json, _) = un_triangle();
    let (parent, cle) = chemin.rsplit_once('/').unwrap();
    json.pointer_mut(parent).unwrap()[cle] = valeur;
    json
}

fn lu_avec(chemin: &str, valeur: Value) -> Result<Maillage, Echec> {
    lu("a.glb", &glb(&avec(chemin, valeur), &un_triangle().1))
}

#[test]
fn glb_positions_et_indices() {
    let (json, octets) = un_triangle();
    let lu = lu("a.glb", &glb(&json, &octets)).unwrap();
    assert_eq!(lu.sommets, TRIANGLE);
    assert_eq!(lu.triangles, [[0, 1, 2]]);
    assert_eq!((lu.format, lu.haut), ("glTF binaire", Haut::Y));
}

/// Les côtés de ce que donnent ces nœuds, le premier en racine.
fn cotes(noeuds: Value) -> [f32; 3] {
    let lu = lu_avec("/nodes", noeuds).unwrap();
    dimensions(&lu).map(|c| (c * 1000.0).round() / 1000.0)
}

#[test]
fn glb_les_noeuds_placent_leurs_morceaux() {
    // Deux fois le même triangle (2 × 1), l'un 10 plus haut.
    let deux =
        json!([{ "children": [1, 2] }, { "mesh": 0 }, { "mesh": 0, "translation": [0, 10, 0] }]);
    assert_eq!(cotes(deux), [2.0, 11.0, 0.0]);
    // Un quart de tour autour de Z, puis l'échelle de son parent, en matrice.
    let demi = std::f64::consts::FRAC_1_SQRT_2;
    let tourne = json!([
        { "children": [1], "matrix": [3, 0, 0, 0, 0, 5, 0, 0, 0, 0, 1, 0, 7, 7, 7, 1] },
        { "mesh": 0, "rotation": [0, 0, demi, demi] },
    ]);
    assert_eq!(cotes(tourne), [3.0, 10.0, 0.0]);
    // L'échelle avant la rotation.
    let grandi = json!([{ "mesh": 0, "rotation": [0, 0, demi, demi], "scale": [4, 1, 1] }]);
    assert_eq!(cotes(grandi), [1.0, 8.0, 0.0]);
}

#[test]
fn glb_des_noeuds_en_boucle_finissent() {
    let boucle = json!([{ "mesh": 0, "children": [1, 0] }, { "mesh": 0, "children": [0, 1, 99] }]);
    let lu = lu_avec("/nodes", boucle).unwrap();
    assert_eq!(lu.triangles.len(), 2);
    // Un collier de cent mille nœuds, sans débordement de pile.
    let mut collier: Vec<Value> = (1..100_000).map(|i| json!({ "children": [i] })).collect();
    collier.push(json!({ "mesh": 0 }));
    let long = lu_avec("/nodes", collier.into()).unwrap();
    assert_eq!(long.triangles.len(), 1);
}

#[test]
fn glb_des_enfants_repetes_ne_s_empilent_pas() {
    let repetes = json!([{ "children": vec![1; 100_000] }, { "mesh": 0 }]);
    assert_eq!(lu_avec("/nodes", repetes).unwrap().triangles.len(), 1);
    // Bien plus d'indices que n'en a un vrai modèle : refusé avant d'être lu.
    let sans_fin = format!(
        "{{\"nodes\":[{{\"children\":[{}0]}}]}}",
        "0,".repeat(17 << 20)
    );
    assert_eq!(echec("a.gltf", sans_fin.as_bytes()), Echec::TropGros);
}

#[test]
fn glb_des_sommets_partages_ne_se_recopient_pas() {
    // Une primitive par matériau, toutes sur la même liste de sommets.
    let mut points = TRIANGLE.to_vec();
    points.resize(100_489, [0.0; 3]);
    let mut octets = flottants(&points);
    let debut = octets.len();
    octets.extend([0, 0, 1, 0, 2, 0, 0, 0]);
    let mut json = un_triangle().0;
    json["accessors"][0]["count"] = json!(points.len());
    json["bufferViews"][0]["byteLength"] = json!(debut);
    json["bufferViews"][1]["byteOffset"] = json!(debut);
    json["buffers"][0]["byteLength"] = json!(octets.len());
    let primitive = json["meshes"][0]["primitives"][0].clone();
    json["meshes"][0]["primitives"] = vec![primitive; 70].into();
    // Un autre nœud les pose ailleurs : ce sont d'autres sommets.
    json["nodes"] =
        json!([{ "mesh": 0, "children": [1] }, { "mesh": 0, "translation": [0, 4, 0] }]);
    let lu = lu("a.glb", &glb(&json, &octets)).unwrap();
    assert_eq!((lu.sommets.len(), lu.triangles.len()), (2 * 100_489, 140));
    assert_eq!(dimensions(&lu), [2.0, 5.0, 0.0]);
}

#[test]
fn glb_une_primitive_sans_tranche_se_passe() {
    // Ses nombres sont nuls, sauf ceux que dit « sparse ».
    let (mut json, octets) = un_triangle();
    let creux = |genre: u32, forme: &str| {
        json!({
            "componentType": genre, "count": 3, "type": forme,
            "sparse": { "count": 1, "indices": { "bufferView": 1, "componentType": 5123 },
                        "values": { "bufferView": 0 } },
        })
    };
    let accesseurs = json["accessors"].as_array_mut().unwrap();
    accesseurs.extend([creux(5126, "VEC3"), creux(5123, "SCALAR")]);
    json["meshes"][0]["primitives"] = json!([
        { "attributes": { "POSITION": 2 }, "indices": 1 },
        { "attributes": { "POSITION": 0 }, "indices": 3 },
        { "attributes": { "POSITION": 0 }, "indices": 1 },
    ]);
    let lu = lu("a.glb", &glb(&json, &octets)).unwrap();
    assert_eq!((lu.sommets.len(), lu.triangles.len()), (3, 1));
}

#[test]
fn glb_sans_scene_montre_ses_racines() {
    let (mut json, octets) = un_triangle();
    json.as_object_mut().unwrap().remove("scenes");
    json.as_object_mut().unwrap().remove("scene");
    json["nodes"] = json!([{ "mesh": 0 }, { "children": [0], "scale": [5, 5, 5] }]);
    let lu = lu("a.glb", &glb(&json, &octets)).unwrap();
    assert_eq!((lu.triangles.len(), dimensions(&lu)[0]), (1, 10.0));
}

/// Cinq points en zigzag, et des indices de `genre` ; le mode de la primitive.
fn primitive(mode: Option<u32>, indices: Option<(u32, Vec<u8>, u32)>) -> Result<Maillage, Echec> {
    let points = [0, 1, 2, 3, 4].map(|i| [i as f32, (i % 2) as f32, 0.0]);
    let mut octets = flottants(&points);
    let mut primitive = json!({ "attributes": { "POSITION": 0 } });
    if let Some(mode) = mode {
        primitive["mode"] = json!(mode);
    }
    let mut json = un_triangle().0;
    json["accessors"][0]["count"] = json!(5);
    json["bufferViews"][0]["byteLength"] = json!(60);
    if let Some((genre, valeurs, nombre)) = indices {
        primitive["indices"] = json!(1);
        json["accessors"][1] = json!({
            "bufferView": 1, "componentType": genre, "count": nombre, "type": "SCALAR",
        });
        json["bufferViews"][1] =
            json!({ "buffer": 0, "byteOffset": 60, "byteLength": valeurs.len() });
        octets.extend(valeurs);
    }
    json["meshes"][0]["primitives"] = json!([primitive]);
    json["buffers"][0]["byteLength"] = json!(octets.len());
    lu("a.glb", &glb(&json, &octets))
}

#[test]
fn glb_indices_bandes_et_eventails() {
    let indices = [0_u32, 1, 2, 2, 3, 4];
    let en = |taille: usize| -> Vec<u8> {
        let octets = indices
            .iter()
            .flat_map(|i| i.to_le_bytes()[..taille].to_vec());
        octets.collect()
    };
    for (genre, taille) in [(5121, 1), (5123, 2), (5125, 4)] {
        let lu = primitive(None, Some((genre, en(taille), 6))).unwrap();
        assert_eq!(lu.triangles, [[0, 1, 2], [2, 3, 4]], "{genre}");
    }
    // Sans indices : les points dans l'ordre ; les deux derniers ne font pas un triangle.
    assert_eq!(primitive(None, None).unwrap().triangles, [[0, 1, 2]]);
    let bande = primitive(Some(5), None).unwrap();
    assert_eq!(bande.triangles, [[0, 1, 2], [1, 2, 3], [2, 3, 4]]);
    let eventail = primitive(Some(6), None).unwrap();
    assert_eq!(eventail.triangles, [[0, 1, 2], [0, 2, 3], [0, 3, 4]]);
    // Des lignes n'ont pas de surface.
    assert_eq!(primitive(Some(1), None).err(), Some(Echec::SansSurface));
}

#[test]
fn glb_positions_quantifiees() {
    // Des `u16` normalisés, un tous les 8 octets : 65 535 vaut 1.
    let points: [[u16; 4]; 3] = [[0; 4], [65_535, 0, 0, 0], [0, 32_768, 0, 0]];
    let mut octets: Vec<u8> = points
        .iter()
        .flatten()
        .flat_map(|c| c.to_le_bytes())
        .collect();
    octets.truncate(22);
    let mut json = un_triangle().0;
    json["accessors"][0]["componentType"] = json!(5123);
    json["accessors"][0]["normalized"] = json!(true);
    json["bufferViews"][0] = json!({ "buffer": 0, "byteLength": 22, "byteStride": 8 });
    json["meshes"][0]["primitives"][0] = json!({ "attributes": { "POSITION": 0 } });
    let lu = lu("a.glb", &glb(&json, &octets)).unwrap();
    let cotes = dimensions(&lu);
    assert!((cotes[0] - 1.0).abs() < 1e-6 && (cotes[1] - 0.5).abs() < 1e-4);
}

#[test]
fn glb_aucune_annonce_n_est_crue() {
    for (chemin, valeur) in [
        ("/accessors/0/count", json!(4_000_000_000_u32)),
        ("/accessors/0/count", json!(4)),
        ("/accessors/0/count", json!(u64::MAX)),
        ("/accessors/0/byteOffset", json!(1)),
        ("/accessors/0/byteOffset", json!(u64::MAX)),
        ("/accessors/0/bufferView", json!(9)),
        ("/accessors/0/type", json!("VEC2")),
        ("/accessors/0/componentType", json!(5130)),
        ("/accessors/1/componentType", json!(5126)),
        ("/bufferViews/0/byteStride", json!(1)),
        ("/bufferViews/0/byteStride", json!(u64::MAX)),
        ("/bufferViews/0/byteOffset", json!(u64::MAX)),
        ("/bufferViews/0/buffer", json!(3)),
        ("/bufferViews/1/byteLength", json!(5)),
        ("/bufferViews/1/byteOffset", json!(40)),
        ("/nodes/0/mesh", json!(7)),
        ("/nodes/0/matrix", json!([1, 2, 3])),
        (
            "/meshes/0/primitives/0/attributes",
            json!({ "POSITION": 5 }),
        ),
        ("/meshes/0/primitives/0/indices", json!(5)),
        ("/meshes", json!("rien")),
    ] {
        let lu = lu_avec(chemin, valeur.clone());
        assert_eq!(lu.err(), Some(Echec::Illisible), "{chemin} = {valeur}");
    }
    // Un indice au-delà des sommets de sa primitive ne va pas chercher ceux de la suivante.
    let (json, mut octets) = un_triangle();
    octets[40] = 3;
    let mut deux = json.clone();
    deux["nodes"] = json!([{ "mesh": 0, "children": [1] }, { "mesh": 0 }]);
    assert_eq!(echec("a.glb", &glb(&deux, &octets)), Echec::SansSurface);
}

#[test]
fn glb_tronque_n_importe_ou_dit_illisible() {
    let (json, octets) = un_triangle();
    let entier = glb(&json, &octets);
    // Les deux derniers octets ne servent qu'à l'alignement.
    for fin in 1..entier.len() - 2 {
        assert_eq!(echec("a.glb", &entier[..fin]), Echec::Illisible, "{fin}");
    }
}

#[test]
fn glb_trop_d_objets_est_trop_gros() {
    let noeuds = format!("{{\"nodes\":[{}{{}}]}}", "{},".repeat(600_000));
    let gltf = echec("a.gltf", noeuds.as_bytes());
    assert_eq!(gltf, Echec::TropGros);
}

#[test]
fn glb_compresse_le_dit() {
    let draco = json!({ "KHR_draco_mesh_compression": { "bufferView": 0 } });
    let meshopt = json!({ "EXT_meshopt_compression": { "buffer": 0 } });
    for (chemin, valeur) in [
        ("/meshes/0/primitives/0/extensions", draco),
        ("/bufferViews/0/extensions", meshopt),
    ] {
        assert_eq!(lu_avec(chemin, valeur).err(), Some(Echec::Compresse));
    }
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn en_base64(octets: &[u8]) -> String {
    let mut sortie = String::new();
    for bloc in octets.chunks(3) {
        let n = (0..3).fold(0, |n, i| n << 8 | u32::from(*bloc.get(i).unwrap_or(&0)));
        for i in 0..4 {
            let lettre = BASE64[(n >> (18 - 6 * i) & 63) as usize] as char;
            sortie.push(if i <= bloc.len() { lettre } else { '=' });
        }
    }
    sortie
}

#[test]
fn gltf_lu_seulement_d_un_seul_tenant() {
    let (mut json, octets) = un_triangle();
    let ecrit = format!(
        "data:application/octet-stream;base64,{}",
        en_base64(&octets)
    );
    json["buffers"][0]["uri"] = json!(ecrit);
    let texte = json.to_string();
    // Un « / » protégé, comme certains l'écrivent.
    for texte in [texte.clone(), texte.replace('/', "\\/")] {
        let lu = lu("a.gltf", texte.as_bytes()).unwrap();
        assert_eq!((lu.format, lu.sommets.len()), ("glTF", 3));
    }
    // Un autre fichier ne s'ouvre jamais, même là et bon.
    let dossier = tempfile::tempdir().unwrap();
    std::fs::write(dossier.path().join("a.bin"), &octets).unwrap();
    json["buffers"][0]["uri"] = json!("a.bin");
    let chemin = dossier.path().join("a.gltf");
    std::fs::write(&chemin, json.to_string()).unwrap();
    let lu = lire_modele(&chemin, &jeton());
    assert_eq!(lu.err(), Some(Echec::SansLecteur));
    json["buffers"][0]["uri"] = json!("data:;base64,!!!!");
    let casse = echec("a.gltf", json.to_string().as_bytes());
    assert_eq!(casse, Echec::Illisible);
}
