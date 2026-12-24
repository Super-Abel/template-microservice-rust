use lapin::publisher_confirm::Confirmation;

use crate::messaging::accepted;

#[test]
fn an_ack_is_the_only_confirmation_that_counts() {
    assert!(accepted(&Confirmation::Ack(None)).is_ok());
    assert_eq!(accepted(&Confirmation::Nack(None)).unwrap_err().status, 503);
}

#[test]
fn a_channel_outside_confirm_mode_never_stamps_a_row() {
    assert!(accepted(&Confirmation::NotRequested).is_err());
}
