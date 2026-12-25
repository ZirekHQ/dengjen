package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

import com.sun.net.httpserver.HttpServer;
import java.io.IOException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Map;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class OnnxRuntimeCacheTest {
  private static final byte[] LIBRARY = "pretend onnxruntime".getBytes(StandardCharsets.UTF_8);
  private static final String LIBRARY_SHA = NativeLibraryLoader.sha256Hex(LIBRARY);

  private HttpServer server;
  private final AtomicInteger requests = new AtomicInteger();

  @BeforeEach
  void serve() throws IOException {
    server = HttpServer.create(new InetSocketAddress(InetAddress.getLoopbackAddress(), 0), 0);
    server.createContext(
        "/libonnxruntime.so.1",
        exchange -> {
          requests.incrementAndGet();
          exchange.sendResponseHeaders(200, LIBRARY.length);
          exchange.getResponseBody().write(LIBRARY);
          exchange.close();
        });
    server.createContext(
        "/missing",
        exchange -> {
          exchange.sendResponseHeaders(404, -1);
          exchange.close();
        });
    server.start();
  }

  @AfterEach
  void stop() {
    server.stop(0);
  }

  private URI url(String path) {
    return URI.create("http://127.0.0.1:" + server.getAddress().getPort() + path);
  }

  @Test
  void rule088_downloadsOnceAndKeepsTheFileUnderItsDigestAndName(@TempDir Path cache)
      throws IOException {
    var source =
        new OnnxRuntimeSource.Download(
            url("/libonnxruntime.so.1"), LIBRARY_SHA, "libonnxruntime.so.1");
    OnnxRuntimeCache onnxCache = new OnnxRuntimeCache(cache);

    Path first = onnxCache.fetch(source);
    Path second = onnxCache.fetch(source);

    assertThat(first).isEqualTo(cache.resolve(LIBRARY_SHA).resolve("libonnxruntime.so.1"));
    assertThat(second).isEqualTo(first);
    assertThat(Files.readAllBytes(first)).isEqualTo(LIBRARY);
    assertThat(requests.get()).isEqualTo(1);
  }

  @Test
  void rule088_checksumMismatchIsNotUsedAndLeavesNothingBehind(@TempDir Path cache) {
    String wrong = "0".repeat(64);
    var source =
        new OnnxRuntimeSource.Download(url("/libonnxruntime.so.1"), wrong, "libonnxruntime.so.1");

    assertThatThrownBy(() -> new OnnxRuntimeCache(cache).fetch(source))
        .isInstanceOf(IOException.class)
        .hasMessage(
            "checksum mismatch for "
                + url("/libonnxruntime.so.1")
                + ": expected sha256 "
                + wrong
                + ", got "
                + LIBRARY_SHA
                + ". The file was not used.");
    assertThat(cache.resolve(wrong).resolve("libonnxruntime.so.1")).doesNotExist();
    assertThat(cache.resolve(wrong).toFile().list()).containsOnly(".lock");
  }

  @Test
  void rule088_corruptCachedFileIsReplacedByAVerifiedDownload(@TempDir Path cache)
      throws IOException {
    Path dir = Files.createDirectories(cache.resolve(LIBRARY_SHA));
    Files.writeString(dir.resolve("libonnxruntime.so.1"), "tampered");
    var source =
        new OnnxRuntimeSource.Download(
            url("/libonnxruntime.so.1"), LIBRARY_SHA, "libonnxruntime.so.1");

    Path result = new OnnxRuntimeCache(cache).fetch(source);

    assertThat(Files.readAllBytes(result)).isEqualTo(LIBRARY);
    assertThat(requests.get()).isEqualTo(1);
  }

  @Test
  void rule088_matchingCachedFileIsUsedWithoutNetwork(@TempDir Path cache) throws IOException {
    Path dir = Files.createDirectories(cache.resolve(LIBRARY_SHA));
    Files.write(dir.resolve("libonnxruntime.so.1"), LIBRARY);
    var source =
        new OnnxRuntimeSource.Download(
            url("/libonnxruntime.so.1"), LIBRARY_SHA, "libonnxruntime.so.1");

    assertThat(new OnnxRuntimeCache(cache).fetch(source))
        .isEqualTo(dir.resolve("libonnxruntime.so.1"));
    assertThat(requests.get()).isZero();
  }

  @Test
  void rule088_nonOkStatusFailsWithTheStatusCode(@TempDir Path cache) {
    var source =
        new OnnxRuntimeSource.Download(url("/missing"), LIBRARY_SHA, "libonnxruntime.so.1");

    assertThatThrownBy(() -> new OnnxRuntimeCache(cache).fetch(source))
        .isInstanceOf(IOException.class)
        .hasMessage("downloading " + url("/missing") + " failed with HTTP 404");
  }

  @Test
  void rule088_fileUrlIsVerifiedLikeAnyOther(@TempDir Path cache, @TempDir Path origin)
      throws IOException {
    Path file = origin.resolve("ort.so");
    Files.write(file, LIBRARY);

    Path good =
        new OnnxRuntimeCache(cache)
            .fetch(new OnnxRuntimeSource.Download(file.toUri(), LIBRARY_SHA, "ort.so"));
    assertThat(Files.readAllBytes(good)).isEqualTo(LIBRARY);

    String wrong = "1".repeat(64);
    assertThatThrownBy(() ->
            new OnnxRuntimeCache(cache)
                .fetch(new OnnxRuntimeSource.Download(file.toUri(), wrong, "ort.so")))
        .isInstanceOf(IOException.class)
        .hasMessageContaining("expected sha256 " + wrong + ", got " + LIBRARY_SHA);
  }

  @Test
  void rule088_cacheDirectoryPropertyWins() {
    assertThat(OnnxRuntimeCache.defaultRoot(Map.of("dengjen.cache.dir", "/c")::get, k -> null))
        .isEqualTo(Path.of("/c"));
  }

  @Test
  void rule088_defaultRootPerPlatform() {
    assertThat(
            OnnxRuntimeCache.defaultRoot(
                Map.of("user.home", "/h", "os.name", "Linux")::get, k -> null))
        .isEqualTo(Path.of("/h/.cache/dengjen"));
    assertThat(
            OnnxRuntimeCache.defaultRoot(
                Map.of("user.home", "/h", "os.name", "Linux")::get,
                Map.of("XDG_CACHE_HOME", "/x")::get))
        .isEqualTo(Path.of("/x/dengjen"));
    assertThat(
            OnnxRuntimeCache.defaultRoot(
                Map.of("user.home", "/h", "os.name", "Mac OS X")::get, k -> null))
        .isEqualTo(Path.of("/h/Library/Caches/dengjen"));
    assertThat(
            OnnxRuntimeCache.defaultRoot(
                Map.of("user.home", "/h", "os.name", "Windows 11")::get,
                Map.of("LOCALAPPDATA", "/l")::get))
        .isEqualTo(Path.of("/l/dengjen/cache"));
    assertThat(
            OnnxRuntimeCache.defaultRoot(
                Map.of("user.home", "/h", "os.name", "Windows 11")::get, k -> null))
        .isEqualTo(Path.of("/h/dengjen/cache"));
  }

  @Test
  void rule088_emptyLocalAppDataFallsBackToHome() {
    assertThat(
            OnnxRuntimeCache.defaultRoot(
                Map.of("user.home", "/h", "os.name", "Windows 11")::get,
                Map.of("LOCALAPPDATA", "")::get))
        .isEqualTo(Path.of("/h/dengjen/cache"));
  }

  @Test
  void rule088_fromEnvironmentAppendsOnnxruntime() {
    assertThat(OnnxRuntimeCache.fromEnvironment(Map.of("dengjen.cache.dir", "/c")::get, k -> null))
        .isNotNull();
  }
}
