package net.relay.client;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;

final class GeoResources {
  private static final String[] FILES = {
      "GeoIP.dat", "GeoSite.dat", "Country.mmdb", "GeoLite2-ASN.mmdb"
  };

  interface Source {
    InputStream open(String filename) throws IOException;
  }

  static void install(File dir, Source source) throws IOException {
    byte[] buffer = new byte[64 * 1024];
    for (String name : FILES) {
      File destination = new File(dir, name);
      if (destination.isFile() && destination.length() > 0) continue;
      // Stage on the same filesystem so a killed process cannot publish a
      // partially copied resource or overwrite a user's downloaded database.
      File staged = File.createTempFile(".relay-geo-", ".new", dir);
      try {
        long size = 0;
        try (InputStream input = source.open(name);
             FileOutputStream output = new FileOutputStream(staged)) {
          int count;
          while ((count = input.read(buffer)) != -1) {
            output.write(buffer, 0, count);
            size += count;
          }
          if (size == 0) throw new IOException("内置 Geo 资源为空：" + name);
          output.getFD().sync();
        }
        Files.move(staged.toPath(), destination.toPath(),
            StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
      } catch (IOException error) {
        throw new IOException("无法安装内置 Geo 资源：" + name, error);
      } finally {
        Files.deleteIfExists(staged.toPath());
      }
    }
  }
}
