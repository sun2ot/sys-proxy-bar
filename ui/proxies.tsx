import { pagePadding } from "./chrome";
import { cleanup, computed, createMotion, effect, List, PanResponder, platform, reduceMotion, Scroll, signal, Text, untracked, View } from "nsh";
import { Button, Input, Menu, MenuItem } from "nsh/base";
import type { ListRef, ScrollRef } from "nsh/types";

export type ProxyNode = { name: string; type?: string | null; delay?: number | null; alive?: boolean | null; provider?: string | null; now?: string | null };
export type ProxyGroup = { name: string; type?: string | null; now?: string | null; all: ProxyNode[]; hidden?: boolean; testUrl?: string | null; fixed?: string | null; selectable?: boolean };

export type ProxyPageProps = {
  mode: () => string | null | undefined;
  groups: () => ProxyGroup[];
  running: () => boolean;
  error?: () => string | null | undefined;
  onRetry?: () => void | Promise<unknown>;
  busy: () => boolean;
  groupName: () => string;
  onGroupChange: (name: string) => void;
  onSelect: (group: string, node: string) => void | Promise<unknown>;
  onNodeDelay: (group: string, node: string) => void | Promise<unknown>;
  onDelay: (group: string) => void | Promise<unknown>;
  onUnfix?: (group: string) => void | Promise<unknown>;
  onOpenProfiles: () => void;
};

const ink = "text-foreground";
const subtle = "text-muted-foreground";
const accent = "text-primary";
const panel = "bg-card";
const tonal = "bg-muted";
const selected = "bg-accent";
const field = "h-11 rounded-2xl px-3 text-sm " + tonal + " " + ink;
const modes: Record<string, string> = {rule: "规则", global: "全局", direct: "直连"};
const groupTypes: Record<string, string> = {Selector: "手动选择", URLTest: "延迟优选", Fallback: "故障转移", LoadBalance: "负载均衡", Relay: "中继"};
const sorts = [{id: "default", label: "默认"}, {id: "delay", label: "延迟"}, {id: "name", label: "名称"}] as const;
type Sort = typeof sorts[number]["id"];

function Tool(props: { text: string; label?: string; disabled?: boolean; active?: boolean; onPress: () => void }) {
  return <Button accessibilityLabel={props.label ?? props.text} disabled={props.disabled}
    selected={props.active} class={"h-11 px-3 rounded-full items-center justify-center shrink-0 active:opacity-70 " + (props.active ? selected : tonal)}
    onPress={props.onPress}>
    <Text class={"text-xs font-semibold " + (props.active ? accent : ink)}>{props.text}</Text>
  </Button>;
}

function ProxyCard(props: {node: ProxyNode; group: ProxyGroup; disabled: boolean; testing: boolean; select: (group: string, name: string) => void | Promise<unknown>; test: (group: string, name: string) => void | Promise<unknown>}) {
  const chosen = () => props.group.now === props.node.name;
  const pinned = () => props.group.fixed === props.node.name;
  const title = () => props.node.name;
  const latency = () => props.node.delay;
  const unreachable = () => props.node.alive === false || (latency() != null && latency()! <= 0);
  const delayText = () => props.testing ? "…" : unreachable() ? "超时" : latency() == null ? "ϟ" : latency() + " ms";
  const delayColor = () => props.testing || latency() == null ? accent : unreachable() ? "text-[#aa3838] dark:text-[#ffaead]" :
    latency()! < 300 ? "text-[#1d7544] dark:text-[#90da9d]" : "text-[#865719] dark:text-[#ffd196]";
  const heading = () => <View class="flex-row items-start justify-between gap-1">
    <Text class={"flex-1 min-w-0 text-sm font-semibold " + (chosen() ? accent : ink)} style={{numberOfLines: 2}}>{title()}</Text>
    {chosen() || pinned() ? <View class={"w-5 h-5 rounded-full items-center justify-center shrink-0 " + (chosen() ? "bg-primary" : tonal)}>
      <Text class={"text-xs font-semibold " + (chosen() ? "text-primary-foreground" : accent)}>{chosen() ? "✓" : "◆"}</Text>
    </View> : null}
  </View>;
  const isSelectable = () => props.group.selectable ?? ["Selector", "URLTest", "Fallback"].includes(props.group.type ?? "");
  return <View class={"rounded-[16px] min-h-[96px] min-w-0 px-3 pt-2 pb-1 justify-between " + (chosen() ? selected : panel)}>
    {isSelectable()
      ? <Button testID={"proxy-card-" + title()} class="min-h-[48px] justify-center active:opacity-70 w-full" selected={chosen()} disabled={props.disabled}
          onPress={() => props.select(props.group.name, title())}>{heading()}</Button>
      : <View testID={"proxy-card-" + title()} class="min-h-[48px] justify-center w-full">{heading()}</View>}
    <View class="flex-row items-center justify-between gap-1 min-w-0">
      <Text class={"text-xs flex-1 min-w-0 " + subtle} style={{numberOfLines: 1}}>{props.node.now || props.node.type || ""}</Text>
      <Button accessibilityLabel={"测试节点 " + title()} testID={"proxy-delay-" + title()}
        class="min-w-[44px] min-h-[44px] justify-center items-end shrink-0 active:opacity-60"
        disabled={props.disabled || props.testing} onPress={() => props.test(props.group.name,title())}>
        <Text class={"font-semibold " + (latency() == null && !props.testing ? "text-xl " : "text-xs ") + delayColor()}
          style={{fontVariant: ["tabular-nums"], numberOfLines: 1}}>{delayText()}</Text>
      </Button>
    </View>
  </View>;
}

export function ProxyPage(props: ProxyPageProps) {
  const search = signal("");
  const groupSearch = signal("");
  const sort = signal<Sort>("default");
  const showSort = signal(false);
  const overview = signal(false);
  const compact = signal(false);
  const width = signal(0);
  const checking = signal("");
  const nodeChecking = signal("");
  const stripWidth = signal(0);
  const motion = createMotion();
  let list: ListRef | undefined;
  let tabs: ScrollRef | undefined;
  const tabBounds = new Map<string, {x: number; width: number}>();
  const mode = computed(() => props.mode()?.toLowerCase() ?? "");
  const groups = computed(() => {
    if (mode() === "direct") return [];
    return props.groups().filter(group => mode() === "global" ? group.name === "GLOBAL" : group.name !== "GLOBAL" && !group.hidden);
  });
  const active = computed(() => groups().find(group => group.name === props.groupName()) ?? groups()[0]);
  const activeName = computed(() => active()?.name);
  const groupNames = computed(() => groups().map(group => group.name), {
    equals:(previous,next)=>previous.length===next.length&&previous.every((name,index)=>name===next[index]),
  });
  const columns = computed(() => compact() ? 1 : Math.max(2, Math.min(5, Math.ceil(width() / 234))));
  const nodes = computed(() => {
    const term = search().trim().toLocaleLowerCase();
    const matching = (active()?.all ?? []).filter(n => (n.name + " " + (n.type ?? "") + " " + (n.provider ?? "")).toLocaleLowerCase().includes(term));
    if (sort() === "name") return matching.sort((a, b) => a.name.localeCompare(b.name));
    if (sort() === "delay") {
      const rank = (n: ProxyNode) => n.alive === false || (n.delay != null && n.delay <= 0) ? Number.MAX_SAFE_INTEGER : n.delay ?? Number.MAX_SAFE_INTEGER - 1;
      return matching.sort((a, b) => rank(a) - rank(b));
    }
    return matching;
  });
  const rows = computed(() => {
    const group = active();
    return group ? nodes().map(node => ({group, node})) : [];
  });
  const groupsInPicker = computed(() => groupNames().filter(name => name.toLocaleLowerCase().includes(groupSearch().trim().toLocaleLowerCase())));
  const blocked = props.busy;

  let previous = activeName();
  effect(() => {
    const next = activeName();
    if (next === previous) return;
    const order = groupNames();
    const direction = order.findIndex(name => name === next) < order.findIndex(name => name === previous) ? -1 : 1;
    previous = next;
    untracked(() => {
      list?.scrollToOffset({offset: 0, animated: false});
      const bounds = next && tabBounds.get(next);
      if (bounds) tabs?.scrollTo({x: Math.max(0, bounds.x + bounds.width / 2 - stripWidth() / 2), animated: !reduceMotion()});
      if (!reduceMotion()) void motion.play({keyframes: {opacity: [.65, 1], translateX: [14 * direction, 0]}, duration: 180, easing: "easeOut"});
    });
  });
  cleanup(() => void motion.stop());

  function choose(name: string) {
    if (name === active()?.name) return;
    props.onGroupChange(name);
  }

  const pan = PanResponder.create({
    onMoveShouldSetPanResponderCapture: (_, g) => groups().length > 1 && Math.abs(g.dx) > 22 && Math.abs(g.dx) > Math.abs(g.dy) * 1.5,
    onPanResponderRelease: (_, g) => {
      if (Math.abs(g.dx) < 50 || Math.abs(g.dx) < Math.abs(g.dy) * 1.5) return;
      const current = groups().findIndex(group => group.name === active()?.name);
      const target = groups()[current + (g.dx < 0 ? 1 : -1)];
      if (target) choose(target.name);
    },
  });

  async function testGroup() {
    const group = active();
    if (!group || blocked() || checking()) return;
    checking.set(group.name);
    try { await props.onDelay(group.name); }
    finally { checking.set(""); }
  }

  async function testNode(group: string, name: string) {
    if (blocked() || nodeChecking() || checking()) return;
    nodeChecking.set(JSON.stringify([group,name]));
    try { await props.onNodeDelay(group,name); }
    finally { nodeChecking.set(""); }
  }

  function locate() {
    const index = nodes().findIndex(node => node.name === active()?.now);
    if (index >= 0) list?.scrollToIndex({index, viewPosition: .35, animated: !reduceMotion()});
  }

  return <View class="flex-1 min-h-0 min-w-0 px-3 gap-2" onLayout={({bounds}) => width.set(Math.max(0, bounds.size.width - 24))}>
    <View class="flex-row items-center gap-2">
      <View class="flex-1 min-w-0">
        <Text class={"text-sm font-semibold " + ink} style={{numberOfLines: 1}}>{active()?.name ?? (mode() === "direct" ? "直连" : "代理组")}</Text>
        {active() ? <Text class={"text-xs " + subtle} style={{numberOfLines: 1}}>{groupTypes[active()?.type ?? ""] ?? active()?.type ?? ""}{mode() ? " · " + (modes[mode()] ?? mode()) : ""}</Text> : null}
      </View>
      {active() ? <Tool text={checking() === active()?.name ? "测试中" : "测速"} label="测试延迟" disabled={blocked() || Boolean(checking()) || Boolean(nodeChecking())} onPress={testGroup}/> : null}
    </View>

    {groupNames().length > 1 ? <View class="flex-row h-12 flex-none min-w-0 items-center gap-2" testID="proxy-group-row">
      <View class="flex-1 h-12 min-w-0 overflow-hidden" onLayout={({bounds}) => stripWidth.set(bounds.size.width)}>
        <Scroll ref={node => { tabs = node; }} horizontal scrollbar={false} class="h-12 flex-none" style={{width: stripWidth() || undefined}}
          contentClass="flex-row gap-2 items-center" testID="proxy-group-tabs">
          {groupNames().map(name => <Button accessibilityLabel={"代理组 " + name} selected={activeName() === name}
            onLayout={({bounds}) => tabBounds.set(name, {x: bounds.origin.x, width: bounds.size.width})}
            class={"h-11 max-w-[160px] rounded-full px-3 items-center justify-center shrink-0 active:opacity-70 " + (activeName() === name ? "bg-primary" : tonal)}
            onPress={() => choose(name)}>
            <Text class={"text-sm font-semibold " + (activeName() === name ? "text-primary-foreground" : ink)} style={{numberOfLines: 1}}>{name}</Text>
          </Button>)}
        </Scroll>
      </View>
      <Menu open={overview()} onOpenChange={({open}) => {groupSearch.set("");overview.set(open);}}
        class="w-12 h-12 shrink-0" presentation="popover" placement="bottom" align="end" offset={10} margin={12}
        popupClass={"w-[276px] max-h-[388px] rounded-[20px] p-2 gap-1 "+panel}
        popupStyle={{boxShadow:"0 4px 20px #00000026",transformOrigin:"top right",transitionProperty:reduceMotion()?"none":"opacity, transform",transitionDuration:180,transitionTimingFunction:"ease-out"}}
        popupStartingStyle={reduceMotion()?undefined:{opacity:0,transform:[{scale:.84}]}}
        popupEndingStyle={reduceMotion()?undefined:{opacity:0,transform:[{scale:.92}]}}
        trigger={<Button accessibilityLabel="所有代理组" testID="proxy-group-picker" class={"w-12 h-12 shrink-0 rounded-full items-center justify-center active:opacity-70 " + tonal}
          onPress={() => {groupSearch.set("");overview.set(true);}}>
          <Text class={"text-xl font-bold " + ink}>⌄</Text>
        </Button>}>
        <Input value={groupSearch()} onChange={({value}) => groupSearch.set(value)} placeholder="搜索代理组" class={field}/>
        {groupsInPicker().map(name=><MenuItem accessibilityLabel={"打开代理组 "+name}
          checked={activeName()===name} class={"min-h-[48px] rounded-xl px-3 flex-row items-center gap-2 active:opacity-70 "+(activeName()===name?selected:"")}
          onSelect={()=>choose(name)}>
          <Text class={"text-sm flex-1 min-w-0 "+ink} style={{numberOfLines:1}}>{name}</Text>
        </MenuItem>)}
        {groupsInPicker().length===0?<Text class={"p-3 text-sm "+subtle}>没有匹配的代理组</Text>:null}
      </Menu>
    </View> : null}

    {active() ? <View class="flex-row items-center gap-2">
      <Input value={search()} onChange={({value}) => search.set(value)} placeholder="搜索节点" class={"flex-1 min-w-0 " + field}/>
      <Tool text={sorts.find(option => option.id === sort())?.label ?? "排序"} label="节点排序" active={showSort()} onPress={() => showSort.set(!showSort())}/>
      <Tool text={compact() ? "网格" : "列表"} label="切换节点布局" onPress={() => compact.set(!compact())}/>
      <Tool text="定位" label="定位当前节点" disabled={!nodes().some(n => n.name === active()?.now)} onPress={locate}/>
    </View> : null}

    {active() && showSort() ? <View class="flex-row items-center gap-2">
      {sorts.map(option => <Tool text={option.label} label={option.label + "排序"} active={sort() === option.id}
        onPress={() => {sort.set(option.id); showSort.set(false);}}/>)}
    </View> : null}

    {active()?.fixed && props.onUnfix ? <View class="flex-row items-center gap-2">
      <Text class={"flex-1 min-w-0 text-xs " + subtle} style={{numberOfLines: 1}}>{"已固定：" + active()?.fixed}</Text>
      <Tool text="恢复自动" disabled={blocked()} onPress={() => { const group = active(); if (group) void props.onUnfix?.(group.name); }}/>
    </View> : null}

    <View class="flex-1 min-h-0 overflow-hidden" {...(!platform.desktop ? pan.panHandlers : {})}>
      <View class="flex-1 min-h-0" style={motion.style}>
        <List testID="proxy-nodes" ref={node => { list = node; }} each={rows()} keyExtractor={row => JSON.stringify([row.group.name, row.node.name])}
          numColumns={columns()} estimatedItemSize={104} class="flex-1 min-h-0" contentClass="gap-2 pb-3" contentStyle={{...pagePadding(0,24),gap:8}}
          empty={() => <View class="flex-1 items-center justify-center gap-2 py-10">
            <Text class={"text-sm " + subtle}>{active() ? (search().trim() ? "没有匹配的节点" : "此代理组没有节点") : mode() === "direct" ? "直连模式不使用代理组" : props.error?.() ? "无法载入代理组" : "当前配置没有代理组"}</Text>
            {!active() && mode() !== "direct" ? <Tool text="打开配置" onPress={props.onOpenProfiles}/> : null}
            {!active() && props.error?.() && props.onRetry ? <Tool text="重新载入" disabled={blocked()} onPress={()=>void props.onRetry?.()}/> : null}
          </View>}>
          {item => <ProxyCard node={item().node} group={item().group} disabled={blocked() || Boolean(checking()) || Boolean(nodeChecking())} testing={nodeChecking() === JSON.stringify([item().group.name,item().node.name])} select={props.onSelect} test={testNode}/>}
        </List>
      </View>
    </View>

  </View>;
}
