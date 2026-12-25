package io.github.zirekhq.dengjen;

import java.util.Locale;

/** Maps the JVM's OS and architecture to a native classifier; others are refused. */
final class NativePlatform {
  private enum Os {
    LINUX("linux"),
    MACOS("macos"),
    WINDOWS("windows");

    private final String classifier;

    Os(String classifier) {
      this.classifier = classifier;
    }
  }

  private enum Arch {
    ARM64,
    X64,
    OTHER
  }

  private static final String AARCH64 = "aarch64";

  private NativePlatform() {}

  static String classifier(String osName, String osArch) {
    Os os = os(osName);
    return os.classifier + "-" + arch(os, osName, osArch);
  }

  private static Os os(String osName) {
    String lower = osName.toLowerCase(Locale.ROOT);
    if (lower.contains("linux")) {
      return Os.LINUX;
    }
    if (lower.contains("mac") || lower.contains("darwin")) {
      return Os.MACOS;
    }
    if (lower.contains("windows")) {
      return Os.WINDOWS;
    }
    throw new IllegalStateException("unsupported OS for a dengjen native library: " + osName);
  }

  private static String arch(Os os, String osName, String osArch) {
    return switch (os) {
      case WINDOWS ->
          requireArch(
              family(osArch) == Arch.X64,
              "x64",
              "unsupported Windows architecture for a dengjen native library: " + osArch);
      case MACOS ->
          requireArch(
              family(osArch) == Arch.ARM64,
              AARCH64,
              "unsupported macOS architecture for a dengjen native library: " + osArch);
      case LINUX ->
          switch (family(osArch)) {
            case ARM64 -> AARCH64;
            case X64 -> "x86_64";
            case OTHER ->
                throw new IllegalStateException(
                    "unsupported "
                        + osName
                        + " architecture for a dengjen native library: "
                        + osArch);
          };
    };
  }

  private static String requireArch(boolean supported, String arch, String refusal) {
    if (!supported) {
      throw new IllegalStateException(refusal);
    }
    return arch;
  }

  private static Arch family(String osArch) {
    return switch (osArch.toLowerCase(Locale.ROOT)) {
      case "aarch64", "arm64" -> Arch.ARM64;
      case "x86_64", "amd64", "x64" -> Arch.X64;
      default -> Arch.OTHER;
    };
  }
}
