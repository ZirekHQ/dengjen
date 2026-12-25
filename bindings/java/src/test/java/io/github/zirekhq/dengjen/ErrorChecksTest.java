package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThat;

import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import org.junit.jupiter.api.Test;

class ErrorChecksTest {
  @Test
  void readMessageReturnsNullForANullPointerWithoutTouchingNativeMemory() {
    assertThat(Native.readString(MemorySegment.NULL)).isEmpty();
  }

  @Test
  void readAndFreeMessageReturnsNullForANullPointerWithoutTouchingNativeMemory() {
    MethodHandle free = MethodHandles.empty(MethodType.methodType(void.class, MemorySegment.class));
    assertThat(Native.takeString(MemorySegment.NULL, free, "libdengjenFreeString")).isEmpty();
  }

  @Test
  void checkAndThrowIsANoopForASuccessCode() {
    var externError =
        java.lang.foreign.Arena.ofAuto().allocate(DengjenLayouts.EXTERN_ERROR.byteSize());
    externError.set(
        java.lang.foreign.ValueLayout.JAVA_INT, DengjenLayouts.EXTERN_ERROR_CODE_OFFSET, 0);
    DengjenException.throwIfSet(externError);
  }
}
