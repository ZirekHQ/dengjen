package io.github.zirekhq.dengjen.android;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

public class EspeakDataTest {
  @Rule public final TemporaryFolder tmp = new TemporaryFolder();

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

  @Test
  public void unpacksTheDataUnderADirectoryNamedAfterItsVersion() throws IOException {
    byte[] zip = zip("espeak-ng-data/phontab", "tab", "espeak-ng-data/lang/ku", "kurmanji");

    File parent = EspeakData.install(source(zip), "abc", tmp.getRoot());

    assertEquals(new File(tmp.getRoot(), "espeak-abc"), parent);
    assertEquals("tab", read(new File(parent, "espeak-ng-data/phontab")));
    assertEquals("kurmanji", read(new File(parent, "espeak-ng-data/lang/ku")));
  }

  @Test
  public void doesNotReadTheArchiveAgainOnceInstalled() throws IOException {
    EspeakData.install(source(zip("espeak-ng-data/phontab", "tab")), "abc", tmp.getRoot());

    File parent =
        EspeakData.install(
            () -> {
              throw new IOException("must not be read");
            },
            "abc",
            tmp.getRoot());

    assertEquals("tab", read(new File(parent, "espeak-ng-data/phontab")));
  }

  @Test
  public void removesOtherVersionsAndLeavesUnrelatedDirectoriesAlone() throws IOException {
    File other = tmp.newFolder("voices");
    EspeakData.install(source(zip("espeak-ng-data/phontab", "old")), "old", tmp.getRoot());

    EspeakData.install(source(zip("espeak-ng-data/phontab", "new")), "new", tmp.getRoot());

    assertArrayEquals(
        new String[] {"espeak-new", "voices"},
        java.util.Arrays.stream(tmp.getRoot().list()).sorted().toArray(String[]::new));
    assertEquals(true, other.isDirectory());
  }

  @Test
  public void removesAnAbandonedUnpackButNotOneThatMayStillBeRunning() throws IOException {
    File abandoned = tmp.newFolder("unpack-abandoned");
    Files.write(new File(abandoned, "partial").toPath(), new byte[] {1});
    assertTrue(abandoned.setLastModified(System.currentTimeMillis() - 2 * 60 * 60 * 1000L));
    tmp.newFolder("unpack-running");

    EspeakData.install(source(zip("espeak-ng-data/phontab", "tab")), "abc", tmp.getRoot());

    assertArrayEquals(
        new String[] {"espeak-abc", "unpack-running"},
        java.util.Arrays.stream(tmp.getRoot().list()).sorted().toArray(String[]::new));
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
        assertThrows(IOException.class, () -> EspeakData.install(broken, "abc", tmp.getRoot()));

    assertEquals("disk gone", e.getMessage());
    assertArrayEquals(new String[0], tmp.getRoot().list());
  }

  @Test
  public void anArchiveWithoutPhontabIsRejected() throws IOException {
    byte[] zip = zip("espeak-ng-data/ku_dict", "dict");

    IOException e =
        assertThrows(
            IOException.class, () -> EspeakData.install(source(zip), "abc", tmp.getRoot()));

    assertEquals("the eSpeak NG data archive has no espeak-ng-data/phontab", e.getMessage());
    assertArrayEquals(new String[0], tmp.getRoot().list());
  }

  @Test
  public void anEntryOutsideTheTargetDirectoryIsRejected() throws IOException {
    byte[] zip = zip("../escaped", "x");

    IOException e =
        assertThrows(
            IOException.class, () -> EspeakData.install(source(zip), "abc", tmp.getRoot()));

    assertEquals("the eSpeak NG data archive has an unsafe entry: ../escaped", e.getMessage());
    assertFalse(new File(tmp.getRoot(), "escaped").exists());
  }
}
