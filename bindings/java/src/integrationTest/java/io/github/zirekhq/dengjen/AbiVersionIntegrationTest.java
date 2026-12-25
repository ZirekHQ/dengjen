package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThat;

import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.ValueLayout;
import java.lang.invoke.MethodHandle;
import org.junit.jupiter.api.Test;

class AbiVersionIntegrationTest {
  @Test
  void rule086_bindingExpectsAbi1AndTheLoadedLibraryReportsAbi1() throws Throwable {
    MethodHandle abi =
        Linker.nativeLinker()
            .downcallHandle(
                NativeLibraryLoader.load().find("libdengjenAbiVersion").orElseThrow(),
                FunctionDescriptor.of(ValueLayout.JAVA_INT));
    assertThat(DengjenLib.EXPECTED_ABI_VERSION).isEqualTo(1);
    assertThat((int) abi.invokeExact()).isEqualTo(DengjenLib.EXPECTED_ABI_VERSION);
  }

  @Test
  void rule086_bindingInitialisesAgainstTheMatchingLibrary() {
    assertThat(DengjenLib.get().freeString).isNotNull();
  }
}
