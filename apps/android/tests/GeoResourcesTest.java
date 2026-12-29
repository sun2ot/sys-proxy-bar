package net.relay.client;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.Comparator;
import java.util.stream.Stream;

public final class GeoResourcesTest {
  private static final String[] FILES = {
      "GeoIP.dat", "GeoSite.dat", "Country.mmdb", "GeoLite2-ASN.mmdb"
  };

  private static byte[] content(String name) {
    return ("bundled:" + name).getBytes(StandardCharsets.UTF_8);
  }

  private static void verify(boolean condition, String message) {
    if (!condition) throw new AssertionError(message);
  }

  public static void main(String[] args) throws Exception {
    Path directory = Files.createTempDirectory("relay-geo-");
    try {
      Path original = directory.resolve("GeoSite.dat");
      byte[] updated = "downloaded user version".getBytes(StandardCharsets.UTF_8);
      Files.write(original, updated);
      Files.createFile(directory.resolve("GeoIP.dat"));
      GeoResources.install(directory.toFile(), name -> new ByteArrayInputStream(content(name)));
      for (String name : FILES) {
        byte[] expected = name.equals("GeoSite.dat") ? updated : content(name);
        verify(Arrays.equals(Files.readAllBytes(directory.resolve(name)), expected),
            "missing/empty resources seeded, updates preserved: " + name);
      }

      GeoResources.install(directory.toFile(), name -> {
        throw new IOException("already installed resources must not be re-copied");
      });

      Path missing = directory.resolve("Country.mmdb");
      Files.delete(missing);
      try {
        GeoResources.install(directory.toFile(), name -> new InputStream() {
          private boolean first = true;
          @Override
          public int read() throws IOException {
            if (!first) throw new IOException("interrupted asset stream");
            first = false;
            return 42;
          }
        });
        throw new AssertionError("interrupted copy did not fail");
      } catch (IOException expected) {
        verify(!Files.exists(missing), "partial resource published");
      }
      try (Stream<Path> files = Files.list(directory)) {
        verify(files.count() == 3, "failed copy left staging files");
      }
      GeoResources.install(directory.toFile(), name -> new ByteArrayInputStream(content(name)));
      verify(Arrays.equals(content("Country.mmdb"), Files.readAllBytes(missing)),
          "retry did not install complete resource");
      System.out.println("Android GEO offline bootstrap, upgrade preservation and atomic retry passed");
    } finally {
      try (Stream<Path> files = Files.walk(directory)) {
        for (Path file : (Iterable<Path>) files.sorted(Comparator.reverseOrder())::iterator)
          Files.delete(file);
      }
    }
  }
}
