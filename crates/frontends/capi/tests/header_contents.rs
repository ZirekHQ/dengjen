//! The generated C header declares the ABI version and every exported function.

#[test]
fn rule091_header_declares_the_abi_version_and_every_exported_function() {
    let header = include_str!("../libdengjen.h");
    assert!(header.contains("#define DENGJEN_ABI_VERSION 1"));
    for function in [
        "libdengjenAbiVersion",
        "libdengjenFreeString",
        "libdengjenFreePiperSynthConfig",
        "libdengjenFreeSynthesisEvent",
        "libdengjenLoadVoiceFromConfigPath",
        "libdengjenUnloadDengjenVoice",
        "libdengjenGetAudioInfo",
        "libdengjenGetPiperDefaultSynthConfig",
        "libdengjenSetPiperSynthConfig",
        "libdengjenSetSynthesisParameter",
        "libdengjenGetSynthesisParameter",
        "libdengjenSpeak",
        "libdengjenCancel",
        "libdengjenSpeakToFile",
        "libdengjenSetLogCallback",
    ] {
        let declaration = format!("{function}(");
        assert!(header.contains(&declaration), "{function} is not declared");
    }
}
