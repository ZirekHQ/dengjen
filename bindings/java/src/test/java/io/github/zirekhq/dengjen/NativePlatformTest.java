package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.CsvSource;

class NativePlatformTest {
  @ParameterizedTest(name = "RULE-146 {0} / {1} -> {2}")
  @CsvSource({
    "Linux,amd64,linux-x86_64",
    "Linux,x86_64,linux-x86_64",
    "Linux,x64,linux-x86_64",
    "Linux,aarch64,linux-aarch64",
    "Linux,arm64,linux-aarch64",
    "Linux,AMD64,linux-x86_64",
    "Mac OS X,aarch64,macos-aarch64",
    "Mac OS X,arm64,macos-aarch64",
    "Darwin,arm64,macos-aarch64",
    "Windows 11,amd64,windows-x64",
    "Windows 10,x86_64,windows-x64",
    "Windows Server 2022,x64,windows-x64"
  })
  void rule146_supportedPairsMapToClassifier(String os, String arch, String expected) {
    assertThat(NativePlatform.classifier(os, arch)).isEqualTo(expected);
  }

  @Test
  void rule146_windowsOnArmIsUnsupported() {
    assertThatThrownBy(() -> NativePlatform.classifier("Windows 11", "aarch64"))
        .isInstanceOf(IllegalStateException.class)
        .hasMessage("unsupported Windows architecture for a dengjen native library: aarch64");
  }

  @Test
  void rule146_macosOnIntelIsUnsupported() {
    assertThatThrownBy(() -> NativePlatform.classifier("Mac OS X", "x86_64"))
        .isInstanceOf(IllegalStateException.class)
        .hasMessage("unsupported macOS architecture for a dengjen native library: x86_64");
  }

  @Test
  void rule146_linuxOnUnknownArchitectureIsUnsupported() {
    assertThatThrownBy(() -> NativePlatform.classifier("Linux", "riscv64"))
        .isInstanceOf(IllegalStateException.class)
        .hasMessage("unsupported Linux architecture for a dengjen native library: riscv64");
  }

  @Test
  void rule146_unknownOperatingSystemIsUnsupported() {
    assertThatThrownBy(() -> NativePlatform.classifier("FreeBSD", "amd64"))
        .isInstanceOf(IllegalStateException.class)
        .hasMessage("unsupported OS for a dengjen native library: FreeBSD");
  }
}
