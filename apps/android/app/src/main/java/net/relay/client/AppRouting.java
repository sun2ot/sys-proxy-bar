package net.relay.client;

import android.content.Context;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.net.VpnService;
import java.io.IOException;
import java.util.Collections;
import java.util.HashSet;
import java.util.Map;
import java.util.TreeMap;
import java.util.function.Function;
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

  Map<String, Integer> resolve(Context context) throws IOException {
    return resolve(context.getPackageName(), context.getApplicationInfo().uid, name -> {
      try {
        return context.getPackageManager().getApplicationInfo(name, 0).uid;
      } catch (PackageManager.NameNotFoundException missing) {
        return null;
      }
    });
  }

  Map<String, Integer> resolve(String relay, int relayUid, Function<String, Integer> uid)
      throws IOException {
    Map<String, Integer> installed = new TreeMap<>();
    if (mode != Mode.ALLOW) installed.put(relay, relayUid);
    for (String name : activePackages()) {
      if (relay.equals(name)) continue;
      Integer resolved = uid.apply(name);
      if (resolved != null) installed.put(name, resolved);
    }
    // An empty list passed to Android's builder means ALL apps, not no apps.
    if (mode == Mode.ALLOW && installed.isEmpty()) {
      throw new IOException("请至少选择一个仍已安装的应用");
    }
    return Collections.unmodifiableMap(installed);
  }

  boolean needsRebuild(AppRouting previous, Map<String, Integer> applied,
      Map<String, Integer> resolved) {
    return mode != previous.mode || !applied.equals(resolved);
  }

  Set<String> unavailablePackages(Map<String, Integer> installed) {
    Set<String> unavailable = new HashSet<>(activePackages());
    unavailable.removeAll(installed.keySet());
    return unavailable;
  }

  void apply(VpnService.Builder builder, Map<String, Integer> installed) throws IOException {
    for (String name : installed.keySet()) {
      try {
        if (mode == Mode.ALLOW) builder.addAllowedApplication(name);
        if (mode != Mode.ALLOW) builder.addDisallowedApplication(name);
      } catch (PackageManager.NameNotFoundException missing) {
        throw new IOException("无法应用分应用代理：" + name + " 已卸载或不可见", missing);
      }
    }
  }
}
