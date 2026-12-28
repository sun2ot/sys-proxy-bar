package net.relay.client;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.net.VpnService;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import java.io.IOException;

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
  private int proxyPort;
  private final Handler handler = new Handler(Looper.getMainLooper());
  private final Runnable checkCore = () -> Client.worker.execute(this::checkConnection);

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
      Client.lastError = "无法从当前位置启动 VPN，请打开 Relay 后重试";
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
            establish(saved, VpnNetwork.load(this));
            active = this;
            Client.lastError = "";
            setState(this, State.CONNECTED);
            startForeground(1, connectionNotification(true));
            handler.postDelayed(checkCore, 3000);
          } catch (Exception error) {
            Client.lastError = error.getMessage();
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

  private Builder builder(AppRouting policy, VpnNetwork network) throws IOException {
    Builder vpn = new Builder()
        .setSession("Relay")
        .setBlocking(false)
        .setConfigureIntent(openHome());
    network.apply(vpn);
    policy.apply(this, vpn);
    return vpn;
  }

  private void establish(AppRouting policy,VpnNetwork network) throws IOException {
    ParcelFileDescriptor next = builder(policy,network).establish();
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
    proxyPort = network.proxyPort();
    if (previous != null) previous.close();
  }

  static void saveRouting(Context context, AppRouting next) throws IOException {
    next.validateAllowList(context);
    Tunnel tunnel = active;
    if (tunnel == null) {
      next.save(context);
      return;
    }
    AppRouting previous = tunnel.routing;
    if (previous.mode == next.mode && previous.activePackages().equals(next.activePackages())) {
      next.save(context);
      tunnel.routing = next;
      return;
    }
    VpnNetwork network=VpnNetwork.load(tunnel);
    try {
      tunnel.establish(next,network);
      next.save(context);
    } catch (IOException | RuntimeException error) {
      try {
        tunnel.establish(previous,network);
      } catch (IOException | RuntimeException restoreError) {
        tunnel.stopTunnel(0);
        throw new IOException("应用名单失败，VPN 已断开：" + error.getMessage(), restoreError);
      }
      throw error;
    }
  }

  static void refreshProxyPort() throws IOException {
    Tunnel tunnel=active;
    if(tunnel==null||tunnel.proxyPort==0) return;
    VpnNetwork network=VpnNetwork.load(tunnel);
    if(network.proxyPort()==tunnel.proxyPort) return;
    try {
      tunnel.establish(tunnel.routing,network);
    } catch(IOException|RuntimeException error) {
      tunnel.stopTunnel(0);
      throw new IOException("代理端口已改变，VPN 已断开",error);
    }
  }

  private void checkConnection() {
    if (active != this || state != State.CONNECTED) return;
    try {
      if (Client.call(this, 5, -1).startsWith("VPN 已连接")) {
        handler.postDelayed(checkCore, 3000);
        return;
      }
      Client.lastError = "Mihomo 已停止，VPN 已断开";
    } catch (Exception error) {
      Client.lastError = error.getMessage();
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
      Client.lastError = error.getMessage();
    } finally {
      device = null;
    }
  }

  @Override
  public void onDestroy() {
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
