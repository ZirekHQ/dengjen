package dengjen

/*
#include <stdlib.h>
#include "libdengjen.h"

// _cgo_export.h is generated from this preamble, so it cannot be included here; the prototype
// is redeclared with the exact signature instead.
extern uint8_t goDengjenSpeechCallback(struct SynthesisEvent event, void *userData);
*/
import "C"
import "unsafe"

const (
	SynthModeLazy     int32 = C.SYNTH_MODE_LAZY
	SynthModeParallel int32 = C.SYNTH_MODE_PARALLEL
	SynthModeRealtime int32 = C.SYNTH_MODE_REALTIME
	SynthModeBatched  int32 = C.SYNTH_MODE_BATCHED
)

// SynthesisParams controls one synthesis request.
type SynthesisParams struct {
	Mode              int32
	Rate              uint8
	Volume            uint8
	Pitch             uint8
	AppendedSilenceMs uint32
	Nonblocking       bool
}

func boolToUint8(b bool) C.uint8_t {
	if b {
		return 1
	}
	return 0
}

// newCParams allocates the parameter struct in C memory. The caller sets `callback` and
// `user_data` where needed and frees it with C.free once the call returns: libdengjen copies the
// struct, nonblocking calls included.
func newCParams(params SynthesisParams) *C.struct_SynthesisParams {
	cParams := (*C.struct_SynthesisParams)(C.calloc(1, C.sizeof_struct_SynthesisParams))
	cParams.struct_size = C.uint32_t(C.sizeof_struct_SynthesisParams)
	cParams.mode = C.int32_t(params.Mode)
	cParams.rate = C.uint8_t(params.Rate)
	cParams.volume = C.uint8_t(params.Volume)
	cParams.pitch = C.uint8_t(params.Pitch)
	cParams.appended_silence_ms = C.uint32_t(params.AppendedSilenceMs)
	cParams.nonblocking = boolToUint8(params.Nonblocking)
	return cParams
}

// SpeakToFile writes the speech for text to a WAV file at outFilename and reports whether a file
// was written.
func (v *Voice) SpeakToFile(text string, params SynthesisParams, outFilename string) (bool, error) {
	var wrote bool
	err := v.use(func(ptr *C.struct_DengjenVoice) error {
		cText := C.CString(text)
		defer C.free(unsafe.Pointer(cText))
		cOutFilename := C.CString(outFilename)
		defer C.free(unsafe.Pointer(cOutFilename))
		cParams := newCParams(params)
		defer C.free(unsafe.Pointer(cParams))

		var cErr C.struct_ExternError
		result := C.libdengjenSpeakToFile(ptr, C.FfiStr(cText), cParams, C.FfiStr(cOutFilename), &cErr)
		wrote = result != 0
		return checkError(cErr)
	})
	if err != nil {
		return false, err
	}
	return wrote, nil
}

// Speak synthesizes text and delivers its events to onEvent; returning false from onEvent stops
// synthesis. With params.Nonblocking set, Speak does not wait for the events: onEvent runs on
// another thread and may start before Speak returns.
func (v *Voice) Speak(text string, params SynthesisParams, onEvent func(SynthesisEvent) bool) error {
	return v.use(func(ptr *C.struct_DengjenVoice) error {
		cText := C.CString(text)
		defer C.free(unsafe.Pointer(cText))
		cParams := newCParams(params)
		defer C.free(unsafe.Pointer(cParams))

		token := registerVoiceCallback(v, onEvent)
		cParams.callback = C.SpeechSynthesisCallback(C.goDengjenSpeechCallback)
		cParams.user_data = unsafe.Pointer(token)

		var cErr C.struct_ExternError
		C.libdengjenSpeak(ptr, C.FfiStr(cText), cParams, &cErr)
		err := checkError(cErr)
		if err != nil {
			releaseCallback(token)
		}
		return err
	})
}

// Cancel stops the voice's running realtime stream; with none running it does nothing.
func (v *Voice) Cancel() error {
	return v.use(func(ptr *C.struct_DengjenVoice) error {
		var cErr C.struct_ExternError
		C.libdengjenCancel(ptr, &cErr)
		return checkError(cErr)
	})
}
