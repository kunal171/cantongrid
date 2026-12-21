use super::*;
#[test]
fn client_contracts_keep_exact_values_nullability_and_revision_identity() {
    let text = include_str!("../../assets/poc/models.json");
    let catalog = Catalog::parse(text).unwrap();
    let ts = catalog.typescript().unwrap();
    let gql = catalog.graphql_schema().unwrap();
    assert!(ts.contains("readonly quantityLot: string;"));
    assert!(ts.contains("readonly outcome: boolean | null;"));
    assert!(gql.contains("quantityLot: String!"));
    assert!(gql.contains("outcome: Boolean\n"));
    assert!(!gql.contains("Float"));
    let changed = Catalog::parse(&text.replace("\"revision\": 1", "\"revision\": 2")).unwrap();
    assert_ne!(
        catalog.models()[0].api_name().unwrap(),
        changed.models()[0].api_name().unwrap()
    );
}
