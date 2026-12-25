package io.github.zirekhq.dengjen;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.util.Objects;

/**
 * Settings of one speak request: rate, volume and pitch are 0-100, the appended silence is at least
 * 0 ms and the mode is required. Callbacks run on the calling thread unless {@code nonblocking} is
 * set.
 */
public record SynthesisParams(
    SynthesisMode mode,
    int rate,
    int volume,
    int pitch,
    int appendedSilenceMs,
    boolean nonblocking) {

  public SynthesisParams {
    Objects.requireNonNull(mode, "mode");
    if (appendedSilenceMs < 0) {
      throw new IllegalArgumentException(
          "appendedSilenceMs must be >= 0, got " + appendedSilenceMs);
    }
    requirePercent(rate, "rate");
    requirePercent(volume, "volume");
    requirePercent(pitch, "pitch");
  }

  /** A blocking request. */
  public SynthesisParams(
      SynthesisMode mode, int rate, int volume, int pitch, int appendedSilenceMs) {
    this(mode, rate, volume, pitch, appendedSilenceMs, false);
  }

  private static void requirePercent(int value, String name) {
    if (value < 0 || value > 100) {
      throw new IllegalArgumentException(name + " must be 0-100, got " + value);
    }
  }

  /** The C {@code SynthesisParams} struct, living as long as {@code arena}. */
  MemorySegment toNative(Arena arena, MemorySegment callback, MemorySegment userData) {
    MemorySegment params = arena.allocate(DengjenLayouts.SYNTHESIS_PARAMS);
    params.set(
        ValueLayout.JAVA_INT,
        DengjenLayouts.SYNTHESIS_PARAMS_STRUCT_SIZE_OFFSET,
        (int) DengjenLayouts.SYNTHESIS_PARAMS.byteSize());
    params.set(ValueLayout.JAVA_INT, DengjenLayouts.SYNTHESIS_PARAMS_MODE_OFFSET, mode.value());
    params.set(ValueLayout.JAVA_BYTE, DengjenLayouts.SYNTHESIS_PARAMS_RATE_OFFSET, (byte) rate);
    params.set(ValueLayout.JAVA_BYTE, DengjenLayouts.SYNTHESIS_PARAMS_VOLUME_OFFSET, (byte) volume);
    params.set(ValueLayout.JAVA_BYTE, DengjenLayouts.SYNTHESIS_PARAMS_PITCH_OFFSET, (byte) pitch);
    params.set(
        ValueLayout.JAVA_INT,
        DengjenLayouts.SYNTHESIS_PARAMS_APPENDED_SILENCE_MS_OFFSET,
        appendedSilenceMs);
    params.set(ValueLayout.ADDRESS, DengjenLayouts.SYNTHESIS_PARAMS_CALLBACK_OFFSET, callback);
    params.set(
        ValueLayout.JAVA_BYTE,
        DengjenLayouts.SYNTHESIS_PARAMS_NONBLOCKING_OFFSET,
        (byte) (nonblocking ? 1 : 0));
    params.set(ValueLayout.ADDRESS, DengjenLayouts.SYNTHESIS_PARAMS_USER_DATA_OFFSET, userData);
    return params;
  }
}
