package net.relay.client;

import android.content.Context;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.net.VpnService;
import java.io.IOException;
import java.util.Collections;
import java.util.HashSet;
import java.util.Set;

final class AppRouting {
  enum Mode {
    ALL, ALLOW, EXCLUDE
  }

  final Mode mode;
  final Mode preferredMode;
  final Set<String> allowed;
  final Set<String> excluded;

  AppRouting(Mode mode, Mode preferredMode, Set<String> allowed, Set<String> excluded) {
    this.mode = mode;
    this.preferredMode = preferredMode;
    this.allowed = Collections.unmodifiableSet(new HashSet<>(allowed));
    this.excluded = Collections.unmodifiableSet(new HashSet<>(excluded));
  }

  Set<String> activePackages() {
    if (mode == Mode.ALLOW) return allowed;
    return mode == Mode.EXCLUDE ? excluded : Collections.emptySet();
  }

  static AppRouting load(Context context) {
    SharedPreferences prefs = context.getSharedPreferences("app-routing", Context.MODE_PRIVATE);
    Mode mode = Mode.valueOf(prefs.getString("mode", Mode.ALL.name()));
    Set<String> legacy = prefs.getStringSet("packages", Collections.emptySet());
    return new AppRouting(
        mode,
        mode == Mode.ALL
            ? Mode.valueOf(prefs.getString("preferredMode", Mode.EXCLUDE.name())) : mode,
        prefs.getStringSet("allowed", mode == Mode.EXCLUDE ? Collections.emptySet() : legacy),
        prefs.getStringSet("excluded", mode == Mode.ALLOW ? Collections.emptySet() : legacy));
  }

  void save(Context context) throws IOException {
    boolean saved =
        context.getSharedPreferences("app-routing", Context.MODE_PRIVATE).edit()
            .putString("mode", mode.name())
            .putString("preferredMode", preferredMode.name())
            .putStringSet("allowed", allowed)
            .putStringSet("excluded", excluded)
            .remove("packages")
            .commit();
    if (!saved) throw new IOException("无法保存分应用代理设置");
  }

  void apply(Context context, VpnService.Builder builder) throws IOException {
    String relay = context.getPackageName();
    if (mode != Mode.ALLOW) addPackage(builder, relay);
    if (mode == Mode.ALL) return;
    int installed = 0;
    for (String name : activePackages()) {
      if (relay.equals(name)) continue;
      if (addPackage(builder, name)) installed++;
    }
    if (mode == Mode.ALLOW && installed == 0) throw emptyAllowList();
  }

  void validateAllowList(Context context) throws IOException {
    if (mode != Mode.ALLOW) return;
    for (String name : allowed) {
      if (context.getPackageName().equals(name)) continue;
      try {
        context.getPackageManager().getApplicationInfo(name, 0);
        return;
      } catch (PackageManager.NameNotFoundException missing) {
        continue;
      }
    }
    throw emptyAllowList();
  }

  private static IOException emptyAllowList() {
    return new IOException("请至少选择一个仍已安装的应用");
  }

  private boolean addPackage(VpnService.Builder builder, String name) {
    try {
      if (mode == Mode.ALLOW) builder.addAllowedApplication(name);
      if (mode != Mode.ALLOW) builder.addDisallowedApplication(name);
      return true;
    } catch (PackageManager.NameNotFoundException missing) {
      return false;
    }
  }
}
