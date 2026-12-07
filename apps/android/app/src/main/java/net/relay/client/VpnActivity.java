package net.relay.client;

import android.app.Activity;
import android.content.Intent;
import android.net.VpnService;
import android.os.Handler;
import android.os.Looper;

abstract class VpnActivity extends RelayActivity {
  private final Handler handler = new Handler(Looper.getMainLooper());
  private int generation;
  static final int VPN_PERMISSION = 10;

  protected abstract void render(String status);

  protected final void toggleVpn() {
    if (Tunnel.state() == Tunnel.State.CONNECTED) {
      Tunnel.disconnect(this);
      return;
    }
    if (Tunnel.state() == Tunnel.State.OFF) requestConnection(this);
  }

  static boolean requestConnection(Activity activity) {
    Intent permission = VpnService.prepare(activity);
    if (permission != null) {
      activity.startActivityForResult(permission, VPN_PERMISSION);
      return true;
    }
    Tunnel.connect(activity);
    return false;
  }

  @Override
  protected void onActivityResult(int request, int result, Intent data) {
    super.onActivityResult(request, result, data);
    if (request == VPN_PERMISSION && result == RESULT_OK) Tunnel.connect(this);
  }

  private void refresh(int active) {
    Client.worker.execute(
        () -> {
          String status;
          try {
            status = Client.call(this, 5, -1);
          } catch (Exception error) {
            Client.lastError = error.getMessage();
            status = "Mihomo 已停止";
          }
          String current = status;
          runOnUiThread(
              () -> {
                if (generation != active) return;
                render(current);
                handler.postDelayed(() -> refresh(active), 1500);
              });
        });
  }

  @Override
  protected void onResume() {
    super.onResume();
    refresh(++generation);
  }

  @Override
  protected void onPause() {
    generation++;
    handler.removeCallbacksAndMessages(null);
    super.onPause();
  }
}
