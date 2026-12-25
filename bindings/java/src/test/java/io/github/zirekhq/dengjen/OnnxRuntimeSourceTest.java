package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

import java.net.URI;
import java.nio.file.Path;
import java.util.Map;
import java.util.Optional;
import java.util.function.UnaryOperator;
import org.junit.jupiter.api.Test;

class OnnxRuntimeSourceTest {
  private static final String P = "dengjen.onnxruntime";
  private static final String SHA = "ab".repeat(32);
  private static final ClassLoader LOADER = OnnxRuntimeSourceTest.class.getClassLoader();

  private static UnaryOperator<String> props(Map<String, String> map) {
    return map::get;
  }

  private static Optional<OnnxRuntimeSource> resolve(Map<String, String> map) {
    return OnnxRuntimeSource.resolve(P, props(map), LOADER, "no-such-classifier");
  }

  @Test
  void rule105_pathAloneIsALocalSource() {
    assertThat(resolve(Map.of(P + ".path", "/opt/ort/libonnxruntime.so")))
        .contains(new OnnxRuntimeSource.Local(Path.of("/opt/ort/libonnxruntime.so")));
  }

  @Test
  void rule105_pathAndUrlTogetherAreRefused() {
    var settings = Map.of(P + ".path", "/x", P + ".url", "https://h/x.so");
    assertThatThrownBy(() -> resolve(settings))
        .isInstanceOf(IllegalStateException.class)
        .hasMessage("set either -Ddengjen.onnxruntime.path or -Ddengjen.onnxruntime.url, not both");
  }

  @Test
  void rule105_urlWithoutChecksumIsRefused() {
    var settings = Map.of(P + ".url", "https://h/libonnxruntime.so");
    assertThatThrownBy(() -> resolve(settings))
        .isInstanceOf(IllegalStateException.class)
        .hasMessageStartingWith(
            "-Ddengjen.onnxruntime.url needs -Ddengjen.onnxruntime.sha256 with the SHA-256");
  }

  @Test
  void rule105_checksumWithoutUrlIsRefused() {
    var settings = Map.of(P + ".sha256", SHA);
    assertThatThrownBy(() -> resolve(settings))
        .isInstanceOf(IllegalStateException.class)
        .hasMessage("-Ddengjen.onnxruntime.sha256 is set without -Ddengjen.onnxruntime.url");
  }

  @Test
  void rule105_urlWithChecksumDownloadsUnderTheUrlsLastSegment() {
    assertThat(resolve(Map.of(P + ".url", "https://h/a/b/libonnxruntime.so.1", P + ".sha256", SHA)))
        .contains(
            new OnnxRuntimeSource.Download(
                URI.create("https://h/a/b/libonnxruntime.so.1"), SHA, "libonnxruntime.so.1"));
  }

  @Test
  void rule105_explicitFileNameOverridesTheUrlSegment() {
    assertThat(
            resolve(
                Map.of(
                    P + ".url",
                    "https://h/download?id=7",
                    P + ".sha256",
                    SHA,
                    P + ".file",
                    "ort.so")))
        .contains(
            new OnnxRuntimeSource.Download(URI.create("https://h/download?id=7"), SHA, "ort.so"));
  }

  @Test
  void rule105_checksumIsLowerCased() {
    var source =
        new OnnxRuntimeSource.Download(URI.create("https://h/x.so"), SHA.toUpperCase(), "x.so");
    assertThat(source.sha256()).isEqualTo(SHA);
  }

  @Test
  void rule105_nonHexOrShortChecksumIsRefused() {
    URI url = URI.create("https://h/x.so");
    assertThatThrownBy(() -> new OnnxRuntimeSource.Download(url, "zz", "x.so"))
        .isInstanceOf(IllegalArgumentException.class)
        .hasMessage("not a SHA-256 hex digest: zz");
  }

  @Test
  void rule105_fileNameMustBePlain() {
    URI url = URI.create("https://h/x");
    assertThatThrownBy(() -> new OnnxRuntimeSource.Download(url, SHA, "../x.so"))
        .isInstanceOf(IllegalArgumentException.class)
        .hasMessage("not a plain library file name: ../x.so");
    assertThatThrownBy(() -> new OnnxRuntimeSource.Download(url, SHA, ""))
        .isInstanceOf(IllegalArgumentException.class);
  }

  @Test
  void rule105_httpHttpsAndFileSchemesAreAllowed() {
    for (String scheme :
        new String[] {"http://h/x.so", "https://h/x.so", "file:///tmp/x.so", "HTTP://h/x.so"}) {
      assertThat(new OnnxRuntimeSource.Download(URI.create(scheme), SHA, "x.so").url())
          .isEqualTo(URI.create(scheme));
    }
  }

  @Test
  void rule105_otherSchemesAreRefused() {
    URI ftp = URI.create("ftp://h/x.so");
    assertThatThrownBy(() -> new OnnxRuntimeSource.Download(ftp, SHA, "x.so"))
        .isInstanceOf(IllegalArgumentException.class)
        .hasMessage("ONNX Runtime URL must be https, http or file: ftp://h/x.so");
    URI path = URI.create("/just/a/path");
    assertThatThrownBy(() -> new OnnxRuntimeSource.Download(path, SHA, "x.so"))
        .isInstanceOf(IllegalArgumentException.class);
  }

  @Test
  void rule105_noSettingAndNoPinnedDefaultYieldsNothing() {
    assertThat(resolve(Map.of())).isEmpty();
  }

  @Test
  void rule105_jarPinsADefaultForLinuxX86_64() {
    Optional<OnnxRuntimeSource> pinned =
        OnnxRuntimeSource.resolve(P, props(Map.of()), LOADER, "linux-x86_64");
    assertThat(pinned).isPresent();
    var download = (OnnxRuntimeSource.Download) pinned.get();
    assertThat(download.url().getScheme()).isEqualTo("https");
    assertThat(download.sha256()).matches("[0-9a-f]{64}");
    assertThat(download.fileName()).isEqualTo("libonnxruntime.so");
  }

  @Test
  void rule088_explicitSettingBeatsThePinnedDefault() {
    assertThat(
            OnnxRuntimeSource.resolve(
                P, props(Map.of(P + ".path", "/mine.so")), LOADER, "linux-x86_64"))
        .contains(new OnnxRuntimeSource.Local(Path.of("/mine.so")));
  }

  @Test
  void rule088_pinnedDefaultNeverOverridesAnExportedOrtDylibPath() {
    assertThat(
            OnnxRuntime.resolveSource(
                props(Map.of()),
                Map.of("ORT_DYLIB_PATH", "/env/ort.so")::get,
                LOADER,
                "linux-x86_64",
                true))
        .isEmpty();
  }

  @Test
  void rule088_pinnedDefaultDoesNotApplyWhenTheLibraryEmbedsOnnxRuntime() {
    assertThat(OnnxRuntime.resolveSource(props(Map.of()), k -> null, LOADER, "linux-x86_64", false))
        .isEmpty();
  }

  @Test
  void rule088_explicitSettingStillAppliesWhenOrtDylibPathIsExported() {
    assertThat(
            OnnxRuntime.resolveSource(
                props(Map.of(P + ".path", "/mine.so")),
                Map.of("ORT_DYLIB_PATH", "/env/ort.so")::get,
                LOADER,
                "linux-x86_64",
                true))
        .contains(new OnnxRuntimeSource.Local(Path.of("/mine.so")));
  }

  @Test
  void rule088_blankOrtDylibPathDoesNotBlockThePinnedDefault() {
    assertThat(
            OnnxRuntime.resolveSource(
                props(Map.of()), Map.of("ORT_DYLIB_PATH", "  ")::get, LOADER, "linux-x86_64", true))
        .isPresent();
  }

  @Test
  void rule088_applyWithoutASetterExplainsTheNativeLibraryEmbedsOnnxRuntime() {
    assertThatThrownBy(() -> OnnxRuntime.apply("/x.so", Optional.empty()))
        .isInstanceOf(IllegalStateException.class)
        .hasMessage("-Ddengjen.onnxruntime.path is set but this native library embeds onnxruntime");
  }
}
