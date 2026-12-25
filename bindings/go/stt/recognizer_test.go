package stt

import (
	"errors"
	"os"
	"testing"
)

const zeroSum = "0000000000000000000000000000000000000000000000000000000000000000"

// An unreadable model directory is a typed error.
func TestRule165_LoadUnknownModelDirIsAnUnreadableModelError(t *testing.T) {
	_, err := Load("/definitely/not/here", zeroSum, 1)
	if !errors.Is(err, ErrUnreadableModelFile) {
		t.Fatalf("want ErrUnreadableModelFile, got %v", err)
	}
}

// Zero threads is rejected before the model is read.
func TestRule165_LoadRejectsZeroThreads(t *testing.T) {
	_, err := Load("/definitely/not/here", zeroSum, 0)
	if !errors.Is(err, ErrInvalidConfiguration) {
		t.Fatalf("want ErrInvalidConfiguration, got %v", err)
	}
}

// Double Close returns nil; Recognize after Close is ErrClosed.
func TestRule165_ClosedRecognizerAndDoubleClose(t *testing.T) {
	r := &Recognizer{}
	if err := r.Close(); err != nil {
		t.Fatalf("close of an empty recognizer: %v", err)
	}
	if err := r.Close(); err != nil {
		t.Fatalf("second close: %v", err)
	}
	if _, err := r.Recognize(make([]float32, 1600), 16000); !errors.Is(err, ErrClosed) {
		t.Fatalf("want ErrClosed, got %v", err)
	}
}

func loadModel(t *testing.T) *Recognizer {
	t.Helper()
	dir, sum := os.Getenv("DENGJEN_STT_MODEL_DIR"), os.Getenv("DENGJEN_STT_MODEL_SHA256")
	if dir == "" || sum == "" {
		t.Skip("needs DENGJEN_STT_MODEL_DIR and DENGJEN_STT_MODEL_SHA256")
	}
	r, err := Load(dir, sum, 1)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { r.Close() })
	return r
}

// Invalid audio is a typed error.
func TestRule165_InvalidAudioIsTyped(t *testing.T) {
	r := loadModel(t)
	if _, err := r.Recognize(nil, 16000); !errors.Is(err, ErrInvalidAudio) {
		t.Fatalf("empty audio: want ErrInvalidAudio, got %v", err)
	}
	if _, err := r.Recognize(make([]float32, 1600), 0); !errors.Is(err, ErrInvalidAudio) {
		t.Fatalf("zero rate: want ErrInvalidAudio, got %v", err)
	}
}

// Silence recognises without error.
func TestRule165_SilenceRecognizesWithoutError(t *testing.T) {
	r := loadModel(t)
	if _, err := r.Recognize(make([]float32, 16000), 16000); err != nil {
		t.Fatalf("silence: %v", err)
	}
}
