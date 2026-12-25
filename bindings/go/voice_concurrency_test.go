package dengjen

import (
	"errors"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
	"testing"
	"time"
)

const (
	testTimeout = 30 * time.Second
	raceRounds  = 8
	longText    = "This is a long sentence that keeps the synthesizer busy. "
)

// raceVoice loads LIBDENGJEN_TEST_PIPER_STD when set (failing if it does not load), otherwise
// the synthetic fixture.
func raceVoice(t *testing.T) *Voice {
	t.Helper()
	if p := os.Getenv("LIBDENGJEN_TEST_PIPER_STD"); p != "" {
		v, err := LoadVoice(p)
		if err != nil {
			t.Fatalf("LIBDENGJEN_TEST_PIPER_STD is set but does not load: %v", err)
		}
		return v
	}
	return loadSynthetic(t)
}

func longSpeech() string { return strings.Repeat(longText, 20) }

// requireNilOrClosed fails unless err is nil or exactly ErrVoiceClosed (never a raw FFIError).
func requireNilOrClosed(t *testing.T, what string, err error) {
	t.Helper()
	if err == nil {
		return
	}
	if err != error(ErrVoiceClosed) {
		t.Errorf("%s: got %v (%T), want nil or ErrVoiceClosed", what, err, err)
	}
}

func within(t *testing.T, what string, fn func()) {
	t.Helper()
	done := make(chan struct{})
	go func() { defer close(done); fn() }()
	select {
	case <-done:
	case <-time.After(testTimeout):
		t.Fatalf("%s did not finish within %s", what, testTimeout)
	}
}

type terminalCounter struct {
	mu    sync.Mutex
	count int
	ch    chan struct{}
}

func newTerminalCounter() *terminalCounter { return &terminalCounter{ch: make(chan struct{}, 16)} }

func (c *terminalCounter) onEvent(e SynthesisEvent) bool {
	if e.Type == EventFinished || e.Type == EventError {
		c.mu.Lock()
		c.count++
		c.mu.Unlock()
		c.ch <- struct{}{}
	}
	return true
}

func (c *terminalCounter) seen() int {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.count
}

// raceClose runs op on one goroutine while the test closes the voice after a varying delay.
func raceClose(t *testing.T, op func(v *Voice)) {
	t.Helper()
	for i := 0; i < raceRounds; i++ {
		v := raceVoice(t)
		opDone := make(chan struct{})
		go func() { defer close(opDone); op(v) }()
		time.Sleep(time.Duration(i) * 3 * time.Millisecond)
		within(t, "Close", func() {
			if err := v.Close(); err != nil {
				t.Errorf("Close returned %v, want nil", err)
			}
		})
		select {
		case <-opDone:
		case <-time.After(testTimeout):
			t.Fatalf("round %d: operation racing Close did not return within %s", i, testTimeout)
		}
	}
}

// Close racing a blocking Speak.
func TestRule153_CloseWhileBlockingSpeakIsRunning(t *testing.T) {
	raceClose(t, func(v *Voice) {
		c := newTerminalCounter()
		params := lazyParams()
		err := v.Speak(longSpeech(), params, c.onEvent)
		requireNilOrClosed(t, "blocking Speak", err)
		if err == nil && c.seen() == 0 {
			t.Error("blocking Speak returned nil without a terminal event")
		}
	})
}

// Close racing a nonblocking Speak.
func TestRule153_CloseWhileNonblockingSpeakIsRunning(t *testing.T) {
	raceClose(t, func(v *Voice) {
		c := newTerminalCounter()
		params := lazyParams()
		params.Nonblocking = true
		err := v.Speak(longSpeech(), params, c.onEvent)
		requireNilOrClosed(t, "nonblocking Speak", err)
		if err != nil {
			if c.seen() != 0 {
				t.Error("terminal event delivered although Speak returned ErrVoiceClosed")
			}
			return
		}
		select {
		case <-c.ch:
		case <-time.After(testTimeout):
			t.Error("no terminal event after nonblocking Speak returned nil")
			return
		}
		time.Sleep(50 * time.Millisecond)
		if got := c.seen(); got != 1 {
			t.Errorf("terminal events = %d, want exactly 1", got)
		}
	})
}

// Close racing SpeakToFile.
func TestRule153_CloseWhileSpeakToFileIsRunning(t *testing.T) {
	dir := t.TempDir()
	raceClose(t, func(v *Voice) {
		_, err := v.SpeakToFile(longSpeech(), lazyParams(), filepath.Join(dir, "out.wav"))
		requireNilOrClosed(t, "SpeakToFile", err)
	})
}

// Close racing Cancel, AudioInfo and SetSynthesisParameter.
func TestRule153_CloseWhileCancelAudioInfoAndSetParameterRun(t *testing.T) {
	raceClose(t, func(v *Voice) {
		for i := 0; i < 200; i++ {
			requireNilOrClosed(t, "Cancel", v.Cancel())
			_, err := v.AudioInfo()
			requireNilOrClosed(t, "AudioInfo", err)
			requireNilOrClosed(t, "SetSynthesisParameter", v.SetSynthesisParameter("noise_scale", 0.5))
			if err == error(ErrVoiceClosed) {
				return
			}
		}
	})
}

// Close from inside the voice's own callback does not deadlock.
func TestRule153_CloseFromInsideBlockingSpeakCallbackReturns(t *testing.T) {
	v := loadSynthetic(t)
	var once sync.Once
	var closeErr error
	within(t, "blocking Speak with Close in callback", func() {
		err := v.Speak("Test.", lazyParams(), func(e SynthesisEvent) bool {
			once.Do(func() { closeErr = v.Close() })
			return true
		})
		requireNilOrClosed(t, "Speak", err)
	})
	if closeErr != nil {
		t.Errorf("Close inside callback returned %v, want nil", closeErr)
	}
	if _, err := v.AudioInfo(); err != error(ErrVoiceClosed) {
		t.Errorf("AudioInfo after in-callback Close = %v, want ErrVoiceClosed", err)
	}
}

// Close from inside a nonblocking Speak callback does not deadlock.
func TestRule153_CloseFromInsideNonblockingSpeakCallbackReturns(t *testing.T) {
	v := loadSynthetic(t)
	closed := make(chan error, 1)
	var once sync.Once
	params := lazyParams()
	params.Nonblocking = true
	err := v.Speak("Test.", params, func(e SynthesisEvent) bool {
		once.Do(func() { closed <- v.Close() })
		return true
	})
	if err != nil {
		t.Fatalf("Speak failed: %v", err)
	}
	select {
	case err := <-closed:
		if err != nil {
			t.Errorf("Close inside callback returned %v, want nil", err)
		}
	case <-time.After(testTimeout):
		t.Fatalf("Close inside nonblocking callback did not return within %s", testTimeout)
	}
}

func TestSecondCloseReturnsWhileTheFirstStillWaits(t *testing.T) {
	v := loadSynthetic(t)
	entered := make(chan struct{})
	release := make(chan struct{})
	var once sync.Once
	spoken := make(chan error, 1)
	go func() {
		spoken <- v.Speak("a", lazyParams(), func(SynthesisEvent) bool {
			once.Do(func() { close(entered); <-release })
			return true
		})
	}()
	select {
	case <-entered:
	case err := <-spoken:
		t.Fatalf("Speak ended before its first event: %v", err)
	case <-time.After(testTimeout):
		t.Fatalf("no event within %s", testTimeout)
	}
	closed := make(chan error, 1)
	go func() { closed <- v.Close() }()
	within(t, "first Close to take the voice", func() {
		for v.isOpen() {
			time.Sleep(time.Millisecond)
		}
	})
	within(t, "second Close", func() {
		if err := v.Close(); err != nil {
			t.Errorf("second Close: %v", err)
		}
	})
	select {
	case err := <-closed:
		t.Fatalf("first Close returned while its callback was running: %v", err)
	default:
	}
	close(release)
	within(t, "first Close and Speak", func() {
		if err := <-closed; err != nil {
			t.Errorf("first Close: %v", err)
		}
		if err := <-spoken; err != nil {
			t.Errorf("Speak: %v", err)
		}
	})
}

// After Close every method returns exactly ErrVoiceClosed (Code -2); double Close is nil.
func TestRule153_EveryMethodAfterCloseReturnsErrVoiceClosed(t *testing.T) {
	v := loadSynthetic(t)
	cfg, err := v.PiperDefaultSynthConfig()
	if err != nil {
		t.Fatalf("PiperDefaultSynthConfig failed: %v", err)
	}
	if err := v.Close(); err != nil {
		t.Fatalf("Close: %v", err)
	}
	if err := v.Close(); err != nil {
		t.Fatalf("second Close: %v", err)
	}
	if ErrVoiceClosed.Code != -2 {
		t.Fatalf("ErrVoiceClosed.Code = %d, want -2", ErrVoiceClosed.Code)
	}
	calls := map[string]func() error{
		"AudioInfo":               func() error { _, e := v.AudioInfo(); return e },
		"SpeakToFile":             func() error { _, e := v.SpeakToFile("a", lazyParams(), filepath.Join(t.TempDir(), "x.wav")); return e },
		"Speak":                   func() error { return v.Speak("a", lazyParams(), func(SynthesisEvent) bool { return true }) },
		"Cancel":                  v.Cancel,
		"PiperDefaultSynthConfig": func() error { _, e := v.PiperDefaultSynthConfig(); return e },
		"SetPiperSynthConfig":     func() error { return v.SetPiperSynthConfig(cfg) },
		"SetSynthesisParameter":   func() error { return v.SetSynthesisParameter("noise_scale", 0.5) },
		"SynthesisParameter":      func() error { _, _, e := v.SynthesisParameter("noise_scale"); return e },
	}
	for name, call := range calls {
		if got := call(); got != error(ErrVoiceClosed) {
			t.Errorf("%s after Close = %v, want ErrVoiceClosed", name, got)
		}
	}
}

// Real realtime voice, Close racing a nonblocking realtime Speak.
func TestRule153_CloseWhileRealtimeSpeakIsRunning(t *testing.T) {
	path := os.Getenv("LIBDENGJEN_TEST_PIPER_RT")
	if path == "" {
		t.Skip("needs LIBDENGJEN_TEST_PIPER_RT")
	}
	for i := 0; i < raceRounds; i++ {
		v, err := LoadVoice(path)
		if err != nil {
			t.Fatalf("LIBDENGJEN_TEST_PIPER_RT is set but does not load: %v", err)
		}
		c := newTerminalCounter()
		params := SynthesisParams{Mode: SynthModeRealtime, Rate: 10, Volume: 100, Pitch: 50, Nonblocking: true}
		err = v.Speak(longSpeech(), params, c.onEvent)
		requireNilOrClosed(t, "realtime Speak", err)
		time.Sleep(time.Duration(i) * 5 * time.Millisecond)
		within(t, "Close", func() { _ = v.Close() })
		if err != nil {
			continue
		}
		select {
		case <-c.ch:
		case <-time.After(testTimeout):
			t.Fatalf("round %d: no terminal event after Close", i)
		}
	}
}

//go:noinline
func growStack(depth int) byte {
	var pad [8192]byte
	pad[depth%len(pad)] = byte(depth)
	if depth == 0 {
		return pad[0]
	}
	return growStack(depth-1) + pad[depth%len(pad)]
}

func checkVoiceInfoAndParameters(v *Voice, errs chan<- error) {
	growStack(64)
	if info, err := v.AudioInfo(); err != nil || info.SampleRate != 22050 {
		errs <- errors.Join(err, errors.New("AudioInfo mismatch"))
	}
	runtime.GC()
	growStack(128)
	if err := v.SetSynthesisParameter("noise_scale", 0.5); err != nil {
		errs <- err
	}
	growStack(64)
	if _, ok, err := v.SynthesisParameter("noise_scale"); err != nil || !ok {
		errs <- errors.Join(err, errors.New("SynthesisParameter not found"))
	}
	runtime.GC()
}

func checkVoiceSpeakAndClose(v *Voice, errs chan<- error) {
	total := 0
	err := v.Speak("Test.", lazyParams(), func(e SynthesisEvent) bool { total += len(e.Data); return true })
	growStack(128)
	if err != nil || total != 16000 {
		errs <- errors.Join(err, errors.New("Speak byte count mismatch"))
	}
	growStack(64)
	if err := v.Cancel(); err != nil {
		errs <- err
	}
	runtime.GC()
	if err := v.Close(); err != nil {
		errs <- err
	}
	growStack(64)
	if _, err := v.AudioInfo(); err != error(ErrVoiceClosed) {
		errs <- errors.Join(err, errors.New("want ErrVoiceClosed"))
	}
}

func stressVoices(cfgPath string, iterations int, errs chan<- error) {
	for i := 0; i < iterations; i++ {
		v, err := LoadVoice(cfgPath)
		if err != nil {
			errs <- err
			return
		}
		checkVoiceInfoAndParameters(v, errs)
		checkVoiceSpeakAndClose(v, errs)
	}
}

// Native handles are never held in Go pointer-typed values; stack growth and GC are safe.
func TestRule153_StressStackGrowthAndGCWithManyVoices(t *testing.T) {
	const goroutines, iterations = 16, 3
	cfgPath := syntheticPiperConfigPath(t)
	var wg sync.WaitGroup
	errs := make(chan error, goroutines*iterations*8)
	for g := 0; g < goroutines; g++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			stressVoices(cfgPath, iterations, errs)
		}()
	}
	done := make(chan struct{})
	go func() { wg.Wait(); close(done) }()
	select {
	case <-done:
	case <-time.After(2 * time.Minute):
		t.Fatal("stress test did not finish within 2m")
	}
	close(errs)
	for err := range errs {
		t.Error(err)
	}
}
