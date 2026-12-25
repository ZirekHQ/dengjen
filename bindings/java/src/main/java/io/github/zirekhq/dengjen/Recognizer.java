package io.github.zirekhq.dengjen;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.util.Optional;
import java.util.concurrent.locks.ReentrantLock;

/**
 * Offline speech recognizer backed by libdengjen-stt. One lock covers each recognition and the
 * close, so {@link #close()} waits for a running decode.
 */
public final class Recognizer implements AutoCloseable {
  private final ReentrantLock lock = new ReentrantLock();
  private Optional<MemorySegment> handle;

  private Recognizer(MemorySegment handle) {
    this.handle = Optional.of(handle);
  }

  /** Test seam: a recognizer holding a NULL handle; close it before any other use. */
  static Recognizer closedForTest() {
    return new Recognizer(MemorySegment.NULL);
  }

  /** Loads the model in {@code modelDir} after checking it hashes to {@code sha256}. */
  public static Recognizer load(String modelDir, String sha256, int numThreads) {
    SttLib stt = SttLib.get();
    try (Arena arena = Arena.ofConfined()) {
      MemorySegment config = arena.allocate(SttLib.STT_CONFIG);
      config.set(
          ValueLayout.JAVA_INT,
          SttLib.STT_CONFIG_STRUCT_SIZE_OFFSET,
          (int) SttLib.STT_CONFIG.byteSize());
      config.set(ValueLayout.JAVA_INT, SttLib.STT_CONFIG_NUM_THREADS_OFFSET, numThreads);
      MemorySegment cModelDir = arena.allocateFrom(modelDir);
      MemorySegment cSha256 = arena.allocateFrom(sha256);
      MemorySegment outError = arena.allocate(DengjenLayouts.EXTERN_ERROR);
      MemorySegment loaded =
          Native.call(
              "libdengjenSttLoad",
              () -> (MemorySegment) stt.load.invokeExact(cModelDir, config, cSha256, outError));
      SttException.throwIfSet(outError);
      return new Recognizer(loaded);
    }
  }

  /**
   * Transcribes mono samples in [-1, 1] recorded at {@code sampleRate}. A concurrent {@link
   * #close()} waits for the decode to finish.
   */
  public String recognize(float[] samples, int sampleRate) {
    lock.lock();
    try {
      return recognizeWith(handle.orElseThrow(SttException::recognizerClosed), samples, sampleRate);
    } finally {
      lock.unlock();
    }
  }

  @Override
  public void close() {
    lock.lock();
    try {
      Optional<MemorySegment> closing = handle;
      handle = Optional.empty();
      closing
          .filter(pointer -> !Native.isNull(pointer))
          .ifPresent(pointer ->
              Native.run(
                  "libdengjenSttUnload",
                  () -> {
                    SttLib.get().unload.invokeExact(pointer);
                  }));
    } finally {
      lock.unlock();
    }
  }

  private static String recognizeWith(MemorySegment recognizer, float[] samples, int sampleRate) {
    try (Arena arena = Arena.ofConfined()) {
      MemorySegment buffer = arena.allocateFrom(ValueLayout.JAVA_FLOAT, samples);
      MemorySegment outError = arena.allocate(DengjenLayouts.EXTERN_ERROR);
      MemorySegment text =
          Native.call(
              "libdengjenSttRecognize",
              () ->
                  (MemorySegment)
                      SttLib.get()
                          .recognize
                          .invokeExact(
                              recognizer, buffer, (long) samples.length, sampleRate, outError));
      SttException.throwIfSet(outError);
      return Native.takeString(text, SttLib.get().freeString, "libdengjenSttFreeString")
          .orElse(null);
    }
  }
}
