package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThatThrownBy;

import java.lang.foreign.Arena;
import org.junit.jupiter.api.Test;

/** {@code DengjenLib} and {@code SttLib} check the ABI version before binding any other symbol. */
class LibAbiCheckTest {
  @Test
  void rule086_dengjenLibRefusesAbi2BeforeBindingAnyHandle() {
    try (Arena arena = Arena.ofConfined()) {
      var lookup = FakeLibrary.reportingAbi(DengjenLib.ABI_VERSION_SYMBOL, 2, arena);
      assertThatThrownBy(() -> new DengjenLib(lookup))
          .isExactlyInstanceOf(IllegalStateException.class)
          .hasMessage("native library ABI 2 != bindings ABI 1");
    }
  }

  @Test
  void rule086_dengjenLibBindsHandlesOnceAbi1Matches() {
    try (Arena arena = Arena.ofConfined()) {
      var lookup = FakeLibrary.reportingAbi(DengjenLib.ABI_VERSION_SYMBOL, 1, arena);
      assertThatThrownBy(() -> new DengjenLib(lookup))
          .isExactlyInstanceOf(IllegalStateException.class)
          .hasMessage("missing symbol: libdengjenFreeString");
    }
  }

  @Test
  void rule086_sttLibRefusesAbi2BeforeBindingAnyHandle() {
    try (Arena arena = Arena.ofConfined()) {
      var lookup = FakeLibrary.reportingAbi(SttLib.ABI_VERSION_SYMBOL, 2, arena);
      assertThatThrownBy(() -> new SttLib(lookup))
          .isExactlyInstanceOf(IllegalStateException.class)
          .hasMessage("native library ABI 2 != bindings ABI 1");
    }
  }

  @Test
  void rule086_sttLibBindsHandlesOnceAbi1Matches() {
    try (Arena arena = Arena.ofConfined()) {
      var lookup = FakeLibrary.reportingAbi(SttLib.ABI_VERSION_SYMBOL, 1, arena);
      assertThatThrownBy(() -> new SttLib(lookup))
          .isExactlyInstanceOf(IllegalStateException.class)
          .hasMessage("missing symbol: libdengjenSttLoad");
    }
  }
}
