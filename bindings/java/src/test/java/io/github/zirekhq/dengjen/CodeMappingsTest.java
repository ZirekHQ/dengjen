package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

import java.util.Map;
import org.junit.jupiter.api.Test;

class CodeMappingsTest {
  @Test
  void errorCodesCarryTheNativeNumbers() {
    Map<ErrorCode, Integer> expected =
        Map.ofEntries(
            Map.entry(ErrorCode.PANIC, -1),
            Map.entry(ErrorCode.INVALID_HANDLE, -1000),
            Map.entry(ErrorCode.INVALID_SYNTHESIS_MODE, 16),
            Map.entry(ErrorCode.FAILED_TO_LOAD_RESOURCE, 17),
            Map.entry(ErrorCode.PHONEMIZATION_ERROR, 18),
            Map.entry(ErrorCode.OPERATION_ERROR, 19),
            Map.entry(ErrorCode.INVALID_UTF8_SEQUENCE, 20),
            Map.entry(ErrorCode.UNKNOWN_ERROR, 21),
            Map.entry(ErrorCode.NULL_POINTER, 22),
            Map.entry(ErrorCode.INFERENCE_ERROR, 23),
            Map.entry(ErrorCode.INVALID_CONFIGURATION, 24),
            Map.entry(ErrorCode.UNSUPPORTED_OPERATION, 25));
    assertThat(ErrorCode.values()).hasSize(expected.size());
    expected.forEach((code, number) -> {
      assertThat(code.code()).isEqualTo(number);
      assertThat(ErrorCode.fromCode(number)).isEqualTo(code);
    });
  }

  @Test
  void unknownErrorNumbersMapToUnknownError() {
    assertThat(ErrorCode.fromCode(9999)).isEqualTo(ErrorCode.UNKNOWN_ERROR);
    assertThat(ErrorCode.fromCode(1)).isEqualTo(ErrorCode.UNKNOWN_ERROR);
    assertThat(ErrorCode.fromCode(0)).isEqualTo(ErrorCode.UNKNOWN_ERROR);
  }

  @Test
  void eventTypesMapFromNativeValues() {
    assertThat(EventType.fromValue(0)).isEqualTo(EventType.SPEECH);
    assertThat(EventType.fromValue(1)).isEqualTo(EventType.FINISHED);
    assertThat(EventType.fromValue(2)).isEqualTo(EventType.ERROR);
  }

  @Test
  void unknownEventTypeIsRejected() {
    assertThatThrownBy(() -> EventType.fromValue(3))
        .isInstanceOf(IllegalArgumentException.class)
        .hasMessage("unknown SynthesisEvent event_type: 3");
    assertThatThrownBy(() -> EventType.fromValue(-1)).isInstanceOf(IllegalArgumentException.class);
  }

  @Test
  void synthesisModesCarryTheNativeNumbers() {
    assertThat(SynthesisMode.LAZY.value()).isEqualTo(0);
    assertThat(SynthesisMode.PARALLEL.value()).isEqualTo(1);
    assertThat(SynthesisMode.REALTIME.value()).isEqualTo(2);
    assertThat(SynthesisMode.BATCHED.value()).isEqualTo(3);
    assertThat(SynthesisMode.values()).hasSize(4);
  }

  @Test
  void exceptionUsesTheNativeMessageWhenPresent() {
    DengjenException e = new DengjenException(ErrorCode.OPERATION_ERROR, "boom");
    assertThat(e).hasMessage("boom");
    assertThat(e.errorCode()).isEqualTo(ErrorCode.OPERATION_ERROR);
  }

  @Test
  void exceptionFallsBackToTheCodeNameForNullOrEmptyMessage() {
    assertThat(new DengjenException(ErrorCode.PANIC, null))
        .hasMessage("PANIC (no message from libdengjen)");
    assertThat(new DengjenException(ErrorCode.NULL_POINTER, ""))
        .hasMessage("NULL_POINTER (no message from libdengjen)");
  }

  @Test
  void synthesisEventCopiesDataOnTheWayInAndOut() {
    byte[] source = {1, 2, 3};
    SynthesisEvent event = new SynthesisEvent(EventType.SPEECH, source, null);
    source[0] = 99;
    assertThat(event.data()).containsExactly(1, 2, 3);
    event.data()[1] = 77;
    assertThat(event.data()).containsExactly(1, 2, 3);
  }

  @Test
  void synthesisEventEqualityComparesDataByContent() {
    assertThat(new SynthesisEvent(EventType.SPEECH, new byte[] {1}, null))
        .isEqualTo(new SynthesisEvent(EventType.SPEECH, new byte[] {1}, null))
        .hasSameHashCodeAs(new SynthesisEvent(EventType.SPEECH, new byte[] {1}, null))
        .isNotEqualTo(new SynthesisEvent(EventType.SPEECH, new byte[] {2}, null))
        .isNotEqualTo(new SynthesisEvent(EventType.FINISHED, new byte[] {1}, null))
        .isNotEqualTo("not a SynthesisEvent");
    assertThat(new SynthesisEvent(EventType.FINISHED, null, null).data()).isNull();
  }

  @Test
  void synthesisEventToStringShowsDataContent() {
    assertThat(new SynthesisEvent(EventType.SPEECH, new byte[] {1, 2}, null))
        .hasToString("SynthesisEvent[type=SPEECH, data=[1, 2], error=null]");
  }
}
