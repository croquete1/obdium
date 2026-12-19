use obdium::iupr::{collect_can_iupr_observations, parse_can_iupr, IuprError, IuprInfoType};

#[test]
fn public_api_preserves_explicit_no_data_without_inventing_ecus() {
    assert_eq!(
        parse_can_iupr("NO DATA", IuprInfoType::Info08),
        Err(IuprError::NoData)
    );

    let report = collect_can_iupr_observations("NO DATA", "NO DATA").unwrap();
    assert!(report.info08_adapter_no_data);
    assert!(report.info0b_adapter_no_data);
    assert!(report.ecus.is_empty());

    let projected = report.historical_profiles().unwrap();
    assert!(projected.info08_adapter_no_data);
    assert!(projected.info0b_adapter_no_data);
    assert!(projected.ecus.is_empty());
}
