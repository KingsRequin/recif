use super::*;

#[test]
fn le_role_d_un_disque_se_lit_sans_casse() {
    let r = Reglages {
        roles_disques: [('E', "Données".to_owned())].into(),
        ..Reglages::default()
    };
    assert_eq!(r.role_du_disque('e'), Some("Données"));
    assert_eq!(r.role_du_disque('Q'), None);
}
