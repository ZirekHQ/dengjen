package io.github.zirekhq.dengjen;

import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;

/** An error reported by {@code libdengjen-stt}. */
public final class SttException extends RuntimeException {
  private final SttErrorCode errorCode;

  /** A null or empty message becomes the code's name and a note that libdengjen-stt sent none. */
  SttException(SttErrorCode errorCode, String message) {
    super(
        message != null && !message.isEmpty()
            ? message
            : errorCode.name() + " (no message from libdengjen-stt)");
    this.errorCode = errorCode;
  }

  public SttErrorCode errorCode() {
    return errorCode;
  }

  static SttException recognizerClosed() {
    return new SttException(SttErrorCode.INVALID_HANDLE, "recognizer is closed");
  }

  /** Throws the error an {@code ExternError} out-parameter holds, freeing its message. */
  static void throwIfSet(MemorySegment externError) {
    int code = externError.get(ValueLayout.JAVA_INT, DengjenLayouts.EXTERN_ERROR_CODE_OFFSET);
    if (code != 0) {
      MemorySegment message =
          externError.get(ValueLayout.ADDRESS, DengjenLayouts.EXTERN_ERROR_MESSAGE_OFFSET);
      throw new SttException(
          SttErrorCode.fromCode(code),
          Native.takeString(message, SttLib.get().freeString, "libdengjenSttFreeString")
              .orElse(null));
    }
  }
}
