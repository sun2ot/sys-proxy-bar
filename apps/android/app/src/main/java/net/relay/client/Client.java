package net.relay.client;

import android.content.Context;
import java.io.*;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;

final class Client {
  static {
    System.loadLibrary("relay_android");
  }

  static final ExecutorService worker = Executors.newSingleThreadExecutor();
  static volatile String lastError = "";

  static String takeError() {
    String error = lastError;
    lastError = "";
    return error;
  }

  private static native String command(String dir, String binary, int operation, int fd);

  static synchronized String call(Context context, int op, int fd) throws IOException {
    File dir = context.getFilesDir();
    File ui = new File(dir, "ui");
    if (!new File(ui, "index.html").isFile()) {
      File staging = new File(dir, "ui.install");
      String base = staging.getCanonicalPath() + File.separator;
      try (ZipInputStream zip = new ZipInputStream(context.getAssets().open("dashboard.zip"))) {
        for (ZipEntry entry; (entry = zip.getNextEntry()) != null; ) {
          if (entry.isDirectory()) continue;
          String name = entry.getName().replaceFirst("^dist/", "");
          File dest = new File(staging, name);
          if (!dest.getCanonicalPath().startsWith(base)) throw new IOException("面板资源路径无效");
          dest.getParentFile().mkdirs();
          try (FileOutputStream out = new FileOutputStream(dest)) {
            byte[] bytes = new byte[32768];
            int n;
            while ((n = zip.read(bytes)) != -1) out.write(bytes, 0, n);
          }
        }
      }
      if (!new File(staging, "index.html").isFile() || !staging.renameTo(ui))
        throw new IOException("无法安装 zashboard");
    }
    File binary = new File(context.getApplicationInfo().nativeLibraryDir, "libmihomo.so");
    return command(dir.getAbsolutePath(), binary.getAbsolutePath(), op, fd);
  }
}
