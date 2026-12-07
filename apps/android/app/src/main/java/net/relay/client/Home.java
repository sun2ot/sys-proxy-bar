package net.relay.client;

import android.app.StatusBarManager;
import android.content.ComponentName;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.Icon;
import android.os.Build;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.TextView;

public final class Home extends VpnActivity {
  private TextView state;
  private TextView stateDetail;
  private TextView endpoint;
  private TextView connectLabel;
  private TextView error;
  private TextView statusPill;
  private ProgressBar busy;

  private LinearLayout actionCard(
      String title, String detail, int icon, View.OnClickListener click) {
    LinearLayout card = new LinearLayout(this);
    card.setOrientation(LinearLayout.HORIZONTAL);
    card.setGravity(Gravity.CENTER_VERTICAL);
    card.setPadding(dp(18), dp(17), dp(16), dp(17));
    card.setBackground(touch(SURFACE, 18));
    card.setElevation(dp(1));
    card.setOnClickListener(click);

    ImageView mark = new ImageView(this);
    mark.setImageResource(icon);
    mark.setColorFilter(ACCENT);
    LinearLayout.LayoutParams markParams = new LinearLayout.LayoutParams(dp(44), dp(44));
    markParams.setMarginEnd(dp(14));
    card.addView(mark, markParams);

    LinearLayout labels = new LinearLayout(this);
    labels.setOrientation(LinearLayout.VERTICAL);
    card.addView(
        labels, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
    labels.addView(text(title, 16, INK, Typeface.BOLD));
    TextView description = text(detail, 13, MUTED, Typeface.NORMAL);
    description.setPadding(0, dp(3), 0, 0);
    labels.addView(description);

    TextView arrow = text("›", 28, Color.rgb(126, 149, 136), Typeface.NORMAL);
    arrow.setGravity(Gravity.CENTER);
    card.addView(arrow, new LinearLayout.LayoutParams(dp(24), dp(44)));
    return card;
  }

  @Override
  public void onCreate(Bundle bundle) {
    super.onCreate(bundle);
    ScrollView scroll = new ScrollView(this);
    scroll.setFillViewport(true);
    insetPage(scroll);
    LinearLayout content = new LinearLayout(this);
    content.setOrientation(LinearLayout.VERTICAL);
    content.setPadding(dp(GUTTER), dp(24), dp(GUTTER), dp(32));
    scroll.addView(content);
    setContentView(scroll);

    LinearLayout brand = new LinearLayout(this);
    brand.setGravity(Gravity.CENTER_VERTICAL);
    content.addView(
        brand, new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(48)));
    ImageView logo = new ImageView(this);
    logo.setImageResource(R.drawable.ic_mark);
    brand.addView(logo, new LinearLayout.LayoutParams(dp(42), dp(42)));
    TextView name = text("Relay", 26, INK, Typeface.BOLD);
    name.setLetterSpacing(-0.04f);
    LinearLayout.LayoutParams nameParams =
        new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
    nameParams.setMarginStart(dp(10));
    brand.addView(name, nameParams);
    statusPill = text("启动中", 12, Color.rgb(28, 100, 69), Typeface.BOLD);
    statusPill.setGravity(Gravity.CENTER);
    statusPill.setPadding(dp(11), dp(6), dp(11), dp(6));
    statusPill.setBackground(shape(Color.rgb(221, 244, 231), 18));
    brand.addView(statusPill);

    LinearLayout hero = new LinearLayout(this);
    hero.setOrientation(LinearLayout.VERTICAL);
    hero.setPadding(dp(22), dp(22), dp(22), dp(20));
    GradientDrawable heroShape =
        new GradientDrawable(
            GradientDrawable.Orientation.TL_BR,
            new int[] {Color.rgb(17, 52, 39), Color.rgb(28, 91, 63)});
    heroShape.setCornerRadius(dp(24));
    hero.setBackground(heroShape);
    hero.setElevation(dp(3));
    LinearLayout.LayoutParams heroParams =
        new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(252));
    heroParams.topMargin = dp(26);
    content.addView(hero, heroParams);

    TextView eyebrow = text("设备连接", 12, 0xffb9ebcf, Typeface.BOLD);
    eyebrow.setLetterSpacing(0.14f);
    hero.addView(eyebrow);
    state = text("正在准备代理核心", 30, Color.WHITE, Typeface.BOLD);
    state.setLetterSpacing(-0.03f);
    state.setPadding(0, dp(10), 0, dp(2));
    hero.addView(state);
    stateDetail = text("本机 Mihomo · 自动选择端口", 14, Color.rgb(205, 231, 218), Typeface.NORMAL);
    hero.addView(stateDetail);

    LinearLayout divider = new LinearLayout(this);
    divider.setBackgroundColor(Color.argb(35, 255, 255, 255));
    LinearLayout.LayoutParams dividerParams =
        new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(1));
    dividerParams.topMargin = dp(18);
    hero.addView(divider, dividerParams);

    LinearLayout endpointRow = new LinearLayout(this);
    endpointRow.setGravity(Gravity.CENTER_VERTICAL);
    endpointRow.setPadding(0, dp(13), 0, dp(12));
    hero.addView(endpointRow);
    TextView endpointLabel = text("本机代理", 13, Color.rgb(173, 211, 192), Typeface.NORMAL);
    endpointRow.addView(
        endpointLabel,
        new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
    endpoint = text("等待启动", 14, Color.WHITE, Typeface.BOLD);
    endpoint.setGravity(Gravity.END);
    endpointRow.addView(endpoint);

    LinearLayout connectButton = new LinearLayout(this);
    connectButton.setGravity(Gravity.CENTER);
    connectButton.setBackground(touch(MINT, 14));
    connectButton.setOnClickListener(view -> toggleVpn());
    hero.addView(
        connectButton,
        new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.MATCH_PARENT, 1f));
    connectLabel = text("连接 VPN", 16, Color.rgb(16, 74, 49), Typeface.BOLD);
    connectButton.addView(connectLabel);
    busy = new ProgressBar(this, null, android.R.attr.progressBarStyleSmall);
    busy.setVisibility(View.GONE);
    LinearLayout.LayoutParams busyParams = new LinearLayout.LayoutParams(dp(20), dp(20));
    busyParams.setMarginStart(dp(8));
    connectButton.addView(busy, busyParams);

    error = text("", 13, Color.rgb(134, 45, 53), Typeface.NORMAL);
    error.setPadding(dp(16), dp(12), dp(16), dp(12));
    error.setBackground(shape(Color.rgb(255, 236, 237), 14));
    error.setVisibility(View.GONE);
    LinearLayout.LayoutParams errorParams =
        new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
    errorParams.topMargin = dp(14);
    content.addView(error, errorParams);

    TextView manageTitle = text("管理", 14, MUTED, Typeface.BOLD);
    LinearLayout.LayoutParams manageParams =
        new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, dp(44));
    manageParams.topMargin = dp(13);
    content.addView(manageTitle, manageParams);

    LinearLayout panelCard =
        actionCard("打开 zashboard", "节点、规则、连接与实时流量", R.drawable.ic_dashboard, view -> open(1));
    content.addView(panelCard, cardParams(0));
    LinearLayout settingsCard =
        actionCard("订阅与配置", "导入链接或编辑 Mihomo YAML", R.drawable.ic_settings, view -> open(0));
    content.addView(settingsCard, cardParams(10));
    content.addView(
        actionCard("分应用代理", "选择哪些应用走 VPN", R.drawable.ic_settings,
            view -> startActivity(new Intent(this, AppRoutingActivity.class))),
        cardParams(10));
    TextView footer =
        text("Mihomo 与 zashboard 在本机运行", 12, Color.rgb(117, 133, 125), Typeface.NORMAL);
    footer.setGravity(Gravity.CENTER);
    footer.setPadding(0, dp(26), 0, 0);
    content.addView(footer);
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
        Icon.createWithResource(this, R.drawable.ic_stat_relay), getMainExecutor(), result -> {});
  }

  private LinearLayout.LayoutParams cardParams(int topMargin) {
    LinearLayout.LayoutParams params =
        new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
    params.topMargin = dp(topMargin);
    return params;
  }

  private void open(int operation) {
    Client.worker.execute(
        () -> {
          try {
            String url = Client.call(this, operation, -1);
            runOnUiThread(
                () -> {
                  Intent screen = new Intent(this, WebScreen.class);
                  screen.putExtra(WebScreen.EXTRA_URL, url);
                  screen.putExtra(WebScreen.EXTRA_SETTINGS, operation == 0);
                  startActivity(screen);
                });
          } catch (Exception exception) {
            Client.lastError = exception.getMessage();
            runOnUiThread(
                () -> {
                  error.setText(exception.getMessage());
                  error.setVisibility(View.VISIBLE);
                });
          }
        });
  }

  @Override
  protected void render(String message) {
    boolean connected = message.startsWith("VPN 已连接");
    boolean running = message.contains("127.0.0.1:");
    state.setText(connected ? "VPN 已连接" : running ? "代理核心已就绪" : "代理核心已停止");
    stateDetail.setText(
        connected ? "按分应用代理设置接管流量" : running ? "连接 VPN 后接管设备网络" : "请在设置中检查配置");
    statusPill.setText(connected ? "已保护" : running ? "运行中" : "需检查");
    statusPill.setTextColor(running ? Color.rgb(28, 100, 69) : Color.rgb(132, 66, 35));
    statusPill.setBackground(
        shape(running ? Color.rgb(221, 244, 231) : Color.rgb(255, 232, 219), 18));
    int endpointStart = message.indexOf("127.0.0.1");
    endpoint.setText(endpointStart < 0 ? "等待启动" : message.substring(endpointStart));
    connectLabel.setText(connected ? "断开 VPN" : "连接 VPN");
    String issue = Client.takeError();
    error.setText(issue == null ? "" : issue);
    error.setVisibility(issue == null || issue.isEmpty() ? View.GONE : View.VISIBLE);
    busy.setVisibility(View.GONE);
  }
}
