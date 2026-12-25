package dengjen

/*
#include <stdlib.h>
#include "libdengjen.h"
*/
import "C"
import "unsafe"

// SynthConfig is the synthesis configuration of a Piper voice.
type SynthConfig struct {
	Speaker     uint32
	LengthScale float32
	NoiseScale  float32
	NoiseW      float32
}

// PiperDefaultSynthConfig returns the voice's current Piper synthesis configuration.
func (v *Voice) PiperDefaultSynthConfig() (SynthConfig, error) {
	var cfg SynthConfig
	err := v.use(func(ptr *C.struct_DengjenVoice) error {
		var cErr C.struct_ExternError
		cCfg := C.libdengjenGetPiperDefaultSynthConfig(ptr, &cErr)
		if err := checkError(cErr); err != nil {
			return err
		}
		defer C.libdengjenFreePiperSynthConfig(cCfg)
		cfg = SynthConfig{
			Speaker:     uint32(cCfg.speaker),
			LengthScale: float32(cCfg.length_scale),
			NoiseScale:  float32(cCfg.noise_scale),
			NoiseW:      float32(cCfg.noise_w),
		}
		return nil
	})
	return cfg, err
}

// SetPiperSynthConfig replaces the voice's Piper synthesis configuration.
func (v *Voice) SetPiperSynthConfig(cfg SynthConfig) error {
	return v.use(func(ptr *C.struct_DengjenVoice) error {
		cCfg := C.struct_PiperSynthConfig{
			speaker:      C.uint32_t(cfg.Speaker),
			length_scale: C.float(cfg.LengthScale),
			noise_scale:  C.float(cfg.NoiseScale),
			noise_w:      C.float(cfg.NoiseW),
		}
		var cErr C.struct_ExternError
		C.libdengjenSetPiperSynthConfig(ptr, cCfg, &cErr)
		return checkError(cErr)
	})
}

// SetSynthesisParameter sets one named synthesis parameter of the voice.
func (v *Voice) SetSynthesisParameter(key string, value float32) error {
	return v.use(func(ptr *C.struct_DengjenVoice) error {
		cKey := C.CString(key)
		defer C.free(unsafe.Pointer(cKey))
		var cErr C.struct_ExternError
		C.libdengjenSetSynthesisParameter(ptr, C.FfiStr(cKey), C.float(value), &cErr)
		return checkError(cErr)
	})
}

// SynthesisParameter returns one named synthesis parameter; ok is false when the voice has none
// by that name.
func (v *Voice) SynthesisParameter(key string) (value float32, ok bool, err error) {
	err = v.use(func(ptr *C.struct_DengjenVoice) error {
		cKey := C.CString(key)
		defer C.free(unsafe.Pointer(cKey))
		var cValue C.float
		var cErr C.struct_ExternError
		found := C.libdengjenGetSynthesisParameter(ptr, C.FfiStr(cKey), &cValue, &cErr)
		if err := checkError(cErr); err != nil {
			return err
		}
		value, ok = float32(cValue), bool(found)
		return nil
	})
	if err != nil {
		return 0, false, err
	}
	return value, ok, nil
}
