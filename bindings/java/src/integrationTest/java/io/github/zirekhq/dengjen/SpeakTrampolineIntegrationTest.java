package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThat;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.util.ArrayList;
import java.util.List;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;

@Timeout(60)
class SpeakTrampolineIntegrationTest {
  private static MemorySegment event(Arena arena, int type) {
    MemorySegment event = arena.allocate(DengjenLayouts.SYNTHESIS_EVENT);
    event.set(ValueLayout.JAVA_INT, DengjenLayouts.SYNTHESIS_EVENT_TYPE_OFFSET, type);
    event.set(ValueLayout.JAVA_LONG, DengjenLayouts.SYNTHESIS_EVENT_LEN_OFFSET, 0L);
    event.set(
        ValueLayout.ADDRESS,
        DengjenLayouts.SYNTHESIS_EVENT_DATA_OFFSET,
        MemorySegment.ofAddress(1));
    event.set(
        ValueLayout.ADDRESS, DengjenLayouts.SYNTHESIS_EVENT_ERROR_PTR_OFFSET, MemorySegment.NULL);
    return event;
  }

  @Test
  void rule166_eventForARemovedHandlerReturnsStopAndNeverCallsTheHandler() {
    try (Arena arena = Arena.ofConfined();
        Capture capture = new Capture()) {
      SpeakTrampoline trampoline = SpeakTrampoline.create(capture);
      trampoline.release();
      assertThat(SpeakTrampoline.invoke(event(arena, 0), trampoline.userData()))
          .isEqualTo((byte) 1);
      assertThat(capture.events).isEmpty();
      assertThat(capture.releases.get()).isEqualTo(1);
    }
  }

  @Test
  void rule166_unregisteredUserDataReturnsStop() {
    try (Arena arena = Arena.ofConfined()) {
      assertThat(SpeakTrampoline.invoke(event(arena, 1), MemorySegment.ofAddress(Long.MAX_VALUE)))
          .isEqualTo((byte) 1);
    }
  }

  @Test
  void rule166_finishedEventReleasesTheHandlerAndKeepsGoingAsTheHandlerAsked() {
    try (Arena arena = Arena.ofConfined();
        Capture capture = new Capture()) {
      SpeakTrampoline trampoline = SpeakTrampoline.create(capture);
      assertThat(SpeakTrampoline.invoke(event(arena, 1), trampoline.userData()))
          .isEqualTo((byte) 0);
      assertThat(capture.types()).containsExactly(EventType.FINISHED);
      assertThat(capture.releases.get()).isEqualTo(1);
      trampoline.release();
      assertThat(capture.releases.get()).as("release is idempotent").isEqualTo(1);
    }
  }

  @Test
  void rule166_errorEventWithNullErrorPointerIsTerminalAndCarriesNoError() {
    try (Arena arena = Arena.ofConfined();
        Capture capture = new Capture()) {
      SpeakTrampoline trampoline = SpeakTrampoline.create(capture);
      assertThat(SpeakTrampoline.invoke(event(arena, 2), trampoline.userData()))
          .isEqualTo((byte) 0);
      assertThat(capture.types()).containsExactly(EventType.ERROR);
      assertThat(capture.events.getFirst().error()).isNull();
      assertThat(capture.releases.get()).isEqualTo(1);
    }
  }

  @Test
  void rule166_speechEventWithZeroLengthHasEmptyDataAndStaysRegistered() {
    try (Arena arena = Arena.ofConfined();
        Capture capture = new Capture()) {
      SpeakTrampoline trampoline = SpeakTrampoline.create(capture);
      assertThat(SpeakTrampoline.invoke(event(arena, 0), trampoline.userData()))
          .isEqualTo((byte) 0);
      assertThat(capture.events.getFirst().data()).isEmpty();
      assertThat(capture.releases.get()).isZero();
      trampoline.release();
      assertThat(capture.releases.get()).isEqualTo(1);
    }
  }

  @Test
  void rule166_handlerReturningFalseGetsStopAndIsReleased() {
    try (Arena arena = Arena.ofConfined();
        Capture capture = new Capture()) {
      SpeakTrampoline trampoline = SpeakTrampoline.create(e -> false);
      assertThat(SpeakTrampoline.invoke(event(arena, 0), trampoline.userData()))
          .isEqualTo((byte) 1);
      assertThat(capture.releases.get()).isEqualTo(1);
    }
  }

  @Test
  void rule166_handlerThrowingReturnsStopAndIsReleased() {
    try (Arena arena = Arena.ofConfined();
        Capture capture = new Capture()) {
      SpeakTrampoline runtime =
          SpeakTrampoline.create(e -> {
            throw new IllegalStateException("boom");
          });
      assertThat(SpeakTrampoline.invoke(event(arena, 0), runtime.userData())).isEqualTo((byte) 1);
      SpeakTrampoline error =
          SpeakTrampoline.create(e -> {
            throw new AssertionError("boom");
          });
      assertThat(SpeakTrampoline.invoke(event(arena, 0), error.userData())).isEqualTo((byte) 1);
      assertThat(capture.releases.get()).isEqualTo(2);
    }
  }

  @Test
  void rule166_unknownEventTypeReturnsStopAndReleases() {
    try (Arena arena = Arena.ofConfined();
        Capture capture = new Capture()) {
      List<SynthesisEvent> seen = new ArrayList<>();
      SpeakTrampoline trampoline = SpeakTrampoline.create(e -> seen.add(e));
      try {
        assertThat(SpeakTrampoline.invoke(event(arena, 7), trampoline.userData()))
            .isEqualTo((byte) 1);
        assertThat(seen).isEmpty();
        assertThat(capture.releases.get()).as("a decode failure releases the entry").isEqualTo(1);
      } finally {
        trampoline.release();
      }
    }
  }

  @Test
  void rule166_undersizedEventSegmentDegradesToStop() {
    try (Arena arena = Arena.ofConfined()) {
      assertThat(
              SpeakTrampoline.invoke(
                  arena.allocate(1), MemorySegment.ofAddress(Long.MAX_VALUE - 1)))
          .isEqualTo((byte) 1);
    }
  }

  @Test
  void userDataIsTheRegistrationIdAndIdsAreDistinct() {
    SpeakTrampoline a = SpeakTrampoline.create(e -> true);
    SpeakTrampoline b = SpeakTrampoline.create(e -> true);
    try {
      assertThat(a.userData().address()).isPositive().isNotEqualTo(b.userData().address());
    } finally {
      a.release();
      b.release();
    }
  }
}
