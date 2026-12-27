import { computed, effect, host, List, mount, platform, Scroll, signal, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { Icon, TabBar, type TabBarItem } from "nsh/mobile";

type ProxyNode = { name: string; delay?: number };
type ProxyGroup = { name: string; now?: string; all?: ProxyNode[] };
type Connection = {
  id?: string;
  metadata?: { host?: string; destinationIP?: string; type?: string };
  rule?: string;
};
type Runtime = {
  proxies?: ProxyGroup[];
  connections?: Connection[];
  logs?: Array<{ text?: string; type?: string }>;
  traffic?: { up?: number; down?: number; uploadTotal?: number; downloadTotal?: number };
  mode?: string;
};
type ProfileSummary = { id: string; name: string; active?: boolean; remote?: boolean; draft?: boolean };
type Status = {
  running?: boolean;
  tun?: boolean;
  port?: number;
  controllerPort?: number;
  profiles?: ProfileSummary[];
  bypass?: string;
  ports?: { controller?: number };
};
type ProfileDraft = { id: string; revision: string; yaml: string };

const pages = ["仪表盘", "代理", "配置", "设置"];
const current = signal(0);
const runtime = signal<Runtime>({});
const status = signal<Status>({});
const busy = signal(false);
const vpnConnected = signal(false);
const message = signal("正在连接 Mihomo…");
const connectionQuery = signal("");
const connectionSort = signal<"recent" | "target">("recent");
const profileDraft = signal<ProfileDraft>({ id: "", revision: "", yaml: "" });
const profileName = signal("");
const profileYaml = signal("mode: rule\nrules:\n  - MATCH,DIRECT\n");
const bypassDraft = signal("");
const bypassLoaded = signal(false);
const controllerPort = signal("");
const portsLoaded = signal(false);
const syncProvider = signal("webdav");
const syncEndpoint = signal("");
const syncRegion = signal("");
const syncBucket = signal("");
const syncKey = signal("");
const syncAccount = signal("");
const syncSecret = signal("");
const expandedGroups = signal<string[]>([]);
const proxyQuery = signal("");
const loaded = signal(false);

function PageGlyph(index: number, active: boolean) {
  const tone = active ? "bg-[#2f6d54]" : "bg-[#718096] dark:bg-[#8fa0b4]";
  if (index === 0) return <View class="w-5 h-5 flex-row flex-wrap gap-1"><View class={`w-2 h-2 rounded-sm ${tone}`} /><View class={`w-2 h-2 rounded-sm ${tone}`} /><View class={`w-2 h-2 rounded-sm ${tone}`} /><View class={`w-2 h-2 rounded-sm ${tone}`} /></View>;
  if (index === 1) return <View class="w-5 h-5 gap-1 justify-center"><View class={`h-1 rounded-full ${tone}`} /><View class={`h-1 rounded-full ${tone}`} /><View class={`h-1 rounded-full ${tone}`} /></View>;
  if (index === 2) return <View class={`w-4 h-5 rounded-sm border-2 ${active ? "border-[#2f6d54]" : "border-[#718096] dark:border-[#8fa0b4]"} p-1 gap-1`}><View class={`h-[2px] rounded-full ${tone}`} /><View class={`h-[2px] rounded-full ${tone}`} /><View class={`h-[2px] rounded-full ${tone}`} /></View>;
  return <View class={`w-5 h-5 rounded-full border-2 ${active ? "border-[#2f6d54]" : "border-[#718096] dark:border-[#8fa0b4]"} items-center justify-center`}><View class={`w-2 h-2 rounded-full ${tone}`} /></View>;
}

const mobileTabItems: TabBarItem[] = [
  {
    title: "仪表盘",
    icon: <Icon symbol="home" svg="<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='M4 10.5 12 4l8 6.5V20a1 1 0 0 1-1 1h-4v-6H9v6H5a1 1 0 0 1-1-1z'/></svg>" />,
  },
  {
    title: "代理",
    icon: <Icon symbol="globe" svg="<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Zm0 0c2.1 2.4 3.2 5.4 3.2 9S14.1 18.6 12 21m0-18C9.9 5.4 8.8 8.4 8.8 12s1.1 6.6 3.2 9M3.3 9h17.4M3.3 15h17.4'/></svg>" />,
  },
  {
    title: "配置",
    icon: <Icon symbol="doc" svg="<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='M6 3h8l4 4v14H6zM14 3v5h5M9 13h6m-6 4h6'/></svg>" />,
  },
  {
    title: "设置",
    icon: <Icon symbol="gear" svg="<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='m12 3 1 2.1 2.3.8 2.1-1 1.7 1.7-1 2.1.8 2.3L21 12l-2.1 1 .8 2.3 1 2.1-1.7 1.7-2.1-1-2.3.8L12 21l-1-2.1-2.3-.8-2.1 1-1.7-1.7 1-2.1L6.1 13 3 12l3.1-1 .8-2.3-1-2.1 1.7-1.7 2.1 1 2.3-.8zM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6Z'/></svg>" />,
  },
];

function isRuntimeAction(action: string) {
  return ["runtime", "proxy-delay", "proxy-select", "connection-close", "connections-close"].includes(action);
}

async function call(command: string, params: Record<string, unknown> = {}) {
  busy.set(true);
  try {
    const result = await host.call("client.command", { command, params });
    if (result && typeof result === "object" && "status" in result && "runtime" in result) {
      const snapshot = result as { status: Status; runtime: Runtime };
      status.set(snapshot.status);
      runtime.set(snapshot.runtime);
      message.set(command === "start" ? "核心已启动" : command === "stop" ? "核心已停止" : "已更新");
      return command === "snapshot" ? result : snapshot;
    }
    if (result && typeof result === "object" && isRuntimeAction(command)) runtime.set(result as Runtime);
    if (command === "state" && result && typeof result === "object") status.set(result as Status);
    message.set(command === "start" ? "核心已启动" : command === "stop" ? "核心已停止" : "已更新");
    return result;
  } catch (error) {
    message.set(error instanceof Error ? error.message : "操作失败");
    return undefined;
  } finally {
    busy.set(false);
  }
}

async function refresh() {
  await call("snapshot");
  if (platform.os === "android") {
    const vpn = await host.call("vpn.state", {});
    if (vpn && typeof vpn === "object" && "connected" in vpn) vpnConnected.set(Boolean((vpn as { connected?: unknown }).connected));
  }
  const next = status();
  if (!bypassLoaded()) bypassDraft.set(next.bypass ?? "");
  if (!portsLoaded()) {
    controllerPort.set(next.ports?.controller ? String(next.ports.controller) : "");
    portsLoaded.set(true);
  }
}

async function operate(action: string, body: Record<string, unknown> = {}) {
  const result = await call(action, body);
  if (result === undefined) return;
  await refresh();
}

async function toggleVpn() {
  const result = await host.call("vpn.toggle", {});
  if (result && typeof result === "object" && "connected" in result) {
    vpnConnected.set(Boolean((result as { connected?: unknown }).connected));
  }
}

function Header() {
  const desktop = platform.desktop;
  if (desktop) return (
    <View class="flex-row items-center justify-between gap-4 px-7 py-5 border-b border-[#dfe5ec] dark:border-[#2c3948] bg-[#fbfcfe] dark:bg-[#151c25]">
      <View class="gap-1"><Text class="text-xl font-bold text-[#172033] dark:text-[#f3f6fa]">Mihomo</Text><Text class="text-xs text-[#64748b] dark:text-[#8fa0b4]">统一代理工作区</Text></View>
      <View class="flex-row items-center gap-2">
        <View class={`flex-row items-center gap-2 px-3 h-9 rounded-full ${status().running ? "bg-[#eaf5ee]" : "bg-[#f3f4f6]"}`}><View class={`w-2 h-2 rounded-full ${status().running ? "bg-[#18a56b]" : "bg-[#94a3b8]"}`} /><Text class={`text-xs font-semibold ${status().running ? "text-[#267052]" : "text-[#64748b]"}`}>{status().running ? "运行中" : "已停止"}</Text></View>
        <Button class="h-10 px-4 items-center justify-center rounded-xl bg-[#edf1f8]" disabled={busy()} onPress={refresh}><Text class="text-sm font-semibold text-[#334155] dark:text-[#d4deea]">刷新</Text></Button>
        <Button class="h-10 px-4 items-center justify-center rounded-xl bg-[#206448]" disabled={busy()} onPress={() => operate(status().running ? "stop" : "start")}><Text class="text-sm font-semibold text-white">{status().running ? "停止核心" : "启动核心"}</Text></Button>
      </View>
    </View>
  );
  return (
    <View class="gap-3 px-5 py-4 bg-[#f7faf8] dark:bg-[#151c25] border-b border-[#e4ece7] dark:border-[#2c3948]">
      <View class="flex-row items-center justify-between gap-3">
        <View class="min-w-0 flex-1 gap-1"><Text class="text-xl font-bold text-[#172033] dark:text-[#f3f6fa]">Mihomo</Text><Text class="text-xs text-[#64748b] dark:text-[#8fa0b4]">{pages[current()]} · 统一代理工作区</Text></View>
        <View class={`flex-row items-center gap-2 px-3 h-9 rounded-full ${status().running ? "bg-[#eaf5ee]" : "bg-[#f3f4f6]"}`}><View class={`w-2 h-2 rounded-full ${status().running ? "bg-[#18a56b]" : "bg-[#94a3b8]"}`} /><Text class={`text-xs font-semibold ${status().running ? "text-[#267052]" : "text-[#64748b]"}`}>{status().running ? "运行中" : "已停止"}</Text></View>
      </View>
      <View class="flex-row gap-2">
        <Button class="min-w-0 flex-1 h-11 items-center justify-center rounded-xl bg-[#d6f9e6]" onPress={toggleVpn}><Text class="text-sm font-semibold text-[#15543a]">{vpnConnected() ? "断开 VPN" : "连接 VPN"}</Text></Button>
        <Button class="h-11 w-20 items-center justify-center rounded-xl bg-[#e7efe9]" disabled={busy()} onPress={refresh}><Text class="text-sm font-semibold text-[#315d49]">刷新</Text></Button>
      </View>
    </View>
  );
}

function runningLabel() {
  return status().running ? (status().tun ? "TUN 运行中" : "运行中") : "未连接";
}

function formatRate(value?: number) {
  if (!value) return "0 B/s";
  if (value >= 1024 * 1024) return `${(value / 1024 / 1024).toFixed(1)} MB/s`;
  if (value >= 1024) return `${(value / 1024).toFixed(1)} KB/s`;
  return `${Math.round(value)} B/s`;
}

function formatBytes(value?: number) {
  if (!value) return "0 B";
  if (value >= 1024 * 1024 * 1024) return `${(value / 1024 / 1024 / 1024).toFixed(1)} GB`;
  if (value >= 1024 * 1024) return `${(value / 1024 / 1024).toFixed(1)} MB`;
  if (value >= 1024) return `${(value / 1024).toFixed(1)} KB`;
  return `${Math.round(value)} B`;
}

function Overview() {
  const groups = computed(() => runtime().proxies ?? []);
  const connections = computed(() => runtime().connections ?? []);
  const traffic = computed(() => runtime().traffic ?? {});
  const desktop = platform.desktop;
  return (
    <View class={desktop ? "gap-5" : "gap-4"}>
      <View class={desktop ? "rounded-[28px] bg-[#193f32] p-6 gap-4" : "rounded-3xl bg-[#193f32] p-5 gap-3"}>
        <View class="flex-row items-center justify-between gap-3"><View class="min-w-0 flex-1 gap-1"><Text class={desktop ? "text-sm font-semibold text-[#bcebd2]" : "text-xs font-semibold text-[#bcebd2]"}>Mihomo 状态</Text><Text class={desktop ? "text-3xl font-bold text-white" : "text-2xl font-bold text-white"}>{runningLabel()}</Text></View><View class={desktop ? "rounded-full bg-[#d7f4e3] px-4 py-2" : "rounded-full bg-[#d7f4e3] px-3 py-2"}><Text class="text-sm font-semibold text-[#216447]">{status().tun ? "TUN 已启用" : "系统代理"}</Text></View></View>
        <Text class="text-sm text-[#c6e8d5]">{message()}</Text>
        <View class="flex-row gap-3"><Button class={desktop ? "flex-1 h-11 items-center justify-center rounded-xl bg-[#d7f4e3]" : "flex-1 h-11 items-center justify-center rounded-xl bg-[#d7f4e3]"} disabled={busy()} onPress={() => operate(status().running ? "stop" : "start")}><Text class="text-sm font-semibold text-[#1e513d]">{status().running ? "停止核心" : "启动核心"}</Text></Button><Button class={desktop ? "h-11 px-4 items-center justify-center rounded-xl bg-[#326b54]" : "h-11 w-20 items-center justify-center rounded-xl bg-[#326b54]"} disabled={busy()} onPress={refresh}><Text class="text-sm font-semibold text-white">刷新</Text></Button></View>
      </View>
      <View class="flex-row gap-3">
        <View class="min-w-0 flex-1 basis-0 rounded-2xl bg-white dark:bg-[#19212b] p-4 gap-2"><Text class="text-xs font-semibold text-[#64748b] dark:text-[#8fa0b4]">上传</Text><Text class="text-2xl font-bold text-[#172033] dark:text-[#f3f6fa]">{formatRate(traffic().up)}</Text><Text class="text-xs text-[#94a3b8]">累计 {formatBytes(traffic().uploadTotal)}</Text></View>
        <View class="min-w-0 flex-1 basis-0 rounded-2xl bg-white dark:bg-[#19212b] p-4 gap-2"><Text class="text-xs font-semibold text-[#64748b] dark:text-[#8fa0b4]">下载</Text><Text class="text-2xl font-bold text-[#172033] dark:text-[#f3f6fa]">{formatRate(traffic().down)}</Text><Text class="text-xs text-[#94a3b8]">累计 {formatBytes(traffic().downloadTotal)}</Text></View>
      </View>
      <View class="rounded-2xl bg-white dark:bg-[#19212b] p-5 gap-3"><View class="flex-row items-center justify-between gap-3"><View class="min-w-0 flex-1 gap-1"><Text class="text-base font-semibold text-[#172033] dark:text-[#f3f6fa]">出站模式</Text><Text class="text-xs text-[#64748b] dark:text-[#8fa0b4]">当前路由方式 · 活动连接 {connections().length}</Text></View><Text class="text-sm font-semibold text-[#2f6d54]">{runtime().mode || "rule"}</Text></View><Button class="h-11 items-center justify-center rounded-xl bg-[#edf6f1]" onPress={() => current.set(1)}><Text class="text-sm font-semibold text-[#2f6d54]">选择节点</Text></Button></View>
      <View class="rounded-2xl bg-white dark:bg-[#19212b] p-5 gap-3"><View class="flex-row items-center justify-between gap-3"><Text class="text-base font-semibold text-[#172033] dark:text-[#f3f6fa]">策略组</Text><Button class="h-9 px-3 items-center justify-center rounded-lg bg-[#edf6f1]" onPress={() => current.set(1)}><Text class="text-xs font-semibold text-[#2f6d54]">查看全部</Text></Button></View>{groups().slice(0, 4).map((group) => <View class="flex-row items-center justify-between gap-3 border-b border-[#eef1f5] py-3"><Text class="min-w-0 flex-1 text-sm font-medium text-[#273449] dark:text-[#d4deea]">{group.name}</Text><Text class="text-sm text-[#64748b] dark:text-[#8fa0b4]">{group.now || "未选择"}</Text></View>)}{!groups().length ? <Text class="text-sm text-[#94a3b8] dark:text-[#73859a]">暂无运行数据，启动核心后会显示策略组。</Text> : null}</View>
      <Connections />
    </View>
  );
}

function toggleGroup(name: string) {
  const currentGroups = expandedGroups();
  expandedGroups.set(currentGroups.includes(name) ? currentGroups.filter((group) => group !== name) : [...currentGroups, name]);
}

function Proxies() {
  const groups = computed(() => {
    const query = proxyQuery().trim().toLowerCase();
    return (runtime().proxies ?? []).filter((group) => !query || group.name.toLowerCase().includes(query) || (group.all ?? []).some((node) => node.name.toLowerCase().includes(query)));
  });
  const allExpanded = computed(() => groups().length > 0 && groups().every((group) => expandedGroups().includes(group.name)));
  return <View class="gap-4">
    <View class="flex-row items-center justify-between gap-3"><View class="min-w-0 flex-1"><Input value={proxyQuery()} placeholder="搜索策略组或节点" class="h-11 rounded-xl border border-[#e4e8f0] dark:border-[#2c3948] bg-white dark:bg-[#19212b] px-3 text-sm text-[#334155] dark:text-[#d4deea]" onChange={({ value }) => proxyQuery.set(value)} /></View><Button class="h-11 px-3 items-center justify-center rounded-xl bg-[#edf6f1]" onPress={() => expandedGroups.set(allExpanded() ? [] : groups().map((group) => group.name))}><Text class="text-xs font-semibold text-[#2f6d54]">{allExpanded() ? "全部收起" : "全部展开"}</Text></Button></View>
    <Text class="text-xs text-[#64748b] dark:text-[#8fa0b4]">点击策略组查看节点。默认收起，避免十几个节点同时占满页面。</Text>
    <List each={groups()} keyExtractor={(group) => group.name} estimatedItemSize={108} class="gap-4">
      {(group) => <View class="rounded-2xl border border-[#e4e8f0] dark:border-[#2c3948] bg-white dark:bg-[#19212b] p-4 gap-3">
        <View class="flex-row items-center gap-2"><Button class="min-w-0 flex-1 items-start justify-center" onPress={() => toggleGroup(group().name)}><View class="min-w-0 gap-1"><Text class="text-base font-semibold text-[#172033] dark:text-[#f3f6fa]">{group().name}</Text><Text class="text-xs text-[#64748b] dark:text-[#8fa0b4]">{group().now || "未选择"} · {(group().all ?? []).length} 个节点</Text></View></Button><Button class="h-10 px-3 items-center justify-center rounded-lg bg-[#edf6f1]" onPress={() => call("proxy-delay", { group: group().name })}><Text class="text-xs font-semibold text-[#2f6d54]">测速</Text></Button><Button class="h-10 w-10 items-center justify-center rounded-lg bg-[#f3f5f7]" onPress={() => toggleGroup(group().name)}><Text class="text-base text-[#475569]">{expandedGroups().includes(group().name) ? "⌃" : "⌄"}</Text></Button></View>
        {expandedGroups().includes(group().name) ? <List each={(group().all ?? []).slice(0, 80)} keyExtractor={(node) => node.name} estimatedItemSize={42} class="gap-2 border-t border-[#eef1f5] pt-3">{(node) => <Button class="flex-row items-center justify-between rounded-xl px-3 py-3 bg-[#f7faf8] dark:bg-[#111820]" onPress={() => operate("proxy-select", { group: group().name, name: node().name })}><View class="min-w-0 flex-1 flex-row items-center gap-2"><Text class="text-sm text-[#334155] dark:text-[#d4deea]">{node().name}</Text>{node().name === group().now ? <Text class="text-xs font-semibold text-[#2f6d54]">当前</Text> : null}</View><Text class="text-xs text-[#64748b] dark:text-[#8fa0b4]">{node().delay ? `${node().delay} ms` : "测速"}</Text></Button>}</List> : null}
      </View>}
    </List>
    {!groups().length ? <Text class="text-sm text-[#94a3b8] dark:text-[#73859a]">暂无策略组。</Text> : null}
  </View>;
}

function Connections() {
  const connections = computed(() => {
    const query = connectionQuery().trim().toLowerCase();
    const filtered = (runtime().connections ?? []).filter((connection) => {
      const text = `${connection.metadata?.host ?? ""} ${connection.metadata?.destinationIP ?? ""} ${connection.rule ?? ""}`.toLowerCase();
      return !query || text.includes(query);
    });
    return filtered.sort((left, right) => {
      if (connectionSort() === "target") {
        const leftTarget = left.metadata?.host ?? left.metadata?.destinationIP ?? "";
        const rightTarget = right.metadata?.host ?? right.metadata?.destinationIP ?? "";
        return leftTarget.localeCompare(rightTarget);
      }
      return String(right.id ?? "").localeCompare(String(left.id ?? ""));
    });
  });
  return <View class="rounded-2xl border border-[#e4e8f0] dark:border-[#2c3948] bg-white dark:bg-[#19212b] p-5 gap-2">
    <View class="flex-row items-center justify-between gap-3 mb-2"><Text class="text-base font-semibold text-[#172033] dark:text-[#f3f6fa]">连接</Text><View class="flex-row gap-2"><Button class="h-8 px-3 rounded-lg bg-[#eef2ff]" onPress={() => connectionSort.set(connectionSort() === "recent" ? "target" : "recent")}><Text class="text-xs font-semibold text-[#4f46e5]">{connectionSort() === "recent" ? "按目标排序" : "按最近排序"}</Text></Button><Button class="h-8 px-3 rounded-lg bg-[#f3e8e8]" onPress={() => operate("connections-close")}><Text class="text-xs font-semibold text-[#a33b45]">全部关闭</Text></Button></View></View>
    <Input value={connectionQuery()} placeholder="搜索目标、规则或地址" class="h-10 rounded-lg border border-[#e4e8f0] dark:border-[#2c3948] bg-[#f8fafc] dark:bg-[#111820] px-3 text-sm text-[#334155] dark:text-[#d4deea]" onChange={({ value }) => connectionQuery.set(value)} />
    <List each={connections()} keyExtractor={(connection) => connection.id || `${connection.metadata?.host || "connection"}-${connection.rule || ""}`} estimatedItemSize={58} class="flex-1">
      {(connection) => <View class="flex-row items-center justify-between border-b border-[#eef1f5] py-3"><View class="gap-1"><Text class="text-sm text-[#334155] dark:text-[#d4deea]">{connection().metadata?.host || connection().metadata?.destinationIP || "未知目标"}</Text><Text class="text-xs text-[#94a3b8] dark:text-[#73859a]">{connection().rule || connection().metadata?.type || "连接"}</Text></View><Button class="h-8 px-3 rounded-lg bg-[#f8fafc] dark:bg-[#111820]" onPress={() => operate("connection-close", { id: connection().id })}><Text class="text-xs text-[#64748b] dark:text-[#8fa0b4]">关闭</Text></Button></View>}
    </List>
    {!connections().length ? <Text class="text-sm text-[#94a3b8] dark:text-[#73859a]">没有匹配的活动连接。</Text> : null}
  </View>;
}

function Logs() {
  const logs = computed(() => (runtime().logs ?? []).slice(-200));
  return <View class="rounded-2xl border border-[#e4e8f0] dark:border-[#2c3948] bg-[#0f172a] p-5 gap-1"><Text class="text-base font-semibold text-white mb-2">核心日志</Text><List each={logs()} keyExtractor={(line) => `${line.type ?? "log"}-${line.text ?? ""}`} estimatedItemSize={22} class="max-h-[360px]">{(line) => <Text class="text-xs text-[#cbd5e1]">{line().text || ""}</Text>}</List>{!logs().length ? <Text class="text-sm text-[#94a3b8] dark:text-[#73859a]">暂无日志。</Text> : null}</View>;
}

async function openProfile(id: string) {
  const result = await call("profile-read", { id });
  if (!result || typeof result !== "object") return;
  const profile = result as { id?: string; revision?: string; yaml?: string };
  profileDraft.set({ id: profile.id ?? id, revision: profile.revision ?? "", yaml: profile.yaml ?? "" });
}

async function saveProfile() {
  const draft = profileDraft();
  if (!draft.id || !draft.revision) { message.set("请先选择一份配置"); return; }
  const result = await call("profile-save", { id: draft.id, revision: draft.revision, yaml: draft.yaml });
  if (result === undefined) return;
  await refresh();
}

async function createProfile() {
  if (!profileName().trim()) { message.set("请输入配置名称"); return; }
  const result = await call("profile-create", { source: "local", name: profileName(), yaml: profileYaml() });
  if (result === undefined) return;
  profileName.set("");
  await refresh();
}

function Profiles() {
  const profiles = computed(() => status().profiles ?? []);
  const draft = profileDraft();
  return <View class="gap-4">
    <View class="rounded-2xl border border-[#e4e8f0] dark:border-[#2c3948] bg-white dark:bg-[#19212b] p-5 gap-3"><Text class="text-base font-semibold text-[#172033] dark:text-[#f3f6fa]">配置文件</Text>{profiles().map((profile) => <View class="rounded-lg px-3 py-3 bg-[#f8fafc] dark:bg-[#111820] gap-3"><View class="flex-row items-center justify-between"><Button class="flex-1 items-start" onPress={() => openProfile(profile.id)}><View class="gap-1"><Text class="text-sm font-medium text-[#273449]">{profile.name}</Text><Text class="text-xs text-[#64748b] dark:text-[#8fa0b4]">{profile.active ? "当前启用" : profile.remote ? "订阅配置" : "本地配置"}{profile.draft ? " · 有草稿" : ""}</Text></View></Button><Text class="text-xs font-semibold text-[#4f46e5]">{profile.active ? "编辑" : "选择"}</Text></View><View class="flex-row gap-2">{!profile.active ? <Button class="h-8 px-3 rounded-lg bg-[#eef2ff]" onPress={() => operate("profile-activate", { id: profile.id })}><Text class="text-xs font-semibold text-[#4f46e5]">启用</Text></Button> : null}{profile.remote ? <Button class="h-8 px-3 rounded-lg bg-white dark:bg-[#19212b]" onPress={() => operate("profile-refresh", { id: profile.id })}><Text class="text-xs text-[#334155] dark:text-[#d4deea]">刷新订阅</Text></Button> : null}{!profile.active ? <Button class="h-8 px-3 rounded-lg bg-white dark:bg-[#19212b]" onPress={() => operate("profile-delete", { id: profile.id })}><Text class="text-xs text-[#a33b45]">删除</Text></Button> : null}</View></View>)}{!profiles().length ? <Text class="text-sm text-[#94a3b8] dark:text-[#73859a]">还没有配置文件。</Text> : null}</View>
    <View class="rounded-2xl border border-[#e4e8f0] dark:border-[#2c3948] bg-white dark:bg-[#19212b] p-5 gap-3"><View class="flex-row items-center justify-between"><Text class="text-base font-semibold text-[#172033] dark:text-[#f3f6fa]">编辑 YAML</Text><Button class="h-8 px-3 rounded-lg bg-[#4f46e5]" onPress={saveProfile}><Text class="text-xs font-semibold text-white">保存</Text></Button></View><Input multiline value={draft.yaml} placeholder="先选择一份配置" class="min-h-[320px] rounded-xl border border-[#e4e8f0] dark:border-[#2c3948] bg-[#0f172a] p-4 text-xs text-[#dbeafe]" onChange={({ value }) => profileDraft.set({ ...profileDraft(), yaml: value })} /><Text class="text-xs text-[#94a3b8] dark:text-[#73859a]">保存时会先交给 Mihomo 校验，失败会保留上一份可用配置。</Text></View>
    <View class="rounded-2xl border border-[#e4e8f0] dark:border-[#2c3948] bg-white dark:bg-[#19212b] p-5 gap-3"><Text class="text-base font-semibold text-[#172033] dark:text-[#f3f6fa]">新增本地配置</Text><Input value={profileName()} placeholder="配置名称" class="h-10 rounded-lg border border-[#e4e8f0] dark:border-[#2c3948] bg-[#f8fafc] dark:bg-[#111820] px-3 text-sm text-[#334155] dark:text-[#d4deea]" onChange={({ value }) => profileName.set(value)} /><Input multiline value={profileYaml()} class="min-h-[170px] rounded-xl border border-[#e4e8f0] dark:border-[#2c3948] bg-[#f8fafc] dark:bg-[#111820] p-3 text-xs text-[#334155] dark:text-[#d4deea]" onChange={({ value }) => profileYaml.set(value)} /><Button class="h-10 self-start px-4 rounded-lg bg-[#eef2ff]" onPress={createProfile}><Text class="text-sm font-semibold text-[#4f46e5]">创建配置</Text></Button></View>
  </View>;
}

async function saveBypass() {
  bypassLoaded.set(true);
  await operate("bypass-save", { rules: bypassDraft() });
}

function Bypass() {
  return <View class="rounded-2xl border border-[#e4e8f0] dark:border-[#2c3948] bg-white dark:bg-[#19212b] p-5 gap-3"><View class="flex-row items-center justify-between"><View class="gap-1"><Text class="text-base font-semibold text-[#172033] dark:text-[#f3f6fa]">代理绕过</Text><Text class="text-xs text-[#64748b] dark:text-[#8fa0b4]">每行一个域名、IP 或 CIDR 网段</Text></View><Button class="h-8 px-3 rounded-lg bg-[#4f46e5]" onPress={saveBypass}><Text class="text-xs font-semibold text-white">应用</Text></Button></View><Input multiline value={bypassDraft()} placeholder="localhost\n192.168.0.0/16" class="min-h-[280px] rounded-xl border border-[#e4e8f0] dark:border-[#2c3948] bg-[#0f172a] p-4 text-sm text-[#dbeafe]" onChange={({ value }) => { bypassLoaded.set(true); bypassDraft.set(value); }} /><Text class="text-xs text-[#94a3b8] dark:text-[#73859a]">Windows 和 Debian 使用系统代理/PAC。Android 通过 VPN 路由规则处理绕过。</Text></View>;
}

async function configureSync() {
  const result = await call("sync-configure", { provider: syncProvider(), endpoint: syncEndpoint(), region: syncRegion(), bucket: syncBucket(), key: syncKey(), account: syncAccount(), secret: syncSecret() });
  if (result === undefined) return;
  message.set("同步设置已保存");
}

async function syncAction(action: string) {
  const result = await call(`sync-${action}`);
  if (result && typeof result === "object" && "conflict" in result) message.set(String((result as { conflict?: string }).conflict ?? "同步冲突"));
}

function Sync() {
  return <View class="gap-4"><View class="rounded-2xl border border-[#e4e8f0] dark:border-[#2c3948] bg-white dark:bg-[#19212b] p-5 gap-3"><Text class="text-base font-semibold text-[#172033] dark:text-[#f3f6fa]">多端同步</Text><View class="flex-row gap-2"><Button class={"h-9 px-3 rounded-lg " + (syncProvider() === "webdav" ? "bg-[#eef2ff]" : "bg-[#f8fafc] dark:bg-[#111820]")} onPress={() => syncProvider.set("webdav")}><Text class="text-xs font-semibold text-[#4f46e5]">WebDAV</Text></Button><Button class={"h-9 px-3 rounded-lg " + (syncProvider() === "s3" ? "bg-[#eef2ff]" : "bg-[#f8fafc] dark:bg-[#111820]")} onPress={() => syncProvider.set("s3")}><Text class="text-xs font-semibold text-[#4f46e5]">S3</Text></Button></View><Input value={syncEndpoint()} placeholder="服务地址" class="h-10 rounded-lg border border-[#e4e8f0] dark:border-[#2c3948] bg-[#f8fafc] dark:bg-[#111820] px-3 text-sm text-[#334155] dark:text-[#d4deea]" onChange={({ value }) => syncEndpoint.set(value)} /><View class="flex-row gap-2"><Input value={syncAccount()} placeholder="账号" class="flex-1 h-10 rounded-lg border border-[#e4e8f0] dark:border-[#2c3948] bg-[#f8fafc] dark:bg-[#111820] px-3 text-sm text-[#334155] dark:text-[#d4deea]" onChange={({ value }) => syncAccount.set(value)} /><Input value={syncSecret()} placeholder="密钥" masked class="flex-1 h-10 rounded-lg border border-[#e4e8f0] dark:border-[#2c3948] bg-[#f8fafc] dark:bg-[#111820] px-3 text-sm text-[#334155] dark:text-[#d4deea]" onChange={({ value }) => syncSecret.set(value)} /></View>{syncProvider() === "s3" ? <View class="flex-row gap-2"><Input value={syncRegion()} placeholder="区域" class="flex-1 h-10 rounded-lg border border-[#e4e8f0] dark:border-[#2c3948] bg-[#f8fafc] dark:bg-[#111820] px-3 text-sm text-[#334155] dark:text-[#d4deea]" onChange={({ value }) => syncRegion.set(value)} /><Input value={syncBucket()} placeholder="桶" class="flex-1 h-10 rounded-lg border border-[#f8fafc] bg-[#f8fafc] dark:bg-[#111820] px-3 text-sm text-[#334155] dark:text-[#d4deea]" onChange={({ value }) => syncBucket.set(value)} /><Input value={syncKey()} placeholder="对象路径" class="flex-1 h-10 rounded-lg border border-[#f8fafc] bg-[#f8fafc] dark:bg-[#111820] px-3 text-sm text-[#334155] dark:text-[#d4deea]" onChange={({ value }) => syncKey.set(value)} /></View> : null}<View class="flex-row gap-2"><Button class="h-10 px-4 rounded-lg bg-[#4f46e5]" onPress={configureSync}><Text class="text-sm font-semibold text-white">保存设置</Text></Button><Button class="h-10 px-4 rounded-lg bg-[#f8fafc] dark:bg-[#111820]" onPress={() => syncAction("test")}><Text class="text-sm font-semibold text-[#334155] dark:text-[#d4deea]">测试连接</Text></Button></View></View><View class="rounded-2xl border border-[#e4e8f0] dark:border-[#2c3948] bg-white dark:bg-[#19212b] p-5 gap-3"><Text class="text-base font-semibold text-[#172033] dark:text-[#f3f6fa]">配置同步</Text><View class="flex-row gap-2"><Button class="h-10 px-4 rounded-lg bg-[#eef2ff]" onPress={() => syncAction("upload")}><Text class="text-sm font-semibold text-[#4f46e5]">上传当前配置</Text></Button><Button class="h-10 px-4 rounded-lg bg-[#f8fafc] dark:bg-[#111820]" onPress={() => syncAction("pull")}><Text class="text-sm font-semibold text-[#334155] dark:text-[#d4deea]">拉取远端配置</Text></Button></View></View></View>;
}

async function savePorts() {
  const parsePort = (value: string) => value.trim() ? Number(value) : null;
  await operate("ports-save", { controller: parsePort(controllerPort()) });
}

function Ports() {
  return <View class="rounded-2xl border border-[#e4e8f0] dark:border-[#2c3948] bg-white dark:bg-[#19212b] p-5 gap-4"><View class="gap-1"><Text class="text-base font-semibold text-[#172033] dark:text-[#f3f6fa]">控制器端口</Text><Text class="text-xs text-[#64748b] dark:text-[#8fa0b4]">留空会自动分配。控制器只监听回环地址。</Text></View><Input value={controllerPort()} placeholder="Mihomo 控制器端口" class="h-10 rounded-lg border border-[#e4e8f0] dark:border-[#2c3948] bg-[#f8fafc] dark:bg-[#111820] px-3 text-sm text-[#334155] dark:text-[#d4deea]" onChange={({ value }) => controllerPort.set(value)} /><Button class="h-10 self-start px-4 rounded-lg bg-[#4f46e5]" onPress={savePorts}><Text class="text-sm font-semibold text-white">保存端口</Text></Button></View>;
}

function Settings() {
  const android = platform.os === "android";
  return <View class="gap-4">
    <Ports />
    {android ? <View class="rounded-2xl border border-[#dfe5ec] dark:border-[#2c3948] bg-white dark:bg-[#19212b] p-5 gap-3"><View class="gap-1"><Text class="text-base font-semibold text-[#172033] dark:text-[#f3f6fa]">分应用代理</Text><Text class="text-xs text-[#64748b] dark:text-[#8fa0b4]">选择哪些 Android 应用进入 Mihomo VPN。</Text></View><Button class="h-10 self-start px-4 rounded-lg bg-[#eaf2ff]" onPress={async () => { await host.call("app-routing.open", {}); }}><Text class="text-sm font-semibold text-[#1f6feb]">管理应用</Text></Button></View> : null}
    <View class="rounded-2xl border border-[#dfe5ec] dark:border-[#2c3948] bg-white dark:bg-[#19212b] p-5 gap-3">
      <View class="gap-1"><Text class="text-base font-semibold text-[#172033] dark:text-[#f3f6fa]">网络模式</Text><Text class="text-xs text-[#64748b] dark:text-[#8fa0b4]">系统代理和 TUN 共用当前 Mihomo 会话。</Text></View>
      <View class="flex-row gap-2"><Button class="h-10 px-4 rounded-lg bg-[#eaf2ff]" onPress={() => operate("start")}><Text class="text-sm font-semibold text-[#1f6feb]">启动核心</Text></Button><Button class="h-10 px-4 rounded-lg bg-[#f4f6f8]" onPress={() => operate("set-tun", { enabled: !status().tun })}><Text class="text-sm font-semibold text-[#334155] dark:text-[#d4deea]">{status().tun ? "关闭 TUN" : "启用 TUN"}</Text></Button></View>
    </View><Logs /><Bypass /><Sync />
  </View>;
}


function App() {
  effect(() => {
    if (loaded()) return;
    loaded.set(true);
    void refresh();
    setInterval(() => {
      if (!busy()) void refresh();
    }, 3000);
  });
  const index = current();
  const desktop = platform.desktop;
  return <View class="flex-1 bg-[#f3f6fa] dark:bg-[#10151d]"> <Header /><View class={desktop ? "flex-1 flex-row min-h-0" : "flex-1 min-h-0"}>
    <View class={desktop ? "flex w-[232px] bg-[#fbfcfe] dark:bg-[#151c25] border-r border-[#dfe5ec] dark:border-[#2c3948] p-4 gap-2" : "hidden"}>
      <Text class="text-xs font-semibold text-[#94a3b8] dark:text-[#73859a] px-3 py-3">工作区</Text>
      {pages.map((page, pageIndex) => <Button selected={index === pageIndex} class={"h-11 rounded-xl px-3 flex-row items-center gap-3 " + (index === pageIndex ? "bg-[#eaf2ff]" : "bg-[#fbfcfe] dark:bg-[#151c25]")} onPress={() => current.set(pageIndex)}>{PageGlyph(pageIndex, index === pageIndex)}<Text class={index === pageIndex ? "text-sm font-semibold text-[#1f6feb]" : "text-sm text-[#475569] dark:text-[#aebdce]"}>{page}</Text></Button>)}
      <View class="flex-1" /><View class="rounded-xl bg-[#f0f3f7] p-3 gap-1"><Text class="text-xs font-semibold text-[#334155] dark:text-[#d4deea]">{status().profiles?.find((profile) => profile.active)?.name || "未选择配置"}</Text><Text class="text-xs text-[#94a3b8] dark:text-[#73859a]">{message()}</Text></View>
    </View>
    <Scroll class="min-h-0 flex-1" contentStyle={{ padding: desktop ? 28 : 16, paddingBottom: desktop ? 28 : 24 }}>{current() === 0 ? <Overview /> : current() === 1 ? <Proxies /> : current() === 2 ? <Profiles /> : <Settings />}</Scroll>
  </View>{desktop ? null : <TabBar items={mobileTabItems} selectedIndex={index} labelVisibility="visible" onChange={({ index: next }) => current.set(next)} style={{ height: 72, backgroundColor: "#fbfcfe", accentColor: "#2f6d54" }} />}</View>;
}

host.on("refresh", () => refresh());
mount(App);
