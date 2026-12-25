package io.github.zirekhq.dengjen;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.util.Optional;
import java.util.function.UnaryOperator;

/**
 * Points a dynamically linked native library at the onnxruntime the {@code dengjen.onnxruntime.*}
 * system properties name, downloading it first when they give a URL; applied once per process.
 */
final class OnnxRuntime {
  static final String PREFIX = "dengjen.onnxruntime";
  static final String PATH_PROPERTY = PREFIX + ".path";

  private static boolean configured;

  private OnnxRuntime() {}

  /**
   * Applies the configured onnxruntime once per process. Without any setting, and no default pinned
   * in the jar, the native side falls back to {@code ORT_DYLIB_PATH} and the platform loader search
   * path.
   */
  static synchronized void configure() {
    if (!configured) {
      configure(resolvePath(), DengjenLib.get().setOrtDylibPath);
    }
  }

  private static Optional<String> resolvePath() {
    String classifier =
        NativePlatform.classifier(System.getProperty("os.name"), System.getProperty("os.arch"));
    return resolveSource(
            System::getProperty,
            System::getenv,
            OnnxRuntime.class.getClassLoader(),
            classifier,
            DengjenLib.get().setOrtDylibPath.isPresent())
        .map(OnnxRuntime::localFile);
  }

  /**
   * The source to apply. A jar's pinned default never overrides an {@code ORT_DYLIB_PATH} the user
   * already exported, and never applies to a native library that embeds onnxruntime ({@code
   * canSetPath} false); an explicit {@code -D} setting still does.
   */
  static Optional<OnnxRuntimeSource> resolveSource(
      UnaryOperator<String> properties,
      UnaryOperator<String> environment,
      ClassLoader loader,
      String classifier,
      boolean canSetPath) {
    boolean explicit =
        properties.apply(PREFIX + ".path") != null || properties.apply(PREFIX + ".url") != null;
    boolean exported =
        Optional.ofNullable(environment.apply("ORT_DYLIB_PATH"))
            .filter(p -> !p.isBlank())
            .isPresent();
    if (!explicit && (!canSetPath || exported)) {
      return Optional.empty();
    }
    return OnnxRuntimeSource.resolve(PREFIX, properties, loader, classifier);
  }

  /** The file for {@code source}, downloaded into the per-user cache when it is remote. */
  static String localFile(OnnxRuntimeSource source) {
    return switch (source) {
      case OnnxRuntimeSource.Local local -> local.file().toString();
      case OnnxRuntimeSource.Download download -> {
        try {
          yield OnnxRuntimeCache.fromEnvironment(System::getProperty, System::getenv)
              .fetch(download)
              .toString();
        } catch (IOException e) {
          throw new UncheckedIOException("cannot get ONNX Runtime from " + download.url(), e);
        }
      }
    };
  }

  static synchronized void configure(Optional<String> path, Optional<MethodHandle> setter) {
    if (!configured && path.isPresent()) {
      apply(path.get(), setter);
      configured = true;
    }
  }

  static void apply(String path, Optional<MethodHandle> setter) {
    MethodHandle setPath =
        setter.orElseThrow(() ->
            new IllegalStateException(
                "-D" + PATH_PROPERTY + " is set but this native library embeds onnxruntime"));
    try (Arena arena = Arena.ofConfined()) {
      MemorySegment cPath = arena.allocateFrom(path);
      MemorySegment outError = arena.allocate(DengjenLayouts.EXTERN_ERROR);
      Native.run(
          "libdengjenSetOrtDylibPath",
          () -> {
            setPath.invokeExact(cPath, outError);
          });
      DengjenException.throwIfSet(outError);
    }
  }
}
