package io.github.zirekhq.dengjen;

import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.util.Optional;

/** An error reported by {@code libdengjen}. */
public final class DengjenException extends RuntimeException {
  private final ErrorCode errorCode;

  /** A null or empty message becomes the code's name and a note that libdengjen sent none. */
  DengjenException(ErrorCode errorCode, String message) {
    super(
        message != null && !message.isEmpty()
            ? message
            : errorCode.name() + " (no message from libdengjen)");
    this.errorCode = errorCode;
  }

  public ErrorCode errorCode() {
    return errorCode;
  }

  static DengjenException voiceClosed() {
    return new DengjenException(ErrorCode.INVALID_HANDLE, "voice is closed");
  }

  /** A blocking {@code speak} whose handler threw {@code cause}, which stopped the request. */
  static DengjenException handlerFailed(Throwable cause) {
    DengjenException failure =
        new DengjenException(ErrorCode.OPERATION_ERROR, "speak handler failed");
    failure.initCause(cause);
    return failure;
  }

  /** A native function returned NULL without setting an error. */
  static DengjenException nullResult(String function) {
    return new DengjenException(
        ErrorCode.NULL_POINTER, function + " returned NULL without an error");
  }

  /** Throws the error an {@code ExternError} out-parameter holds, freeing its message. */
  static void throwIfSet(MemorySegment externError) {
    int code = externError.get(ValueLayout.JAVA_INT, DengjenLayouts.EXTERN_ERROR_CODE_OFFSET);
    if (code != 0) {
      MemorySegment message =
          externError.get(ValueLayout.ADDRESS, DengjenLayouts.EXTERN_ERROR_MESSAGE_OFFSET);
      throw of(
          code, Native.takeString(message, DengjenLib.get().freeString, "libdengjenFreeString"));
    }
  }

  /** The error a synthesis event points to; the event owns the message. */
  static DengjenException borrowed(MemorySegment externError) {
    MemorySegment error = externError.reinterpret(DengjenLayouts.EXTERN_ERROR.byteSize());
    return of(
        error.get(ValueLayout.JAVA_INT, DengjenLayouts.EXTERN_ERROR_CODE_OFFSET),
        Native.readString(
            error.get(ValueLayout.ADDRESS, DengjenLayouts.EXTERN_ERROR_MESSAGE_OFFSET)));
  }

  private static DengjenException of(int code, Optional<String> message) {
    return new DengjenException(ErrorCode.fromCode(code), message.orElse(null));
  }
}
