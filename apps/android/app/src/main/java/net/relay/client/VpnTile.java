package net.relay.client;

import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.graphics.drawable.Icon;
import android.net.VpnService;
import android.os.Build;
import android.service.quicksettings.Tile;
import android.service.quicksettings.TileService;

public final class VpnTile extends TileService {
  private final BroadcastReceiver stateChanged =
      new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
          updateTile(Tunnel.state());
        }
      };

  @Override
  public void onStartListening() {
    super.onStartListening();
    IntentFilter filter = new IntentFilter(Tunnel.STATE_CHANGED);
    if (Build.VERSION.SDK_INT >= 33) {
      registerReceiver(stateChanged, filter, Context.RECEIVER_NOT_EXPORTED);
    }
    if (Build.VERSION.SDK_INT < 33) registerReceiver(stateChanged, filter);
    updateTile(Tunnel.state());
  }

  @Override
  public void onStopListening() {
    unregisterReceiver(stateChanged);
    super.onStopListening();
  }

  private void updateTile(Tunnel.State state) {
    Tile tile = getQsTile();
    if (tile == null) return;
    switch (state) {
      case CONNECTED:
        tile.setState(Tile.STATE_ACTIVE);
        tile.setIcon(Icon.createWithResource(this, R.drawable.ic_stat_relay));
        tile.setSubtitle("已连接");
        break;
      case CONNECTING:
        tile.setState(Tile.STATE_UNAVAILABLE);
        tile.setIcon(Icon.createWithResource(this, R.drawable.ic_stat_relay_connecting));
        tile.setSubtitle("正在连接");
        break;
      case DISCONNECTING:
        tile.setState(Tile.STATE_UNAVAILABLE);
        tile.setIcon(Icon.createWithResource(this, R.drawable.ic_stat_relay_connecting));
        tile.setSubtitle("正在断开");
        break;
      default:
        tile.setState(Tile.STATE_INACTIVE);
        tile.setIcon(Icon.createWithResource(this, Client.lastError.isEmpty() ? R.drawable.ic_stat_relay_disconnected : R.drawable.ic_stat_relay_error));
        tile.setSubtitle(Client.lastError.isEmpty() ? "已断开" : "请打开 Relay 检查");
    }
    tile.updateTile();
  }

  @Override
  public void onClick() {
    if (isLocked()) {
      unlockAndRun(this::toggle);
      return;
    }
    toggle();
  }

  private void toggle() {
    Tunnel.State state = Tunnel.state();
    if (state == Tunnel.State.CONNECTED) {
      updateTile(Tunnel.State.DISCONNECTING);
      Tunnel.disconnect(this);
      return;
    }
    if (state != Tunnel.State.OFF) return;
    updateTile(Tunnel.State.CONNECTING);
    if (VpnService.prepare(this) == null) {
      Tunnel.connect(this);
      return;
    }
    updateTile(Tunnel.State.OFF);
    Intent consent = new Intent(this, VpnConsentActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
    if (Build.VERSION.SDK_INT >= 34) {
      startActivityAndCollapse(
          PendingIntent.getActivity(this, 0, consent, PendingIntent.FLAG_IMMUTABLE));
      return;
    }
    startActivityAndCollapse(consent);
  }
}
