package net.relay.client;

import java.io.IOException;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

public final class AppRoutingPolicyTest {
  private static final String RELAY = "net.relay.client";
  private static final String BROWSER = "com.fixture.browser";
  private static final String CHAT = "com.openai.chatgpt";

  private static Set<String> names(String... values) {
    return new HashSet<>(Arrays.asList(values));
  }

  private static AppRouting policy(AppRouting.Mode mode, Set<String> allow, Set<String> exclude) {
    return new AppRouting(mode, mode == AppRouting.Mode.ALL ? AppRouting.Mode.EXCLUDE : mode,
        allow, exclude);
  }

  private static void verify(boolean condition, String message) {
    if (!condition) throw new AssertionError(message);
  }

  public static void main(String[] args) throws Exception {
    Map<String, Integer> installed = new HashMap<>();
    installed.put(BROWSER, 10101);
    installed.put(CHAT, 10102);
    AppRouting first = policy(AppRouting.Mode.ALLOW, names(BROWSER), names());
    Map<String, Integer> original = first.resolve(RELAY, 10000, installed::get);
    verify(original.equals(Collections.singletonMap(BROWSER, 10101)), "initial browser route");
    AppRouting next = policy(AppRouting.Mode.ALLOW, names(BROWSER, CHAT), names());
    Map<String, Integer> expanded = next.resolve(RELAY, 10000, installed::get);
    verify(next.needsRebuild(first, original, expanded), "adding ChatGPT must re-establish VPN");
    verify(expanded.keySet().equals(names(BROWSER, CHAT)), "both applications must join new VPN");
    verify(next.unavailablePackages(expanded).isEmpty(), "all selected apps applied");

    AppRouting inactive = policy(AppRouting.Mode.ALLOW, names(BROWSER, CHAT), names(CHAT));
    verify(!inactive.needsRebuild(next, expanded, inactive.resolve(RELAY, 10000, installed::get)),
        "inactive reject list must not disrupt the active VPN");

    installed.remove(CHAT);
    Map<String, Integer> missing = next.resolve(RELAY, 10000, installed::get);
    verify(next.unavailablePackages(missing).equals(names(CHAT)), "missing selection must be reported");
    verify(next.needsRebuild(next, expanded, missing), "uninstalled app changes effective policy");
    installed.put(CHAT, 10202);
    Map<String, Integer> reinstalled = next.resolve(RELAY, 10000, installed::get);
    verify(next.needsRebuild(next, missing, reinstalled), "previously unavailable app must be applied");
    verify(next.needsRebuild(next, expanded, reinstalled), "changed UID must re-establish VPN");
    AppRouting exclude = policy(AppRouting.Mode.EXCLUDE, names(BROWSER, CHAT), names(CHAT));
    Map<String, Integer> rejected = exclude.resolve(RELAY, 10000, installed::get);
    verify(exclude.needsRebuild(next, reinstalled, rejected), "mode change must re-establish VPN");
    verify(rejected.keySet().equals(names(RELAY, CHAT)), "exclude only ChatGPT and Relay own UID");
    AppRouting all = policy(AppRouting.Mode.ALL, names(BROWSER, CHAT), names(CHAT));
    verify(all.resolve(RELAY, 10000, installed::get).equals(Collections.singletonMap(RELAY, 10000)),
        "all mode must exclude Relay itself to avoid a tunnel loop");
    try {
      policy(AppRouting.Mode.ALLOW, names(RELAY, "com.fixture.missing"), names())
          .resolve(RELAY, 10000, installed::get);
      throw new AssertionError("empty effective allow-list must never fall through to all apps");
    } catch (IOException expected) {
      verify(expected.getMessage().contains("至少"), "actionable empty allow-list diagnostic");
    }
    System.out.println("Android app-routing policy: runtime additions, changed UID, unavailable apps, mode changes and empty allow-list passed");
  }
}
