package net.relay.client;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;

public final class VpnConsentActivity extends Activity {
  @Override
  protected void onCreate(Bundle state) {
    super.onCreate(state);
    if (state == null && !VpnActivity.requestConnection(this)) finish();
  }

  @Override
  protected void onActivityResult(int request, int result, Intent data) {
    super.onActivityResult(request, result, data);
    if (request != VpnActivity.VPN_PERMISSION) return;
    if (result == RESULT_OK) Tunnel.connect(this);
    finish();
  }
}
