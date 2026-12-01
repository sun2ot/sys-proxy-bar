package net.relay.client;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Color;
import android.net.Uri;
import android.net.VpnService;
import android.os.Bundle;
import android.view.View;
import android.widget.*;

public final class Home extends Activity {
  private TextView state;
  private LinearLayout content;
  private final android.os.Handler handler =
      new android.os.Handler(android.os.Looper.getMainLooper());
  private boolean visible;

  private void button(String label, View.OnClickListener click) {
    Button b = new Button(this);
    b.setText(label);
    b.setAllCaps(false);
    b.setOnClickListener(click);
    content.addView(b);
  }

  @Override
  public void onCreate(Bundle bundle) {
    super.onCreate(bundle);
    content = new LinearLayout(this);
    content.setOrientation(LinearLayout.VERTICAL);
    int pad = (int) (24 * getResources().getDisplayMetrics().density);
    content.setPadding(pad, pad, pad, pad);
    content.setOnApplyWindowInsetsListener(
        (v, insets) -> {
          content.setPadding(
              pad,
              pad + insets.getSystemWindowInsetTop(),
              pad,
              pad + insets.getSystemWindowInsetBottom());
          return insets;
        });
    ScrollView scroll = new ScrollView(this);
    scroll.addView(content);
    setContentView(scroll);
    TextView title = new TextView(this);
    title.setText("Relay");
    title.setTextSize(36);
    title.setTextColor(Color.rgb(25, 80, 56));
    content.addView(title);
    state = new TextView(this);
    state.setText("正在启动 Mihomo…");
    state.setPadding(0, pad, 0, pad);
    content.addView(state);
    button("打开面板", v -> open(1));
    button("订阅与配置", v -> open(0));
    button(
        "连接 VPN",
        v -> {
          Intent intent = VpnService.prepare(this);
          if (intent == null) {
            connect();
            return;
          }
          startActivityForResult(intent, 10);
        });
    button(
        "断开 VPN", v -> startService(new Intent(this, Tunnel.class).setAction(Tunnel.DISCONNECT)));
  }

  private void connect() {
    startForegroundService(new Intent(this, Tunnel.class));
  }

  @Override
  protected void onActivityResult(int request, int result, Intent data) {
    super.onActivityResult(request, result, data);
    if (request == 10 && result == RESULT_OK) connect();
  }

  private void open(int op) {
    Client.worker.execute(
        () -> {
          try {
            String url = Client.call(this, op, -1);
            runOnUiThread(() -> startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url))));
          } catch (Exception e) {
            Client.lastError = e.getMessage();
          }
        });
  }

  private final Runnable refresh =
      new Runnable() {
        public void run() {
          Client.worker.execute(
              () -> {
                String text;
                try {
                  text = Client.call(Home.this, 5, -1);
                } catch (Exception e) {
                  text = e.getMessage();
                }
                String status = Client.lastError.isEmpty() ? text : text + "\n" + Client.lastError;
                runOnUiThread(
                    () -> {
                      if (!visible) return;
                      state.setText(status);
                      handler.removeCallbacks(refresh);
                      handler.postDelayed(refresh, 1800);
                    });
              });
        }
      };

  @Override
  protected void onResume() {
    super.onResume();
    visible = true;
    refresh.run();
  }

  @Override
  protected void onPause() {
    visible = false;
    handler.removeCallbacks(refresh);
    super.onPause();
  }
}
