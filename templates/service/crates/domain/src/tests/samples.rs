use crate::{Sample, SampleStatus};

#[test]
fn create_rejects_a_blank_name() {
    assert!(Sample::create("id", "  ").is_err());
}

#[test]
fn rename_bumps_the_version() {
    let mut sample = Sample::create("id", "alpha").unwrap();
    sample.rename("beta", 1).unwrap();
    assert_eq!(sample.name, "beta");
    assert_eq!(sample.version, 2);
}

#[test]
fn activate_is_one_way() {
    let mut sample = Sample::create("id", "alpha").unwrap();
    sample.activate().unwrap();
    assert_eq!(sample.status, SampleStatus::Active);
    assert!(sample.activate().is_err());
}
