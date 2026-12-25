package dengjen

/*
#include "libdengjen.h"
*/
import "C"
import (
	"bytes"
	"math"
	"runtime"
	"sync"
	"sync/atomic"
	"unsafe"
)

// EventType is the kind of a synthesis event.
type EventType int32

const (
	EventSpeech   EventType = C.SYNTH_EVENT_SPEECH
	EventFinished EventType = C.SYNTH_EVENT_FINISHED
	EventError    EventType = C.SYNTH_EVENT_ERROR
)

// SynthesisEvent is one event of a Speak request: PCM bytes in Data for EventSpeech, the
// failure in Err for EventError.
type SynthesisEvent struct {
	Type EventType
	Data []byte
	Err  error
}

// callbackToken is the user_data libdengjen hands back with each event. It is pinned while
// registered, so its address stays valid in C.
type callbackToken struct{ id uint64 }

var callbackSeq atomic.Uint64

// callbackEntry is one registered request. It keeps its voice reachable until the registration
// is released, so the voice's finalizer never runs while the request can still send events.
type callbackEntry struct {
	fn     func(SynthesisEvent) bool
	voice  *Voice
	pinner runtime.Pinner
}

var (
	callbackRegistryMu sync.Mutex
	callbackRegistry   = map[*callbackToken]*callbackEntry{}
)

func registerCallback(fn func(SynthesisEvent) bool) *callbackToken {
	return registerVoiceCallback(nil, fn)
}

func registerVoiceCallback(v *Voice, fn func(SynthesisEvent) bool) *callbackToken {
	token := &callbackToken{id: callbackSeq.Add(1)}
	entry := &callbackEntry{fn: fn, voice: v}
	entry.pinner.Pin(token)

	callbackRegistryMu.Lock()
	callbackRegistry[token] = entry
	callbackRegistryMu.Unlock()
	return token
}

// releaseCallback removes a registration; releasing one that is already gone does nothing.
func releaseCallback(token *callbackToken) {
	callbackRegistryMu.Lock()
	entry, ok := callbackRegistry[token]
	delete(callbackRegistry, token)
	callbackRegistryMu.Unlock()
	if !ok {
		return
	}
	entry.pinner.Unpin()
	if testCallbackDataReleased != nil {
		testCallbackDataReleased()
	}
}

var testCallbackDataReleased func()

func lookupCallback(token *callbackToken) *callbackEntry {
	callbackRegistryMu.Lock()
	defer callbackRegistryMu.Unlock()
	return callbackRegistry[token]
}

// invokeCallback reports false (stop) when the user callback panics, so the
// panic never unwinds across the Rust frames above.
func invokeCallback(fn func(SynthesisEvent) bool, ev SynthesisEvent) (wantsMore bool) {
	defer func() {
		if recover() != nil {
			wantsMore = false
		}
	}()
	return fn(ev)
}

// deliver hands ev to the registered handler. An event whose registration is already gone
// answers continue.
func deliver(entry *callbackEntry, ev SynthesisEvent) bool {
	if entry == nil || entry.fn == nil {
		return true
	}
	return invokeCallback(entry.fn, ev)
}

// isTerminal reports whether ev is the last event of its request.
func isTerminal(t EventType) bool { return t == EventFinished || t == EventError }

func (e *callbackEntry) voiceIsOpen() bool {
	return e != nil && e.voice != nil && e.voice.isOpen()
}

// closedByOwnCallback reports whether the voice, open before this delivery, was closed on this
// thread during it. libdengjen then sends this request no further event, terminal ones included.
// Only the innermost delivery of a Close gets true: enclosing requests still get theirs.
func (e *callbackEntry) closedByOwnCallback(wasOpen bool, thread uintptr) bool {
	return wasOpen && e.voice.takeCloseOn(thread)
}

// chunkLen returns a speech chunk's length as a slice length. It reports false for an empty
// chunk and for one longer than a Go slice can hold.
func chunkLen(n int64) (int, bool) {
	if n <= 0 || uint64(n) > math.MaxInt {
		return 0, false
	}
	return int(n), true
}

func goEvent(event C.struct_SynthesisEvent) SynthesisEvent {
	ev := SynthesisEvent{Type: EventType(event.event_type)}
	switch ev.Type {
	case EventSpeech:
		if n, ok := chunkLen(int64(event.len)); ok {
			ev.Data = bytes.Clone(unsafe.Slice((*byte)(unsafe.Pointer(event.data)), n))
		}
	case EventError:
		if event.error_ptr != nil {
			ev.Err = &FFIError{Code: int32(event.error_ptr.code), Message: C.GoString(event.error_ptr.message)}
		}
	}
	return ev
}

// goDengjenSpeechCallback receives every event of a Speak request. The registration is removed
// on a terminal event, a stop, a panic, or a Close of the voice from this callback;
// it returns 1 to stop synthesis.
//
//export goDengjenSpeechCallback
func goDengjenSpeechCallback(event C.struct_SynthesisEvent, userData unsafe.Pointer) C.uint8_t {
	token := (*callbackToken)(userData)
	ev := goEvent(event)
	C.libdengjenFreeSynthesisEvent(event)

	entry, thread := lookupCallback(token), currentThread()
	wasOpen := entry.voiceIsOpen()
	wantsMore := deliver(entry, ev)
	// Evaluated on every delivery: a Close left untaken would pass to an enclosing request.
	closed := entry.closedByOwnCallback(wasOpen, thread)
	if isTerminal(ev.Type) || !wantsMore || closed {
		releaseCallback(token)
	}
	if wantsMore {
		return 0
	}
	return 1
}
