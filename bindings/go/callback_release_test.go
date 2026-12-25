package dengjen

import (
	"sync"
	"testing"
	"time"
)

func registrySize() int {
	callbackRegistryMu.Lock()
	defer callbackRegistryMu.Unlock()
	return len(callbackRegistry)
}

// waitForEmptyRegistry fails unless every callback registration is released within testTimeout.
func waitForEmptyRegistry(t *testing.T) {
	t.Helper()
	deadline := time.Now().Add(testTimeout)
	for registrySize() != 0 {
		if time.Now().After(deadline) {
			t.Fatalf("%d callback registration(s) still held %s after Close", registrySize(), testTimeout)
		}
		time.Sleep(10 * time.Millisecond)
	}
}

// A Close from a nested request's callback ends only that request without a terminal event;
// the enclosing request still receives its FINISHED.
func TestCloseFromANestedCallbackLeavesTheOuterRequestItsFinished(t *testing.T) {
	v := loadSynthetic(t)
	var once sync.Once
	var last EventType
	var nestedRan bool
	err := v.Speak("Test.", lazyParams(), func(e SynthesisEvent) bool {
		last = e.Type
		once.Do(func() {
			inner := v.Speak("Test.", lazyParams(), func(SynthesisEvent) bool {
				nestedRan = true
				_ = v.Close()
				return true
			})
			requireNilOrClosed(t, "nested Speak", inner)
		})
		return true
	})
	requireNilOrClosed(t, "Speak", err)
	if !nestedRan {
		t.Error("the nested callback did not run")
	}
	if last != EventFinished {
		t.Errorf("last event of the outer request = %d, want FINISHED", last)
	}
	waitForEmptyRegistry(t)
}

// A nested callback that closes the voice and stops must not cost the enclosing request its FINISHED.
func TestCloseFromANestedCallbackThatStopsLeavesTheOuterRequestItsFinished(t *testing.T) {
	v := loadSynthetic(t)
	var once sync.Once
	var last EventType
	var nestedRan bool
	err := v.Speak("Test.", lazyParams(), func(e SynthesisEvent) bool {
		last = e.Type
		once.Do(func() {
			inner := v.Speak("Test.", lazyParams(), func(SynthesisEvent) bool {
				nestedRan = true
				_ = v.Close()
				return false
			})
			requireNilOrClosed(t, "nested Speak", inner)
		})
		return true
	})
	requireNilOrClosed(t, "Speak", err)
	if !nestedRan {
		t.Error("the nested callback did not run")
	}
	if last != EventFinished {
		t.Errorf("last event of the outer request = %d, want FINISHED", last)
	}
	waitForEmptyRegistry(t)
}

// libdengjen sends no terminal event to a request whose own callback closed
// the voice, so the binding releases that registration itself.
func TestRule164_CloseFromOwnCallbackReleasesTheRegistration(t *testing.T) {
	for _, nonblocking := range []bool{false, true} {
		if n := registrySize(); n != 0 {
			t.Fatalf("registry holds %d entries before the test", n)
		}
		v := loadSynthetic(t)
		var once sync.Once
		params := lazyParams()
		params.Nonblocking = nonblocking
		err := v.Speak("Test.", params, func(SynthesisEvent) bool {
			once.Do(func() { _ = v.Close() })
			return true
		})
		requireNilOrClosed(t, "Speak", err)
		waitForEmptyRegistry(t)
	}
}
