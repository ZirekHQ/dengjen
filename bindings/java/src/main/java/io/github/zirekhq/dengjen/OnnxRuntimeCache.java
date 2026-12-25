package io.github.zirekhq.dengjen;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.channels.FileChannel;
import java.nio.channels.FileLock;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.security.DigestInputStream;
import java.security.MessageDigest;
import java.time.Duration;
import java.util.Locale;
import java.util.Optional;
import java.util.function.UnaryOperator;

/**
 * Downloads an ONNX Runtime library once and keeps it under {@code <cache>/<sha256>/<file name>}.
 *
 * <p>A file is only ever reused for the digest that names its directory. The download streams into
 * a temporary file while it is hashed and is renamed into place only when the digest matches. A
 * file lock on the directory keeps two processes from downloading the same file at once.
 */
final class OnnxRuntimeCache {
  static final String CACHE_DIR_PROPERTY = "dengjen.cache.dir";

  private static final String APP_DIRECTORY = "dengjen";

  private static final Duration TIMEOUT = Duration.ofMinutes(5);
  private static final Duration CONNECT_TIMEOUT = Duration.ofSeconds(30);

  private final Path root;

  OnnxRuntimeCache(Path root) {
    this.root = root;
  }

  /** The cache under {@value #CACHE_DIR_PROPERTY}, or the platform's per-user cache directory. */
  static OnnxRuntimeCache fromEnvironment(
      UnaryOperator<String> properties, UnaryOperator<String> environment) {
    return new OnnxRuntimeCache(defaultRoot(properties, environment).resolve("onnxruntime"));
  }

  static Path defaultRoot(UnaryOperator<String> properties, UnaryOperator<String> environment) {
    Optional<String> override = Optional.ofNullable(properties.apply(CACHE_DIR_PROPERTY));
    if (override.isPresent()) {
      return Path.of(override.get());
    }
    String home = properties.apply("user.home");
    String os = String.valueOf(properties.apply("os.name")).toLowerCase(Locale.ROOT);
    if (os.startsWith("windows")) {
      return Optional.ofNullable(environment.apply("LOCALAPPDATA"))
          .filter(local -> !local.isEmpty())
          .map(local -> Path.of(local, APP_DIRECTORY, "cache"))
          .orElseGet(() -> Path.of(home, APP_DIRECTORY, "cache"));
    }
    if (os.startsWith("mac")) {
      return Path.of(home, "Library", "Caches", APP_DIRECTORY);
    }
    return Optional.ofNullable(environment.apply("XDG_CACHE_HOME"))
        .filter(xdg -> !xdg.isEmpty())
        .map(xdg -> Path.of(xdg, APP_DIRECTORY))
        .orElseGet(() -> Path.of(home, ".cache", APP_DIRECTORY));
  }

  /** Returns the verified library for {@code source}, downloading it when the cache lacks it. */
  Path fetch(OnnxRuntimeSource.Download source) throws IOException {
    Path directory = Files.createDirectories(root.resolve(source.sha256()));
    Path target = directory.resolve(source.fileName());
    if (matches(target, source.sha256())) {
      return target;
    }
    try (FileChannel lockFile =
            FileChannel.open(
                directory.resolve(".lock"), StandardOpenOption.CREATE, StandardOpenOption.WRITE);
        FileLock ignored = lockFile.lock()) {
      // Another process may have finished the download while this one waited for the lock.
      if (!matches(target, source.sha256())) {
        downloadVerified(source, directory, target);
      }
    }
    return target;
  }

  private static void downloadVerified(
      OnnxRuntimeSource.Download source, Path directory, Path target) throws IOException {
    Path partial = Files.createTempFile(directory, "partial-", ".tmp");
    try {
      String actual = download(source, partial);
      if (!actual.equals(source.sha256())) {
        throw new IOException(
            "checksum mismatch for "
                + source.url()
                + ": expected sha256 "
                + source.sha256()
                + ", got "
                + actual
                + ". The file was not used.");
      }
      PrivateFiles.moveIntoPlace(partial, target);
    } finally {
      Files.deleteIfExists(partial);
    }
  }

  private static String download(OnnxRuntimeSource.Download source, Path partial)
      throws IOException {
    if ("file".equalsIgnoreCase(source.url().getScheme())) {
      try (InputStream in = Files.newInputStream(Path.of(source.url()))) {
        return copyHashing(in, partial);
      }
    }
    HttpClient client =
        HttpClient.newBuilder()
            .followRedirects(HttpClient.Redirect.NORMAL)
            .connectTimeout(CONNECT_TIMEOUT)
            .build();
    HttpRequest request = HttpRequest.newBuilder(source.url()).timeout(TIMEOUT).GET().build();
    try {
      HttpResponse<InputStream> response =
          client.send(request, HttpResponse.BodyHandlers.ofInputStream());
      try (InputStream in = response.body()) {
        if (response.statusCode() != 200) {
          throw new IOException(
              "downloading " + source.url() + " failed with HTTP " + response.statusCode());
        }
        return copyHashing(in, partial);
      }
    } catch (InterruptedException e) {
      Thread.currentThread().interrupt();
      throw new IOException("interrupted while downloading " + source.url(), e);
    }
  }

  private static String copyHashing(InputStream in, Path partial) throws IOException {
    try (OutputStream out = Files.newOutputStream(partial)) {
      return hashWhileCopying(in, out);
    }
  }

  private static boolean matches(Path file, String sha256) throws IOException {
    if (!Files.isRegularFile(file)) {
      return false;
    }
    try (InputStream in = Files.newInputStream(file)) {
      return hashWhileCopying(in, OutputStream.nullOutputStream()).equals(sha256);
    }
  }

  private static String hashWhileCopying(InputStream in, OutputStream out) throws IOException {
    MessageDigest digest = PrivateFiles.sha256();
    try (DigestInputStream hashing = new DigestInputStream(in, digest)) {
      hashing.transferTo(out);
    }
    return PrivateFiles.hex(digest.digest());
  }
}
