package dengjen

/*
#include <stdint.h>
#include <stdlib.h>
#include "libdengjen.h"

#ifdef _WIN32
#include <windows.h>
static uintptr_t dengjenThreadID(void) { return (uintptr_t)GetCurrentThreadId(); }
#else
#include <pthread.h>
static uintptr_t dengjenThreadID(void) { return (uintptr_t)pthread_self(); }
#endif
*/
import "C"
import (
	"runtime"
	"sync"
	"unsafe"
)

// Voice is a loaded voice. It is safe for concurrent use, and Close may run while other calls
// on it are in progress, including from the voice's own speech callback.
type Voice struct {
	mu     sync.RWMutex
	ptr    *C.struct_DengjenVoice
	closer uintptr // OS thread that ran Close; meaningful once ptr is nil
}

// currentThread identifies the calling OS thread. A goroutine running a callback from
// libdengjen stays on the thread that called it, so a Close inside that callback runs there too.
func currentThread() uintptr { return uintptr(C.dengjenThreadID()) }

// AudioInfo describes the PCM audio a voice produces.
type AudioInfo struct {
	SampleRate  uint32
	NumChannels uint32
	SampleWidth uint32
}

// LoadVoice loads the voice described by the config file at configPath. The voice is unloaded
// by Close, or by the garbage collector if Close is never called.
func LoadVoice(configPath string) (*Voice, error) {
	cPath := C.CString(configPath)
	defer C.free(unsafe.Pointer(cPath))

	var cErr C.struct_ExternError
	ptr := C.libdengjenLoadVoiceFromConfigPath(C.FfiStr(cPath), &cErr)
	if err := checkError(cErr); err != nil {
		return nil, err
	}
	v := &Voice{ptr: ptr}
	runtime.SetFinalizer(v, (*Voice).Close)
	return v, nil
}

// Close unloads the voice; later calls return ErrVoiceClosed. A second Close does nothing and
// does not wait. libdengjen stops the voice's Speak requests at their next chunk and waits for
// calls still running on it; a running SpeakToFile writes its whole file first. In a callback,
// Close does not wait for its own voice, or when waiting would close a cycle of Close calls.
// The Close that unloads deadlocks if a running callback of the voice waits for its goroutine.
// A callback's Close that follows another goroutine's Close does nothing, so its Speak still
// ends with a FINISHED or ERROR event.
func (v *Voice) Close() error {
	v.mu.Lock()
	ptr := v.ptr
	if ptr != nil {
		v.ptr = nil
		v.closer = currentThread()
	}
	v.mu.Unlock()
	if ptr == nil {
		return nil
	}
	runtime.SetFinalizer(v, nil)
	C.libdengjenUnloadDengjenVoice(ptr)
	return nil
}

func (v *Voice) isOpen() bool {
	v.mu.RLock()
	defer v.mu.RUnlock()
	return v.ptr != nil
}

// takeCloseOn reports whether Close ran on the given OS thread and no earlier call has taken it.
func (v *Voice) takeCloseOn(thread uintptr) bool {
	v.mu.Lock()
	defer v.mu.Unlock()
	if v.ptr != nil || v.closer != thread {
		return false
	}
	v.closer = 0
	return true
}

// use runs call with the native handle. The lock covers only the read of the handle, so Close
// never waits on a running call here; libdengjen does that waiting.
func (v *Voice) use(call func(ptr *C.struct_DengjenVoice) error) error {
	v.mu.RLock()
	ptr := v.ptr
	v.mu.RUnlock()
	if ptr == nil {
		return ErrVoiceClosed
	}
	defer runtime.KeepAlive(v)
	return closedIfInvalidHandle(call(ptr))
}

// AudioInfo returns the sample rate, channel count and sample width of the voice's audio.
func (v *Voice) AudioInfo() (AudioInfo, error) {
	var info AudioInfo
	err := v.use(func(ptr *C.struct_DengjenVoice) error {
		var cInfo C.struct_AudioInfo
		var cErr C.struct_ExternError
		C.libdengjenGetAudioInfo(ptr, &cInfo, &cErr)
		if err := checkError(cErr); err != nil {
			return err
		}
		info = AudioInfo{
			SampleRate:  uint32(cInfo.sample_rate),
			NumChannels: uint32(cInfo.num_channels),
			SampleWidth: uint32(cInfo.sample_width),
		}
		return nil
	})
	return info, err
}
