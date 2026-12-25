package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.PosixFilePermissions;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.DisabledOnOs;
import org.junit.jupiter.api.condition.OS;
import org.junit.jupiter.api.io.TempDir;

class NativeLibraryLoaderTest {
  private static final byte[] CONTENT = "fake library bytes".getBytes(StandardCharsets.UTF_8);
  private static final String SHA = NativeLibraryLoader.sha256Hex(CONTENT);

  private static ClassLoader loaderWith(Path dir, String resource) {
    return new ClassLoader(null) {
      @Override
      public java.net.URL getResource(String name) {
        try {
          return name.equals(resource) ? dir.resolve("res.bin").toUri().toURL() : null;
        } catch (java.net.MalformedURLException e) {
          throw new IllegalStateException(e);
        }
      }

      @Override
      public java.io.InputStream getResourceAsStream(String name) {
        try {
          return name.equals(resource) ? Files.newInputStream(dir.resolve("res.bin")) : null;
        } catch (IOException e) {
          throw new IllegalStateException(e);
        }
      }
    };
  }

  @Test
  void sha256HexOfKnownInput() {
    assertThat(NativeLibraryLoader.sha256Hex("abc".getBytes(StandardCharsets.UTF_8)))
        .isEqualTo("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
  }

  @Test
  void rule087_extractedFileNameIsHashPlusFlattenedResourcePath(
      @TempDir Path res, @TempDir Path out) throws IOException {
    Files.write(res.resolve("res.bin"), CONTENT);
    Path extracted =
        NativeLibraryLoader.extractResource(
            "natives/linux-x86_64/liblibdengjen.so",
            loaderWith(res, "natives/linux-x86_64/liblibdengjen.so"),
            out);
    assertThat(extracted).isEqualTo(out.resolve(SHA + "-natives_linux-x86_64_liblibdengjen.so"));
    assertThat(Files.readAllBytes(extracted)).isEqualTo(CONTENT);
  }

  @Test
  void rule087_existingFileWithMatchingHashIsReusedUntouched(@TempDir Path res, @TempDir Path out)
      throws IOException {
    Files.write(res.resolve("res.bin"), CONTENT);
    ClassLoader loader = loaderWith(res, "a/b");
    Path first = NativeLibraryLoader.extractResource("a/b", loader, out);
    var stamp = Files.getLastModifiedTime(first);
    Path second = NativeLibraryLoader.extractResource("a/b", loader, out);
    assertThat(second).isEqualTo(first);
    assertThat(Files.getLastModifiedTime(second)).isEqualTo(stamp);
  }

  @Test
  void rule087_existingFileWithWrongContentIsReplaced(@TempDir Path res, @TempDir Path out)
      throws IOException {
    Files.write(res.resolve("res.bin"), CONTENT);
    ClassLoader loader = loaderWith(res, "a/b");
    Path target = out.resolve(SHA + "-a_b");
    Files.writeString(target, "tampered");
    Path result = NativeLibraryLoader.extractResource("a/b", loader, out);
    assertThat(result).isEqualTo(target);
    assertThat(Files.readAllBytes(target)).isEqualTo(CONTENT);
  }

  @Test
  @DisabledOnOs(OS.WINDOWS)
  void rule087_extractedFileIsOwnerOnly(@TempDir Path res, @TempDir Path out) throws IOException {
    Files.write(res.resolve("res.bin"), CONTENT);
    Path extracted = NativeLibraryLoader.extractResource("a/b", loaderWith(res, "a/b"), out);
    assertThat(Files.getPosixFilePermissions(extracted))
        .isEqualTo(PosixFilePermissions.fromString("rw-------"));
  }

  @Test
  void rule087_missingResourceExplainsHowToProvideTheLibrary(@TempDir Path res, @TempDir Path out)
      throws IOException {
    var loader = loaderWith(res, "x");
    assertThatThrownBy(() -> NativeLibraryLoader.extractResource("nope/lib.so", loader, out))
        .isInstanceOf(IllegalStateException.class)
        .hasMessageStartingWith("no native library found on the classpath at 'nope/lib.so'")
        .hasMessageContaining("-Ddengjen.native.library.path");
  }

  @Test
  void writeIntoKeepsTheOriginalFileNameAndReusesIdenticalContent(@TempDir Path out)
      throws IOException {
    Path first = NativeLibraryLoader.writeInto(CONTENT, out, "libonnxruntime.so");
    var stamp = Files.getLastModifiedTime(first);
    Path second = NativeLibraryLoader.writeInto(CONTENT, out, "libonnxruntime.so");
    assertThat(first).isEqualTo(out.resolve("libonnxruntime.so"));
    assertThat(Files.getLastModifiedTime(second)).isEqualTo(stamp);
    NativeLibraryLoader.writeInto(
        "other".getBytes(StandardCharsets.UTF_8), out, "libonnxruntime.so");
    assertThat(Files.readString(first)).isEqualTo("other");
  }

  @Test
  @DisabledOnOs(OS.WINDOWS)
  void rule087_extractionDirectoryIsCreatedPrivate(@TempDir Path tmp) throws IOException {
    withTmpdir(
        tmp,
        "tester",
        () -> {
          Path dir = NativeLibraryLoader.privateSubdirectory("sub");
          assertThat(dir).isEqualTo(tmp.resolve("dengjen-native-tester").resolve("sub"));
          assertThat(Files.getPosixFilePermissions(tmp.resolve("dengjen-native-tester")))
              .isEqualTo(PosixFilePermissions.fromString("rwx------"));
          assertThat(Files.getPosixFilePermissions(dir))
              .isEqualTo(PosixFilePermissions.fromString("rwx------"));
        });
  }

  @Test
  @DisabledOnOs(OS.WINDOWS)
  void rule087_extractionIntoAWorldReadableDirectoryIsRefused(@TempDir Path tmp)
      throws IOException {
    Path shared = tmp.resolve("dengjen-native-tester");
    Files.createDirectories(shared);
    Files.setPosixFilePermissions(shared, PosixFilePermissions.fromString("rwxr-xr-x"));
    withTmpdir(
        tmp,
        "tester",
        () ->
            assertThatThrownBy(() -> NativeLibraryLoader.privateSubdirectory("sub"))
                .isInstanceOf(IOException.class)
                .hasMessage(
                    "refusing to extract native library into "
                        + shared
                        + ": not private to tester"));
  }

  @Test
  @DisabledOnOs(OS.WINDOWS)
  void rule087_userNameIsSanitisedInTheDirectoryName(@TempDir Path tmp) throws IOException {
    withTmpdir(
        tmp,
        "a b/c",
        () -> {
          Path dir = NativeLibraryLoader.privateSubdirectory("s");
          assertThat(dir.getParent().getFileName()).hasToString("dengjen-native-a_b_c");
        });
  }

  @Test
  void rule087_explicitLibraryPathPropertyLoadsUnverified(@TempDir Path tmp) {
    String old = System.getProperty("dengjen.native.library.path");
    System.setProperty("dengjen.native.library.path", tmp.resolve("not-a-library.so").toString());
    try {
      assertThatThrownBy(NativeLibraryLoader::load).isInstanceOf(IllegalArgumentException.class);
    } finally {
      if (old == null) {
        System.clearProperty("dengjen.native.library.path");
      } else {
        System.setProperty("dengjen.native.library.path", old);
      }
    }
  }

  private interface ThrowingRunnable {
    void run() throws IOException;
  }

  private static void withTmpdir(Path tmp, String user, ThrowingRunnable body) throws IOException {
    String oldTmp = System.getProperty("java.io.tmpdir");
    String oldUser = System.getProperty("user.name");
    System.setProperty("java.io.tmpdir", tmp.toString());
    System.setProperty("user.name", user);
    try {
      body.run();
    } finally {
      System.setProperty("java.io.tmpdir", oldTmp);
      System.setProperty("user.name", oldUser);
    }
  }
}
