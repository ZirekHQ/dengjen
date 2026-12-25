package io.github.zirekhq.dengjen;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.lang.ref.Cleaner;
import java.lang.ref.Reference;
import java.util.Optional;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Consumer;

/**
 * A loaded voice. Every method may run on any thread, concurrently with {@link #close()}: a call
 * that loses the race throws {@code DengjenException(INVALID_HANDLE, "voice is closed")}. A voice
 * that becomes unreachable without {@link #close()} is unloaded by a {@link Cleaner}.
 */
public final class Voice implements AutoCloseable {
  private sealed interface State permits Open, Closed {}

  private record Open(MemorySegment handle) implements State {}

  private record Closed() implements State {}

  @FunctionalInterface
  private interface Body<T> {
    T apply(MemorySegment handle, Arena arena, MemorySegment outError);
  }

  /** Test seam: gets the handle after every unload, from {@link #close()} or the cleaner. */
  static final AtomicReference<Consumer<MemorySegment>> testCallUnloaded = new AtomicReference<>();

  private static final Cleaner CLEANER = Cleaner.create();

  /**
   * The state the cleaner shares with the voice. It must not reach the {@code Voice}, or the voice
   * never becomes unreachable; live requests do reach it, so a speaking voice is never cleaned.
   */
  private record Unloader(AtomicReference<State> state, Set<SpeakTrampoline> requests)
      implements Runnable {
    @Override
    public void run() {
      if (state.getAndSet(new Closed()) instanceof Open(MemorySegment handle)) {
        try {
          Native.run(
              "libdengjenUnloadDengjenVoice",
              () -> {
                DengjenLib.get().unloadDengjenVoice.invokeExact(handle);
              });
        } finally {
          SpeakTrampoline.releaseSilenced(requests);
          Optional.ofNullable(testCallUnloaded.get()).ifPresent(hook -> hook.accept(handle));
        }
      }
    }
  }

  private final Unloader unloader;
  private final Cleaner.Cleanable cleanable;

  private Voice(MemorySegment handle) {
    this.unloader =
        new Unloader(new AtomicReference<>(new Open(handle)), ConcurrentHashMap.newKeySet());
    this.cleanable = CLEANER.register(this, unloader);
  }

  public static Voice load(String configPath) {
    OnnxRuntime.configure();
    try (Arena arena = Arena.ofConfined()) {
      MemorySegment path = arena.allocateFrom(configPath);
      MemorySegment outError = arena.allocate(DengjenLayouts.EXTERN_ERROR);
      MemorySegment handle =
          Native.call(
              "libdengjenLoadVoiceFromConfigPath",
              () ->
                  (MemorySegment)
                      DengjenLib.get().loadVoiceFromConfigPath.invokeExact(path, outError));
      DengjenException.throwIfSet(outError);
      return new Voice(Native.requireNonNull(handle, "libdengjenLoadVoiceFromConfigPath"));
    }
  }

  /**
   * Unloads the voice once and releases the handlers of the requests it silences; a handler that
   * closes its voice from a nested speak leaves the outer request to end. Later calls do nothing. A
   * call made while the first is still unloading returns without waiting for it.
   */
  @Override
  public void close() {
    cleanable.clean();
  }

  void track(SpeakTrampoline request) {
    unloader.requests().add(request);
  }

  void untrack(SpeakTrampoline request) {
    unloader.requests().remove(request);
  }

  public AudioInfo getAudioInfo() {
    return withHandle((handle, arena, outError) -> {
      MemorySegment info = arena.allocate(DengjenLayouts.AUDIO_INFO);
      Native.run(
          "libdengjenGetAudioInfo",
          () -> {
            DengjenLib.get().getAudioInfo.invokeExact(handle, info, outError);
          });
      DengjenException.throwIfSet(outError);
      return new AudioInfo(
          info.get(ValueLayout.JAVA_INT, DengjenLayouts.AUDIO_INFO_SAMPLE_RATE_OFFSET),
          info.get(ValueLayout.JAVA_INT, DengjenLayouts.AUDIO_INFO_NUM_CHANNELS_OFFSET),
          info.get(ValueLayout.JAVA_INT, DengjenLayouts.AUDIO_INFO_SAMPLE_WIDTH_OFFSET));
    });
  }

  public PiperSynthConfig getDefaultSynthConfig() {
    MemorySegment config =
        withHandle((handle, arena, outError) -> {
          MemorySegment pointer =
              Native.call(
                  "libdengjenGetPiperDefaultSynthConfig",
                  () ->
                      (MemorySegment)
                          DengjenLib.get()
                              .getPiperDefaultSynthConfig
                              .invokeExact(handle, outError));
          DengjenException.throwIfSet(outError);
          return Native.requireNonNull(pointer, "libdengjenGetPiperDefaultSynthConfig");
        });
    PiperSynthConfig result =
        readSynthConfig(config.reinterpret(DengjenLayouts.PIPER_SYNTH_CONFIG.byteSize()));
    Native.run(
        "libdengjenFreePiperSynthConfig",
        () -> {
          DengjenLib.get().freePiperSynthConfig.invokeExact(config);
        });
    return result;
  }

  public void setSynthConfig(PiperSynthConfig config) {
    withHandle((handle, arena, outError) -> {
      MemorySegment cConfig = writeSynthConfig(arena, config);
      Native.run(
          "libdengjenSetPiperSynthConfig",
          () -> {
            DengjenLib.get().setPiperSynthConfig.invokeExact(handle, cConfig, outError);
          });
      DengjenException.throwIfSet(outError);
      return null;
    });
  }

  public void setSynthesisParameter(String key, float value) {
    withHandle((handle, arena, outError) -> {
      MemorySegment cKey = arena.allocateFrom(key);
      Native.run(
          "libdengjenSetSynthesisParameter",
          () -> {
            DengjenLib.get().setSynthesisParameter.invokeExact(handle, cKey, value, outError);
          });
      DengjenException.throwIfSet(outError);
      return null;
    });
  }

  public Optional<Float> getSynthesisParameter(String key) {
    return withHandle((handle, arena, outError) -> {
      MemorySegment cKey = arena.allocateFrom(key);
      MemorySegment outValue = arena.allocate(ValueLayout.JAVA_FLOAT);
      boolean found =
          Native.call(
              "libdengjenGetSynthesisParameter",
              () ->
                  (boolean)
                      DengjenLib.get()
                          .getSynthesisParameter
                          .invokeExact(handle, cKey, outValue, outError));
      DengjenException.throwIfSet(outError);
      return found ? Optional.of(outValue.get(ValueLayout.JAVA_FLOAT, 0)) : Optional.empty();
    });
  }

  public boolean speakToFile(String text, SynthesisParams params, String outFilename) {
    return withHandle((handle, arena, outError) -> {
      MemorySegment cText = arena.allocateFrom(text);
      MemorySegment cOutFilename = arena.allocateFrom(outFilename);
      MemorySegment cParams = params.toNative(arena, MemorySegment.NULL, MemorySegment.NULL);
      byte wrote =
          Native.call(
              "libdengjenSpeakToFile",
              () ->
                  (byte)
                      DengjenLib.get()
                          .speakToFile
                          .invokeExact(handle, cText, cParams, cOutFilename, outError));
      DengjenException.throwIfSet(outError);
      return wrote != 0;
    });
  }

  /**
   * Speaks {@code text}, delivering each event to {@code handler}. The registration of {@code
   * handler} ends on a terminal event, on a stop, on a handler failure, or when this voice closes.
   * A handler that throws stops the request; a blocking speak then rethrows an {@link Error} as it
   * is and wraps any other throwable in a {@code DengjenException(OPERATION_ERROR)}.
   */
  public void speak(String text, SynthesisParams params, SynthesisEventHandler handler) {
    requireOpen();
    SpeakTrampoline trampoline = SpeakTrampoline.create(handler, this);
    try {
      withHandle((handle, arena, outError) -> {
        MemorySegment cText = arena.allocateFrom(text);
        MemorySegment cParams =
            params.toNative(arena, SpeakTrampoline.stubPointer(), trampoline.userData());
        Native.run(
            "libdengjenSpeak",
            () -> {
              DengjenLib.get().speak.invokeExact(handle, cText, cParams, outError);
            });
        DengjenException.throwIfSet(outError);
        return null;
      });
    } catch (RuntimeException | Error e) {
      trampoline.release();
      throw e;
    }
    if (!params.nonblocking()) {
      trampoline.handlerFailure().ifPresent(Voice::rethrowHandlerFailure);
    }
  }

  private static void rethrowHandlerFailure(Throwable failure) {
    if (failure instanceof Error error) {
      throw error;
    }
    throw failure instanceof Exception exception
        ? DengjenException.handlerFailed(exception)
        : new IllegalStateException("speak handler failed", failure);
  }

  public void cancel() {
    withHandle((handle, arena, outError) -> {
      Native.run(
          "libdengjenCancel",
          () -> {
            DengjenLib.get().cancel.invokeExact(handle, outError);
          });
      DengjenException.throwIfSet(outError);
      return null;
    });
  }

  /** The native handle, or the closed-voice error once the voice is closed. */
  MemorySegment requireOpen() {
    return switch (unloader.state().get()) {
      case Open(MemorySegment handle) -> handle;
      case Closed ignored -> throw DengjenException.voiceClosed();
    };
  }

  /**
   * Runs {@code body} with the handle, a confined arena and an error out-parameter. INVALID_HANDLE
   * from a close that won the race becomes the closed-voice error.
   */
  private <T> T withHandle(Body<T> body) {
    MemorySegment handle = requireOpen();
    try (Arena arena = Arena.ofConfined()) {
      return body.apply(handle, arena, arena.allocate(DengjenLayouts.EXTERN_ERROR));
    } catch (DengjenException e) {
      throw e.errorCode() == ErrorCode.INVALID_HANDLE ? DengjenException.voiceClosed() : e;
    } finally {
      Reference.reachabilityFence(this);
    }
  }

  private static PiperSynthConfig readSynthConfig(MemorySegment config) {
    return new PiperSynthConfig(
        config.get(ValueLayout.JAVA_INT, DengjenLayouts.PIPER_SYNTH_CONFIG_SPEAKER_OFFSET),
        config.get(ValueLayout.JAVA_FLOAT, DengjenLayouts.PIPER_SYNTH_CONFIG_LENGTH_SCALE_OFFSET),
        config.get(ValueLayout.JAVA_FLOAT, DengjenLayouts.PIPER_SYNTH_CONFIG_NOISE_SCALE_OFFSET),
        config.get(ValueLayout.JAVA_FLOAT, DengjenLayouts.PIPER_SYNTH_CONFIG_NOISE_W_OFFSET));
  }

  private static MemorySegment writeSynthConfig(Arena arena, PiperSynthConfig config) {
    MemorySegment cConfig = arena.allocate(DengjenLayouts.PIPER_SYNTH_CONFIG);
    cConfig.set(
        ValueLayout.JAVA_INT, DengjenLayouts.PIPER_SYNTH_CONFIG_SPEAKER_OFFSET, config.speaker());
    cConfig.set(
        ValueLayout.JAVA_FLOAT,
        DengjenLayouts.PIPER_SYNTH_CONFIG_LENGTH_SCALE_OFFSET,
        config.lengthScale());
    cConfig.set(
        ValueLayout.JAVA_FLOAT,
        DengjenLayouts.PIPER_SYNTH_CONFIG_NOISE_SCALE_OFFSET,
        config.noiseScale());
    cConfig.set(
        ValueLayout.JAVA_FLOAT, DengjenLayouts.PIPER_SYNTH_CONFIG_NOISE_W_OFFSET, config.noiseW());
    return cConfig;
  }
}
