package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.catchThrowable;

import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.Executor;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;

/** Calls that race a close, and a close made from the voice's own handler. */
@Tag("deviation")
class VoiceLifecycleDeviationIntegrationTest {
  private static final Executor OWN_THREAD = task -> Thread.ofPlatform().daemon().start(task);

  private static boolean isClosedVoiceError(Throwable t) {
    return t instanceof DengjenException e
        && e.errorCode() == ErrorCode.INVALID_HANDLE
        && "voice is closed".equals(e.getMessage());
  }

  private static boolean awaitLatch(CountDownLatch latch) {
    try {
      return latch.await(20, TimeUnit.SECONDS);
    } catch (InterruptedException e) {
      Thread.currentThread().interrupt();
      return false;
    }
  }

  private void raceCloseAgainstSpeak(Voice voice, SynthesisParams params) throws Exception {
    AtomicReference<Throwable> unexpected = new AtomicReference<>();
    AtomicBoolean running = new AtomicBoolean(true);
    CountDownLatch inCallback = new CountDownLatch(1);
    CountDownLatch voiceClosing = new CountDownLatch(1);
    SynthesisEventHandler gated =
        event -> {
          inCallback.countDown();
          return awaitLatch(voiceClosing);
        };
    CompletableFuture<Void> speaker =
        CompletableFuture.runAsync(
            () -> {
              while (running.get()) {
                try {
                  voice.speak("Hello world. Hello again world.", params, gated);
                } catch (Throwable t) {
                  if (!isClosedVoiceError(t)) {
                    unexpected.set(t);
                  }
                  return;
                }
              }
            },
            OWN_THREAD);
    try {
      assertThat(inCallback.await(20, TimeUnit.SECONDS)).as("a request is active").isTrue();
      CompletableFuture<Void> closer = CompletableFuture.runAsync(voice::close, OWN_THREAD);
      long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(20);
      assertThat(
              isClosedVoiceError(
                  catchThrowable(() -> {
                    while (System.nanoTime() < deadline) {
                      voice.getAudioInfo();
                    }
                  })))
          .as("the voice reports closed while a request is active")
          .isTrue();
      voiceClosing.countDown();
      closer.get(20, TimeUnit.SECONDS);
    } finally {
      voiceClosing.countDown();
      running.set(false);
    }
    speaker.get(30, TimeUnit.SECONDS);
    assertThat(unexpected.get()).as("speak either completes or throws 'voice is closed'").isNull();
  }

  @Test
  @Timeout(90)
  void rule154_closeWhileAnotherThreadSpeaksBlockingNeverCrashesAndCloseReturns() throws Exception {
    raceCloseAgainstSpeak(
        TestFixtures.loadStd(), new SynthesisParams(SynthesisMode.LAZY, 50, 50, 50, 0, false));
  }

  @Test
  @Timeout(90)
  void rule154_closeWhileAnotherThreadSpeaksNonblockingNeverCrashesAndCloseReturns()
      throws Exception {
    raceCloseAgainstSpeak(
        TestFixtures.loadStd(), new SynthesisParams(SynthesisMode.LAZY, 50, 50, 50, 0, true));
  }

  @Test
  @Timeout(90)
  void rule154_closeWhileAnotherThreadSpeaksRealtimeNeverCrashesAndCloseReturns() throws Exception {
    raceCloseAgainstSpeak(
        TestFixtures.loadRt(), new SynthesisParams(SynthesisMode.REALTIME, 50, 50, 50, 0, false));
  }

  @Test
  @Timeout(60)
  void rule166_closingTheVoiceFromInsideItsOwnCallbackStillReleasesTheRegistration()
      throws Exception {
    try (Capture probe = new Capture()) {
      Voice voice = TestFixtures.loadStd();
      CompletableFuture<Throwable> outcome =
          CompletableFuture.supplyAsync(() -> {
            try {
              voice.speak(
                  "Hello world.",
                  new SynthesisParams(SynthesisMode.LAZY, 50, 50, 50, 0, false),
                  e -> {
                    voice.close();
                    return true;
                  });
              return null;
            } catch (Throwable t) {
              return t;
            }
          });
      try {
        assertThat(outcome.get(30, TimeUnit.SECONDS)).isNull();
      } catch (TimeoutException | ExecutionException e) {
        throw new AssertionError("speak did not return after closing from its own callback", e);
      }
      assertThat(probe.releases.get()).as("registration released exactly once").isEqualTo(1);
    }
  }
}
