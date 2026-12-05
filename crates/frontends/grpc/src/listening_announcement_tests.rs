use super::*;

#[test]
fn listening_announcement_reports_the_given_port() {
    assert_eq!(
        listening_announcement(49314),
        "DENGJEN_GRPC_LISTENING port=49314"
    );
}

#[test]
fn listening_announcement_reports_an_ephemeral_high_port() {
    assert_eq!(
        listening_announcement(65535),
        "DENGJEN_GRPC_LISTENING port=65535"
    );
}
