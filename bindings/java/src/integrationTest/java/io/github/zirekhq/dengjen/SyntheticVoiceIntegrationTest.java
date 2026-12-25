package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatCode;
import static org.assertj.core.api.Assertions.assertThatThrownBy;
import static org.assertj.core.api.Assertions.catchThrowable;
import static org.assertj.core.api.Assertions.within;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Optional;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class SyntheticVoiceIntegrationTest {
  @Test
  void loadReportsAnErrorForAMissingConfigPath() {
    assertThatThrownBy(() -> Voice.load("/nonexistent-dengjen-java-binding-test.json"))
        .isInstanceOf(DengjenException.class);
  }

  @Test
  void loadAudioInfoAndClose(@TempDir Path tempDir) {
    Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString());
    AudioInfo info = voice.getAudioInfo();
    assertThat(info.sampleRate()).isEqualTo(22050);
    assertThat(info.numChannels()).isEqualTo(1);

    voice.close();
    assertThatCode(voice::close).as("close must be idempotent").doesNotThrowAnyException();
  }

  @Test
  void synthConfigRoundTrip(@TempDir Path tempDir) {
    try (Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString())) {
      PiperSynthConfig cfg = voice.getDefaultSynthConfig();
      assertThat(cfg.noiseScale()).isCloseTo(0.667f, within(0.0001f));

      voice.setSynthConfig(
          new PiperSynthConfig(cfg.speaker(), 2.0f, cfg.noiseScale(), cfg.noiseW()));

      voice.setSynthesisParameter("noise_scale", 0.5f);
      Optional<Float> value = voice.getSynthesisParameter("noise_scale");
      assertThat(value).isPresent();
      assertThat(value.get()).isCloseTo(0.5f, within(0.0001f));

      assertThat(voice.getSynthesisParameter("no_such_key")).isEmpty();
    }
  }

  @Test
  void speakToFileWritesAWavFile(@TempDir Path tempDir) throws IOException {
    try (Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString())) {
      Path outPath = tempDir.resolve("output.wav");
      SynthesisParams params = new SynthesisParams(SynthesisMode.LAZY, 10, 100, 50, 0);
      boolean wrote = voice.speakToFile("Test.", params, outPath.toString());
      assertThat(wrote).isTrue();

      byte[] data = Files.readAllBytes(outPath);

      assertThat(data).hasSize(44 + 8000 * 2);
    }
  }

  @Test
  void speakLazyModeDeliversSpeechThenFinished(@TempDir Path tempDir) {
    try (Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString())) {
      List<EventType> events = new ArrayList<>();
      int[] totalBytes = {0};
      SynthesisParams params = new SynthesisParams(SynthesisMode.LAZY, 10, 100, 50, 0);
      voice.speak(
          "Test.",
          params,
          event -> {
            events.add(event.type());
            totalBytes[0] += event.data().length;
            assertThat(event.error()).isNull();
            return true;
          });
      assertThat(events).isNotEmpty();
      assertThat(events).last().isEqualTo(EventType.FINISHED);
      assertThat(totalBytes[0]).isEqualTo(8000 * 2);
    }
  }

  @Test
  void speakHandlerReturningFalseStopsEarly(@TempDir Path tempDir) {
    try (Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString())) {
      int[] calls = {0};
      SynthesisParams params = new SynthesisParams(SynthesisMode.LAZY, 10, 100, 50, 0);
      voice.speak(
          "Test.",
          params,
          event -> {
            calls[0]++;
            return false;
          });
      assertThat(calls[0]).isEqualTo(1);
    }
  }

  @Test
  void blockingSpeakWhoseHandlerClosesTheVoiceReleasesTheCallRegistration(@TempDir Path tempDir) {
    Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString());
    int[] releases = {0};
    Runnable prevHook = SpeakTrampoline.testCallReleased.get();
    SpeakTrampoline.testCallReleased.set(() -> releases[0]++);
    try {
      SynthesisParams params = new SynthesisParams(SynthesisMode.LAZY, 10, 100, 50, 0);
      voice.speak(
          "Test.",
          params,
          event -> {
            voice.close();
            return true;
          });
    } finally {
      SpeakTrampoline.testCallReleased.set(prevHook);
      voice.close();
    }
    assertThat(releases[0]).isEqualTo(1);
  }

  @Test
  void nonblockingSpeakWhoseHandlerClosesTheVoiceReleasesTheCallRegistration(@TempDir Path tempDir)
      throws InterruptedException {
    Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString());
    CountDownLatch released = new CountDownLatch(1);
    Runnable prevHook = SpeakTrampoline.testCallReleased.get();
    SpeakTrampoline.testCallReleased.set(released::countDown);
    try {
      SynthesisParams params = new SynthesisParams(SynthesisMode.LAZY, 10, 100, 50, 0, true);
      voice.speak(
          "Test.",
          params,
          event -> {
            voice.close();
            return true;
          });
      assertThat(released.await(10, TimeUnit.SECONDS)).isTrue();
    } finally {
      SpeakTrampoline.testCallReleased.set(prevHook);
      voice.close();
    }
  }

  @Test
  void closingTheVoiceFromANestedCallStillFinishesTheOuterCall(@TempDir Path tempDir) {
    Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString());
    SynthesisParams params = new SynthesisParams(SynthesisMode.LAZY, 10, 100, 50, 0);
    List<EventType> outer = new ArrayList<>();
    try {
      voice.speak(
          "Test.",
          params,
          event -> {
            outer.add(event.type());
            if (event.type() == EventType.SPEECH) {
              voice.speak(
                  "Test.",
                  params,
                  nested -> {
                    voice.close();
                    return true;
                  });
            }
            return true;
          });
    } finally {
      voice.close();
    }
    assertThat(outer).containsExactly(EventType.SPEECH, EventType.FINISHED);
  }

  @Test
  void closingTheVoiceFromACallbackStillFinishesAnotherThreadsRequest(@TempDir Path tempDir)
      throws Exception {
    Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString());
    SynthesisParams params = new SynthesisParams(SynthesisMode.LAZY, 10, 100, 50, 0);
    CountDownLatch inOtherHandler = new CountDownLatch(1);
    CountDownLatch closed = new CountDownLatch(1);
    List<EventType> other = new ArrayList<>();
    FutureTask<Void> speaker =
        new FutureTask<>(
            () ->
                voice.speak(
                    "Test.",
                    params,
                    event -> {
                      other.add(event.type());
                      inOtherHandler.countDown();
                      awaitUninterrupted(closed);
                      return true;
                    }),
            null);
    new Thread(speaker).start();
    assertThat(inOtherHandler.await(10, TimeUnit.SECONDS)).isTrue();

    voice.speak(
        "Test.",
        params,
        event -> {
          voice.close();
          return true;
        });
    closed.countDown();
    speaker.get(10, TimeUnit.SECONDS);

    assertThat(other).containsExactly(EventType.SPEECH, EventType.FINISHED);
  }

  private static void awaitUninterrupted(CountDownLatch latch) {
    try {
      assertThat(latch.await(10, TimeUnit.SECONDS)).isTrue();
    } catch (InterruptedException e) {
      Thread.currentThread().interrupt();
      throw new AssertionError("interrupted while waiting", e);
    }
  }

  @Test
  void aHandlerThrowableThatIsNoExceptionIsWrappedToo(@TempDir Path tempDir) {
    Throwable thrown = new Throwable("boom");
    SynthesisParams params = new SynthesisParams(SynthesisMode.LAZY, 10, 100, 50, 0);
    try (Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString())) {
      SynthesisEventHandler handler = event -> sneakyThrow(thrown);
      assertThatThrownBy(() -> voice.speak("Test.", params, handler))
          .isInstanceOf(DengjenException.class)
          .hasCause(thrown);
    }
  }

  private static <T extends Throwable> boolean sneakyThrow(Throwable failure) throws T {
    throw (T) failure;
  }

  @Test
  void handlerCanUseTheVoiceWhileAnotherThreadClosesIt(@TempDir Path tempDir)
      throws InterruptedException {
    Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString());
    SynthesisParams params = new SynthesisParams(SynthesisMode.LAZY, 10, 100, 50, 0);
    CountDownLatch inHandler = new CountDownLatch(1);
    AtomicReference<Throwable> handlerFailure = new AtomicReference<>();
    FutureTask<Void> speaker =
        new FutureTask<>(
            () ->
                voice.speak(
                    "Test.",
                    params,
                    event -> {
                      inHandler.countDown();
                      handlerFailure.set(
                          catchThrowable(() -> {
                            while (true) {
                              voice.getAudioInfo();
                            }
                          }));
                      return false;
                    }),
            null);
    FutureTask<Void> closer = new FutureTask<>(voice::close, null);

    startDaemon(speaker);
    assertThat(inHandler.await(10, TimeUnit.SECONDS)).isTrue();
    startDaemon(closer);

    assertThatCode(() -> closer.get(10, TimeUnit.SECONDS))
        .as("close() failed or deadlocked with a running handler")
        .doesNotThrowAnyException();
    assertThatCode(() -> speaker.get(10, TimeUnit.SECONDS))
        .as("speak() failed or deadlocked with close()")
        .doesNotThrowAnyException();
    assertThat(handlerFailure.get()).isInstanceOf(DengjenException.class);
  }

  private static void startDaemon(Runnable task) {
    Thread thread = new Thread(task);
    thread.setDaemon(true);
    thread.start();
  }

  @Test
  void speakHandlerReturningFalseReleasesTheCallRegistration(@TempDir Path tempDir) {
    try (Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString())) {
      boolean[] released = {false};
      Runnable prevHook = SpeakTrampoline.testCallReleased.get();
      SpeakTrampoline.testCallReleased.set(() -> released[0] = true);
      try {
        SynthesisParams params = new SynthesisParams(SynthesisMode.LAZY, 10, 100, 50, 0);
        voice.speak("Test.", params, event -> false);
      } finally {
        SpeakTrampoline.testCallReleased.set(prevHook);
      }
      assertThat(released[0])
          .as(
              "the registry entry for an early-stopped speak() call was never released, leaking the handler")
          .isTrue();
    }
  }

  @Test
  void speakHandlerThrowingAnErrorDoesNotCrossTheNativeBoundaryAndReleasesTheRegistration(
      @TempDir Path tempDir) {
    try (Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString())) {
      boolean[] released = {false};
      Runnable prevHook = SpeakTrampoline.testCallReleased.get();
      SpeakTrampoline.testCallReleased.set(() -> released[0] = true);
      try {
        SynthesisParams params = new SynthesisParams(SynthesisMode.LAZY, 10, 100, 50, 0);

        assertThatThrownBy(() ->
                voice.speak(
                    "Test.",
                    params,
                    event -> {
                      throw new AssertionError("boom");
                    }))
            .isExactlyInstanceOf(AssertionError.class)
            .hasMessage("boom");
      } finally {
        SpeakTrampoline.testCallReleased.set(prevHook);
      }
      assertThat(released[0])
          .as("the registry entry for a call whose handler threw an Error was never released")
          .isTrue();
    }
  }

  @Test
  void speakReleasesTheCallRegistrationWhenMarshallingThrows(@TempDir Path tempDir) {
    try (Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString())) {
      int[] releases = {0};
      Runnable prevHook = SpeakTrampoline.testCallReleased.get();
      SpeakTrampoline.testCallReleased.set(() -> releases[0]++);
      try {
        SynthesisParams params = new SynthesisParams(SynthesisMode.LAZY, 10, 100, 50, 0);

        assertThatThrownBy(() -> voice.speak(null, params, event -> true))
            .isInstanceOf(NullPointerException.class);
      } finally {
        SpeakTrampoline.testCallReleased.set(prevHook);
      }
      assertThat(releases[0])
          .as(
              "a speak() call that threw before reaching the downcall left its handler pinned in the registry")
          .isEqualTo(1);
    }
  }

  @Test
  void cancelOnAnIdleVoiceIsANoop(@TempDir Path tempDir) {
    try (Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString())) {
      assertThatCode(voice::cancel).doesNotThrowAnyException();
    }
  }

  @Test
  void speakRealtimeModeThenCancelDoesNotDeadlock(@TempDir Path tempDir)
      throws InterruptedException {
    try (Voice voice = Voice.load(TestFixtures.syntheticPiperConfigPath(tempDir).toString())) {
      SynthesisParams params = new SynthesisParams(SynthesisMode.REALTIME, 10, 100, 50, 0, true);
      voice.speak("Test.", params, event -> true);

      Thread canceller = new Thread(voice::cancel);
      canceller.start();
      canceller.join(5000);
      assertThat(canceller.isAlive())
          .as("cancel() did not return within 5s -- possible deadlock")
          .isFalse();
    }
  }
}
