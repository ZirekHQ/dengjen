package io.github.zirekhq.dengjen;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_BOOLEAN;
import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static java.lang.foreign.ValueLayout.JAVA_FLOAT;

import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.MemoryLayout;
import java.lang.foreign.SymbolLookup;
import java.lang.invoke.MethodHandle;
import java.util.Optional;

/** Downcall handles of {@code libdengjen}, bound only after the ABI version matches. */
final class DengjenLib {
  /** Must equal {@code DENGJEN_ABI_VERSION} in {@code libdengjen.h}. */
  static final int EXPECTED_ABI_VERSION = 1;

  static final String ABI_VERSION_SYMBOL = "libdengjenAbiVersion";

  final MethodHandle freeString;
  final MethodHandle freePiperSynthConfig;
  final MethodHandle freeSynthesisEvent;

  /** Present only when the native library was built with the {@code ort-dylib} feature. */
  final Optional<MethodHandle> setOrtDylibPath;

  final MethodHandle loadVoiceFromConfigPath;
  final MethodHandle unloadDengjenVoice;
  final MethodHandle getAudioInfo;
  final MethodHandle getPiperDefaultSynthConfig;
  final MethodHandle setPiperSynthConfig;
  final MethodHandle setSynthesisParameter;
  final MethodHandle getSynthesisParameter;
  final MethodHandle speak;
  final MethodHandle cancel;
  final MethodHandle speakToFile;

  /**
   * Binds every handle from {@code lookup}.
   *
   * @throws IllegalStateException if the library's ABI version differs from {@link
   *     #EXPECTED_ABI_VERSION}, before any handle is bound, or if a symbol is missing
   */
  DengjenLib(SymbolLookup lookup) {
    Native.requireAbi(lookup, ABI_VERSION_SYMBOL, EXPECTED_ABI_VERSION);
    freeString = Native.bind(lookup, "libdengjenFreeString", ofVoid(ADDRESS));
    freePiperSynthConfig = Native.bind(lookup, "libdengjenFreePiperSynthConfig", ofVoid(ADDRESS));
    freeSynthesisEvent =
        Native.bind(lookup, "libdengjenFreeSynthesisEvent", ofVoid(DengjenLayouts.SYNTHESIS_EVENT));
    setOrtDylibPath = Native.find(lookup, "libdengjenSetOrtDylibPath", ofVoid(ADDRESS, ADDRESS));
    loadVoiceFromConfigPath =
        Native.bind(
            lookup,
            "libdengjenLoadVoiceFromConfigPath",
            FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS));
    unloadDengjenVoice = Native.bind(lookup, "libdengjenUnloadDengjenVoice", ofVoid(ADDRESS));
    getAudioInfo = Native.bind(lookup, "libdengjenGetAudioInfo", ofVoid(ADDRESS, ADDRESS, ADDRESS));
    getPiperDefaultSynthConfig =
        Native.bind(
            lookup,
            "libdengjenGetPiperDefaultSynthConfig",
            FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS));
    setPiperSynthConfig =
        Native.bind(
            lookup,
            "libdengjenSetPiperSynthConfig",
            ofVoid(ADDRESS, DengjenLayouts.PIPER_SYNTH_CONFIG, ADDRESS));
    setSynthesisParameter =
        Native.bind(
            lookup,
            "libdengjenSetSynthesisParameter",
            ofVoid(ADDRESS, ADDRESS, JAVA_FLOAT, ADDRESS));
    getSynthesisParameter =
        Native.bind(
            lookup,
            "libdengjenGetSynthesisParameter",
            FunctionDescriptor.of(JAVA_BOOLEAN, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
    speak = Native.bind(lookup, "libdengjenSpeak", ofVoid(ADDRESS, ADDRESS, ADDRESS, ADDRESS));
    cancel = Native.bind(lookup, "libdengjenCancel", ofVoid(ADDRESS, ADDRESS));
    speakToFile =
        Native.bind(
            lookup,
            "libdengjenSpeakToFile",
            FunctionDescriptor.of(JAVA_BYTE, ADDRESS, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
  }

  /**
   * Returns the handles of the loaded {@code libdengjen}; the first call loads and binds it.
   *
   * @throws ExceptionInInitializerError if loading or binding fails on the first call; later calls
   *     then throw {@link NoClassDefFoundError}
   */
  static DengjenLib get() {
    return Loaded.LIB;
  }

  private static FunctionDescriptor ofVoid(MemoryLayout... arguments) {
    return FunctionDescriptor.ofVoid(arguments);
  }

  private static final class Loaded {
    static final DengjenLib LIB = new DengjenLib(NativeLibraryLoader.load());

    private Loaded() {}
  }
}
