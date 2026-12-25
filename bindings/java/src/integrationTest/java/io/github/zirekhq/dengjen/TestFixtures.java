package io.github.zirekhq.dengjen;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import org.junit.jupiter.api.Assumptions;

/**
 * Real voices come from environment variables; an absent variable skips, an unloadable file fails.
 * The synthetic Piper voice is built from a checked-in network and always runs.
 */
final class TestFixtures {
  static final String STD_VAR = "LIBDENGJEN_TEST_PIPER_STD";
  static final String RT_VAR = "LIBDENGJEN_TEST_PIPER_RT";

  private TestFixtures() {}

  static Path syntheticPiperConfigPath(Path tempDir) {
    try {
      Path modelSrc =
          Path.of("../../crates/dengjen/models/piper/tests/fixtures/synthetic_piper_batch.onnx");
      Path modelDst = tempDir.resolve("model.onnx");
      Files.copy(modelSrc, modelDst);

      String configJson =
          """
          {
              "key": null,
              "language": {"code": "en-US"},
              "audio": {"sample_rate": 22050, "quality": null},
              "num_speakers": 1,
              "speaker_id_map": {"default": 0},
              "streaming": false,
              "espeak": {"voice": "en-us"},
              "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
              "num_symbols": 8,
              "phoneme_map": {},
              "phoneme_id_map": {"^": [1], "$": [2], "_": [3], "t": [4]},
              "phoneme_type": "text",
              "hop_length": 256
          }
          """;
      Path configPath = tempDir.resolve("model.onnx.json");
      Files.writeString(configPath, configJson);
      return configPath;
    } catch (IOException e) {
      throw new UncheckedIOException(e);
    }
  }

  static String stdConfig() {
    return configFrom(STD_VAR);
  }

  static String rtConfig() {
    return configFrom(RT_VAR);
  }

  private static String configFrom(String variable) {
    String value = System.getenv(variable);
    Assumptions.assumeTrue(value != null && !value.isBlank(), variable + " is not set");
    if (!Files.isRegularFile(Path.of(value))) {
      throw new IllegalStateException(variable + " is set but " + value + " is not a file");
    }
    return value;
  }

  static Voice loadStd() {
    return Voice.load(stdConfig());
  }

  static Voice loadRt() {
    return Voice.load(rtConfig());
  }
}
