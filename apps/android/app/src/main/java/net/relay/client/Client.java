package net.relay.client;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.util.AtomicFile;
import java.net.InetAddress;
import java.io.*;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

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
  private static native String nativeCommand(String request);

  static synchronized String callNative(Context context, String request) throws IOException {
    call(context, 0, -1);
    return nativeCommand(request);
  }

  static synchronized String call(Context context, int op, int fd) throws IOException {
    File dir = context.getFilesDir();
    saveSystemDns(context, dir);
    File binary = new File(context.getApplicationInfo().nativeLibraryDir, "libmihomo.so");
    return command(dir.getAbsolutePath(), binary.getAbsolutePath(), op, fd);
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
