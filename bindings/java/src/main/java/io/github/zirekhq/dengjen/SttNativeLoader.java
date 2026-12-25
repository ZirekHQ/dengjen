package io.github.zirekhq.dengjen;

import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.lang.foreign.Arena;
import java.lang.foreign.SymbolLookup;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Optional;
import java.util.stream.Stream;

/**
 * Loads the speech recognition libraries (onnxruntime, sherpa-onnx, dengjen_stt) dependencies
 * first, from {@code dengjen.stt.native.dir} or from the jar's natives extracted into a private
 * directory keyed by their content.
 */
final class SttNativeLoader {
  static final String DIR_PROPERTY = "dengjen.stt.native.dir";

  /**
   * ONNX Runtime settings for speech recognition, separate from the text-to-speech ones because
   * sherpa-onnx needs the ONNX Runtime build it was compiled against.
   */
  static final String ONNXRUNTIME_PREFIX = "dengjen.stt.onnxruntime";

  private static final String STT = "dengjen_stt";
  private static final String SHERPA = "sherpa-onnx-c-api";
  private static final String RUNTIME = "onnxruntime";

  private SttNativeLoader() {}

  /** Loads the libraries dependencies-first and returns the lookup of the STT library. */
  static SymbolLookup load() {
    Path directory =
        Optional.ofNullable(System.getProperty(DIR_PROPERTY))
            .map(Path::of)
            .orElseGet(SttNativeLoader::extractFromClasspath);
    List<String> order = loadOrder(listLibraries(directory));
    Optional<SymbolLookup> stt = Optional.empty();
    for (String name : order) {
      SymbolLookup lookup = SymbolLookup.libraryLookup(directory.resolve(name), Arena.global());
      stt = name.contains(STT) ? Optional.of(lookup) : stt;
    }
    return stt.orElseThrow(
        () -> new IllegalStateException("no " + STT + " library in " + directory));
  }

  /** Orders library file names so each loads after the libraries it links against. */
  static List<String> loadOrder(List<String> names) {
    names.forEach(SttNativeLoader::requireKnown);
    return names.stream().sorted(Comparator.comparingInt(SttNativeLoader::rank)).toList();
  }

  private static int rank(String name) {
    if (name.contains(RUNTIME)) {
      return 0;
    }
    return name.contains(SHERPA) ? 1 : 2;
  }

  private static boolean isKnown(String name) {
    return name.contains(RUNTIME) || name.contains(SHERPA) || name.contains(STT);
  }

  private static void requireKnown(String name) {
    if (!isKnown(name)) {
      throw new IllegalStateException("unexpected file in the STT natives: " + name);
    }
  }

  private static List<String> listLibraries(Path directory) {
    try (Stream<Path> files = Files.list(directory)) {
      return files.map(p -> p.getFileName().toString()).filter(SttNativeLoader::isKnown).toList();
    } catch (IOException e) {
      throw new UncheckedIOException("cannot list " + directory, e);
    }
  }

  private static Path extractFromClasspath() {
    String classifier =
        NativePlatform.classifier(System.getProperty("os.name"), System.getProperty("os.arch"));
    ClassLoader loader = SttNativeLoader.class.getClassLoader();
    Optional<Path> runtime =
        OnnxRuntimeSource.resolve(ONNXRUNTIME_PREFIX, System::getProperty, loader, classifier)
            .map(OnnxRuntime::localFile)
            .map(Path::of);
    return extractManifest(loader, classifier, runtime);
  }

  static Path extractManifest(ClassLoader loader, String classifier) {
    return extractManifest(loader, classifier, Optional.empty());
  }

  /**
   * Extracts the jar's natives for {@code classifier}. The ONNX Runtime file {@code runtime} is
   * stored under the name sherpa-onnx links against: that of the jar's own copy, else the one in
   * the jar's {@code RUNTIME_NAME} entry, else its own. A jar with that entry has no copy, so it
   * needs {@code runtime}.
   */
  static Path extractManifest(ClassLoader loader, String classifier, Optional<Path> runtime) {
    String base = "natives/" + classifier + "/";
    try {
      List<String> names = manifest(loader, base, classifier);
      Optional<String> linked = linkedRuntimeName(loader, base);
      if (runtime.isPresent()) {
        return extractWithRuntime(loader, base, names, linked, runtime.get());
      }
      linked.ifPresent(SttNativeLoader::rejectMissingRuntime);
      return extractBundled(loader, base, names);
    } catch (IOException e) {
      throw new UncheckedIOException("failed to extract the STT natives", e);
    }
  }

  private static List<String> manifest(ClassLoader loader, String base, String classifier)
      throws IOException {
    try (InputStream manifest = loader.getResourceAsStream(base + "MANIFEST")) {
      if (manifest == null) {
        throw new IllegalStateException(
            "no STT natives on the classpath at '"
                + base
                + "' -- add a runtimeOnly dependency on io.github.zirekhq:dengjen-stt-natives:<version>:"
                + classifier
                + ", or set -D"
                + DIR_PROPERTY
                + " to a directory you built yourself");
      }
      return new String(manifest.readAllBytes(), StandardCharsets.UTF_8)
          .lines()
          .map(String::strip)
          .filter(name -> !name.isEmpty())
          .toList();
    }
  }

  private static Path extractBundled(ClassLoader loader, String base, List<String> names)
      throws IOException {
    Path directory =
        NativeLibraryLoader.privateSubdirectory("stt-" + contentKey(base, names, loader));
    for (String name : names) {
      NativeLibraryLoader.extractInto(base + name, loader, directory, name);
    }
    return directory;
  }

  private static Optional<String> linkedRuntimeName(ClassLoader loader, String base)
      throws IOException {
    try (InputStream in = loader.getResourceAsStream(base + "RUNTIME_NAME")) {
      return in == null
          ? Optional.empty()
          : Optional.of(new String(in.readAllBytes(), StandardCharsets.UTF_8).strip());
    }
  }

  private static void rejectMissingRuntime(String name) {
    throw new IllegalStateException(
        "the STT natives carry no "
            + name
            + " and no download is pinned for this platform -- set -D"
            + ONNXRUNTIME_PREFIX
            + ".path");
  }

  private static Path extractWithRuntime(
      ClassLoader loader, String base, List<String> names, Optional<String> linked, Path runtime)
      throws IOException {
    List<String> libraries = names.stream().filter(name -> !name.contains(RUNTIME)).toList();
    String runtimeName =
        names.stream()
            .filter(name -> name.contains(RUNTIME))
            .findFirst()
            .or(() -> linked)
            .orElse(runtime.getFileName().toString());
    if (!runtimeName.contains(RUNTIME)) {
      throw new IllegalStateException(
          "the ONNX Runtime file for speech recognition must have 'onnxruntime' in its name: "
              + runtimeName);
    }
    byte[] runtimeBytes = Files.readAllBytes(runtime);
    String key =
        NativeLibraryLoader.sha256Hex(
            (contentKey(base, libraries, loader)
                    + runtimeName
                    + ':'
                    + NativeLibraryLoader.sha256Hex(runtimeBytes))
                .getBytes(StandardCharsets.UTF_8));
    Path directory = NativeLibraryLoader.privateSubdirectory("stt-" + key);
    for (String name : libraries) {
      NativeLibraryLoader.extractInto(base + name, loader, directory, name);
    }
    NativeLibraryLoader.writeInto(runtimeBytes, directory, runtimeName);
    return directory;
  }

  /**
   * Digest of every entry's name and bytes, so two versions with equal file names never share a
   * directory.
   */
  private static String contentKey(String base, List<String> names, ClassLoader loader)
      throws IOException {
    List<String> entries = new ArrayList<>(names.size());
    for (String name : names) {
      entries.add(name + ':' + NativeLibraryLoader.sha256Hex(readEntry(loader, base, name)) + '\n');
    }
    return NativeLibraryLoader.sha256Hex(String.join("", entries).getBytes(StandardCharsets.UTF_8));
  }

  private static byte[] readEntry(ClassLoader loader, String base, String name) throws IOException {
    try (InputStream in = loader.getResourceAsStream(base + name)) {
      if (in == null) {
        throw new IllegalStateException(
            "STT natives manifest lists a missing file: " + base + name);
      }
      return in.readAllBytes();
    }
  }
}
