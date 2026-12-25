package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatCode;
import static org.assertj.core.api.Assertions.assertThatThrownBy;
import static org.awaitility.Awaitility.await;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.time.Duration;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Consumer;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;

/**
 * Handler failures reach a blocking caller, a voice releases every request it still tracks when it
 * closes, an event is freed at most once, and an unreachable voice is unloaded by its cleaner.
 */
@Tag("deviation")
@Timeout(60)
class VoiceRequestReleaseIntegrationTest {
  private static final SynthesisParams BLOCKING =
      new SynthesisParams(SynthesisMode.LAZY, 50, 50, 50, 0, false);
  private static final SynthesisParams NONBLOCKING =
      new SynthesisParams(SynthesisMode.LAZY, 50, 50, 50, 0, true);

  @Test
  void rule166_blockingSpeakRethrowsAHandlerExceptionAsOperationErrorWithItsCause() {
    IllegalStateException boom = new IllegalStateException("boom");
    try (Capture probe = new Capture();
        Voice voice = TestFixtures.loadStd()) {
      assertThatThrownBy(() ->
              voice.speak(
                  "Hello world.",
                  BLOCKING,
                  e -> {
                    throw boom;
                  }))
          .isInstanceOfSatisfying(
              DengjenException.class,
              e -> {
                assertThat(e.errorCode()).isEqualTo(ErrorCode.OPERATION_ERROR);
                assertThat(e.getMessage()).isEqualTo("speak handler failed");
                assertThat(e.getCause()).isSameAs(boom);
              });
      assertThat(probe.releases.get()).as("registration released exactly once").isEqualTo(1);
    }
  }

  @Test
  void rule166_blockingSpeakRethrowsAHandlerErrorUnchanged() {
    AssertionError boom = new AssertionError("boom");
    try (Voice voice = TestFixtures.loadStd()) {
      assertThatThrownBy(() ->
              voice.speak(
                  "Hello world.",
                  BLOCKING,
                  e -> {
                    throw boom;
                  }))
          .isSameAs(boom);
    }
  }

  @Test
  void rule166_nonblockingSpeakReturnsNormallyAndStopsAfterTheHandlerThrows() {
    AtomicInteger calls = new AtomicInteger();
    try (Capture probe = new Capture();
        Voice voice = TestFixtures.loadStd()) {
      assertThatCode(() ->
              voice.speak(
                  "Hello world. Hello again world.",
                  NONBLOCKING,
                  e -> {
                    calls.incrementAndGet();
                    throw new IllegalStateException("boom");
                  }))
          .doesNotThrowAnyException();
      await().atMost(Duration.ofSeconds(30)).until(() -> probe.releases.get() == 1);
      assertThat(calls.get()).as("no event after the handler failed").isEqualTo(1);
    }
  }

  @Test
  void rule154_aHandlerThatHandsCloseToAnotherThreadReleasesItsRegistrationOnce()
      throws InterruptedException {
    AtomicReference<Thread> closer = new AtomicReference<>();
    try (Capture probe = new Capture()) {
      Voice voice = TestFixtures.loadStd();
      voice.speak(
          "Hello world. Hello again world.",
          BLOCKING,
          e -> {
            closer.compareAndSet(null, Thread.ofPlatform().start(voice::close));
            return true;
          });
      closer.get().join(Duration.ofSeconds(30));
      assertThat(closer.get().isAlive()).as("close returned").isFalse();
      assertThat(probe.releases.get()).as("registration released exactly once").isEqualTo(1);
    }
  }

  @Test
  void anEventIsFreedOnceEvenWhenTheFreeItselfFails() {
    AtomicInteger frees = new AtomicInteger();
    Consumer<MemorySegment> failingFree =
        event -> {
          frees.incrementAndGet();
          throw new IllegalStateException("free failed");
        };
    try (Arena arena = Arena.ofConfined();
        Capture probe = new Capture()) {
      SpeakTrampoline trampoline = SpeakTrampoline.create(probe);
      MemorySegment event = arena.allocate(DengjenLayouts.SYNTHESIS_EVENT);
      event.set(ValueLayout.JAVA_INT, DengjenLayouts.SYNTHESIS_EVENT_TYPE_OFFSET, 0);
      assertThat(SpeakTrampoline.invoke(event, trampoline.userData(), failingFree))
          .isEqualTo((byte) 1);
      assertThat(frees.get()).isEqualTo(1);
      assertThat(probe.events).as("the handler never sees an event it cannot own").isEmpty();
      assertThat(probe.releases.get()).isEqualTo(1);
    }
  }

  @Test
  void aVoiceThatBecomesUnreachableIsUnloadedByItsCleaner() {
    Set<Long> unloaded = ConcurrentHashMap.newKeySet();
    Consumer<MemorySegment> previous =
        Voice.testCallUnloaded.getAndSet(handle -> unloaded.add(handle.address()));
    try {
      long handle = loadAndDropVoice();
      await()
          .atMost(Duration.ofSeconds(30))
          .pollInterval(Duration.ofMillis(100))
          .until(() -> {
            System.gc();
            return unloaded.contains(handle);
          });
    } finally {
      Voice.testCallUnloaded.set(previous);
    }
  }

  private static long loadAndDropVoice() {
    return TestFixtures.loadStd().requireOpen().address();
  }
}
