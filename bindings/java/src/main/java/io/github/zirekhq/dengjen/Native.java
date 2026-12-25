package io.github.zirekhq.dengjen;

import static java.lang.foreign.ValueLayout.JAVA_INT;

import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.SymbolLookup;
import java.lang.invoke.MethodHandle;
import java.util.Optional;

/** Downcall plumbing shared by the text-to-speech and recognition libraries. */
final class Native {
  private static final Linker LINKER = Linker.nativeLinker();

  @FunctionalInterface
  interface Call<T> {
    T invoke() throws Throwable;
  }

  @FunctionalInterface
  interface Action {
    void invoke() throws Throwable;
  }

  private Native() {}

  static MethodHandle bind(SymbolLookup lookup, String symbol, FunctionDescriptor descriptor) {
    return find(lookup, symbol, descriptor)
        .orElseThrow(() -> new IllegalStateException("missing symbol: " + symbol));
  }

  static Optional<MethodHandle> find(
      SymbolLookup lookup, String symbol, FunctionDescriptor descriptor) {
    return lookup.find(symbol).map(address -> LINKER.downcallHandle(address, descriptor));
  }

  /** Refuses a library whose ABI version differs from the one these bindings were built for. */
  static void requireAbi(SymbolLookup lookup, String symbol, int expected) {
    MethodHandle version = bind(lookup, symbol, FunctionDescriptor.of(JAVA_INT));
    int actual = call(symbol, () -> (int) version.invokeExact());
    if (actual != expected) {
      throw new IllegalStateException(
          "native library ABI " + actual + " != bindings ABI " + expected);
    }
  }

  /**
   * Runs one downcall. An exception from the call itself becomes an IllegalStateException; an
   * {@link Error} propagates unchanged.
   */
  static <T> T call(String function, Call<T> call) {
    try {
      return call.invoke();
    } catch (Error e) {
      throw e;
    } catch (Throwable t) {
      throw new IllegalStateException(function + " downcall failed", t);
    }
  }

  /** Returns {@code pointer}, or throws NULL_POINTER when {@code function} returned NULL. */
  static MemorySegment requireNonNull(MemorySegment pointer, String function) {
    if (isNull(pointer)) {
      throw DengjenException.nullResult(function);
    }
    return pointer;
  }

  static void run(String function, Action action) {
    call(
        function,
        () -> {
          action.invoke();
          return null;
        });
  }

  static Optional<String> readString(MemorySegment pointer) {
    return isNull(pointer)
        ? Optional.empty()
        : Optional.of(pointer.reinterpret(Long.MAX_VALUE).getString(0));
  }

  /** Reads a string the library allocated, then hands it back to {@code free}. */
  static Optional<String> takeString(MemorySegment pointer, MethodHandle free, String freeName) {
    Optional<String> value = readString(pointer);
    value.ifPresent(ignored ->
        run(
            freeName,
            () -> {
              free.invokeExact(pointer);
            }));
    return value;
  }

  static boolean isNull(MemorySegment pointer) {
    return pointer.equals(MemorySegment.NULL);
  }
}
