use super::*;

#[test]
fn batch_size_is_unset_by_default() {
    let req = grpc::SynthesisRequest::default();
    assert_eq!(req.batch_size, None);
}
