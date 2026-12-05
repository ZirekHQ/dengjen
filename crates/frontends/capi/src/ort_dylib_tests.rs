use super::*;

#[test]
fn a_null_onnxruntime_path_is_a_null_pointer_error() {
    let error = set_ort_dylib_path(None).unwrap_err();

    assert_eq!(error.0, error_codes::NULL_POINTER);
}
