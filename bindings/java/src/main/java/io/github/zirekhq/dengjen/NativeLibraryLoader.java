package io.github.zirekhq.dengjen;

import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.lang.foreign.Arena;
import java.lang.foreign.SymbolLookup;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.Optional;

/**
 * Finds {@code libdengjen}: the {@code dengjen.native.library.path} override as is, else the
 * classpath copy for this platform, extracted into a per-user directory only that user can open.
 */
final class NativeLibraryLoader {
  static final String PATH_PROPERTY = "dengjen.native.library.path";

  private NativeLibraryLoader() {}

  static SymbolLookup load() {
    Path library =
        Optional.ofNullable(System.getProperty(PATH_PROPERTY))
            .map(Path::of)
            .orElseGet(NativeLibraryLoader::extractBundled);
    return SymbolLookup.libraryLookup(library, Arena.global());
  }

  private static Path extractBundled() {
    String classifier =
        NativePlatform.classifier(System.getProperty("os.name"), System.getProperty("os.arch"));
    String resourcePath = "natives/" + classifier + "/" + System.mapLibraryName("libdengjen");
    try {
      return extractResource(resourcePath, NativeLibraryLoader.class.getClassLoader());
    } catch (IOException e) {
      throw new UncheckedIOException("failed to extract native library " + resourcePath, e);
    }
  }

  static Path extractResource(String resourcePath, ClassLoader loader) throws IOException {
    return extractResource(resourcePath, loader, extractionDirectory());
  }

  /** Extracts under a name that starts with the content's digest, reusing a matching copy. */
  static Path extractResource(String resourcePath, ClassLoader loader, Path directory)
      throws IOException {
    byte[] content = readResource(resourcePath, loader);
    String hash = sha256Hex(content);
    Path target = directory.resolve(hash + "-" + resourcePath.replace('/', '_'));
    if (!(Files.isRegularFile(target) && sha256Hex(Files.readAllBytes(target)).equals(hash))) {
      PrivateFiles.writeAtomically(content, directory, target);
    }
    return target;
  }

  /**
   * Extracts the resource under its original file name, so the loader resolves sibling libraries.
   */
  static Path extractInto(String resourcePath, ClassLoader loader, Path directory, String fileName)
      throws IOException {
    return writeInto(readResource(resourcePath, loader), directory, fileName);
  }

  /** Writes {@code content} as {@code directory/fileName} unless that file already holds it. */
  static Path writeInto(byte[] content, Path directory, String fileName) throws IOException {
    Path target = directory.resolve(fileName);
    if (!(Files.isRegularFile(target) && Arrays.equals(Files.readAllBytes(target), content))) {
      PrivateFiles.writeAtomically(content, directory, target);
    }
    return target;
  }

  /** An owner-only directory inside the checked per-user extraction directory. */
  static Path privateSubdirectory(String name) throws IOException {
    return PrivateFiles.createDirectories(extractionDirectory().resolve(name));
  }

  static String sha256Hex(byte[] content) {
    return PrivateFiles.hex(PrivateFiles.sha256().digest(content));
  }

  private static byte[] readResource(String resourcePath, ClassLoader loader) throws IOException {
    try (InputStream in = loader.getResourceAsStream(resourcePath)) {
      if (in == null) {
        throw new IllegalStateException(
            "no native library found on the classpath at '"
                + resourcePath
                + "' -- add a runtimeOnly dependency on the matching "
                + "io.github.zirekhq:dengjen-tts:<version>:<classifier> "
                + "artifact, or set -Ddengjen.native.library.path to a library you built "
                + "yourself");
      }
      return in.readAllBytes();
    }
  }

  /**
   * {@code <tmpdir>/dengjen-native-<user>}. On POSIX file systems it must belong to the current
   * user and carry mode {@code rwx------}, else extraction is refused.
   */
  private static Path extractionDirectory() throws IOException {
    String user = System.getProperty("user.name", "unknown").replaceAll("[^A-Za-z0-9_.-]", "_");
    Path directory =
        PrivateFiles.createDirectories(
            Path.of(System.getProperty("java.io.tmpdir"), "dengjen-native-" + user));
    if (PrivateFiles.isPosix() && !isPrivate(directory)) {
      throw new IOException(
          "refusing to extract native library into " + directory + ": not private to " + user);
    }
    return directory;
  }

  private static boolean isPrivate(Path directory) throws IOException {
    return ownedByCurrentUser(directory)
        && Files.getPosixFilePermissions(directory).equals(PrivateFiles.OWNER_ONLY_DIRECTORY);
  }

  /** Compares the directory's owner with that of a file this process creates in it. */
  private static boolean ownedByCurrentUser(Path directory) throws IOException {
    Path probe = PrivateFiles.createTempFile(directory, "owner-", ".probe");
    try {
      return Files.getOwner(directory).equals(Files.getOwner(probe));
    } finally {
      Files.deleteIfExists(probe);
    }
  }
}
