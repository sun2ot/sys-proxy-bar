package net.relay.client;

import android.app.*;
import android.content.Intent;
import android.net.*;
import android.os.ParcelFileDescriptor;
import java.io.IOException;

public final class Tunnel extends VpnService {
  private ParcelFileDescriptor device;
  private static final String CHANNEL = "vpn";
  static final String DISCONNECT = "net.relay.client.DISCONNECT";

  @Override
  public int onStartCommand(Intent intent, int flags, int startId) {
    if (intent != null && DISCONNECT.equals(intent.getAction())) {
      Client.worker.execute(
          () -> {
            releaseTunnel();
            stopSelf(startId);
          });
      return START_NOT_STICKY;
    }
    NotificationManager manager = getSystemService(NotificationManager.class);
    manager.createNotificationChannel(
        new NotificationChannel(CHANNEL, "VPN 连接", NotificationManager.IMPORTANCE_LOW));
    PendingIntent open =
        PendingIntent.getActivity(
            this, 0, new Intent(this, Home.class), PendingIntent.FLAG_IMMUTABLE);
    startForeground(
        1,
        new Notification.Builder(this, CHANNEL)
            .setContentTitle("Relay VPN")
            .setContentText("打开连接设置")
            .setSmallIcon(android.R.drawable.stat_sys_upload)
            .setContentIntent(open)
            .setOngoing(true)
            .build());
    Client.worker.execute(
        () -> {
          if (device != null) return;
          try {
            int port = Integer.parseInt(Client.call(this, 4, -1));
            Builder vpn =
                new Builder()
                    .setSession("Relay")
                    .setMtu(1500)
                    .addAddress("172.19.0.1", 30)
                    .addRoute("0.0.0.0", 0)
                    .addAddress("fdfe:dcba:9876::1", 126)
                    .addRoute("::", 0)
                    .addDnsServer("172.19.0.2")
                    .setBlocking(false)
                    .setHttpProxy(ProxyInfo.buildDirectProxy("127.0.0.1", port))
                    .addDisallowedApplication(getPackageName())
                    .setConfigureIntent(open);
            device = vpn.establish();
            if (device == null) throw new IOException("VPN 授权已失效");
            Client.call(this, 2, device.getFd());
            Client.lastError = "";
          } catch (Exception e) {
            Client.lastError = e.getMessage();
            releaseTunnel();
            stopSelf(startId);
          }
        });
    return START_NOT_STICKY;
  }

  @Override
  public void onRevoke() {
    Client.worker.execute(
        () -> {
          releaseTunnel();
          stopSelf();
        });
  }

  private void releaseTunnel() {
    if (device == null) return;
    try (ParcelFileDescriptor closing = device) {
      Client.call(this, 3, -1);
    } catch (Exception e) {
      Client.lastError = e.getMessage();
    } finally {
      device = null;
    }
  }

  @Override
  public void onDestroy() {
    Client.worker.execute(this::releaseTunnel);
    stopForeground(STOP_FOREGROUND_REMOVE);
    super.onDestroy();
  }
}
