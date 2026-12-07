package io.github.zirekhq.dengjen.android;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertThrows;

import java.io.BufferedReader;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.channels.FileChannel;
import java.nio.channels.FileLock;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.nio.file.StandardOpenOption;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

public class EspeakDataTest {
  @Rule public final TemporaryFolder tmp = new TemporaryFolder();

  /** Below the temporary folder, so the lock file beside it is cleaned up too. */
  private File root() {
    return new File(tmp.getRoot(), "data");
  }

  private static byte[] zip(String... namesAndContents) throws IOException {
    ByteArrayOutputStream bytes = new ByteArrayOutputStream();
    try (ZipOutputStream out = new ZipOutputStream(bytes)) {
      for (int i = 0; i < namesAndContents.length; i += 2) {
        out.putNextEntry(new ZipEntry(namesAndContents[i]));
        out.write(namesAndContents[i + 1].getBytes(StandardCharsets.UTF_8));
        out.closeEntry();
      }
    }
    return bytes.toByteArray();
  }

  private static EspeakData.Source source(byte[] zip) {
    return () -> new ByteArrayInputStream(zip);
  }

  private static String read(File file) throws IOException {
    return new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8);
  }

  private String[] installed() {
    return java.util.Arrays.stream(root().list()).sorted().toArray(String[]::new);
  }

  @Test
  public void unpacksTheDataUnderADirectoryNamedAfterItsVersion() throws IOException {
    byte[] zip = zip("espeak-ng-data/phontab", "tab", "espeak-ng-data/lang/ku", "kurmanji");

    File parent = EspeakData.install(source(zip), "abc", root());

    assertEquals(new File(root(), "espeak-abc"), parent);
    assertEquals("tab", read(new File(parent, "espeak-ng-data/phontab")));
    assertEquals("kurmanji", read(new File(parent, "espeak-ng-data/lang/ku")));
  }

  @Test
  public void doesNotReadTheArchiveAgainOnceInstalled() throws IOException {
    EspeakData.install(source(zip("espeak-ng-data/phontab", "tab")), "abc", root());

    File parent =
        EspeakData.install(
            () -> {
              throw new IOException("must not be read");
            },
            "abc",
            root());

    assertEquals("tab", read(new File(parent, "espeak-ng-data/phontab")));
  }

  @Test
  public void removesOtherVersionsAndLeavesUnrelatedDirectoriesAlone() throws IOException {
    File other = new File(root(), "voices");
    Files.createDirectories(other.toPath());
    EspeakData.install(source(zip("espeak-ng-data/phontab", "old")), "old", root());

    EspeakData.install(source(zip("espeak-ng-data/phontab", "new")), "new", root());

    assertArrayEquals(new String[] {"espeak-new", "voices"}, installed());
    assertEquals(true, other.isDirectory());
  }

  @Test
  public void removesALeftoverUnpackHoweverRecent() throws IOException {
    File leftover = new File(root(), "unpack-leftover");
    Files.createDirectories(leftover.toPath());
    Files.write(new File(leftover, "partial").toPath(), new byte[] {1});

    EspeakData.install(source(zip("espeak-ng-data/phontab", "tab")), "abc", root());

    assertArrayEquals(new String[] {"espeak-abc"}, installed());
  }

  @Test(timeout = 60_000)
  public void waitsForAnInstallRunningInAnotherProcess() throws Exception {
    Process holder = holdLock(new File(tmp.getRoot(), "data.lock"));
    EspeakData.Source source = source(zip("espeak-ng-data/phontab", "tab"));
    FutureTask<File> install =
        new FutureTask<>(() -> EspeakData.install(source, "abc", root()));
    try {
      new Thread(install).start();
      assertThrows(TimeoutException.class, () -> install.get(1, TimeUnit.SECONDS));
    } finally {
      holder.getOutputStream().close();
    }

    assertEquals(new File(root(), "espeak-abc"), install.get(30, TimeUnit.SECONDS));
    assertEquals(0, holder.waitFor());
  }

  /** Returns once a child JVM holds the lock; it lets go when its input closes. */
  private static Process holdLock(File lock) throws Exception {
    String classes =
        new File(LockHolder.class.getProtectionDomain().getCodeSource().getLocation().toURI())
            .getPath();
    Process holder =
        new ProcessBuilder(
                System.getProperty("java.home") + "/bin/java",
                "-cp",
                classes,
                LockHolder.class.getName(),
                lock.getPath())
            .redirectError(ProcessBuilder.Redirect.INHERIT)
            .start();
    try (BufferedReader out =
        new BufferedReader(
            new InputStreamReader(holder.getInputStream(), StandardCharsets.US_ASCII))) {
      assertEquals("locked", out.readLine());
    }
    return holder;
  }

  public static final class LockHolder {
    public static void main(String[] args) throws IOException {
      try (FileChannel channel =
              FileChannel.open(
                  Paths.get(args[0]), StandardOpenOption.CREATE, StandardOpenOption.WRITE);
          FileLock lock = channel.lock()) {
        System.out.println("locked");
        System.in.read();
      }
    }
  }

  @Test
  public void aFailedUnpackLeavesNothingBehind() {
    EspeakData.Source broken =
        () ->
            new InputStream() {
              @Override
              public int read() throws IOException {
                throw new IOException("disk gone");
              }
            };

    IOException e =
        assertThrows(IOException.class, () -> EspeakData.install(broken, "abc", root()));

    assertEquals("disk gone", e.getMessage());
    assertArrayEquals(new String[0], installed());
  }

  @Test
  public void anArchiveWithoutPhontabIsRejected() throws IOException {
    byte[] zip = zip("espeak-ng-data/ku_dict", "dict");

    IOException e =
        assertThrows(IOException.class, () -> EspeakData.install(source(zip), "abc", root()));

    assertEquals("the eSpeak NG data archive has no espeak-ng-data/phontab", e.getMessage());
    assertArrayEquals(new String[0], installed());
  }

  @Test
  public void anEntryOutsideTheTargetDirectoryIsRejected() throws IOException {
    byte[] zip = zip("../escaped", "x");

    IOException e =
        assertThrows(IOException.class, () -> EspeakData.install(source(zip), "abc", root()));

    assertEquals("the eSpeak NG data archive has an unsafe entry: ../escaped", e.getMessage());
    assertFalse(new File(root(), "escaped").exists());
  }
}
