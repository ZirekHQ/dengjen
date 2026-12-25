package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatCode;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

import java.io.IOException;
import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.SymbolLookup;
import java.util.Optional;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.ValueSource;

/** Decided 2026-12-21: Errors cross the downcall wrapper unchanged; NULL results fail clearly. */
class NativeTest {
  private static final String ABI_SYMBOL = "libdengjenAbiVersion";

  @Test
  void callPropagatesAnErrorUnchanged() {
    OutOfMemoryError error = new OutOfMemoryError("native heap");
    assertThatThrownBy(() ->
            Native.call(
                "libdengjenProbe",
                () -> {
                  throw error;
                }))
        .isSameAs(error);
  }

  @Test
  void callWrapsACheckedExceptionInAnIllegalStateExceptionNamingTheFunction() {
    IOException cause = new IOException("link failed");
    assertThatThrownBy(() ->
            Native.call(
                "libdengjenProbe",
                () -> {
                  throw cause;
                }))
        .isExactlyInstanceOf(IllegalStateException.class)
        .hasMessage("libdengjenProbe downcall failed")
        .hasCause(cause);
  }

  @Test
  void requireNonNullRejectsANullResultWithNullPointer() {
    assertThatThrownBy(() -> Native.requireNonNull(MemorySegment.NULL, "libdengjenProbe"))
        .isInstanceOfSatisfying(
            DengjenException.class,
            e -> {
              assertThat(e.errorCode()).isEqualTo(ErrorCode.NULL_POINTER);
              assertThat(e.getMessage())
                  .isEqualTo("libdengjenProbe returned NULL without an error");
            });
  }

  @Test
  void requireNonNullReturnsANonNullPointer() {
    MemorySegment pointer = MemorySegment.ofAddress(42);
    assertThat(Native.requireNonNull(pointer, "libdengjenProbe")).isEqualTo(pointer);
  }

  @ParameterizedTest(name = "RULE-086 library ABI {0} is refused")
  @ValueSource(ints = {2, 0, Integer.MIN_VALUE, Integer.MAX_VALUE})
  void rule086_refusesALibraryWhoseAbiVersionDiffersFromTheExpectedOne(int actual) {
    try (Arena arena = Arena.ofConfined()) {
      SymbolLookup lookup = FakeLibrary.reportingAbi(ABI_SYMBOL, actual, arena);
      assertThatThrownBy(() -> Native.requireAbi(lookup, ABI_SYMBOL, 1))
          .isExactlyInstanceOf(IllegalStateException.class)
          .hasMessage("native library ABI " + actual + " != bindings ABI 1");
    }
  }

  @Test
  void rule086_acceptsALibraryWhoseAbiVersionMatchesTheExpectedOne() {
    try (Arena arena = Arena.ofConfined()) {
      SymbolLookup lookup = FakeLibrary.reportingAbi(ABI_SYMBOL, 1, arena);
      assertThatCode(() -> Native.requireAbi(lookup, ABI_SYMBOL, 1)).doesNotThrowAnyException();
    }
  }

  @Test
  void rule086_refusesALibraryWithoutAnAbiVersionSymbol() {
    SymbolLookup empty = name -> Optional.empty();
    assertThatThrownBy(() -> Native.requireAbi(empty, ABI_SYMBOL, 1))
        .isExactlyInstanceOf(IllegalStateException.class)
        .hasMessage("missing symbol: " + ABI_SYMBOL);
  }
}
