package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.ValueSource;

class SynthesisParamsTest {
  @ParameterizedTest(name = "RULE-106 rate {0} is rejected")
  @ValueSource(ints = {-1, 101, Integer.MAX_VALUE, Integer.MIN_VALUE})
  void rule106_rateOutsideZeroToHundredIsRejected(int rate) {
    assertThatThrownBy(() -> new SynthesisParams(SynthesisMode.LAZY, rate, 50, 50, 0))
        .isInstanceOf(IllegalArgumentException.class)
        .hasMessage("rate must be 0-100, got " + rate);
  }

  @ParameterizedTest(name = "RULE-106 volume {0} is rejected")
  @ValueSource(ints = {-1, 101})
  void rule106_volumeOutsideZeroToHundredIsRejected(int volume) {
    assertThatThrownBy(() -> new SynthesisParams(SynthesisMode.LAZY, 50, volume, 50, 0))
        .isInstanceOf(IllegalArgumentException.class)
        .hasMessage("volume must be 0-100, got " + volume);
  }

  @ParameterizedTest(name = "RULE-106 pitch {0} is rejected")
  @ValueSource(ints = {-1, 101})
  void rule106_pitchOutsideZeroToHundredIsRejected(int pitch) {
    assertThatThrownBy(() -> new SynthesisParams(SynthesisMode.LAZY, 50, 50, pitch, 0))
        .isInstanceOf(IllegalArgumentException.class)
        .hasMessage("pitch must be 0-100, got " + pitch);
  }

  @Test
  void rule106_boundariesZeroAndHundredAreAccepted() {
    SynthesisParams low = new SynthesisParams(SynthesisMode.BATCHED, 0, 0, 0, 0, true);
    SynthesisParams high = new SynthesisParams(SynthesisMode.REALTIME, 100, 100, 100, 5000, false);
    assertThat(low.rate()).isZero();
    assertThat(high.pitch()).isEqualTo(100);
    assertThat(high.appendedSilenceMs()).isEqualTo(5000);
  }

  @Test
  void rule106_negativeSilenceIsRejected() {
    assertThatThrownBy(() -> new SynthesisParams(SynthesisMode.LAZY, 50, 50, 50, -1))
        .isInstanceOf(IllegalArgumentException.class)
        .hasMessage("appendedSilenceMs must be >= 0, got -1");
  }

  @Test
  void rule106_modeIsRequired() {
    assertThatThrownBy(() -> new SynthesisParams(null, 50, 50, 50, 0))
        .isInstanceOf(NullPointerException.class)
        .hasMessage("mode");
  }

  @Test
  void rule106_silenceIsCheckedBeforeRate() {
    assertThatThrownBy(() -> new SynthesisParams(SynthesisMode.LAZY, 101, 50, 50, -1))
        .isInstanceOf(IllegalArgumentException.class)
        .hasMessage("appendedSilenceMs must be >= 0, got -1");
  }

  @Test
  void rule106_fiveArgumentConstructorDefaultsToBlocking() {
    SynthesisParams params = new SynthesisParams(SynthesisMode.PARALLEL, 10, 20, 30, 40);
    assertThat(params)
        .isEqualTo(new SynthesisParams(SynthesisMode.PARALLEL, 10, 20, 30, 40, false));
    assertThat(params.nonblocking()).isFalse();
  }
}
