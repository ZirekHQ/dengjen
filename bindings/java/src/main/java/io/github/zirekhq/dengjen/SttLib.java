package io.github.zirekhq.dengjen;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;

import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.MemoryLayout;
import java.lang.foreign.MemoryLayout.PathElement;
import java.lang.foreign.SymbolLookup;
import java.lang.invoke.MethodHandle;

/** Downcall handles of {@code libdengjen-stt}, bound only after the ABI version matches. */
final class SttLib {
  /** Must equal {@code STT_ABI_VERSION} in {@code libdengjen_stt.h}. */
  static final int EXPECTED_ABI_VERSION = 1;

  static final String ABI_VERSION_SYMBOL = "libdengjenSttAbiVersion";

  static final MemoryLayout STT_CONFIG =
      MemoryLayout.structLayout(JAVA_INT.withName("struct_size"), JAVA_INT.withName("num_threads"));
  static final long STT_CONFIG_STRUCT_SIZE_OFFSET =
      STT_CONFIG.byteOffset(PathElement.groupElement("struct_size"));
  static final long STT_CONFIG_NUM_THREADS_OFFSET =
      STT_CONFIG.byteOffset(PathElement.groupElement("num_threads"));

  final MethodHandle load;
  final MethodHandle recognize;
  final MethodHandle freeString;
  final MethodHandle unload;

  /**
   * Binds every handle from {@code lookup}.
   *
   * @throws IllegalStateException if the library's ABI version differs from {@link
   *     #EXPECTED_ABI_VERSION}, before any handle is bound, or if a symbol is missing
   */
  SttLib(SymbolLookup lookup) {
    Native.requireAbi(lookup, ABI_VERSION_SYMBOL, EXPECTED_ABI_VERSION);
    load =
        Native.bind(
            lookup,
            "libdengjenSttLoad",
            FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
    recognize =
        Native.bind(
            lookup,
            "libdengjenSttRecognize",
            FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS, JAVA_LONG, JAVA_INT, ADDRESS));
    freeString = Native.bind(lookup, "libdengjenSttFreeString", FunctionDescriptor.ofVoid(ADDRESS));
    unload = Native.bind(lookup, "libdengjenSttUnload", FunctionDescriptor.ofVoid(ADDRESS));
  }

  /**
   * Returns the handles of the loaded {@code libdengjen-stt}; the first call loads and binds it.
   *
   * @throws ExceptionInInitializerError if loading or binding fails on the first call; later calls
   *     then throw {@link NoClassDefFoundError}
   */
  static SttLib get() {
    return Loaded.LIB;
  }

  private static final class Loaded {
    static final SttLib LIB = new SttLib(SttNativeLoader.load());

    private Loaded() {}
  }
}
