package io.github.zirekhq.dengjen;

import static java.lang.foreign.ValueLayout.JAVA_INT;

import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.SymbolLookup;
import java.lang.invoke.MethodHandles;
import java.util.Optional;

/** Symbol lookups that stand in for a native library in unit tests. */
final class FakeLibrary {
  private FakeLibrary() {}

  /**
   * A lookup that resolves only {@code abiSymbol}, to a stub that returns {@code version}. The stub
   * stays valid until {@code arena} closes.
   */
  static SymbolLookup reportingAbi(String abiSymbol, int version, Arena arena) {
    MemorySegment stub =
        Linker.nativeLinker()
            .upcallStub(
                MethodHandles.constant(int.class, version), FunctionDescriptor.of(JAVA_INT), arena);
    return name -> abiSymbol.equals(name) ? Optional.of(stub) : Optional.empty();
  }
}
