package net.relay.client;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.net.Uri;
import android.net.VpnService;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import java.io.IOException;
import java.util.Map;
import java.util.Set;

public final class Tunnel extends VpnService {
  enum State { OFF, CONNECTING, CONNECTED, DISCONNECTING }

  static final String STATE_CHANGED = "net.relay.client.VPN_STATE_CHANGED";
  private static final String CHANNEL = "vpn";
  private static final String DISCONNECT = "net.relay.client.DISCONNECT";
  private static volatile State state = State.OFF;
  // The service instance, interface and routing policy are owned by Client.worker.
  private static Tunnel active;
  private ParcelFileDescriptor device;
  private AppRouting routing;
  private Map<String, Integer> appliedPackages;
  private int proxyPort;
  private final Handler handler = new Handler(Looper.getMainLooper());
  private final Runnable checkCore = () -> Client.worker.execute(this::checkConnection);

  private final BroadcastReceiver packagesChanged = new BroadcastReceiver() {
    @Override
    public void onReceive(Context context, Intent intent) {
      Uri data = intent.getData();
      if (data == null) return;
      if (Intent.ACTION_PACKAGE_REMOVED.equals(intent.getAction())
          && intent.getBooleanExtra(Intent.EXTRA_REPLACING, false)) return;
      String name = data.getSchemeSpecificPart();
      Client.worker.execute(() -> applyPackageChange(name));
    }
  };

  @Override
  public void onCreate() {
    super.onCreate();
    IntentFilter filter = new IntentFilter(Intent.ACTION_PACKAGE_ADDED);
    filter.addAction(Intent.ACTION_PACKAGE_REMOVED);
    filter.addAction(Intent.ACTION_PACKAGE_REPLACED);
    filter.addDataScheme("package");
    if (Build.VERSION.SDK_INT >= 33) {
      registerReceiver(packagesChanged, filter, Context.RECEIVER_NOT_EXPORTED);
      return;
    }
    registerReceiver(packagesChanged, filter);
  }

  private void applyPackageChange(String name) {
    if (active != this || state != State.CONNECTED || !routing.activePackages().contains(name)) return;
    try {
      Map<String, Integer> installed = routing.resolve(this);
      if (!routing.needsRebuild(routing, appliedPackages, installed)) return;
      VpnNetwork network = VpnNetwork.load(this);
      establish(builder(routing, network, installed), routing, network, installed);
    } catch (IOException | RuntimeException error) {
      // The previous UID set is no longer the requested policy after install/remove.
      Client.setError("应用名单已失效，VPN 已断开：" + error.getMessage());
      stopTunnel(0);
    }
  }

  static State state() {
    return state;
  }

  private static void setState(Context context, State value) {
    state = value;
    context.sendBroadcast(new Intent(STATE_CHANGED).setPackage(context.getPackageName()));
  }

  static void connect(Context context) {
    if (state != State.OFF) return;
    setState(context, State.CONNECTING);
    try {
      context.startForegroundService(new Intent(context, Tunnel.class));
    } catch (IllegalStateException error) {
      Client.setError("无法从当前位置启动 VPN，请打开 Relay 后重试");
      setState(context, State.OFF);
    }
  }

  static void disconnect(Context context) {
    if (state != State.CONNECTED) return;
    setState(context, State.DISCONNECTING);
    context.startService(new Intent(context, Tunnel.class).setAction(DISCONNECT));
  }

  @Override
  public int onStartCommand(Intent intent, int flags, int startId) {
    if (intent != null && DISCONNECT.equals(intent.getAction())) {
      Client.worker.execute(() -> stopTunnel(startId));
      return START_NOT_STICKY;
    }
    NotificationManager manager = getSystemService(NotificationManager.class);
    manager.createNotificationChannel(
        new NotificationChannel(CHANNEL, "VPN 连接", NotificationManager.IMPORTANCE_LOW));
    startForeground(1, connectionNotification(state == State.CONNECTED));
    Client.worker.execute(
        () -> {
          if (device != null) return;
          try {
            AppRouting saved = AppRouting.load(this);
            VpnNetwork network = VpnNetwork.load(this);
            Map<String, Integer> installed = saved.resolve(this);
            establish(builder(saved, network, installed), saved, network, installed);
            active = this;
            Client.setError("");
            setState(this, State.CONNECTED);
            startForeground(1, connectionNotification(true));
            handler.postDelayed(checkCore, 3000);
          } catch (Exception error) {
            Client.setError(error.getMessage());
            stopTunnel(startId);
          }
        });
    return START_NOT_STICKY;
  }

  private Notification connectionNotification(boolean connected) {
    return new Notification.Builder(this, CHANNEL)
        .setContentTitle("Relay VPN")
        .setContentText(connected ? "已连接" : "正在连接")
        .setSmallIcon(connected ? R.drawable.ic_stat_relay : R.drawable.ic_stat_relay_connecting)
        .setContentIntent(openHome())
        .setOngoing(true)
        .build();
  }

  private PendingIntent openHome() {
    return PendingIntent.getActivity(
        this, 0, new Intent(this, Home.class), PendingIntent.FLAG_IMMUTABLE);
  }

  private Builder builder(AppRouting policy, VpnNetwork network, Map<String, Integer> installed)
      throws IOException {
    Builder vpn = new Builder()
        .setSession("Relay")
        .setBlocking(false)
        // Inherit the underlying network's meteredness instead of forcing VPN
        // traffic to be metered on Android 10+ (including background Wi-Fi).
        .setMetered(false)
        .setConfigureIntent(openHome());
    network.apply(vpn);
    policy.apply(vpn, installed);
    return vpn;
  }

  private void establish(Builder builder, AppRouting policy, VpnNetwork network,
      Map<String, Integer> installed) throws IOException {
    // Builder.establish changes the Android network agent before attach_vpn
    // can advance the core generation. Fence existing background results
    // before that OS-level transition, including policy replacement/rollback.
    Client.cancelDeferred(this);
    ParcelFileDescriptor next = builder.establish();
    if (next == null) throw new IOException("VPN 授权已失效");
    try {
      Client.call(this, 2, next.getFd());
    } catch (IOException | RuntimeException error) {
      try (ParcelFileDescriptor closing = next) {
        throw error;
      }
    }
    ParcelFileDescriptor previous = device;
    device = next;
    routing = policy;
    appliedPackages = installed;
    proxyPort = network.proxyPort();
    if (previous != null) previous.close();
  }

  static Set<String> saveRouting(Context context, AppRouting next) throws IOException {
    Map<String, Integer> installed = next.resolve(context);
    Set<String> unavailable = next.unavailablePackages(installed);
    Tunnel tunnel = active;
    if (tunnel == null || state == State.DISCONNECTING) {
      next.save(context);
      return unavailable;
    }
    AppRouting previous = tunnel.routing;
    if (!next.needsRebuild(previous, tunnel.appliedPackages, installed)) {
      next.save(context);
      tunnel.routing = next;
      return unavailable;
    }

    VpnNetwork network = VpnNetwork.load(tunnel);
    Builder candidate = tunnel.builder(next, network, installed);
    try {
      // Android registers a new VPN NetworkAgent when the application list changes.
      // Success requires both this interface and its Mihomo descriptor to be ready.
      tunnel.establish(candidate, next, network, installed);
      next.save(context);
    } catch (IOException | RuntimeException error) {
      try {
        Map<String, Integer> restored = previous.resolve(tunnel);
        tunnel.establish(tunnel.builder(previous, network, restored), previous, network, restored);
        previous.save(context);
      } catch (IOException | RuntimeException restoreError) {
        tunnel.stopTunnel(0);
        throw new IOException("应用名单失败，VPN 已断开：" + error.getMessage(), restoreError);
      }
      throw error;
    }
    return unavailable;
  }

  static void refreshProxyPort() throws IOException {
    Tunnel tunnel = active;
    if (tunnel == null || tunnel.proxyPort == 0) return;
    VpnNetwork network = VpnNetwork.load(tunnel);
    if (network.proxyPort() == tunnel.proxyPort) return;
    try {
      Map<String, Integer> installed = tunnel.routing.resolve(tunnel);
      tunnel.establish(tunnel.builder(tunnel.routing, network, installed),
          tunnel.routing, network, installed);
    } catch (IOException | RuntimeException error) {
      tunnel.stopTunnel(0);
      throw new IOException("代理端口已改变，VPN 已断开", error);
    }
  }

  private void checkConnection() {
    if (active != this || state != State.CONNECTED) return;
    try {
      if (Client.call(this, 5, -1).startsWith("VPN 已连接")) {
        handler.postDelayed(checkCore, 3000);
        return;
      }
      Client.setError("Mihomo 已停止，VPN 已断开");
    } catch (Exception error) {
      Client.setError(error.getMessage());
    }
    stopTunnel(0);
  }

  @Override
  public void onRevoke() {
    Client.worker.execute(() -> stopTunnel(0));
  }

  private void stopTunnel(int startId) {
    releaseTunnel();
    if (startId != 0) stopSelf(startId);
    if (startId == 0) stopSelf();
    setState(this, State.OFF);
  }

  private void releaseTunnel() {
    handler.removeCallbacks(checkCore);
    if (active == this) active = null;
    if (device == null) return;
    try (ParcelFileDescriptor closing = device) {
      Client.call(this, 3, -1);
    } catch (Exception error) {
      Client.setError(error.getMessage());
    } finally {
      device = null;
      appliedPackages = null;
    }
  }

  @Override
  public void onDestroy() {
    unregisterReceiver(packagesChanged);
    Client.worker.execute(
        () -> {
          if (active != this) return;
          releaseTunnel();
          setState(this, State.OFF);
        });
    stopForeground(STOP_FOREGROUND_REMOVE);
    super.onDestroy();
  }
}
