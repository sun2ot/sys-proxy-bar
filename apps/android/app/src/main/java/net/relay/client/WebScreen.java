package net.relay.client;

import android.content.Intent;
import android.graphics.Bitmap;
import android.net.Uri;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import android.widget.Button;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;
import android.widget.Toast;

public final class WebScreen extends VpnActivity {
  static final String EXTRA_URL = "url";
  static final String EXTRA_SETTINGS = "settings";
  private WebView web;
  private TextView title;
  private Button vpn;
  private ProgressBar loading;
  private ValueCallback<Uri[]> selection;
  private boolean editing;
  private static final int PICK_CONFIG = 11;

  @Override
  public void onCreate(Bundle bundle) {
    super.onCreate(bundle);
    LinearLayout page = new LinearLayout(this);
    page.setOrientation(LinearLayout.VERTICAL);
    insetPage(page);

    LinearLayout bar = new LinearLayout(this);
    page.addView(bar);
    title =
        heading(
            bar,
            getIntent().getBooleanExtra(EXTRA_SETTINGS, false) ? "订阅与配置" : "zashboard",
            view -> {
              if (editing) {
                goBack();
                return;
              }
              startActivity(
                  new Intent(this, Home.class)
                      .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP));
              finish();
            });
    vpn = action("连接 VPN", true, view -> toggleVpn());
    vpn.setEnabled(false);
    bar.addView(vpn);
    ImageButton refresh = iconAction(R.drawable.ic_refresh, "刷新", view -> web.reload());
    LinearLayout.LayoutParams refreshParams = new LinearLayout.LayoutParams(dp(44), dp(44));
    refreshParams.setMarginStart(dp(8));
    bar.addView(refresh, refreshParams);

    web = new WebView(this);
    WebSettings settings = web.getSettings();
    settings.setJavaScriptEnabled(true);
    settings.setDomStorageEnabled(true);
    settings.setDatabaseEnabled(true);
    settings.setAllowFileAccess(false);
    settings.setAllowContentAccess(true);
    settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
    web.setBackgroundColor(BACKGROUND);
    web.setWebViewClient(
        new WebViewClient() {
          @Override
          public void onPageStarted(WebView view, String url, Bitmap icon) {
            String path = Uri.parse(url).getPath();
            editing = "/editor".equals(path);
            title.setText(editing ? "编辑配置" : path.startsWith("/ui") ? "zashboard" : "订阅与配置");
            vpn.setVisibility(editing ? View.GONE : View.VISIBLE);
            refresh.setVisibility(editing ? View.GONE : View.VISIBLE);
            loading.setVisibility(View.VISIBLE);
          }

          @Override
          public void onPageFinished(WebView view, String url) {
            loading.setVisibility(View.GONE);
          }

          @Override
          public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            Uri uri = request.getUrl();
            return !"http".equals(uri.getScheme()) || !"127.0.0.1".equals(uri.getHost());
          }
        });
    web.setWebChromeClient(
        new WebChromeClient() {
          @Override
          public boolean onJsBeforeUnload(
              WebView view, String url, String message, android.webkit.JsResult result) {
            new android.app.AlertDialog.Builder(WebScreen.this)
                .setMessage("有未保存的修改，要离开编辑器吗？")
                .setPositiveButton("离开", (dialog, which) -> result.confirm())
                .setNegativeButton("继续编辑", (dialog, which) -> result.cancel())
                .setOnCancelListener(dialog -> result.cancel())
                .show();
            return true;
          }

          @Override
          public boolean onShowFileChooser(
              WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
            if (selection != null) selection.onReceiveValue(null);
            selection = callback;
            Intent picker =
                new Intent(Intent.ACTION_OPEN_DOCUMENT)
                    .addCategory(Intent.CATEGORY_OPENABLE)
                    .setType("*/*");
            try {
              startActivityForResult(picker, PICK_CONFIG);
            } catch (android.content.ActivityNotFoundException error) {
              finishSelection(null);
              Toast.makeText(WebScreen.this, "系统文件选择器不可用", Toast.LENGTH_LONG).show();
            }
            return true;
          }
        });
    FrameLayout content = new FrameLayout(this);
    page.addView(
        content,
        new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.MATCH_PARENT, 1f));
    content.addView(
        web,
        new FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT));
    loading = new ProgressBar(this);
    loading.setIndeterminateTintList(
        android.content.res.ColorStateList.valueOf(ACCENT));
    loading.setVisibility(View.VISIBLE);
    content.addView(loading, new FrameLayout.LayoutParams(dp(42), dp(42), Gravity.CENTER));
    setContentView(page);
    web.loadUrl(getIntent().getStringExtra(EXTRA_URL));
  }

  private void finishSelection(Uri[] files) {
    if (selection != null) selection.onReceiveValue(files);
    selection = null;
  }

  @Override
  protected void onActivityResult(int request, int result, Intent data) {
    super.onActivityResult(request, result, data);
    if (request == PICK_CONFIG) {
      Uri uri = result == RESULT_OK && data != null ? data.getData() : null;
      finishSelection(uri != null && "content".equals(uri.getScheme()) ? new Uri[] {uri} : null);
    }
  }

  @Override
  protected void render(String status) {
    String label = status.startsWith("VPN 已连接") ? "断开 VPN" : "连接 VPN";
    vpn.setEnabled(true);
    vpn.setText(label);
    vpn.setContentDescription(label);
    String error = Client.takeError();
    if (error != null && !error.isEmpty()) Toast.makeText(this, error, Toast.LENGTH_LONG).show();
  }

  private void goBack() {
    if (web.canGoBack()) {
      web.goBack();
      return;
    }
    finish();
  }

  @Override
  public void onBackPressed() {
    goBack();
  }

  @Override
  protected void onDestroy() {
    finishSelection(null);
    web.destroy();
    super.onDestroy();
  }
}
