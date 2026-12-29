package net.relay.client;

import android.app.StatusBarManager;
import android.content.ActivityNotFoundException;
import android.content.ComponentName;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.drawable.ColorDrawable;
import android.database.Cursor;
import android.graphics.drawable.Icon;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.view.View;
import android.view.Window;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.widget.LinearLayout;
import android.widget.Toast;
import com.longbridge.nsh.NshHostReply;
import com.longbridge.nsh.NshView;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ThreadPoolExecutor;
import org.json.JSONObject;
import org.json.JSONTokener;

public final class Home extends RelayActivity {
  private static final int PICK_CONFIG = 12;
  private static final int EXPORT_LOGS = 14;
  private static final int YAML_LIMIT = 4_194_304;
  private NshView nsh;
  private HostTasks tasks;
  private AppRoutingBridge appRouting;
  private NshHostReply picker;
  private NshHostReply logExporter;
  private byte[] logExportData;
  private boolean consentPending;

  @Override
  public void onCreate(Bundle bundle) {
    super.onCreate(bundle);
    // NSH replies are thread-safe and serialize JSON on the replying thread.
    // Keep large connection/profile/package responses off the render thread.
    tasks = new HostTasks(Runnable::run);
    configureEdgeToEdge();
    nsh = new NshView(this);
    if (Build.VERSION.SDK_INT >= 35) {
      // A category hint applies only while rendering; no fixed display mode.
      nsh.setRequestedFrameRate(android.view.View.REQUESTED_FRAME_RATE_CATEGORY_HIGH);
    }
    nsh.setErrorListener(error -> Toast.makeText(this, "界面运行失败，请重启 Relay", Toast.LENGTH_LONG).show());
    nsh.handle("client.command", this::command);
    nsh.handle("app.chrome", this::updateChrome);
    nsh.handle("vpn.state", (data, reply) -> reply.resolve(vpnState()));
    nsh.handle("vpn.toggle", (data, reply) -> {
      if (!consentPending && Tunnel.state() == Tunnel.State.OFF) {
        consentPending = VpnActivity.requestConnection(this);
        reply.resolve(vpnState());
        return;
      }
      if (Tunnel.state() == Tunnel.State.CONNECTED) {
        Tunnel.disconnect(this);
      }
      reply.resolve(vpnState());
    });
    appRouting = new AppRoutingBridge(this, nsh);
    nsh.handle("profile.pick-file", (data, reply) -> pickFile(reply));
    nsh.handle("logs.export", this::exportLogs);
    setContentView(nsh);
    if (!nsh.loadAssetBundle("nsh")) {
      LinearLayout page = new LinearLayout(this);
      page.setOrientation(LinearLayout.VERTICAL);
      insetPage(page);
      page.addView(text("界面资源加载失败", 18, ERROR, android.graphics.Typeface.BOLD));
      page.addView(action("重新加载", true, view -> recreate()));
      setContentView(page);
    }
  }

  @SuppressWarnings("deprecation")
  private void configureEdgeToEdge() {
    Window window = getWindow();
    View decor = window.getDecorView();
    // Android 15+ / target 35 already enforces edge-to-edge. For earlier
    // devices this embedded NSH surface needs its host window to opt in.
    if (Build.VERSION.SDK_INT >= 30 && Build.VERSION.SDK_INT < 35) {
      window.setDecorFitsSystemWindows(false);
      WindowManager.LayoutParams attributes = window.getAttributes();
      attributes.layoutInDisplayCutoutMode =
          WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
      window.setAttributes(attributes);
    }
    if (Build.VERSION.SDK_INT < 30) {
      decor.setSystemUiVisibility(decor.getSystemUiVisibility()
          | View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
          | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
    }
    if (Build.VERSION.SDK_INT < 35) {
      window.setStatusBarColor(Color.TRANSPARENT);
      window.setNavigationBarColor(Color.TRANSPARENT);
      window.setNavigationBarDividerColor(Color.TRANSPARENT);
    }
    window.setStatusBarContrastEnforced(false);
    window.setNavigationBarContrastEnforced(false);
    boolean dark = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
        == Configuration.UI_MODE_NIGHT_YES;
    applyChrome(dark, dark ? Color.BLACK : Color.WHITE);
  }

  private void updateChrome(Object data, NshHostReply reply) {
    if (!(data instanceof Map)) {
      reply.reject("Invalid system chrome");
      return;
    }
    Map<?, ?> values = (Map<?, ?>) data;
    Object dark = values.get("dark"), background = values.get("background");
    if (!(dark instanceof Boolean) || !(background instanceof String)
        || !((String) background).matches("#[0-9a-fA-F]{6}")) {
      reply.reject("Invalid system chrome");
      return;
    }
    int color = Color.parseColor((String) background);
    runOnUiThread(() -> {
      if (isDestroyed()) return;
      applyChrome((Boolean) dark, color);
      reply.resolve(true);
    });
  }

  @SuppressWarnings("deprecation")
  private void applyChrome(boolean dark, int background) {
    Window window = getWindow();
    // Android 15 derives navigation icon appearance from the window's own
    // background, not just the pixels painted by the embedded NSH app.
    window.setBackgroundDrawable(new ColorDrawable(background));
    if (Build.VERSION.SDK_INT >= 30) {
      WindowInsetsController controller = window.getInsetsController();
      if (controller != null) {
        int light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
            | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
        controller.setSystemBarsAppearance(dark ? 0 : light, light);
      }
      return;
    }
    View decor = window.getDecorView();
    int light = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
    decor.setSystemUiVisibility((decor.getSystemUiVisibility() & ~light) | (dark ? 0 : light));
  }

  void dispatch(ThreadPoolExecutor executor, NshHostReply reply, HostTasks.Work work) {
    tasks.submit(executor, work, reply::resolve, reply::reject);
  }

  private void command(Object data, NshHostReply reply) {
    if (!(data instanceof Map) || !(((Map<?, ?>) data).get("command") instanceof String)) {
      reply.reject("无效的客户端请求");
      return;
    }
    Map<?, ?> values = (Map<?, ?>) data;
    String operation = (String) values.get("command");
    Object params = values.get("params");
    boolean deferred = "profile-refresh".equals(operation) || "profile-meta-save".equals(operation)
        || "proxy-delay".equals(operation) || "proxy-node-delay".equals(operation)
        || ("profile-create".equals(operation) && params instanceof Map
            && "subscription".equals(((Map<?, ?>) params).get("source")))
        || ("exit-ip".equals(operation) && params instanceof Map
            && Boolean.FALSE.equals(((Map<?, ?>) params).get("allowDirect")));
    // Direct exit probes and low-level Geo updates stay in the VPN lane:
    // do not race a direct request or core replacement with VPN establishment.
    dispatch(deferred ? Client.io : Client.worker, reply, () -> {
      if ("network-save".equals(operation) && Tunnel.state() != Tunnel.State.OFF)
        throw new IllegalStateException("请断开 VPN 后修改网络设置");
      if ("set-tun".equals(operation)
          || ("stop".equals(operation) && Tunnel.state() != Tunnel.State.OFF))
        throw new IllegalStateException("请先在 Android 上断开 VPN");
      String response = Client.callNative(getApplicationContext(), new JSONObject(values).toString());
      if ("profile-activate".equals(operation) || "profile-delete".equals(operation)
          || "profile-tool-save".equals(operation)) Tunnel.refreshProxyPort();
      return new JSONTokener(response).nextValue();
    });
  }

  private Map<String, Object> vpnState() {
    Tunnel.State state = Tunnel.state();
    Map<String, Object> value = new HashMap<>();
    value.put("connected", state == Tunnel.State.CONNECTED);
    value.put("state", consentPending ? "connecting" : state.name().toLowerCase(Locale.ROOT));
    String error = Client.takeError();
    if (error != null && !error.isEmpty()) value.put("error", error);
    return value;
  }

  private void pickFile(NshHostReply reply) {
    if (picker != null) {
      reply.reject("文件选择器已打开");
      return;
    }
    picker = reply;
    try {
      startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
          .addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), PICK_CONFIG);
    } catch (ActivityNotFoundException error) {
      picker = null;
      reply.reject("系统文件选择器不可用");
    }
  }

  private void exportLogs(Object data, NshHostReply reply) {
    if (logExporter != null) {
      reply.reject("文件选择器已打开");
      return;
    }
    Object text = data instanceof Map ? ((Map<?, ?>) data).get("text") : null;
    if (!(text instanceof String)) {
      reply.reject("日志内容无效");
      return;
    }
    byte[] bytes = ((String) text).getBytes(StandardCharsets.UTF_8);
    if (bytes.length > 2 * 1024 * 1024) {
      reply.reject("日志文件超过 2 MiB");
      return;
    }
    logExporter = reply;
    logExportData = bytes;
    try {
      startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT)
          .setType("text/plain").addCategory(Intent.CATEGORY_OPENABLE)
          .putExtra(Intent.EXTRA_TITLE, "relay-logs.txt"), EXPORT_LOGS);
    } catch (ActivityNotFoundException error) {
      logExporter = null;
      logExportData = null;
      reply.reject("系统文件选择器不可用");
    }
  }

  private void finishLogExport(int result, Intent data) {
    NshHostReply reply = logExporter;
    byte[] bytes = logExportData;
    logExporter = null;
    logExportData = null;
    if (reply == null) return;
    Uri uri = result == RESULT_OK && data != null ? data.getData() : null;
    if (uri == null) {
      reply.resolve(false);
      return;
    }
    if (!"content".equals(uri.getScheme())) {
      reply.reject("文件位置无效");
      return;
    }
    dispatch(Client.io, reply, () -> {
      try (OutputStream output = getApplicationContext().getContentResolver().openOutputStream(uri, "wt")) {
        if (output == null) throw new IOException("无法写入日志文件");
        output.write(bytes);
        output.flush();
      }
      return true;
    });
  }

  private Map<String, Object> readConfig(Uri uri) throws IOException {
    String name = "本地配置.yaml";
    try (Cursor cursor = getApplicationContext().getContentResolver().query(
        uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
      if (cursor != null && cursor.moveToFirst() && !cursor.isNull(0)) name = cursor.getString(0);
    }
    try (InputStream input = getApplicationContext().getContentResolver().openInputStream(uri);
        ByteArrayOutputStream bytes = new ByteArrayOutputStream()) {
      if (input == null) throw new IOException("无法读取配置文件");
      byte[] block = new byte[32768];
      for (int count; (count = input.read(block)) != -1;) {
        if (bytes.size() + count > YAML_LIMIT) throw new IOException("配置文件超过 4 MiB");
        bytes.write(block, 0, count);
      }
      Map<String, Object> file = new HashMap<>();
      file.put("name", name);
      file.put("yaml", StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes.toByteArray())).toString());
      return file;
    }
  }

  @Override
  protected void onActivityResult(int request, int result, Intent data) {
    super.onActivityResult(request, result, data);
    if (request == VpnActivity.VPN_PERMISSION) {
      consentPending = false;
      if (result == RESULT_OK) {
        Tunnel.connect(this);
        return;
      }
      Client.setError("VPN 授权已取消");
      return;
    }
    if (request == EXPORT_LOGS) {
      finishLogExport(result, data);
      return;
    }
    if (request != PICK_CONFIG || picker == null) return;
    NshHostReply reply = picker;
    picker = null;
    Uri uri = result == RESULT_OK && data != null ? data.getData() : null;
    if (uri == null) {
      reply.resolve(null);
      return;
    }
    if (!"content".equals(uri.getScheme())) {
      reply.reject("文件位置无效");
      return;
    }
    dispatch(Client.io, reply, () -> readConfig(uri));
  }

  @Override
  public void onRequestPermissionsResult(int request, String[] permissions, int[] results) {
    super.onRequestPermissionsResult(request, permissions, results);
    if (appRouting != null) appRouting.onPermissionResult(request);
  }

  @Override
  public void onWindowFocusChanged(boolean hasFocus) {
    super.onWindowFocusChanged(hasFocus);
    if (!hasFocus || Build.VERSION.SDK_INT < 33) return;
    SharedPreferences setup = getSharedPreferences("setup", MODE_PRIVATE);
    if (setup.getBoolean("tileRequested", false)) return;
    setup.edit().putBoolean("tileRequested", true).apply();
    getSystemService(StatusBarManager.class).requestAddTileService(
        new ComponentName(this, VpnTile.class), "Relay VPN",
        Icon.createWithResource(this, R.drawable.ic_stat_relay_disconnected), getMainExecutor(), result -> {});
  }

  @Override
  public void onBackPressed() {
    if (nsh == null || !nsh.handleBack()) super.onBackPressed();
  }

  @Override
  protected void onDestroy() {
    tasks.close();
    if (picker != null) picker.reject("界面已关闭");
    if (logExporter != null) logExporter.reject("界面已关闭");
    if (appRouting != null) appRouting.close();
    if (nsh != null) nsh.destroy();
    super.onDestroy();
  }
}
