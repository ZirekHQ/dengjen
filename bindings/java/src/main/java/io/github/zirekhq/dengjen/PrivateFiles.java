package io.github.zirekhq.dengjen;

import java.io.IOException;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.attribute.FileAttribute;
import java.nio.file.attribute.PosixFilePermission;
import java.nio.file.attribute.PosixFilePermissions;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.HexFormat;
import java.util.Set;

/** Owner-only files and directories, atomic replacement and SHA-256 digests. */
final class PrivateFiles {
  static final Set<PosixFilePermission> OWNER_ONLY_DIRECTORY =
      PosixFilePermissions.fromString("rwx------");

  private static final boolean POSIX =
      FileSystems.getDefault().supportedFileAttributeViews().contains("posix");

  private PrivateFiles() {}

  static boolean isPosix() {
    return POSIX;
  }

  /**
   * Creates {@code directory} and its parents, owner-only where the file system has POSIX modes.
   */
  static Path createDirectories(Path directory) throws IOException {
    return Files.createDirectories(directory, attributes("rwx------"));
  }

  /** A new owner-only temporary file in {@code directory}. */
  static Path createTempFile(Path directory, String prefix, String suffix) throws IOException {
    return Files.createTempFile(directory, prefix, suffix, attributes("rw-------"));
  }

  /**
   * Replaces {@code target} with {@code content} through an owner-only file in {@code directory}.
   */
  static void writeAtomically(byte[] content, Path directory, Path target) throws IOException {
    Path partial = createTempFile(directory, "partial-", ".tmp");
    try {
      Files.write(partial, content);
      moveIntoPlace(partial, target);
    } catch (IOException | RuntimeException e) {
      Files.deleteIfExists(partial);
      throw e;
    }
  }

  /** Renames atomically where the file system allows it, else with a plain replace. */
  static void moveIntoPlace(Path partial, Path target) throws IOException {
    try {
      Files.move(
          partial, target, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
    } catch (AtomicMoveNotSupportedException e) {
      Files.move(partial, target, StandardCopyOption.REPLACE_EXISTING);
    }
  }

  static MessageDigest sha256() {
    try {
      return MessageDigest.getInstance("SHA-256");
    } catch (NoSuchAlgorithmException e) {
      throw new IllegalStateException("SHA-256 unavailable", e);
    }
  }

  static String hex(byte[] digest) {
    return HexFormat.of().formatHex(digest);
  }

  private static FileAttribute<?>[] attributes(String mode) {
    return POSIX
        ? new FileAttribute<?>[] {
          PosixFilePermissions.asFileAttribute(PosixFilePermissions.fromString(mode))
        }
        : new FileAttribute<?>[0];
  }
}
