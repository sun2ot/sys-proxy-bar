package net.relay.client;

import android.Manifest;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.ComponentInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.drawable.Drawable;
import android.net.Uri;
import android.provider.Settings;
import android.util.Base64;
import com.longbridge.nsh.NshHostReply;
import com.longbridge.nsh.NshView;
import java.io.ByteArrayOutputStream;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.regex.Pattern;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

final class AppRoutingBridge {
  private static final int INSTALLED_APPS_REQUEST = 13;
  private static final String INSTALLED_APPS = "com.android.permission.GET_INSTALLED_APPS";
  private static final Pattern PACKAGE_NAME =
      Pattern.compile("[a-zA-Z][a-zA-Z0-9_]*(?:\\.[a-zA-Z][a-zA-Z0-9_]*)+");
  private static final Pattern DOMESTIC_PREFIX = Pattern.compile(
      "^(?:com\\.(?:tencent|alibaba|ali|umeng|qihoo|alipay|amap|sina|weibo|vivo|xiaomi|huawei"
          + "|taobao|honor|netease|baidu|bytedance|miui|oppo|coloros|iqoo|meizu|gionee|oplus"
          + "|unionpay|jingdong|jd|dianping|sankuai|xingin|xiaohongshu|autonavi|kuaishou"
          + "|smile\\.gifmaker|ss\\.android\\.(?:ugc\\.aweme|article))|tv\\.danmaku|cn\\.(?:wps|nubia))");
  private static final Pattern INTERNATIONAL_PREFIX = Pattern.compile(
      "^(?:com\\.(?:google|microsoft|apple|android\\.(?:chrome|vending)|zhiliaoapp\\.musically"
          + "|ss\\.android\\.ugc\\.(?:trill|tiktok\\.lite)|tiktok\\.lite\\.go))(?:\\.|$)");
  private static final int COMPONENTS = PackageManager.GET_ACTIVITIES | PackageManager.GET_SERVICES
      | PackageManager.GET_RECEIVERS | PackageManager.GET_PROVIDERS;

  private final Home activity;
  private final ExecutorService packages = Executors.newFixedThreadPool(2);
  private NshHostReply permissionReply;

  AppRoutingBridge(Home activity, NshView view) {
    this.activity = activity;
    view.handle("app-routing.read", (data, reply) -> packages.execute(() -> {
      try {
        reply.resolve(read());
      } catch (Exception error) {
        reply.reject(error.getMessage());
      }
    }));
    view.handle("app-routing.save", (data, reply) -> Client.worker.execute(() -> {
      try {
        JSONObject value = request(data);
        AppRouting.Mode preferred = AppRouting.Mode.valueOf(value.getString("preferredMode"));
        if (preferred == AppRouting.Mode.ALL) throw new IllegalArgumentException("无效的访问控制模式");
        AppRouting.Mode mode = value.getBoolean("enabled") ? preferred : AppRouting.Mode.ALL;
        AppRouting next = new AppRouting(mode, preferred, names(value, "allowed"), names(value, "excluded"));
        Set<String> unavailable = Tunnel.saveRouting(activity, next);
        Map<String, Object> saved = policy(next);
        saved.put("unavailable", new ArrayList<>(new TreeSet<>(unavailable)));
        reply.resolve(saved);
      } catch (Exception error) {
        reply.reject(error.getMessage());
      }
    }));
    view.handle("app-routing.icon", (data, reply) -> packages.execute(() -> {
      try {
        reply.resolve(icon(request(data).getString("packageName")));
      } catch (Exception error) {
        reply.reject(error.getMessage());
      }
    }));
    view.handle("app-routing.classify", (data, reply) -> packages.execute(() -> {
      try {
        Set<String> names = names(request(data), "packages");
        List<String> domestic = new ArrayList<>();
        PackageManager manager = activity.getPackageManager();
        for (String name : names) {
          if (isDomestic(manager, name)) domestic.add(name);
        }
        reply.resolve(domestic);
      } catch (Exception error) {
        reply.reject(error.getMessage());
      }
    }));
    view.handle("app-routing.permission", (data, reply) -> {
      if (permissionGranted()) {
        reply.resolve(true);
        return;
      }
      if (permissionReply != null) {
        reply.reject("应用列表授权正在进行");
        return;
      }
      permissionReply = reply;
      activity.requestPermissions(new String[]{INSTALLED_APPS}, INSTALLED_APPS_REQUEST);
    });
    view.handle("app-routing.settings", (data, reply) -> {
      activity.startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
          Uri.parse("package:" + activity.getPackageName())));
      reply.resolve(true);
    });
  }

  private JSONObject request(Object data) {
    if (!(data instanceof Map)) throw new IllegalArgumentException("无效的访问控制请求");
    return new JSONObject((Map<?, ?>) data);
  }

  private Set<String> names(JSONObject data, String key) throws JSONException {
    JSONArray values = data.getJSONArray(key);
    Set<String> result = new HashSet<>();
    for (int index = 0; index < values.length(); index++) {
      String name = values.getString(index);
      if (!PACKAGE_NAME.matcher(name).matches() || name.equals(activity.getPackageName()))
        throw new IllegalArgumentException("无效的应用包名");
      result.add(name);
    }
    return result;
  }

  private boolean permissionGranted() {
    PackageManager manager = activity.getPackageManager();
    try {
      manager.getPermissionInfo(INSTALLED_APPS, 0);
      return manager.checkPermission(INSTALLED_APPS, activity.getPackageName())
          == PackageManager.PERMISSION_GRANTED;
    } catch (PackageManager.NameNotFoundException unsupported) {
      return true;
    }
  }

  void onPermissionResult(int request) {
    if (request != INSTALLED_APPS_REQUEST || permissionReply == null) return;
    permissionReply.resolve(permissionGranted());
    permissionReply = null;
  }

  void close() {
    if (permissionReply != null) permissionReply.reject("界面已关闭");
    packages.shutdownNow();
  }

  private Map<String, Object> policy(AppRouting routing) {
    Map<String, Object> value = new HashMap<>();
    value.put("enabled", routing.mode != AppRouting.Mode.ALL);
    value.put("preferredMode", routing.preferredMode.name());
    value.put("allowed", new ArrayList<>(new TreeSet<>(routing.allowed)));
    value.put("excluded", new ArrayList<>(new TreeSet<>(routing.excluded)));
    return value;
  }

  private Map<String, Object> read() {
    Map<String, Object> state = policy(AppRouting.load(activity));
    state.put("permissionGranted", permissionGranted());
    PackageManager manager = activity.getPackageManager();
    List<Map<String, Object>> entries = new ArrayList<>();
    for (PackageInfo info : manager.getInstalledPackages(PackageManager.GET_PERMISSIONS)) {
      String name = info.packageName;
      if (name.equals(activity.getPackageName()) || "android".equals(name)) continue;
      ApplicationInfo app = info.applicationInfo;
      if (app == null) continue;
      Map<String, Object> entry = new HashMap<>();
      entry.put("packageName", name);
      entry.put("label", app.loadLabel(manager).toString());
      entry.put("system", (app.flags & ApplicationInfo.FLAG_SYSTEM) != 0);
      entry.put("internet", manager.checkPermission(Manifest.permission.INTERNET, name)
          == PackageManager.PERMISSION_GRANTED);
      entry.put("lastUpdateTime", info.lastUpdateTime);
      entries.add(entry);
    }
    state.put("apps", entries);
    return state;
  }

  private String icon(String name) throws PackageManager.NameNotFoundException {
    if (!PACKAGE_NAME.matcher(name).matches()) throw new IllegalArgumentException("无效的应用包名");
    Drawable image = activity.getPackageManager().getApplicationIcon(name);
    Bitmap bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888);
    image.setBounds(0, 0, 96, 96);
    image.draw(new Canvas(bitmap));
    ByteArrayOutputStream bytes = new ByteArrayOutputStream();
    bitmap.compress(Bitmap.CompressFormat.PNG, 100, bytes);
    bitmap.recycle();
    return "data:image/png;base64," + Base64.encodeToString(bytes.toByteArray(), Base64.NO_WRAP);
  }

  private static boolean isDomestic(PackageManager manager, String name) {
    if (INTERNATIONAL_PREFIX.matcher(name).find()) return false;
    if (DOMESTIC_PREFIX.matcher(name).find()) return true;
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
}
