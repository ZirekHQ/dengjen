package dengjen

import (
	"math"
	"testing"
)

// An event that arrives after its registration was removed answers continue.
func TestRule164_EventWithNoRegistrationAnswersContinue(t *testing.T) {
	for _, kind := range []EventType{EventSpeech, EventFinished, EventError} {
		if !deliver(nil, SynthesisEvent{Type: kind}) {
			t.Errorf("event %d with no registration answered stop, want continue", kind)
		}
	}
}

// A registered handler's answer is passed through, and a panic answers stop.
func TestRule164_DeliverPassesTheHandlerAnswer(t *testing.T) {
	cases := []struct {
		name string
		fn   func(SynthesisEvent) bool
		want bool
	}{
		{"continue", func(SynthesisEvent) bool { return true }, true},
		{"stop", func(SynthesisEvent) bool { return false }, false},
		{"panic", func(SynthesisEvent) bool { panic("boom") }, false},
	}
	for _, c := range cases {
		if got := deliver(&callbackEntry{fn: c.fn}, SynthesisEvent{Type: EventSpeech}); got != c.want {
			t.Errorf("%s: deliver = %t, want %t", c.name, got, c.want)
		}
	}
}

// A request with no handler runs to its end.
func TestDeliverWithANilHandlerAnswersContinue(t *testing.T) {
	if !deliver(&callbackEntry{}, SynthesisEvent{Type: EventSpeech}) {
		t.Error("a nil handler answered stop, want continue")
	}
}

// FINISHED and ERROR end a request; SPEECH does not.
func TestRule164_OnlyFinishedAndErrorAreTerminal(t *testing.T) {
	want := map[EventType]bool{EventSpeech: false, EventFinished: true, EventError: true}
	for kind, terminal := range want {
		if got := isTerminal(kind); got != terminal {
			t.Errorf("isTerminal(%d) = %t, want %t", kind, got, terminal)
		}
	}
}

// A speech chunk keeps its full length, also above 2 GiB, whenever a Go slice can hold it.
func TestRule164_SpeechChunkKeepsItsFullLength(t *testing.T) {
	type chunkCase struct {
		in     int64
		want   int64
		hasLen bool
	}
	cases := []chunkCase{
		{in: -1, want: 0, hasLen: false},
		{in: 0, want: 0, hasLen: false},
		{in: 1, want: 1, hasLen: true},
		{in: math.MaxInt32, want: math.MaxInt32, hasLen: true},
	}
	if math.MaxInt > math.MaxInt32 {
		cases = append(cases,
			chunkCase{in: math.MaxInt32 + 1, want: math.MaxInt32 + 1, hasLen: true},
			chunkCase{in: 1 << 40, want: 1 << 40, hasLen: true},
		)
	} else {
		cases = append(cases, chunkCase{in: math.MaxInt32 + 1, want: 0, hasLen: false})
	}
	for _, c := range cases {
		got, ok := chunkLen(c.in)
		if int64(got) != c.want || ok != c.hasLen {
			t.Errorf("chunkLen(%d) = (%d, %t), want (%d, %t)", c.in, got, ok, c.want, c.hasLen)
		}
	}
}
