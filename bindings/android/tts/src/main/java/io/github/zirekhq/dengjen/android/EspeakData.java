package io.github.zirekhq.dengjen.android;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.channels.FileChannel;
import java.nio.file.Files;
import java.nio.file.StandardOpenOption;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;

/** Unpacks the eSpeak NG data bundled in the AAR, because eSpeak NG reads only real files. */
final class EspeakData {
  interface Source {
    InputStream open() throws IOException;
  }

  private static final String PREFIX = "espeak-";
  private static final String STAGING_PREFIX = "unpack-";
  private static final String MARKER = "espeak-ng-data/phontab";
  private static final long ABANDONED_AFTER_MILLIS = 60 * 60 * 1000L;

  private EspeakData() {}

  /**
   * Returns the directory holding {@code espeak-ng-data} for {@code version}, unpacking it under
   * {@code root} first when it is not there, and deleting the other versions and abandoned unpacks.
   */
  static synchronized File install(Source zip, String version, File root) throws IOException {
    File target = new File(root, PREFIX + version);
    if (!target.isDirectory()) {
      publish(zip, root, target);
    }
    removeOtherVersions(root, target);
    removeAbandonedUnpacks(root);
    return target;
  }

  /** Renames a complete unpack into place, so a directory at {@code target} is never partial. */
  private static void publish(Source zip, File root, File target) throws IOException {
    Files.createDirectories(root.toPath());
    File staging = Files.createTempDirectory(root.toPath(), STAGING_PREFIX).toFile();
    try {
      unpack(zip, staging);
      if (!new File(staging, MARKER).isFile()) {
        throw new IOException("the eSpeak NG data archive has no " + MARKER);
      }
      if (!staging.renameTo(target) && !target.isDirectory()) {
        throw new IOException("cannot move the unpacked eSpeak NG data to " + target);
      }
    } finally {
      delete(staging);
    }
  }

  private static void unpack(Source zip, File into) throws IOException {
    try (ZipInputStream in = new ZipInputStream(zip.open())) {
      for (ZipEntry e = in.getNextEntry(); e != null; e = in.getNextEntry()) {
        File out = resolve(into, e.getName());
        if (e.isDirectory()) {
          Files.createDirectories(out.toPath());
        } else {
          Files.createDirectories(out.getParentFile().toPath());
          Files.copy(in, out.toPath());
          sync(out);
        }
      }
    }
  }

  /** Without this a power loss can leave truncated files inside a directory already in place. */
  private static void sync(File file) throws IOException {
    try (FileChannel channel = FileChannel.open(file.toPath(), StandardOpenOption.WRITE)) {
      channel.force(true);
    }
  }

  private static File resolve(File into, String name) throws IOException {
    File out = new File(into, name);
    if (!out.getCanonicalPath().startsWith(into.getCanonicalPath() + File.separator)) {
      throw new IOException("the eSpeak NG data archive has an unsafe entry: " + name);
    }
    return out;
  }

  private static void removeOtherVersions(File root, File keep) {
    deleteAll(
        root.listFiles((dir, name) -> name.startsWith(PREFIX) && !name.equals(keep.getName())));
  }

  /** The age limit spares the unpack another process of the app may be running. */
  private static void removeAbandonedUnpacks(File root) {
    long cutoff = System.currentTimeMillis() - ABANDONED_AFTER_MILLIS;
    deleteAll(
        root.listFiles(
            f -> f.getName().startsWith(STAGING_PREFIX) && f.lastModified() < cutoff));
  }

  private static void deleteAll(File[] files) {
    if (files != null) {
      for (File f : files) {
        delete(f);
      }
    }
  }

  /** Best effort: a leftover costs disk space and nothing reads it. */
  private static void delete(File file) {
    File[] children = file.listFiles();
    if (children != null) {
      for (File child : children) {
        delete(child);
      }
    }
    file.delete();
  }
}
