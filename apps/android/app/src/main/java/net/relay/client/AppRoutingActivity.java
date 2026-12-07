package net.relay.client;

import android.Manifest;
import android.animation.ValueAnimator;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.pm.ApplicationInfo;
import android.content.pm.ComponentInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.res.ColorStateList;
import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PixelFormat;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.RippleDrawable;
import android.os.Build;
import android.os.Bundle;
import android.text.Editable;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.animation.LinearInterpolator;
import android.view.inputmethod.InputMethodManager;
import android.widget.BaseAdapter;
import android.widget.Button;
import android.widget.EditText;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.PopupWindow;
import android.widget.ScrollView;
import android.widget.TextView;
import java.text.Collator;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.TreeSet;
import java.util.regex.Pattern;

public final class AppRoutingActivity extends RelayActivity {
  private static final Pattern PACKAGE_NAME =
      Pattern.compile("[a-zA-Z][a-zA-Z0-9_]*(?:\\.[a-zA-Z][a-zA-Z0-9_]*)+");
  private static final Pattern DOMESTIC_PREFIX =
      Pattern.compile(
          "^(?:com\\.(?:tencent|alibaba|aliyun|alimama|alipay|amap|taobao|umeng|qihoo(?:360)?"
              + "|sina|weibo|vivo|xiaomi|huawei|honor|netease|baidu|bytedance|miui|oppo|coloros"
              + "|iqoo|meizu|gionee|oplus|unionpay|jingdong|jd|dianping|sankuai|xingin"
              + "|xiaohongshu|autonavi|kuaishou|smile\\.gifmaker|ss\\.android\\.(?:ugc\\.aweme|article))"
              + "|tv\\.danmaku|cn\\.(?:wps|nubia))\\.");
  private static final Pattern INTERNATIONAL_PREFIX =
      Pattern.compile(
          "^(?:com\\.(?:google|microsoft|apple|android\\.(?:chrome|vending)"
              + "|zhiliaoapp\\.musically|ss\\.android\\.ugc\\.trill))(?:\\.|$)");
  private static final int COMPONENTS =
      PackageManager.GET_ACTIVITIES
          | PackageManager.GET_SERVICES
          | PackageManager.GET_RECEIVERS
          | PackageManager.GET_PROVIDERS;

  private static final int ANIMATION_MS = 160;
  private static final int ICON_INACTIVE = 0xff789286;

  private enum MenuPage {
    ROOT,
    SETTINGS,
    OPERATIONS
  }

  private final List<AppEntry> apps = new ArrayList<>();
  private final List<AppEntry> visible = new ArrayList<>();
  private final Set<String> allowed = new HashSet<>();
  private final Set<String> excluded = new HashSet<>();
  private AppRouting saved;
  private AppRouting.Mode mode;
  private boolean systemApps;
  private boolean selectedOnly;
  private boolean loaded;
  private boolean saving;
  private boolean selecting;
  private boolean closingSearch;
  private LinearLayout page;
  private LinearLayout searchBar;
  private EditText search;
  private ImageButton searchAction;
  private ImageButton more;
  private TextView detail;
  private TextView count;
  private TextView message;
  private TextView status;
  private Button save;
  private LinearLayout modeSummary;
  private ListView list;
  private AppRows rows;
  private PopupWindow menu;
  private LinearLayout menuContent;

  private static final class AppEntry {
    final ApplicationInfo app;
    final String name;
    final String searchText;
    final boolean system;

    AppEntry(ApplicationInfo app, PackageManager manager) {
      this.app = app;
      name = app.loadLabel(manager).toString();
      searchText = (name + "\n" + app.packageName).toLowerCase(Locale.ROOT);
      system = (app.flags & ApplicationInfo.FLAG_SYSTEM) != 0;
    }
  }

  @Override
  public void onCreate(Bundle state) {
    super.onCreate(state);
    saved = AppRouting.load(this);
    mode = state == null ? saved.mode : AppRouting.Mode.valueOf(state.getString("mode"));
    allowed.addAll(state == null ? saved.allowed : state.getStringArrayList("allowed"));
    excluded.addAll(state == null ? saved.excluded : state.getStringArrayList("excluded"));
    systemApps = state != null && state.getBoolean("systemApps");
    selectedOnly = state != null && state.getBoolean("selectedOnly");

    page = new LinearLayout(this);
    page.setOrientation(LinearLayout.VERTICAL);
    page.setFocusableInTouchMode(true);
    insetPage(page);
    LinearLayout bar = new LinearLayout(this);
    bar.setMinimumHeight(dp(64));
    heading(bar, "分应用代理", view -> onBackPressed());
    bar.getChildAt(0).setBackground(touch(SURFACE, 22));
    searchAction = toolbarIcon(Glyph.SEARCH, "搜索应用", view -> toggleSearch());
    bar.addView(searchAction, new LinearLayout.LayoutParams(dp(44), dp(44)));
    more = toolbarIcon(Glyph.MORE, "更多选项", view -> openMenu(MenuPage.ROOT));
    LinearLayout.LayoutParams moreParams = new LinearLayout.LayoutParams(dp(44), dp(44));
    moreParams.setMarginStart(dp(4));
    bar.addView(more, moreParams);
    page.addView(bar);
    page.addView(createSearch(state));

    list = new ListView(this);
    list.setPadding(dp(GUTTER), dp(6), dp(GUTTER), dp(8));
    list.setDivider(null);
    list.setSelector(new ColorDrawable(android.graphics.Color.TRANSPARENT));
    list.setVerticalScrollBarEnabled(false);
    rows = new AppRows();
    list.setAdapter(rows);
    list.setOnItemClickListener(
        (parent, view, position, id) -> {
          if (mode == AppRouting.Mode.ALL || saving || selecting) return;
          String name = visible.get(position).app.packageName;
          Set<String> current = selection();
          if (!current.add(name)) current.remove(name);
          status.setVisibility(View.GONE);
          if (selectedOnly) {
            filterApps();
            return;
          }
          ((AppRow) view).bindSelection(current.contains(name), true);
          updateControls();
        });
    page.addView(list, new LinearLayout.LayoutParams(-1, 0, 1));

    message = text("", 14, MUTED, Typeface.NORMAL);
    message.setGravity(Gravity.CENTER);
    message.setPadding(dp(GUTTER), dp(12), dp(GUTTER), dp(12));
    page.addView(message, new LinearLayout.LayoutParams(-1, 0, 1));
    status = text("", 13, MUTED, Typeface.NORMAL);
    status.setPadding(dp(GUTTER + 8), 0, dp(GUTTER + 8), dp(8));
    status.setVisibility(View.GONE);
    status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
    page.addView(status);
    page.addView(createFooter());
    setContentView(page);
    page.requestFocus();
    filterApps();

    Client.worker.execute(
        () -> {
          PackageManager manager = getPackageManager();
          List<AppEntry> installed = new ArrayList<>();
          for (ApplicationInfo app : manager.getInstalledApplications(0)) {
            if (!getPackageName().equals(app.packageName))
              installed.add(new AppEntry(app, manager));
          }
          installed.sort(
              Comparator.comparing((AppEntry app) -> app.name, Collator.getInstance())
                  .thenComparing(app -> app.app.packageName));
          runOnUiThread(
              () -> {
                if (isDestroyed()) return;
                apps.addAll(installed);
                loaded = true;
                filterApps();
              });
        });
  }

  private View createSearch(Bundle state) {
    LinearLayout outer = new LinearLayout(this);
    outer.setPadding(dp(GUTTER), dp(3), dp(GUTTER), dp(8));
    searchBar = outer;
    search = new EditText(this);
    search.setSingleLine(true);
    search.setTextSize(15);
    search.setTextColor(INK);
    search.setHintTextColor(MUTED);
    search.setHint("搜索应用名称或包名");
    search.setBackground(shape(SURFACE, 16));
    search.setMinimumHeight(dp(48));
    search.setPadding(dp(14), 0, dp(14), 0);
    if (state != null) search.setText(state.getString("query"));
    outer.addView(search, new LinearLayout.LayoutParams(-1, -2));
    boolean open = state != null && state.getBoolean("searchOpen");
    outer.setVisibility(open ? View.VISIBLE : View.GONE);
    if (open) {
      searchAction.setImageDrawable(glyph(Glyph.CLOSE, ACCENT));
      searchAction.setContentDescription("关闭搜索");
    }
    search.addTextChangedListener(
        new TextWatcher() {
          @Override
          public void beforeTextChanged(CharSequence text, int start, int count, int after) {}

          @Override
          public void onTextChanged(CharSequence text, int start, int before, int count) {
            filterApps();
          }

          @Override
          public void afterTextChanged(Editable text) {}
        });
    return outer;
  }

  private void toggleSearch() {
    InputMethodManager keyboard = getSystemService(InputMethodManager.class);
    if (closingSearch) return;
    if (searchBar.isShown()) {
      closingSearch = true;
      keyboard.hideSoftInputFromWindow(search.getWindowToken(), 0);
      page.requestFocus();
      searchAction.setImageDrawable(glyph(Glyph.SEARCH, ACCENT));
      searchAction.setContentDescription("搜索应用");
      searchBar.animate().cancel();
      searchBar
          .animate()
          .alpha(0f)
          .translationY(-dp(4))
          .setDuration(ANIMATION_MS)
          .setInterpolator(new LinearInterpolator())
          .withEndAction(
              () -> {
                searchBar.setVisibility(View.GONE);
                search.setText("");
                closingSearch = false;
              })
          .start();
      return;
    }
    searchBar.setVisibility(View.VISIBLE);
    enter(searchBar, 0, -dp(4));
    searchAction.setImageDrawable(glyph(Glyph.CLOSE, ACCENT));
    searchAction.setContentDescription("关闭搜索");
    search.requestFocus();
    search.post(
        () -> {
          if (search.hasFocus()) keyboard.showSoftInput(search, InputMethodManager.SHOW_IMPLICIT);
        });
  }

  private View createFooter() {
    LinearLayout footer = new LinearLayout(this);
    footer.setGravity(Gravity.CENTER_VERTICAL);
    footer.setPadding(dp(6), dp(5), dp(6), dp(5));
    footer.setBackground(shape(SURFACE, 24));
    footer.setElevation(dp(2));
    LinearLayout.LayoutParams footerParams = new LinearLayout.LayoutParams(-1, -2);
    footerParams.setMargins(dp(GUTTER), dp(4), dp(GUTTER), dp(10));
    footer.setLayoutParams(footerParams);

    modeSummary = new LinearLayout(this);
    modeSummary.setGravity(Gravity.CENTER_VERTICAL);
    modeSummary.setMinimumHeight(dp(46));
    modeSummary.setPadding(dp(9), dp(4), dp(8), dp(4));
    modeSummary.setBackground(touch(SURFACE, 20));
    modeSummary.setOnClickListener(view -> openMenu(MenuPage.SETTINGS));
    modeSummary.addView(
        symbol(Glyph.ROUTES, ACCENT), new LinearLayout.LayoutParams(dp(20), dp(20)));
    detail = text("", 13, INK, Typeface.BOLD);
    detail.setEllipsize(TextUtils.TruncateAt.END);
    detail.setMaxLines(2);
    LinearLayout.LayoutParams modeParams = new LinearLayout.LayoutParams(0, -2, 1f);
    modeParams.setMarginStart(dp(9));
    modeParams.setMarginEnd(dp(6));
    modeSummary.addView(detail, modeParams);
    count = text("", 12, ACCENT, Typeface.BOLD);
    count.setBackground(shape(MINT, 12));
    count.setPadding(dp(8), dp(3), dp(8), dp(3));
    count.setSingleLine(true);
    modeSummary.addView(count);
    footer.addView(modeSummary, new LinearLayout.LayoutParams(0, -2, 1f));
    save = action("保存", true, view -> saveRouting());
    footer.addView(save);
    return footer;
  }

  private ImageButton toolbarIcon(Glyph glyph, String label, View.OnClickListener click) {
    ImageButton button = new ImageButton(this);
    button.setImageDrawable(glyph(glyph, ACCENT));
    button.setBackground(touch(SURFACE, 22));
    button.setContentDescription(label);
    button.setOnClickListener(click);
    return button;
  }

  private ImageView symbol(Glyph glyph, int tint) {
    ImageView view = new ImageView(this);
    view.setScaleType(ImageView.ScaleType.FIT_CENTER);
    view.setImageDrawable(glyph(glyph, tint));
    view.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
    return view;
  }

  private void enter(View view, float x, float y) {
    view.animate().cancel();
    if (!ValueAnimator.areAnimatorsEnabled()) return;
    view.setAlpha(0f);
    view.setTranslationX(x);
    view.setTranslationY(y);
    view.animate()
        .alpha(1f)
        .translationX(0f)
        .translationY(0f)
        .setDuration(ANIMATION_MS)
        .setInterpolator(new LinearInterpolator())
        .start();
  }

  private void openMenu(MenuPage first) {
    ScrollView panel = new ScrollView(this);
    panel.setVerticalScrollBarEnabled(false);
    panel.setClipToOutline(true);
    panel.setBackground(shape(SURFACE, 24));
    menuContent = new LinearLayout(this);
    menuContent.setOrientation(LinearLayout.VERTICAL);
    menuContent.setPadding(dp(8), dp(8), dp(8), dp(8));
    panel.addView(menuContent);
    int width = Math.min(dp(268), page.getWidth() - dp(GUTTER * 2));
    menu = new PopupWindow(panel, width, -2, true);
    menu.setBackgroundDrawable(shape(SURFACE, 24));
    menu.setElevation(dp(8));
    menu.setOutsideTouchable(true);
    menu.setInputMethodMode(PopupWindow.INPUT_METHOD_NOT_NEEDED);
    menu.setAnimationStyle(0);
    renderMenu(first, 0);
    menu.showAsDropDown(more, 0, dp(8), Gravity.END);
    enter(panel, 0, -dp(6));
  }

  private void renderMenu(MenuPage section, int direction) {
    menuContent.removeAllViews();
    if (section == MenuPage.ROOT) {
      menuRow(
          Glyph.SETTINGS,
          "代理设置",
          mode.label,
          Glyph.NEXT,
          true,
          () -> renderMenu(MenuPage.SETTINGS, 1));
      menuRow(
          Glyph.ROUTES,
          "名单操作",
          null,
          Glyph.NEXT,
          loaded && mode != AppRouting.Mode.ALL,
          () -> renderMenu(MenuPage.OPERATIONS, 1));
      if (changed()) {
        menuRow(
            Glyph.CHECK,
            "保存修改",
            null,
            null,
            save.isEnabled(),
            () -> {
              menu.dismiss();
              saveRouting();
            });
      }
    }
    if (section == MenuPage.SETTINGS) {
      menuRow(Glyph.BACK, "代理设置", null, null, true, () -> renderMenu(MenuPage.ROOT, -1));
      menuDivider();
      for (AppRouting.Mode option : AppRouting.Mode.values()) {
        Glyph icon =
            option == AppRouting.Mode.ALL
                ? Glyph.ROUTES
                : option == AppRouting.Mode.ALLOW ? Glyph.CHECK : Glyph.BYPASS;
        menuRow(
            icon,
            option.label,
            null,
            mode == option ? Glyph.CHECK : null,
            true,
            () -> {
              mode = option;
              menu.dismiss();
              status.setVisibility(View.GONE);
              filterApps();
              enter(list, 0, dp(4));
            });
      }
      menuDivider();
      menuRow(
          Glyph.APPS,
          "显示系统应用",
          null,
          systemApps ? Glyph.CHECK : null,
          true,
          () -> {
            systemApps = !systemApps;
            filterApps();
            renderMenu(MenuPage.SETTINGS, 0);
          });
      menuRow(
          Glyph.FILTER,
          "仅看已选",
          null,
          selectedOnly && mode != AppRouting.Mode.ALL ? Glyph.CHECK : null,
          mode != AppRouting.Mode.ALL,
          () -> {
            selectedOnly = !selectedOnly;
            filterApps();
            renderMenu(MenuPage.SETTINGS, 0);
          });
    }
    if (section == MenuPage.OPERATIONS) {
      menuRow(Glyph.BACK, "名单操作", null, null, true, () -> renderMenu(MenuPage.ROOT, -1));
      menuDivider();
      boolean clear = allVisibleSelected(selection());
      menuRow(
          Glyph.SELECT,
          clear ? "取消全选结果" : "全选结果",
          null,
          null,
          !visible.isEmpty(),
          () -> {
            Set<String> current = selection();
            for (AppEntry entry : visible) {
              if (clear) current.remove(entry.app.packageName);
              if (!clear) current.add(entry.app.packageName);
            }
            menu.dismiss();
            status.setVisibility(View.GONE);
            filterApps();
          });
      menuRow(
          Glyph.SPARK,
          "智能选择",
          null,
          null,
          true,
          () -> {
            menu.dismiss();
            smartSelect();
          });
      menuRow(
          Glyph.PASTE,
          "从剪贴板导入",
          null,
          null,
          true,
          () -> {
            importClipboard();
            menu.dismiss();
          });
      menuRow(
          Glyph.COPY,
          "导出到剪贴板",
          null,
          null,
          !selection().isEmpty(),
          () -> {
            getSystemService(ClipboardManager.class)
                .setPrimaryClip(
                    ClipData.newPlainText(
                        "Relay · " + mode.label, String.join("\n", new TreeSet<>(selection()))));
            menu.dismiss();
            if (Build.VERSION.SDK_INT < 33) showStatus("已复制名单", MUTED);
          });
    }
    if (direction != 0) enter(menuContent, direction * dp(8), 0);
  }

  private void menuDivider() {
    View rule = new View(this);
    rule.setBackgroundColor(LINE);
    LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(-1, dp(1));
    params.setMargins(dp(10), dp(4), dp(10), dp(4));
    menuContent.addView(rule, params);
  }

  private void menuRow(
      Glyph icon, String title, String subtitle, Glyph trailing, boolean enabled, Runnable click) {
    LinearLayout row =
        new LinearLayout(this) {
          @Override
          public CharSequence getAccessibilityClassName() {
            return Button.class.getName();
          }
        };
    row.setGravity(Gravity.CENTER_VERTICAL);
    row.setPadding(dp(10), dp(6), dp(10), dp(6));
    row.setMinimumHeight(dp(46));
    row.setBackground(touch(SURFACE, 14));
    row.setOnClickListener(view -> click.run());
    row.setEnabled(enabled);
    row.setAlpha(enabled ? 1f : .42f);
    row.setContentDescription(title);
    row.setSelected(trailing == Glyph.CHECK);
    row.addView(symbol(icon, ACCENT), new LinearLayout.LayoutParams(dp(20), dp(20)));
    LinearLayout labels = new LinearLayout(this);
    labels.setOrientation(LinearLayout.VERTICAL);
    labels.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
    LinearLayout.LayoutParams labelsParams = new LinearLayout.LayoutParams(0, -2, 1f);
    labelsParams.setMarginStart(dp(11));
    labelsParams.setMarginEnd(dp(8));
    labels.addView(text(title, 15, INK, Typeface.NORMAL));
    if (subtitle != null) labels.addView(text(subtitle, 12, MUTED, Typeface.NORMAL));
    row.addView(labels, labelsParams);
    if (trailing != null)
      row.addView(symbol(trailing, ACCENT), new LinearLayout.LayoutParams(dp(18), dp(18)));
    menuContent.addView(row, new LinearLayout.LayoutParams(-1, -2));
  }

  private void importClipboard() {
    ClipData clip = getSystemService(ClipboardManager.class).getPrimaryClip();
    Set<String> imported = new HashSet<>();
    if (clip != null) {
      for (int item = 0; item < clip.getItemCount(); item++) {
        CharSequence text = clip.getItemAt(item).getText();
        if (text == null) continue;
        for (String line : text.toString().replaceFirst("^\\uFEFF", "").split("\\r\\n|\\n|\\r")) {
          String name = line.trim();
          if (PACKAGE_NAME.matcher(name).matches() && !getPackageName().equals(name)) {
            imported.add(name);
          }
        }
      }
    }
    if (imported.isEmpty()) {
      showStatus("剪贴板没有有效包名，请每行填写一个包名", ERROR);
      return;
    }
    selection().clear();
    selection().addAll(imported);
    filterApps();
    showStatus("已导入 " + imported.size() + " 个包名", MUTED);
  }

  private void smartSelect() {
    boolean includeSystem = systemApps;
    selecting = true;
    updateControls();
    showStatus("正在识别应用…", MUTED);
    Client.worker.execute(
        () -> {
          PackageManager manager = getPackageManager();
          Set<String> eligible = new HashSet<>();
          Set<String> domestic = new HashSet<>();
          for (AppEntry entry : apps) {
            String name = entry.app.packageName;
            if ((entry.system && !includeSystem)
                || manager.checkPermission(Manifest.permission.INTERNET, name)
                    != PackageManager.PERMISSION_GRANTED) continue;
            eligible.add(name);
            if (isDomestic(manager, name)) domestic.add(name);
          }
          runOnUiThread(
              () -> {
                if (isDestroyed() || isFinishing()) return;
                selecting = false;
                allowed.removeAll(eligible);
                excluded.removeAll(eligible);
                excluded.addAll(domestic);
                eligible.removeAll(domestic);
                allowed.addAll(eligible);
                filterApps();
                showStatus(
                    eligible.isEmpty() && domestic.isEmpty() ? "没有可智能选择的联网应用" : "已更新两份名单，保存后生效",
                    MUTED);
              });
        });
  }

  private static boolean isDomestic(PackageManager manager, String name) {
    if (INTERNATIONAL_PREFIX.matcher(name).find()) return false;
    if (DOMESTIC_PREFIX.matcher(name + ".").find()) return true;
    try {
      PackageInfo info = manager.getPackageInfo(name, COMPONENTS);
      for (ComponentInfo[] components :
          new ComponentInfo[][] {info.activities, info.services, info.receivers, info.providers}) {
        if (components == null) continue;
        for (ComponentInfo component : components) {
          if (DOMESTIC_PREFIX.matcher(component.name).find()) return true;
        }
      }
    } catch (PackageManager.NameNotFoundException removed) {
      return false;
    }
    return false;
  }

  private void showStatus(String message, int color) {
    status.setTextColor(color);
    status.setText(message);
    status.setVisibility(View.VISIBLE);
  }

  private Set<String> selection() {
    return mode == AppRouting.Mode.ALLOW ? allowed : excluded;
  }

  private boolean changed() {
    return mode != saved.mode || !allowed.equals(saved.allowed) || !excluded.equals(saved.excluded);
  }

  private void filterApps() {
    String query = search.getText().toString().trim().toLowerCase(Locale.ROOT);
    Set<String> current = selection();
    visible.clear();
    for (AppEntry app : apps) {
      boolean matches =
          selectedOnly && mode != AppRouting.Mode.ALL
              ? current.contains(app.app.packageName)
              : !app.system || systemApps;
      if (matches && app.searchText.contains(query)) visible.add(app);
    }
    rows.notifyDataSetChanged();
    list.setSelection(0);
    updateControls();
  }

  private boolean allVisibleSelected(Set<String> current) {
    return !visible.isEmpty()
        && visible.stream().allMatch(app -> current.contains(app.app.packageName));
  }

  private void updateControls() {
    boolean active = mode != AppRouting.Mode.ALL;
    boolean busy = saving || selecting;
    int installedCount = 0;
    if (active) {
      Set<String> current = selection();
      for (AppEntry app : apps) {
        if (current.contains(app.app.packageName)) installedCount++;
      }
    }
    detail.setText(mode == AppRouting.Mode.EXCLUDE ? "所选应用绕过 VPN" : mode.detail);
    count.setVisibility(active ? View.VISIBLE : View.GONE);
    count.setText("已选 " + installedCount);
    modeSummary.setContentDescription(active ? mode.detail + "，已选 " + installedCount : mode.detail);
    modeSummary.setEnabled(!busy);
    more.setEnabled(!busy);
    more.setAlpha(busy ? .46f : 1f);
    list.setEnabled(!busy);
    list.setVisibility(visible.isEmpty() ? View.GONE : View.VISIBLE);
    message.setText(
        !loaded ? "正在读取应用…" : active && selectedOnly && installedCount == 0 ? "尚未选择应用" : "没有匹配的应用");
    message.setVisibility(visible.isEmpty() ? View.VISIBLE : View.GONE);
    boolean canSave = loaded && !busy && changed();
    boolean showSave = changed() || saving;
    boolean appearing = showSave && save.getVisibility() != View.VISIBLE;
    save.setVisibility(showSave ? View.VISIBLE : View.GONE);
    save.setEnabled(canSave);
    save.setAlpha(canSave ? 1f : .46f);
    if (appearing && canSave) enter(save, dp(4), 0);
  }

  private void saveRouting() {
    AppRouting next = new AppRouting(mode, allowed, excluded);
    saving = true;
    updateControls();
    showStatus("正在应用设置…", MUTED);
    Client.worker.execute(
        () -> {
          try {
            Tunnel.saveRouting(this, next);
            runOnUiThread(
                () -> {
                  if (isDestroyed()) return;
                  if (mode == next.mode
                      && allowed.equals(next.allowed)
                      && excluded.equals(next.excluded)) {
                    finish();
                    return;
                  }
                  saved = next;
                  saving = false;
                  status.setVisibility(View.GONE);
                  updateControls();
                });
          } catch (Exception error) {
            runOnUiThread(
                () -> {
                  if (isDestroyed()) return;
                  showStatus(error.getMessage(), ERROR);
                  saving = false;
                  updateControls();
                });
          }
        });
  }

  @Override
  public void onBackPressed() {
    if (saving) return;
    if (searchBar.isShown()) {
      toggleSearch();
      return;
    }
    if (!changed()) {
      finish();
      return;
    }
    new android.app.AlertDialog.Builder(this)
        .setMessage("要放弃未保存的修改吗？")
        .setNegativeButton("继续编辑", null)
        .setPositiveButton("放弃修改", (dialog, button) -> finish())
        .show();
  }

  @Override
  protected void onSaveInstanceState(Bundle state) {
    super.onSaveInstanceState(state);
    state.putString("mode", mode.name());
    state.putStringArrayList("allowed", new ArrayList<>(allowed));
    state.putStringArrayList("excluded", new ArrayList<>(excluded));
    state.putString("query", search.getText().toString());
    state.putBoolean("searchOpen", searchBar.isShown() && !closingSearch);
    state.putBoolean("systemApps", systemApps);
    state.putBoolean("selectedOnly", selectedOnly);
  }

  private final class AppRows extends BaseAdapter {
    @Override
    public int getCount() {
      return visible.size();
    }

    @Override
    public AppEntry getItem(int position) {
      return visible.get(position);
    }

    @Override
    public long getItemId(int position) {
      return position;
    }

    @Override
    public View getView(int position, View convertView, ViewGroup parent) {
      AppRow row = convertView == null ? new AppRow() : (AppRow) convertView;
      AppEntry entry = getItem(position);
      row.name.setText(entry.name);
      row.packageName.setText(entry.app.packageName);
      row.icon.setImageDrawable(entry.app.loadIcon(getPackageManager()));
      row.setContentDescription(entry.name + ", " + entry.app.packageName);
      row.bindSelection(selection().contains(entry.app.packageName), false);
      return row;
    }
  }

  private final class AppRow extends LinearLayout {
    final ImageView icon;
    final TextView name;
    final TextView packageName;
    final ImageView check;
    boolean checked;

    AppRow() {
      super(AppRoutingActivity.this);
      setGravity(Gravity.CENTER_VERTICAL);
      setMinimumHeight(dp(67));
      setPadding(dp(4), dp(8), dp(7), dp(8));
      setBackground(
          new RippleDrawable(ColorStateList.valueOf(0x24347559), null, shape(SURFACE, 18)));
      icon = new ImageView(AppRoutingActivity.this);
      icon.setScaleType(ImageView.ScaleType.FIT_CENTER);
      icon.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
      addView(icon, new LinearLayout.LayoutParams(dp(43), dp(43)));

      LinearLayout labels = new LinearLayout(AppRoutingActivity.this);
      labels.setOrientation(LinearLayout.VERTICAL);
      LinearLayout.LayoutParams placement = new LinearLayout.LayoutParams(0, -2, 1f);
      placement.setMarginStart(dp(13));
      placement.setMarginEnd(dp(9));
      addView(labels, placement);
      name = text("", 16, INK, Typeface.NORMAL);
      packageName = text("", 12, MUTED, Typeface.NORMAL);
      for (TextView label : new TextView[] {name, packageName}) {
        label.setSingleLine(true);
        label.setEllipsize(TextUtils.TruncateAt.END);
        labels.addView(label);
      }
      labels.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
      check = symbol(Glyph.EMPTY, ICON_INACTIVE);
      addView(check, new LinearLayout.LayoutParams(dp(24), dp(24)));
    }

    void bindSelection(boolean selected, boolean animate) {
      checked = selected && mode != AppRouting.Mode.ALL;
      check.animate().cancel();
      check.setAlpha(1f);
      check.setTranslationX(0f);
      check.setImageDrawable(
          checked ? glyph(Glyph.CHECK, SURFACE) : glyph(Glyph.EMPTY, ICON_INACTIVE));
      check.setBackground(checked ? shape(ACCENT, 8) : null);
      check.setVisibility(mode == AppRouting.Mode.ALL ? View.GONE : View.VISIBLE);
      if (animate) {
        enter(check, -dp(3), 0);
        sendAccessibilityEvent(
            android.view.accessibility.AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED);
      }
    }

    @Override
    public void onInitializeAccessibilityNodeInfo(AccessibilityNodeInfo info) {
      super.onInitializeAccessibilityNodeInfo(info);
      if (mode == AppRouting.Mode.ALL) return;
      info.setClassName(android.widget.CheckBox.class.getName());
      info.setCheckable(true);
      info.setChecked(checked);
    }
  }

  private enum Glyph {
    BACK(
        path -> {
          line(path, 19, 12, 5, 12);
          line(path, 11, 6, 5, 12, 11, 18);
        }),
    NEXT(path -> line(path, 9, 6, 15, 12, 9, 18)),
    SEARCH(
        path -> {
          path.addCircle(10.5f, 10.5f, 5.8f, Path.Direction.CW);
          line(path, 15, 15, 20, 20);
        }),
    CLOSE(
        path -> {
          line(path, 6, 6, 18, 18);
          line(path, 18, 6, 6, 18);
        }),
    MORE(
        path -> {
          for (int x : new int[] {5, 12, 19}) path.addCircle(x, 12, .65f, Path.Direction.CW);
        }),
    SETTINGS(
        path -> {
          line(path, 4, 6, 9, 6);
          path.addCircle(11, 6, 2, Path.Direction.CW);
          line(path, 13, 6, 20, 6);
          line(path, 4, 12, 14, 12);
          path.addCircle(16, 12, 2, Path.Direction.CW);
          line(path, 18, 12, 20, 12);
          line(path, 4, 18, 6, 18);
          path.addCircle(8, 18, 2, Path.Direction.CW);
          line(path, 10, 18, 20, 18);
        }),
    ROUTES(
        path -> {
          for (int y : new int[] {6, 12, 18}) {
            line(path, 10, y, 20, y);
            line(path, 4, y, 5, y);
          }
        }),
    CHECK(path -> line(path, 6, 12, 10, 16, 18, 8)),
    EMPTY(path -> path.addRoundRect(3.5f, 3.5f, 20.5f, 20.5f, 5, 5, Path.Direction.CW)),
    BYPASS(
        path -> {
          line(path, 4, 6, 8, 6, 15, 18, 20, 18);
          line(path, 17, 15, 20, 18, 17, 21);
          line(path, 15, 6, 20, 6);
          line(path, 17, 3, 20, 6, 17, 9);
        }),
    APPS(
        path -> {
          for (int x : new int[] {4, 14}) {
            for (int y : new int[] {4, 14}) {
              path.addRoundRect(x, y, x + 6, y + 6, 1, 1, Path.Direction.CW);
            }
          }
        }),
    FILTER(
        path -> {
          line(path, 4, 6, 20, 6);
          line(path, 7, 12, 17, 12);
          line(path, 10, 18, 14, 18);
        }),
    SELECT(
        path -> {
          line(path, 8, 4, 4, 4, 4, 8);
          line(path, 16, 4, 20, 4, 20, 8);
          line(path, 4, 16, 4, 20, 8, 20);
          line(path, 20, 16, 20, 20, 16, 20);
          line(path, 8, 12, 11, 15, 16, 10);
        }),
    SPARK(
        path -> {
          line(
              path, 10, 3, 12.5f, 9.5f, 19, 12, 12.5f, 14.5f, 10, 21, 7.5f, 14.5f, 1, 12, 7.5f,
              9.5f, 10, 3);
          line(path, 19, 3, 19, 9);
          line(path, 16, 6, 22, 6);
        }),
    PASTE(
        path -> {
          line(path, 8, 6, 5, 6, 5, 20, 19, 20, 19, 6, 16, 6);
          path.addRoundRect(8, 4, 16, 9, 1, 1, Path.Direction.CW);
        }),
    COPY(
        path -> {
          line(path, 14, 4, 4, 4, 4, 14);
          path.addRoundRect(8, 8, 20, 20, 2, 2, Path.Direction.CW);
        });

    private final Path path = new Path();

    Glyph(java.util.function.Consumer<Path> draw) {
      draw.accept(path);
    }

    private static void line(Path path, float... points) {
      path.moveTo(points[0], points[1]);
      for (int index = 2; index < points.length; index += 2) {
        path.lineTo(points[index], points[index + 1]);
      }
    }
  }

  private Drawable glyph(Glyph glyph, int color) {
    Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    paint.setColor(color);
    paint.setStyle(Paint.Style.STROKE);
    paint.setStrokeWidth(1.7f);
    paint.setStrokeCap(Paint.Cap.ROUND);
    paint.setStrokeJoin(Paint.Join.ROUND);
    return new Drawable() {
      @Override
      public void draw(Canvas canvas) {
        canvas.save();
        canvas.translate(getBounds().left, getBounds().top);
        canvas.scale(getBounds().width() / 24f, getBounds().height() / 24f);
        canvas.drawPath(glyph.path, paint);
        canvas.restore();
      }

      @Override
      public int getIntrinsicWidth() {
        return dp(22);
      }

      @Override
      public int getIntrinsicHeight() {
        return dp(22);
      }

      @Override
      public void setAlpha(int alpha) {
        paint.setAlpha(alpha);
        invalidateSelf();
      }

      @Override
      public void setColorFilter(ColorFilter filter) {
        paint.setColorFilter(filter);
        invalidateSelf();
      }

      @Override
      public int getOpacity() {
        return PixelFormat.TRANSLUCENT;
      }
    };
  }
}
