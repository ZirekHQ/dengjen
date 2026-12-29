/*
 * Contract for callers:
 * - Set SynthesisParams.struct_size to sizeof(SynthesisParams). It is the compatibility
 *   mechanism for appended fields. DENGJEN_ABI_VERSION is informational: the library never
 *   checks it against the caller.
 * - SynthesisEvent.data is null when len is 0: in FINISHED and ERROR events, and in a SPEECH
 *   event with no samples.
 * - libdengjenUnloadDengjenVoice stops the voice's speak requests at their next chunk and waits
 *   until no call runs on it, blocking calls included. A running libdengjenSpeakToFile is not
 *   stopped: the unload waits for its whole file. Afterwards every function reports
 *   INVALID_HANDLE for that handle. Unloading it again does not wait, but inside a callback of
 *   the voice it still ends that request's events.
 * - Two unloads do not wait: one from a callback of the same voice, and one that closes a cycle
 *   of unloads from callbacks (A's unloads B while B's unloads A, or any longer chain). Keep the
 *   user_data of each nonblocking synthesis on that voice alive until its last event.
 * - The libdengjenSetLogCallback callback runs on any library thread, possibly concurrently.
 *   target and message are valid only until it returns; callback and user_data must stay valid
 *   until the process exits. It must not unwind or throw into the library, and must not call
 *   libdengjen or wait for a thread that does.
 * - libdengjenSetLogCallback succeeds once per process: the callback and max_level cannot be
 *   changed or removed. Events raised on the callback's own thread while it runs are dropped.
 *   One failure can produce several error events. Messages can contain file paths.
 * - Records that dependencies write through the Rust log crate do not reach the callback,
 *   including the record of a panic caught at the library boundary: read that failure from
 *   out_error. With or without a callback, Rust still prints a panic to stderr.
 */

/* Generated with cbindgen:0.29.4 */

#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>

#define PIPER_SYNTH_CONFIG_NO_SPEAKER UINT32_MAX

#define DENGJEN_ABI_VERSION 1

#define DENGJEN_LOG_ERROR 1

#define DENGJEN_LOG_WARN 2

#define DENGJEN_LOG_INFO 3

#define DENGJEN_LOG_DEBUG 4

#define DENGJEN_LOG_TRACE 5

#define INVALID_SYNTHESIS_MODE 16

#define FAILED_TO_LOAD_RESOURCE 17

#define PHONEMIZATION_ERROR 18

#define OPERATION_ERROR 19

#define INVALID_UTF8_SEQUENCE 20

#define UNKNOWN_ERROR 21

#define NULL_POINTER 22

#define INFERENCE_ERROR 23

#define INVALID_CONFIGURATION 24

#define UNSUPPORTED_OPERATION 25

#define SYNTH_EVENT_SPEECH 0

#define SYNTH_EVENT_FINISHED 1

#define SYNTH_EVENT_ERROR 2

#define SYNTH_MODE_LAZY 0

#define SYNTH_MODE_PARALLEL 1

#define SYNTH_MODE_REALTIME 2

#define SYNTH_MODE_BATCHED 3

typedef struct DengjenVoice DengjenVoice;

typedef struct PiperSynthConfig {
  uint32_t speaker;
  float length_scale;
  float noise_scale;
  float noise_w;
} PiperSynthConfig;

typedef int32_t ErrorCode;
#define ErrorCode_SUCCESS 0
#define ErrorCode_PANIC -1
#define ErrorCode_INVALID_HANDLE -1000

typedef struct ExternError {
  ErrorCode code;
  char *message;
} ExternError;

typedef struct SynthesisEvent {
  int32_t event_type;
  struct ExternError *error_ptr;
  int64_t len;
  uint8_t *data;
} SynthesisEvent;

typedef const char *FfiStr;

typedef struct AudioInfo {
  uint32_t sample_rate;
  uint32_t num_channels;
  uint32_t sample_width;
} AudioInfo;

typedef struct SynthesisParams {
  uint32_t struct_size;
  int32_t mode;
  uint8_t rate;
  uint8_t volume;
  uint8_t pitch;
  uint32_t appended_silence_ms;
  uint8_t (*callback)(struct SynthesisEvent, void*);
  uint8_t nonblocking;
  void *user_data;
} SynthesisParams;

typedef void (*DengjenLogCallback)(int32_t level,
                                   const char *target,
                                   const char *message,
                                   void *user_data);

typedef uint8_t (*SpeechSynthesisCallback)(struct SynthesisEvent, void*);

#ifdef __cplusplus
extern "C" {
#endif // __cplusplus

uint32_t libdengjenAbiVersion(void);

void libdengjenFreeString(char *string_ptr);

void libdengjenFreePiperSynthConfig(struct PiperSynthConfig *synth_config);

void libdengjenFreeSynthesisEvent(struct SynthesisEvent event);

#if defined(LIBDENGJEN_ORT_DYLIB)
void libdengjenSetOrtDylibPath(FfiStr path_ptr, struct ExternError *out_error);
#endif

struct DengjenVoice *libdengjenLoadVoiceFromConfigPath(FfiStr config_path_ptr,
                                                       struct ExternError *out_error);

void libdengjenUnloadDengjenVoice(struct DengjenVoice *voice_ptr);

void libdengjenGetAudioInfo(struct DengjenVoice *voice_ptr,
                            struct AudioInfo *audio_info_ptr,
                            struct ExternError *out_error);

struct PiperSynthConfig *libdengjenGetPiperDefaultSynthConfig(struct DengjenVoice *voice_ptr,
                                                              struct ExternError *out_error);

void libdengjenSetPiperSynthConfig(struct DengjenVoice *voice_ptr,
                                   struct PiperSynthConfig synth_config,
                                   struct ExternError *out_error);

void libdengjenSetSynthesisParameter(struct DengjenVoice *voice_ptr,
                                     FfiStr key_ptr,
                                     float value,
                                     struct ExternError *out_error);

bool libdengjenGetSynthesisParameter(struct DengjenVoice *voice_ptr,
                                     FfiStr key_ptr,
                                     float *out_value_ptr,
                                     struct ExternError *out_error);

void libdengjenSpeak(struct DengjenVoice *voice_ptr,
                     FfiStr text_ptr,
                     const struct SynthesisParams *params_ptr,
                     struct ExternError *out_error);

void libdengjenCancel(struct DengjenVoice *voice_ptr, struct ExternError *out_error);

uint8_t libdengjenSpeakToFile(struct DengjenVoice *voice_ptr,
                              FfiStr text_ptr,
                              const struct SynthesisParams *params_ptr,
                              FfiStr out_filename_ptr,
                              struct ExternError *out_error);

void libdengjenSetLogCallback(DengjenLogCallback callback,
                              void *user_data,
                              int32_t max_level,
                              struct ExternError *out_error);

#ifdef __cplusplus
}  // extern "C"
#endif  // __cplusplus
