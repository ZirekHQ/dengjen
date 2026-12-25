package io.github.zirekhq.dengjen;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static java.lang.foreign.ValueLayout.JAVA_FLOAT;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;

import java.lang.foreign.GroupLayout;
import java.lang.foreign.MemoryLayout;
import java.lang.foreign.MemoryLayout.PathElement;

/** The C structs of {@code libdengjen.h} at ABI version 1. */
final class DengjenLayouts {
  static final GroupLayout EXTERN_ERROR =
      MemoryLayout.structLayout(
              JAVA_INT.withName("code"), MemoryLayout.paddingLayout(4), ADDRESS.withName("message"))
          .withName("ExternError");
  static final long EXTERN_ERROR_CODE_OFFSET = offset(EXTERN_ERROR, "code");
  static final long EXTERN_ERROR_MESSAGE_OFFSET = offset(EXTERN_ERROR, "message");

  static final GroupLayout PIPER_SYNTH_CONFIG =
      MemoryLayout.structLayout(
              JAVA_INT.withName("speaker"),
              JAVA_FLOAT.withName("length_scale"),
              JAVA_FLOAT.withName("noise_scale"),
              JAVA_FLOAT.withName("noise_w"))
          .withName("PiperSynthConfig");
  static final long PIPER_SYNTH_CONFIG_SPEAKER_OFFSET = offset(PIPER_SYNTH_CONFIG, "speaker");
  static final long PIPER_SYNTH_CONFIG_LENGTH_SCALE_OFFSET =
      offset(PIPER_SYNTH_CONFIG, "length_scale");
  static final long PIPER_SYNTH_CONFIG_NOISE_SCALE_OFFSET =
      offset(PIPER_SYNTH_CONFIG, "noise_scale");
  static final long PIPER_SYNTH_CONFIG_NOISE_W_OFFSET = offset(PIPER_SYNTH_CONFIG, "noise_w");

  static final GroupLayout AUDIO_INFO =
      MemoryLayout.structLayout(
              JAVA_INT.withName("sample_rate"),
              JAVA_INT.withName("num_channels"),
              JAVA_INT.withName("sample_width"))
          .withName("AudioInfo");
  static final long AUDIO_INFO_SAMPLE_RATE_OFFSET = offset(AUDIO_INFO, "sample_rate");
  static final long AUDIO_INFO_NUM_CHANNELS_OFFSET = offset(AUDIO_INFO, "num_channels");
  static final long AUDIO_INFO_SAMPLE_WIDTH_OFFSET = offset(AUDIO_INFO, "sample_width");

  static final GroupLayout SYNTHESIS_EVENT =
      MemoryLayout.structLayout(
              JAVA_INT.withName("event_type"),
              MemoryLayout.paddingLayout(4),
              ADDRESS.withName("error_ptr"),
              JAVA_LONG.withName("len"),
              ADDRESS.withName("data"))
          .withName("SynthesisEvent");
  static final long SYNTHESIS_EVENT_TYPE_OFFSET = offset(SYNTHESIS_EVENT, "event_type");
  static final long SYNTHESIS_EVENT_ERROR_PTR_OFFSET = offset(SYNTHESIS_EVENT, "error_ptr");
  static final long SYNTHESIS_EVENT_LEN_OFFSET = offset(SYNTHESIS_EVENT, "len");
  static final long SYNTHESIS_EVENT_DATA_OFFSET = offset(SYNTHESIS_EVENT, "data");

  static final GroupLayout SYNTHESIS_PARAMS =
      MemoryLayout.structLayout(
              JAVA_INT.withName("struct_size"),
              JAVA_INT.withName("mode"),
              JAVA_BYTE.withName("rate"),
              JAVA_BYTE.withName("volume"),
              JAVA_BYTE.withName("pitch"),
              MemoryLayout.paddingLayout(1),
              JAVA_INT.withName("appended_silence_ms"),
              ADDRESS.withName("callback"),
              JAVA_BYTE.withName("nonblocking"),
              MemoryLayout.paddingLayout(7),
              ADDRESS.withName("user_data"))
          .withName("SynthesisParams");
  static final long SYNTHESIS_PARAMS_STRUCT_SIZE_OFFSET = offset(SYNTHESIS_PARAMS, "struct_size");
  static final long SYNTHESIS_PARAMS_MODE_OFFSET = offset(SYNTHESIS_PARAMS, "mode");
  static final long SYNTHESIS_PARAMS_RATE_OFFSET = offset(SYNTHESIS_PARAMS, "rate");
  static final long SYNTHESIS_PARAMS_VOLUME_OFFSET = offset(SYNTHESIS_PARAMS, "volume");
  static final long SYNTHESIS_PARAMS_PITCH_OFFSET = offset(SYNTHESIS_PARAMS, "pitch");
  static final long SYNTHESIS_PARAMS_APPENDED_SILENCE_MS_OFFSET =
      offset(SYNTHESIS_PARAMS, "appended_silence_ms");
  static final long SYNTHESIS_PARAMS_CALLBACK_OFFSET = offset(SYNTHESIS_PARAMS, "callback");
  static final long SYNTHESIS_PARAMS_NONBLOCKING_OFFSET = offset(SYNTHESIS_PARAMS, "nonblocking");
  static final long SYNTHESIS_PARAMS_USER_DATA_OFFSET = offset(SYNTHESIS_PARAMS, "user_data");

  private DengjenLayouts() {}

  private static long offset(GroupLayout layout, String field) {
    return layout.byteOffset(PathElement.groupElement(field));
  }
}
