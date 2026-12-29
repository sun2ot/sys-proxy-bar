package net.relay.client;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.util.AtomicFile;
import java.net.InetAddress;
import java.io.*;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;

final class Client {
  static {
    System.loadLibrary("relay_android");
  }

  // Tunnel lifecycle jobs always retain their single serialized lane. The
  // bounded IO lanes cannot starve a disconnect or package/UID replacement.
  static final ThreadPoolExecutor worker = new ThreadPoolExecutor(1, 1, 0, TimeUnit.SECONDS,
      new LinkedBlockingQueue<>());
  static final ThreadPoolExecutor io = HostTasks.bounded(2, 8);
  static final ThreadPoolExecutor packages = HostTasks.bounded(2, 24);
  private static final AtomicReference<String> lastError = new AtomicReference<>("");
  private static boolean initialized;

  static String takeError() {
    return lastError.getAndSet("");
  }

  static void setError(String message) {
    lastError.set(message == null ? "客户端操作失败" : message);
  }

  static boolean hasError() {
    return !lastError.get().isEmpty();
  }

  private static native String command(String dir, String binary, int operation, int fd);
  private static native String nativeCommand(String request);

  static String callNative(Context context, String request) throws IOException {
    prepare(context);
    // Do not hold the Java monitor while the Rust shared entry performs IO.
    return nativeCommand(request);
  }

  private static synchronized void prepare(Context context) throws IOException {
    File dir = context.getFilesDir();
    saveSystemDns(context, dir);
    if (!initialized) {
      GeoResources.install(dir, name -> context.getAssets().open("geo/" + name));
      File binary = new File(context.getApplicationInfo().nativeLibraryDir, "libmihomo.so");
      command(dir.getAbsolutePath(), binary.getAbsolutePath(), 0, -1);
      initialized = true;
    }
  }

  static String call(Context context, int op, int fd) throws IOException {
    prepare(context);
    File dir = context.getFilesDir(), binary = new File(context.getApplicationInfo().nativeLibraryDir, "libmihomo.so");
    return command(dir.getAbsolutePath(), binary.getAbsolutePath(), op, fd);
  }
  static void cancelDeferred(Context context) throws IOException {
    call(context, 4, -1);
  }

  private static String lastSystemDns;

  private static void saveSystemDns(Context context, File dir) {
    ConnectivityManager manager = context.getSystemService(ConnectivityManager.class);
    if (manager == null) return;
    Network active = manager.getActiveNetwork();
    NetworkCapabilities activeCapabilities = active == null ? null : manager.getNetworkCapabilities(active);
    String selected = "";
    int selectedScore = -1;
    for (Network network : manager.getAllNetworks()) {
      NetworkCapabilities capabilities = manager.getNetworkCapabilities(network);
      if (capabilities == null || capabilities.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
          || !capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)) continue;
      LinkProperties properties = manager.getLinkProperties(network);
      if (properties == null || properties.getDnsServers().isEmpty()) continue;
      int score = network.equals(active) ? 8 : 0;
      if (capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)) score += 2;
      if (activeCapabilities != null &&
          ((activeCapabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) &&
            capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) ||
           (activeCapabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) &&
            capabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)))) score += 4;
      if (score <= selectedScore) continue;
      StringBuilder servers = new StringBuilder();
      for (InetAddress address : properties.getDnsServers()) {
        if (!address.isLoopbackAddress() && !address.isAnyLocalAddress() && !address.isLinkLocalAddress())
          servers.append(address.getHostAddress()).append("\n");
      }
      if (servers.length() == 0) continue;
      selected = servers.toString();
      selectedScore = score;
      if (network.equals(active)) break;
    }
    if (selected.equals(lastSystemDns)) return;
    AtomicFile file = new AtomicFile(new File(dir, "system-dns.txt"));
    FileOutputStream output = null;
    try {
      output = file.startWrite();
      output.write(selected.getBytes(java.nio.charset.StandardCharsets.UTF_8));
      file.finishWrite(output);
      lastSystemDns = selected;
    } catch (IOException error) {
      file.failWrite(output);
    }
  }
}
