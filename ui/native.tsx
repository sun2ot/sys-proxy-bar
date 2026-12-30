import { batch, Canvas, cleanup, colorScheme, computed, createAnimatedValue, effect, host, List, mount, platform, reduceMotion, safeArea, Scroll, signal, Storage, Text, untracked, View, windowSize, type PanEvent } from "nsh";
import { AlertDialog, Button } from "nsh/base";
import { BackHandler, type BackProgressEvent } from "nsh/mobile";
import { Application, currentWindow, Window } from "nsh/desktop";
import { flags } from "./flags";
import { BloomPower, ExitGlobe } from "./dashboard-motion";
import { ProxyPage, type ProxyGroup } from "./proxies";
import { ProfilesPage, ProfileHeaderActions, type Profile } from "./profiles";
import { ToolsPage, ToolSettingsPage, type ToolPage, type ToolProps } from "./tools";
import { palette, preferences, restoreToolTheme } from "./theme";
import { PageChrome, pagePadding } from "./chrome";
import { recordConnections, RequestsPage, LogsPage, type Connection, type LogRecord } from "./requests";
import { AccessPage, AccessHeaderActions, confirmAccessExit, accessDirty } from "./access";
import { RulesPage } from "./rules";
import { ProfileEditor } from "./profile-editor";

type Traffic = { up?: number | null; down?: number | null; uploadTotal?: number | null; downloadTotal?: number | null };
type GroupSummary = Pick<ProxyGroup, "name" | "now" | "hidden">;
type Runtime = { proxies?: ProxyGroup[]; groupSummaries?: GroupSummary[]; connections?: Connection[]; connectionCount?: number; logs?: LogRecord[]; proxyError?: string|null; traffic?: Traffic | null; mode?: string | null; version?: string | null; uptimeSeconds?: number | null; memory?: number | null };
type DashboardStats = Pick<Runtime, "traffic" | "uptimeSeconds" | "memory" | "connectionCount">;
type PollScope = "summary" | "proxies" | "connections" | "logs";
type Status = { running?: boolean; tun?: boolean; port?: number; controllerPort?: number; profiles?: Profile[]; startError?: string };
type Snapshot = { status: Status; runtime: Runtime };
type ExitInfo = { ip: string; countryCode: string | null; country: string | null; organization: string | null; source: string; route: "mihomo" | "direct" };
type Vpn = { connected: boolean; state?: string; error?: string };
type Desktop = { proxy?: boolean; tun?: boolean };
type Draft = { id: string; revision: string; name: string; yaml: string; subscription?: string };
type Page = "dashboard" | "proxies" | "profiles" | "connections" | "logs" | "rules" | "edit" | "access" | ToolPage;

function sameData<T>(previous:T,next:T) { return JSON.stringify(previous)===JSON.stringify(next); }
const status = signal<Status>({}, {equals:sameData});
const currentMode = signal<string|undefined>();
const coreVersion = signal<string|undefined>();
const proxyError = signal<string|null|undefined>();
const proxiesLoading = signal(false);
const logs = signal<LogRecord[]>([], {equals:sameData});
const groupSummaries = signal<GroupSummary[]>([], {equals:sameData});
const dashboardStats = signal<DashboardStats>({}, {equals:sameData});
const latestDashboardStats: DashboardStats = {};
let latestSamples:{up:number;down:number}[]=[];
const vpn = signal<Vpn>({ connected: false }, {equals:sameData});
const desktopState = signal<Desktop>({}, {equals:sameData});
const page = signal<Page>("dashboard");
const stack = signal<Page[]>([]);
const visitedTabs = signal<Page[]>(["dashboard"]);
const visibleLayers = signal<Page[]>(["dashboard"]);
// Keep top-level tabs for their scroll/selection state; release secondary
// routes after their exit transition rather than retaining every list forever.
const mountedPages = computed(() => [...new Set([...visitedTabs(),...stack(),...visibleLayers()])],{equals:(a,b)=>a.length===b.length&&a.every((value,index)=>value===b[index])});
const tabAnimation = signal<"fade"|"slide">("fade");
const pageMotion = new Map<Page,{opacity:ReturnType<typeof createAnimatedValue>;offset:ReturnType<typeof createAnimatedValue>;scale:ReturnType<typeof createAnimatedValue>}>();
const getPageMotion = (value: Page) => {
  const existing=pageMotion.get(value);
  if(existing)return existing;
  const motion={opacity:createAnimatedValue(value==="dashboard"?1:0),offset:createAnimatedValue(0),scale:createAnimatedValue(1)};
  pageMotion.set(value,motion);return motion;
};
let pageTurn = 0;
const linuxSlide = signal(false);
const tabDrag = createAnimatedValue(0);
const backProgress = createAnimatedValue(0);
type Preview = {kind:"tab"|"back"; from:Page; next:Page; direction:number; width:number; turn:number; settling?:boolean};
const preview = signal<Preview|null>(null);
let tabCandidate:{from:Page;next:Page;direction:number}|null=null;
const exitInfo = signal<ExitInfo | null>(null);
const exitPhase = signal<"idle" | "checking" | "ready" | "failed">("idle");
let probeKey = "", probeTime = 0;
let probing = false;
const busy = signal(false);
let polling: Promise<void> | undefined;
let pollingScope: PollScope | undefined;
let refreshQueued = false;
let refreshDuringWork = false;
const ready = signal(false);
const notice = signal("");
const failure = signal("");
const groupName = signal("");
const samples = signal<{ up: number; down: number }[]>([]);
const draft = signal<Draft>({ id: "", revision: "", name: "", yaml: "" });
const editorSession = signal(0);
const editorDirty = signal(false);
const groups = signal<ProxyGroup[]>([], {equals:sameData});
const profiles = signal<Profile[]>([], {equals:sameData});
const activeProfile = computed(() => profiles().find(p => p.active));
const routeFingerprint = computed(() => JSON.stringify([
  status().running, status().port, activeProfile()?.id, currentMode(),
  groupSummaries().map(group => [group.name, group.now]), vpn().state, desktopState().proxy, desktopState().tun
]));
const isAndroid = platform.os === "android";
const desktop = platform.desktop;
if (desktop) {
  Application.setQuitMode("lastWindowClosed");
  Application.on("reopen", () => Window.get("main")?.focus());
}
const wide = computed(() => desktop && windowSize().width >= 820);
const nav: { page: Page; label: string; glyph: string }[] = [
  { page: "dashboard", label: "仪表盘", glyph: "dashboard" },
  { page: "proxies", label: "代理", glyph: "globe" },
  { page: "profiles", label: "配置", glyph: "file" },
  { page: "tools", label: "工具", glyph: "tools" },
];
const titles: Record<Page, string> = { dashboard: "仪表盘", proxies: "代理", profiles: "配置", tools: "工具", connections: "请求", logs: "日志", rules: "规则", network:"网络", dns:"DNS", geo:"Geo 资源", theme:"主题", about:"关于", access:"访问控制", edit:"编辑配置" };
const ink = "text-foreground";
const muted = "text-muted-foreground";
const accent = "text-primary";
const card = "rounded-[24px] corner-squircle bg-card px-5 py-[18px] gap-3";
const inset = "rounded-2xl bg-secondary";
const primary = "bg-primary";
const primaryInk = "text-primary-foreground";
const row = "flex-row items-center gap-3";
const line = "flex-row items-center justify-between gap-3";

function errorText(error: unknown) { return error instanceof Error ? error.message : String(error); }
function publishDashboard() {
  dashboardStats.set({...latestDashboardStats});
  samples.set(latestSamples);
}
function setSnapshot(value: Snapshot) {
  batch(()=>{
    const {profiles:nextProfiles,...nextStatus}=value.status;
    const previous=activeProfile();
    status.set(nextStatus);
    profiles.set(nextProfiles??[]);
    const current=activeProfile();
    if(!("proxies" in value.runtime)&&(previous?.id!==current?.id||previous?.updatedAt!==current?.updatedAt||currentMode()!==(value.runtime.mode??undefined)))groups.set([]);
    if (value.status.running && value.runtime.traffic) {
      const { up, down } = value.runtime.traffic;
      if (typeof up === "number" && typeof down === "number") latestSamples=[...latestSamples.slice(-29), {up,down}];
    } else if(latestSamples.length)latestSamples=[];
    setRuntime(value.runtime);
  });
}
function setRuntime(value: Runtime) {
  batch(()=>{
    if ("connections" in value) recordConnections(value.connections??[]);
    if ("mode" in value) currentMode.set(value.mode??undefined);
    if ("version" in value) coreVersion.set(value.version??undefined);
    if ("proxyError" in value) proxyError.set(value.proxyError);
    if ("logs" in value) logs.set(value.logs??[]);
    if ("proxies" in value) {
      groups.set((value.proxies??[]).filter(group=>!group.hidden));
      proxiesLoading.set(false);
    }
    if ("groupSummaries" in value) groupSummaries.set((value.groupSummaries??[]).filter(group=>!group.hidden));
    else if ("proxies" in value) groupSummaries.set(groups().map(({name,now})=>({name,now})));
    if("traffic" in value)latestDashboardStats.traffic=value.traffic;
    if("uptimeSeconds" in value)latestDashboardStats.uptimeSeconds=value.uptimeSeconds;
    if("memory" in value)latestDashboardStats.memory=value.memory;
    if("connectionCount" in value)latestDashboardStats.connectionCount=value.connectionCount;
    else if("connections" in value)latestDashboardStats.connectionCount=value.connections?.length??0;
    // Continue sampling off-page, but do not redraw hidden dashboard graphs.
    if (page()==="dashboard") publishDashboard();
  });
}
function pollScope(value:Page):PollScope {
  if (value==="dashboard")return "summary";
  if (value==="proxies")return "proxies";
  if (value==="logs")return "logs";
  return "connections";
}
function getSnapshot(scope:PollScope=pollScope(page())) {
  return command<Snapshot>("snapshot",{scope});
}
async function command<T>(name: string, params: Record<string, unknown> = {}): Promise<T> {
  const timeout=name.startsWith("geo-")?900000:180000;
  return await host.call("client.command", { command: name, params }, { timeout }) as T;
}
async function checkExit(force = false) {
  if (!ready() || page() !== "dashboard" || vpn().state === "connecting" || vpn().state === "disconnecting") return;
  const key = routeFingerprint();
  if (probing) return;
  if (!force && key === probeKey && Date.now() - probeTime < 90_000) return;
  probing = true;
  probeKey = key;
  probeTime = Date.now();
  exitPhase.set("checking");
  try {
    const direct = !status().running && !vpn().connected && vpn().state !== "connecting" &&
      !desktopState().proxy && !desktopState().tun && !status().tun;
    const result = await command<ExitInfo>("exit-ip", { allowDirect: direct });
    if (key !== routeFingerprint()) return;
    exitInfo.set(result);
    exitPhase.set("ready");
  } catch (_) {
    if (key === routeFingerprint()) exitPhase.set("failed");
  } finally {
    probing = false;
    if (key !== routeFingerprint() && page() === "dashboard" && !busy()) void checkExit();
  }
}
async function refresh() {
  if (busy()&&!refreshDuringWork) return;
  const scope=pollScope(page());
  if (polling) {
    if(scope!==pollingScope)refreshQueued=true;
    return polling;
  }
  pollingScope=scope;
  polling = (async () => {
    try {
      setSnapshot(await getSnapshot(scope));
      if (isAndroid) vpn.set(await host.call("vpn.state", {}) as Vpn);
      if (desktop) desktopState.set(await host.call("desktop.state", {}) as Desktop);
      ready.set(true);
      failure.set("");
      if (vpn().error) notice.set(vpn().error!);
    } catch (error) { failure.set(errorText(error)); if(scope==="proxies")proxiesLoading.set(false); }
  })();
  try { await polling; }
  finally {
    polling=undefined;
    pollingScope=undefined;
    const queued=refreshQueued;
    refreshQueued=false;
    if((!busy()||refreshDuringWork)&&queued)void refresh();
    if(!busy()&&!failure())void checkExit();
  }
}
async function run<T>(work: () => Promise<T>, success = "", deferred = false) {
  if (busy()) return;
  refreshDuringWork=deferred;
  busy.set(true);
  notice.set("");
  try {
    if (polling) await polling;
    const value = await work();
    if (success) notice.set(success);
    return value;
  } catch (error) { notice.set(errorText(error)); return undefined; }
  finally {
    refreshDuringWork=false;
    busy.set(false);
    if(page()==="proxies"&&proxiesLoading())void refresh();
    if(!failure())void checkExit();
  }
}
async function mutate(name: string, params: Record<string, unknown> = {}, success = "") {
  // These commands prepare and perform external IO outside the shared core
  // lock. Keep status polling active, but continue blocking conflicting UI
  // mutations until the command and its final snapshot both settle.
  const deferred=["profile-refresh","profile-meta-save","geo-update","proxy-delay","proxy-node-delay"].includes(name)
    || (name==="profile-create"&&params.source==="subscription");
  return await run(async () => {
    const value = await command<unknown>(name, params);
    if(deferred){
      // A poll may have captured pre-commit state. Drain it before asking
      // for the authoritative post-commit snapshot, never overwrite it later.
      refreshDuringWork=false;
      if(polling)await polling;
    }
    setSnapshot(await getSnapshot());
    return value;
  }, success, deferred);
}
async function toggleVpn() {
  await run(async () => {
    vpn.set(await host.call("vpn.toggle", {}) as Vpn);
    if (vpn().error) notice.set(vpn().error!);
  });
  await refresh();
}
async function toggleDesktop(kind: "proxy" | "tun") {
  await run(async () => {
    desktopState.set(await host.call(kind === "proxy" ? "desktop.toggle-proxy" : "desktop.toggle-tun", {}) as Desktop);
    setSnapshot(await getSnapshot());
  });
}
async function hostAction(name: string) { await run(() => host.call(name, {})); }
function resetMotion(value:Page, opacity=0) {
  const motion=getPageMotion(value);
  motion.opacity.set(opacity);
  motion.offset.set(0);
  motion.scale.set(1);
}
function clearPreview() {
  const state=preview();
  if(!state)return;
  ++pageTurn;
  batch(()=>{
    resetMotion(page(),1);
    resetMotion(state.from,state.from===page()?1:0);
    resetMotion(state.next,state.next===page()?1:0);
    preview.set(null);
    visibleLayers.set([page()]);
    tabDrag.set(0);
    backProgress.set(0);
  });
}
function finishPreview(state:Preview, commit:boolean) {
  if(preview()?.turn!==state.turn)return;
  preview.set({...state,settling:true});
  const driver=state.kind==="tab"?tabDrag:backProgress;
  const end=commit?(state.kind==="tab"?-state.direction*state.width:1):0;
  const duration=state.kind==="tab"?180:commit?120:180;
  void driver.timing(end,{duration,easing:"easeOut"}).then(()=>{
    if(preview()?.turn!==state.turn)return;
    clearPreview();
  });
}
function activatePreview(kind:Preview["kind"],from:Page,next:Page,direction:number) {
  const state={kind,from,next,direction,width:Math.max(1,windowSize().width-safeArea().left-safeArea().right),turn:++pageTurn};
  batch(()=>{
    if(next==="dashboard")publishDashboard();
    resetMotion(from,1);
    resetMotion(next,1);
    preview.set(state);
    visibleLayers.set(kind==="back"?[next,from]:[from,next]);
  });
  return state;
}
function beginTabSwipe(event:PanEvent) {
  tabCandidate=null;
  if(!isTop(page())||visibleLayers().length!==1||preview())return;
  // The system's left/right back edges take precedence over the app pager.
  const x=event.origin.x;
  if(x<24||x>windowSize().width-24)return;
  const delta=event.translation.x||event.velocity.x;
  if(!delta)return;
  const from=page(), direction=delta<0?1:-1;
  const next=nav[nav.findIndex(item=>item.page===from)+direction]?.page;
  if(!next)return;
  tabCandidate={from,next,direction};
  if(!reduceMotion())activatePreview("tab",from,next,direction);
}
function endTabSwipe(event:PanEvent) {
  const candidate=tabCandidate;
  tabCandidate=null;
  const state=preview();
  if(!candidate||page()!==candidate.from){
    if(state?.kind==="tab"&&!state.settling)finishPreview(state,false);
    if(!state)tabDrag.set(0);
    return;
  }
  const along=-event.translation.x*candidate.direction;
  const projected=along-event.velocity.x*candidate.direction*.10;
  const commit=!event.cancelled&&along>30&&(along>windowSize().width*.24||projected>windowSize().width*.36);
  if(commit){if(!state)tabDrag.set(0);go(candidate.next,false,true);return;}
  if(state?.kind==="tab")finishPreview(state,false);
  if(!state)tabDrag.set(0);
}
function canPreviewBack() {
  return !isTop(page())&&!reduceMotion()&&!(page()==="edit"&&editorDirty())&&!(page()==="access"&&accessDirty());
}
function predictiveBack(event:BackProgressEvent) {
  if(event.phase==="start"){
    if(preview()||visibleLayers().length!==1||!canPreviewBack())return;
    const history=stack();
    const target=history[history.length-1]??"dashboard";
    backProgress.set(0);
    activatePreview("back",page(),target,event.edge==="right"?-1:1);
  }
  const state=preview();
  if(state?.kind!=="back"||state.settling)return;
  if(event.phase==="cancel"){finishPreview(state,false);return;}
  if(event.phase==="end"){
    // NSH sends BackPress after end. A selection/overlay can consume that
    // press; settle back in that case, never pop twice on the end event.
    setTimeout(()=>{
      if(preview()?.turn===state.turn&&!preview()?.settling)finishPreview(state,false);
    },120);
    return;
  }
  backProgress.set(Math.max(0,Math.min(1,event.progress)));
}
function go(next: Page, pop=false, swiped=false) {
  if (next === page()) return;
  if(page()==="edit" && editorDirty()){
    if(busy())return;
    void confirm("放弃修改","尚未保存配置，是否放弃修改？").then(ok=>{
      if(!ok)return;
      editorDirty.set(false);
      go(next,pop);
    });
    return;
  }
  if(page()==="access" && accessDirty()){
    void confirmAccessExit(accessProps).then(ok=>{if(ok)go(next,pop);});
    return;
  }
  const currentPreview=preview();
  const continued=currentPreview&&!currentPreview.settling&&currentPreview.from===page()&&currentPreview.next===next&&
    (swiped&&currentPreview.kind==="tab"||pop&&currentPreview.kind==="back")?currentPreview:null;
  if(currentPreview&&!continued)clearPreview();
  const from=page(), turn=continued?.turn??++pageTurn;
  const nextIsTop=isTop(next), fromIsTop=isTop(from);
  const route=!(nextIsTop&&fromIsTop);
  const fresh=getPageMotion(next);
  const activeLayers=visibleLayers();
  const direction=route?(pop?-1:1):(nav.findIndex(item=>item.page===next)>=nav.findIndex(item=>item.page===from)?1:-1);
  const width=windowSize().width-(wide()?210:0);
  const slide=!route&&tabAnimation()==="slide";
  const linuxFade=platform.os==="linux"&&!slide;
  // The connections page already has real history from every background
  // poll. Let its short GTK fade finish before requesting another snapshot
  // (the regular polling loop continues unchanged).
  const refreshAfterFade=linuxFade&&!reduceMotion()&&next==="connections";
  batch(()=>{
    if(!pop) stack.set(nextIsTop?[]:[...stack(),from]);
    if(nextIsTop&&!visitedTabs().includes(next))visitedTabs.set([...visitedTabs(),next]);
    notice.set("");
    if(next==="dashboard")publishDashboard();
    if(next==="proxies")proxiesLoading.set(true);
    if(continued){page.set(next);return;}
    linuxSlide.set(platform.os==="linux"&&slide&&!reduceMotion());
    if(reduceMotion()) {
      page.set(next);visibleLayers.set([next]);resetMotion(next,1);
      for(const value of activeLayers)if(value!==next)resetMotion(value);
      return;
    }
    for(const value of activeLayers)if(value!==from&&value!==next)resetMotion(value);
    // NSH GTK places animated transformed widgets through queue_allocate and
    // ancestor scaling disables cached rounded shadows/clips. Fade in an
    // opaque incoming surface over the static outgoing page instead.
    if(linuxFade){
      resetMotion(from,1);resetMotion(next);
    }else{
      const outgoing=getPageMotion(from);
      if(slide){
        outgoing.opacity.set(1);outgoing.scale.set(1);
        fresh.opacity.set(1);fresh.scale.set(1);
        if(!activeLayers.includes(next))fresh.offset.set(direction*width);
      }else{
        outgoing.offset.set(0);fresh.offset.set(0);
        if(!route){outgoing.scale.set(1);fresh.scale.set(1);}
        if(!activeLayers.includes(next)){
          fresh.opacity.set(0);fresh.scale.set(route?(pop?1.04:.86):1);
        }
      }
    }
    page.set(next);
    visibleLayers.set([from,next]);
  });
  if(continued)finishPreview(continued,true);
  if(!continued&&!reduceMotion()){
    const duration=linuxFade?220:route?340:slide?300:220;
    const easing: [number,number,number,number]=route?[.18,.82,.22,1]:slide?[0,0,.58,1]:[.42,0,.58,1];
    const motion=getPageMotion(from);
    const jobs=linuxFade?[fresh.opacity.timing(1,{duration,easing})]:slide?[
      motion.offset.timing(-direction*width,{duration,easing}),
      fresh.offset.timing(0,{duration,easing})
    ]:route?[
      motion.opacity.timing(0,{duration,easing}),
      motion.scale.timing(pop?.86:.96,{duration,easing}),
      fresh.opacity.timing(1,{duration,easing}),
      fresh.scale.timing(1,{duration,easing})
    ]:[motion.opacity.timing(0,{duration,easing}),fresh.opacity.timing(1,{duration,easing})];
    void Promise.all(jobs).then(()=>{
      if(turn!==pageTurn)return;
      batch(()=>{visibleLayers.set([next]);resetMotion(from);resetMotion(next,1);linuxSlide.set(false);});
      if(refreshAfterFade)void refresh();
    });
  }
  if(!refreshAfterFade&&(next==="dashboard"||next==="proxies"||next==="connections"||next==="logs"))void refresh();
}
function back() {
  if(page()==="edit" && editorDirty()){
    if(busy())return;
    void confirm("放弃修改","尚未保存配置，是否放弃修改？").then(ok=>{
      if(ok){editorDirty.set(false);back();}
    });
    return;
  }
  if(page()==="access" && accessDirty()){void confirmAccessExit(accessProps).then(ok=>{if(ok)back();});return;}
  const history=stack();
  if(!history.length){go("dashboard",true);return;}
  stack.set(history.slice(0,-1));go(history[history.length-1],true);
}
function isTop(value: Page) { return nav.some(item => item.page === value); }
function navSelected(value: Page) {
  const root=isTop(page())?page():stack().find(isTop)??"tools";
  return root===value;
}
function formatBytes(value?: number | null, rate = false) {
  if (value == null) return "—";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let amount = Math.max(0, value), unit = 0;
  while (amount >= 1024 && unit < units.length - 1) { amount /= 1024; unit++; }
  return (unit === 0 ? String(Math.round(amount)) : amount.toFixed(1)) + " " + units[unit] + (rate ? "/s" : "");
}
function elapsed(seconds?: number | null) {
  if (seconds == null) return "—";
  return [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60].map(n => String(n).padStart(2, "0")).join(":");
}

function Glyph(props: { name: string; tone?: string; size?: string }) {
  const dimension = props.size === "text-3xl" ? 32 : props.size === "text-4xl" ? 40 : 24;
  return <Canvas style={{ width: dimension, height: dimension }} draw={(cx, size) => {
    const p=palette();
    cx.scale(size.width / 24, size.height / 24);
    const color = props.tone === accent ? p.primary : props.tone===primaryInk?p.onPrimary : props.tone===ink?p.ink:p.muted;
    cx.strokeStyle = color; cx.fillStyle = color; cx.lineWidth = 1.8;
    cx.lineCap = "round"; cx.lineJoin = "round";
    const path = (points: number[][]) => {
      cx.beginPath(); points.forEach((p,i) => i ? cx.lineTo(p[0],p[1]) : cx.moveTo(p[0],p[1])); cx.stroke();
    };
    const circle = (x:number,y:number,r:number) => { cx.beginPath(); cx.arc(x,y,r,0,Math.PI*2); cx.stroke(); };
    switch (props.name) {
      case "dashboard":
        for (const x of [3,13]) for (const y of [3,13]) { cx.beginPath(); cx.roundRect(x,y,8,8,2); cx.fill(); } break;
      case "globe": circle(12,12,9); cx.beginPath(); cx.ellipse(12,12,4,9,0,0,Math.PI*2);cx.stroke();path([[3,12],[21,12]]);break;
      case "file": path([[6,3],[14,3],[19,8],[19,21],[6,21],[6,3]]);path([[14,3],[14,8],[19,8]]);path([[9,12],[16,12]]);path([[9,16],[16,16]]);break;
      case "tools": cx.beginPath();cx.roundRect(3,8,18,12,3);cx.stroke();path([[8,8],[8,4],[16,4],[16,8]]);path([[3,13],[21,13]]);cx.fillRect(10,11,4,4);break;
      case "connections": circle(12,4,2);circle(4,19,2);circle(20,19,2);path([[11,6],[5,17]]);path([[13,6],[19,17]]);path([[6,19],[18,19]]);break;
      case "memory": cx.beginPath();cx.roundRect(5,5,14,14,2);cx.stroke();cx.beginPath();cx.roundRect(9,9,6,6,1);cx.stroke();for(const v of [8,12,16]){path([[v,2],[v,5]]);path([[v,19],[v,22]]);path([[2,v],[5,v]]);path([[19,v],[22,v]]);}break;
      case "rules": path([[5,5],[19,5],[19,19],[5,19],[5,5]]);for(const y of [9,12,15]) { cx.fillRect(8,y-1,2,2); path([[12,y],[16,y]]); } break;
      case "logs": for (const y of [6,12,18]) path([[4,y],[20,y]]);break;
      case "settings": circle(12,12,4);circle(12,12,9);for(let i=0;i<8;i++){ const t=i*Math.PI/4;path([[12+9*Math.cos(t),12+9*Math.sin(t)],[12+11*Math.cos(t),12+11*Math.sin(t)]]); }break;
      case "sync": path([[4,8],[20,8],[16,4]]);path([[20,16],[4,16],[8,20]]);break;
      case "refresh": cx.beginPath();cx.arc(12,12,8,.15,Math.PI*1.85);cx.stroke();path([[20,3],[20,9],[14,9]]);break;
      case "plus": path([[12,4],[12,20]]);path([[4,12],[20,12]]);break;
      case "back": path([[15,5],[8,12],[15,19]]);break;
      case "chevron": path([[9,5],[16,12],[9,19]]);break;
      case "play": cx.beginPath();cx.moveTo(8,4);cx.lineTo(20,12);cx.lineTo(8,20);cx.closePath();cx.fill();break;
      case "pause": cx.beginPath();cx.roundRect(6,4,4,16,2);cx.roundRect(14,4,4,16,2);cx.fill();break;
      case "shield": path([[12,3],[20,6],[19,15],[12,21],[5,15],[4,6],[12,3]]);path([[9,12],[11,14],[15,9]]);break;
      case "up": path([[12,20],[12,4],[6,10]]);path([[12,4],[18,10]]);break;
      case "down": path([[12,4],[12,20],[6,14]]);path([[12,20],[18,14]]);break;
      default: circle(12,12,8);circle(12,12,2);break;
    }
  }}/>;
}
function Label(props: { text: string; glyph?: string }) {
  return <View class={row}>{props.glyph ? <Glyph name={props.glyph} /> : null}<Text class={"text-sm font-semibold " + ink}>{props.text}</Text></View>;
}
function Action(props: { label: string; onPress: () => void; primary?: boolean; disabled?: boolean }) {
  return <Button disabled={props.disabled ?? busy()} class={"min-h-11 rounded-full px-4 justify-center items-center active:scale-[0.97] transition-transform duration-150 ease-out motion-reduce:transition-none active:opacity-70 " + (props.primary ? primary : inset)} onPress={props.onPress}><Text class={"font-semibold text-sm " + (props.primary ? primaryInk : ink)}>{props.label}</Text></Button>;
}
function IconAction(props: { glyph: string; label: string; onPress: () => void; disabled?: boolean }) {
  return <Button accessibilityLabel={props.label} disabled={props.disabled ?? false} class={"w-11 h-11 rounded-full items-center justify-center active:scale-[0.97] transition-transform duration-150 ease-out motion-reduce:transition-none active:opacity-70 " + inset} onPress={props.onPress}><Glyph name={props.glyph} tone={ink} /></Button>;
}
function SwitchRow(props: { label: string; checked: boolean; detail?: string; onPress: () => void; disabled?: boolean }) {
  return <Button role="switch" accessibilityState={{ checked: props.checked }} disabled={props.disabled ?? false} class={card + " " + line + " min-h-[72px]"} onPress={props.onPress}>
    <View class={row + " flex-1 min-w-0"}><View class={"w-11 h-11 rounded-full items-center justify-center " + inset}><Glyph name="shield" tone={accent}/></View><View class="flex-1 min-w-0 gap-1"><Text class={"text-base font-semibold " + ink}>{props.label}</Text>{props.detail ? <Text class={"text-xs " + muted}>{props.detail}</Text> : null}</View></View>
    <View class={"w-14 h-8 rounded-full p-1 flex-row " + (props.checked ? primary + " justify-end" : "bg-muted justify-start")}><View class="w-6 h-6 rounded-full bg-card" /></View>
  </Button>;
}
const swipeActivation={activeOffsetX:14,failOffsetY:12};
const proxyHeaderSwipe=()=>isAndroid&&page()==="proxies"&&groups().length>1;
const wholeTabSwipe=()=>isAndroid&&isTop(page())&&!proxyHeaderSwipe();
function Header(props: { value: Page }) {
  const swipe=()=>proxyHeaderSwipe()&&props.value===page();
  return <View testID="page-header" pan={swipe()?{x:tabDrag}:undefined} panActivation={swipe()?swipeActivation:undefined}
    onPanStart={swipe()?beginTabSwipe:undefined} onPanEnd={swipe()?endTabSwipe:undefined} class={"h-[60px] px-5 " + line} style={{pointerEvents:"box-none"}}>
    <View class={row + " flex-1 min-w-0"}>{!isTop(props.value) ? <Button accessibilityLabel="返回" class="w-11 h-11 rounded-full items-center justify-center" onPress={back}><Glyph name="back" tone={ink}/></Button> : null}<Text class={"text-[24px] font-semibold flex-1 " + ink}>{titles[props.value]}</Text></View>
    {props.value === "profiles" ? <ProfileHeaderActions {...profileProps}/> : props.value==="access"?<AccessHeaderActions {...accessProps}/>:
      (["dashboard","connections","logs","rules"].includes(props.value)?<Button accessibilityLabel="刷新" class="w-11 h-11 rounded-full items-center justify-center active:opacity-60" onPress={async () => { await refresh(); if (props.value === "dashboard") void checkExit(true); }} disabled={busy()}><Glyph name="refresh" tone={ink}/></Button>:null)}
  </View>;
}
function StatusCard() {
  const active=()=>isAndroid?vpn().connected:Boolean(status().running);
  const country=()=>{const code=exitInfo()?.countryCode?.toLowerCase();return code&&flags[code]?code:"";};
  return <View testID="dashboard-status-card" class={card+" min-w-0 relative overflow-hidden"+(wide()?" flex-1":"")}>
    <View class={line}>
      <View class="flex-1 min-w-0 gap-4">
        <View class={row}><Glyph name="shield"/><Text class={"text-sm font-semibold "+ink}>状态</Text>
          <View class={"flex-row items-center rounded-full px-2 py-1 gap-1 "+(active()?"bg-[#d9eddd] dark:bg-[#254a35]":inset)}>
            {active()?<View class="w-2 h-2 rounded-full bg-[#28774b] dark:bg-[#8fe0a8]"/>:null}
            <Text class={"text-xs font-semibold "+(active()?"text-[#246039] dark:text-[#a6e7b3]":muted)}>{active()?"运行中":status().running?"核心就绪":ready()?"未运行":"正在连接"}</Text>
          </View>
        </View>
        <View class="flex-row items-center gap-2 min-w-0">
          <ExitGlobe visible={()=>page()==="dashboard"} country={country} countryLabel={()=>exitInfo()?.country??""} checking={()=>exitPhase()==="checking"} refresh={()=>void checkExit(true)}/>
          <View class="flex-1 min-w-0 gap-1">
            <Text testID="exit-ip" class={"text-[21px] font-semibold "+ink} adjustsFontSizeToFit minimumFontScale={.65} style={{numberOfLines:exitInfo()?.ip.includes(":")?2:1,fontVariant:["tabular-nums"]}}>{exitInfo()?.ip??(exitPhase()==="failed"?"检测失败":"正在检测")}</Text>
            <View class="flex-row"><View class={inset+" px-2 py-1"}><Text class={"text-xs "+muted}>{exitPhase()==="checking"?"检测中":exitPhase()==="failed"?(exitInfo()?"上次结果":"点击重试"):exitInfo()?.route==="mihomo"?"代理出口":"本机公网"}</Text></View></View>
          </View>
        </View>
        <View class="flex-row items-start gap-4">
          <View class="gap-1 min-w-0"><Text class={"text-xs "+muted}>运行时长</Text><Text class={"text-sm font-semibold "+ink} style={{fontVariant:["tabular-nums"]}}>{active()?elapsed(dashboardStats().uptimeSeconds):"—"}</Text></View>
          <View class="gap-1 flex-1 min-w-0"><Text class={"text-xs "+muted}>组织</Text><Text class={"text-sm font-semibold "+ink} style={{numberOfLines:2}}>{exitInfo()?.organization??"—"}</Text></View>
        </View>
      </View>
      <BloomPower visible={()=>page()==="dashboard"} active={active} label={()=>isAndroid?(active()?"断开 VPN":"连接 VPN"):(active()?"停止核心":"启动核心")} disabled={()=>busy()||(isAndroid&&(vpn().state==="connecting"||vpn().state==="disconnecting"))} toggle={()=>{void(isAndroid?toggleVpn():mutate(status().running?"stop":"start"));}}/>
    </View>
    {status().startError?<Text class="text-sm text-[#bb3939] dark:text-[#ffaaaa]">{status().startError}</Text>:null}
  </View>;
}
function TrafficPlot(props: { direction: "up" | "down" }) {
  return <Canvas class="h-10 w-full" draw={(cx, size) => {
    const points = samples().map(s => s[props.direction]);
    if (points.length < 2) return;
    const peak = Math.max(1, ...points);
    cx.beginPath();
    points.forEach((value, i) => {
      const x = i * size.width / (points.length - 1), y = size.height - 2 - value / peak * (size.height - 4);
      if (i === 0) cx.moveTo(x, y);
      else cx.lineTo(x, y);
    });
    cx.strokeStyle = palette().primary;
    cx.lineWidth = 2;
    cx.stroke();
  }} />;
}
function TrafficCell(props: { direction: "up" | "down"; total: "uploadTotal" | "downloadTotal"; label: string }) {
  return <View class={"flex-1 min-w-0 p-3 gap-2 " + inset}><View class={row}><Glyph name={props.direction} tone={accent} /><Text class={"text-sm font-semibold " + muted}>{props.label}</Text></View><Text class={"text-xl font-bold " + ink} style={{ numberOfLines: 1 }}>{formatBytes(dashboardStats().traffic?.[props.direction], true)}</Text><Text class={"text-xs " + muted}>累计 {formatBytes(dashboardStats().traffic?.[props.total])}</Text><TrafficPlot direction={props.direction} /></View>;
}
function SpeedCard() {
  return <View testID="dashboard-speed-card" class={card+" min-w-0"+(wide()?" flex-1":"")}><Label text="网络速度" glyph="up" /><View class="flex-row gap-2"><TrafficCell direction="up" total="uploadTotal" label="上传" /><TrafficCell direction="down" total="downloadTotal" label="下载" /></View></View>;
}
function ModeCard() {
  return <View class={card}><Label text="出站模式" glyph="rules" /><View class="flex-row gap-1">{([{ mode: "rule", label: "规则", glyph: "rules" }, { mode: "global", label: "全局", glyph: "globe" }, { mode: "direct", label: "直连", glyph: "◎" }]).map(option =>
    <Button selected={currentMode() === option.mode} disabled={!currentMode() || busy()} class={"flex-1 min-w-0 h-[52px] rounded-[16px] corner-squircle items-center justify-center gap-1 " + (currentMode() === option.mode ? primary : inset)} style={{transitionProperty:reduceMotion()?"none":"colors",transitionDuration:220,transitionTimingFunction:"ease-in-out"}} onPress={() => mutate("mode-set", { mode: option.mode })}><Glyph name={option.glyph} tone={currentMode() === option.mode ? primaryInk : muted} /><Text class={"text-sm font-semibold " + (currentMode() === option.mode ? primaryInk : ink)}>{option.label}</Text></Button>)}</View></View>;
}
function DashboardProfileCard() {
  const profile=activeProfile;
  const usage=()=>profile()?.usage;
  const total=()=>usage()?.total??0;
  const used=()=>(usage()?.upload??0)+(usage()?.download??0);
  const canShowUsage=()=>total()>0&&usage()?.upload!=null&&usage()?.download!=null;
  return <View testID="dashboard-profile-card" class={card+" min-w-0 overflow-hidden"+(wide()?" flex-1":"")}>
    <View class={line+" min-h-11"}>
      <Button accessibilityLabel="配置管理" class={row+" flex-1 min-w-0 h-11"} onPress={()=>go("profiles")}><Label text="配置" glyph="file"/><View class="flex-1"/><Glyph name="chevron"/></Button>
      {profile()?.remote?<IconAction glyph="refresh" label="更新订阅" disabled={busy()} onPress={async()=>{
        const id=profile()?.id;
        if(!id)return;
        if(profile()?.draft&&!await confirm("更新配置","覆盖尚未启用的修改？"))return;
        if(await mutate("profile-refresh",{id})!==undefined)await mutate("profile-activate",{id},"已更新配置");
      }}/>:null}
    </View>
    <Button class="flex-none min-w-0 gap-2" onPress={()=>go("profiles")}>
      <Text testID="dashboard-profile-name" class={"text-lg font-semibold "+ink} style={{numberOfLines:1}}>{profile()?.name??"添加配置"}</Text>
      {profile()?<View class={line}>
        <Text class={"text-xs flex-1 min-w-0 "+muted} style={{numberOfLines:1}}>{profile()?.updatedAt?"更新于 "+new Date(profile()!.updatedAt!*1000).toLocaleDateString():""}</Text>
        <Text class={"text-xs shrink-0 "+muted}>{profile()?.remote?"远程":"本地"}</Text>
      </View>:null}
      {canShowUsage()?<View testID="dashboard-profile-usage" class="gap-1">
        <View class={line}><Text class={"font-semibold min-w-0 flex-1 "+ink} style={{numberOfLines:1}}>{formatBytes(used())}</Text><Text class={"text-xs "+muted}>{formatBytes(total())}</Text></View>
        <View class="h-2 rounded-full bg-muted overflow-hidden"><View class={primary+" h-2 rounded-full"} style={{width:`${Math.min(100, Math.max(0,used()/total()*100))}%`}}/></View>
      </View>:null}
    </Button>
  </View>;
}
function DashboardGroupsCard() {
  const shortLabel=(name:string)=>Array.from(name.trim()).slice(0,1).join("")||"◎";
  return <View testID="dashboard-groups-card" class={card+" min-w-0 overflow-hidden"+(wide()?" flex-1":"")}>
    <Button accessibilityLabel="查看代理组" class={line+" min-h-11"} onPress={()=>go("proxies")}><Label text="代理组" glyph="globe"/><Glyph name="chevron"/></Button>
    {groupSummaries().length?<View class={line+" flex-none min-w-0"}>
      <Button class="flex-row flex-1 min-w-0 items-end gap-1" onPress={()=>go("proxies")}><Text testID="dashboard-group-count" class={"text-[32px] font-semibold "+ink} style={{fontVariant:["tabular-nums"]}}>{String(groupSummaries().length)}</Text><Text class={"text-sm mb-1 "+muted}>个</Text></Button>
      <View class="flex-row items-center gap-1 shrink-0" testID="dashboard-group-badges">
        {groupSummaries().slice(0,3).map(group=><Button accessibilityLabel={"打开代理组 "+group.name} class={inset+" w-9 h-9 items-center justify-center overflow-hidden"} onPress={()=>{groupName.set(group.name);go("proxies");}}><Text class={"text-base font-semibold "+ink} style={{numberOfLines:1}}>{shortLabel(group.name)}</Text></Button>)}
        {groupSummaries().length>3?<Button accessibilityLabel="全部代理组" class={inset+" w-9 h-9 items-center justify-center"} onPress={()=>go("proxies")}><Text class={"text-xs font-semibold "+muted}>+{groupSummaries().length-3}</Text></Button>:null}
      </View>
    </View>:<Text class={"text-sm "+muted}>{currentMode()==="direct"?"直连模式":"暂无代理组"}</Text>}
  </View>;
}
function Dashboard() {
  return <Scroll testID="dashboard-scroll" scrollbar={platform.desktop} class="flex-1 min-h-0 min-w-0" contentClass="p-3 gap-3" contentStyle={{...pagePadding(0,12),paddingLeft:12,paddingRight:12,gap:12}}>
    {wide()?<View class="flex-row items-stretch gap-3 flex-none"><View class="flex-1 min-w-0"><StatusCard/></View><View class="flex-1 min-w-0"><SpeedCard/></View></View>:<>
      <View class="flex-none w-full min-w-0"><StatusCard/></View><View class="flex-none w-full min-w-0"><SpeedCard/></View>
    </>}
    <View class="flex-none w-full min-w-0"><ModeCard/></View>
    {isAndroid?null:wide()?<View class="flex-row gap-3 flex-none"><View class="flex-1 min-w-0"><SwitchRow label="系统代理" checked={desktopState().proxy??false} disabled={busy()} onPress={()=>toggleDesktop("proxy")}/></View><View class="flex-1 min-w-0"><SwitchRow label="TUN" checked={desktopState().tun??status().tun??false} disabled={busy()} onPress={()=>toggleDesktop("tun")}/></View></View>:<>
      <View class="flex-none w-full"><SwitchRow label="系统代理" checked={desktopState().proxy??false} disabled={busy()} onPress={()=>toggleDesktop("proxy")}/></View><View class="flex-none w-full"><SwitchRow label="TUN" checked={desktopState().tun??status().tun??false} disabled={busy()} onPress={()=>toggleDesktop("tun")}/></View>
    </>}
    {wide()?<View class="flex-row items-stretch flex-none gap-3"><View class="flex-1 min-w-0"><DashboardProfileCard/></View><View class="flex-1 min-w-0"><DashboardGroupsCard/></View></View>:<>
      <View class="flex-none w-full min-w-0"><DashboardProfileCard/></View><View class="flex-none w-full min-w-0"><DashboardGroupsCard/></View>
    </>}
    <View testID="core-memory-card" class={card+" "+line+" flex-none"}><Label text="核心内存" glyph="memory"/><Text testID="core-memory-value" class={"text-xl font-bold "+ink}>{formatBytes(dashboardStats().memory)}</Text></View>
    {desktop?<Button class={card+" "+line+" flex-none"} onPress={()=>go("connections")}><Label text="活动连接" glyph="connections"/><Text class={"font-bold "+accent}>{dashboardStats().connectionCount??0}</Text></Button>:null}
  </Scroll>;
}
function Proxies() {
  return <ProxyPage mode={currentMode} groups={groups} running={()=>!!status().running} busy={()=>busy()||proxiesLoading()} loading={proxiesLoading} groupName={groupName} error={()=>proxyError()} onRetry={()=>mutate("proxy-prepare")}
    onGroupChange={groupName.set} onSelect={(group,name)=>mutate("proxy-select",{group,name})} onDelay={group=>mutate("proxy-delay",{group})} onNodeDelay={(group,name)=>mutate("proxy-node-delay",{group,name})}
    onUnfix={group=>mutate("proxy-unfix",{group})} onOpenProfiles={()=>go("profiles")}/>;
}
async function openDraft(id: string) {
  const value = await run(() => command<Draft>("profile-read", { id }));
  if (!value) return;
  editorDirty.set(false);
  draft.set(value);
  editorSession.set(editorSession()+1);
  go("edit");
}
async function saveDraft() {
  const value = draft();
  const result = await run(() => command<Draft>("profile-save", { id: value.id, revision: value.revision, yaml: value.yaml, name: value.name }));
  if (!result) return;
  draft.set({ ...value, ...result });
  editorDirty.set(false);
  go("profiles");
  await refresh();
}
async function confirm(title: string, description: string) {
  return (await AlertDialog.show({ title, description, actions: [{ id: "cancel", label: "取消", role: "cancel" }, { id: "ok", label: "确认", role: "destructive" }], closeOnEscape: true })).action === "ok";
}
const profileProps = { profiles, busy, command, mutate, run, onNotice:(value:string)=>notice.set(value), onEditor:openDraft };
function Profiles() { return <ProfilesPage {...profileProps}/>; }
function Edit() {
  return <Each of={[editorSession()]} key={value=>value}>{()=>(
    <ProfileEditor name={draft().name} yaml={draft().yaml} busy={busy}
      onSave={async yaml=>{draft.set({...draft(),yaml});await saveDraft();}} onDirtyChange={editorDirty.set}/>
  )}</Each>;
}

const accessProps={onNotice:(text:string)=>notice.set(text),onSaved:()=>void refresh()};
const requestProps={busy,mutate,command,onNotice:(value:string)=>notice.set(value)};
const toolProps:ToolProps={
  go,busy,running:()=>!!status().running,mode:currentMode,vpnConnected:()=>vpn().connected,
  systemProxy:()=>!!desktopState().proxy,tun:()=>!!status().tun||!!desktopState().tun,
  port:()=>status().port,version:()=>coreVersion(),animation:tabAnimation,
  setAnimation:value=>{tabAnimation.set(value);void Storage.setItem("tab-animation",value);},
  mutate,toggleVpn,toggleDesktop,appRouting:()=>go("access"),command,run
};
function NavItem(props:{item:typeof nav[number];selected:()=>boolean;desktop:boolean}) {
  const scale=createAnimatedValue(1);
  let last=props.selected();
  effect(()=>{
    const next=props.selected();
    if(next===last)return;last=next;
    if(next&&!reduceMotion())void scale.keyframes([1,1.1,1],{duration:350,easing:"easeInOut"});
  });
  cleanup(()=>{void scale.stop();});
  return <Button accessibilityLabel={props.item.label} selected={props.selected()} class={props.desktop?
    "h-12 px-3 rounded-xl flex-row gap-3 items-center "+(props.selected()?"bg-accent":""):
    "flex-1 min-w-0 h-[52px] rounded-full items-center justify-center gap-1"} onPress={()=>go(props.item.page)}>
    <View style={{scale}}><Glyph name={props.item.glyph} tone={props.selected()?accent:muted}/></View>
    <Text class={(props.desktop?"text-sm":"text-xs")+" font-semibold "+(props.selected()?accent:muted)}>{props.item.label}</Text>
  </Button>;
}
function Nav() {
  const position=createAnimatedValue(0);
  const visibility=createAnimatedValue(1);
  const width=signal(0);
  const shown=()=>wide()||isTop(page());
  effect(()=>{
    const index=Math.max(0,nav.findIndex(item=>navSelected(item.page)));
    if(reduceMotion())position.set(index);
    else void position.spring(index,{stiffness:165,damping:20,mass:1});
  });
  effect(()=>{
    const next=shown();
    if(reduceMotion())visibility.set(+next);
    else void visibility.timing(+next,{duration:300,easing:next?[0,.0,.2,1]:[.4,0,1,1]});
  });
  cleanup(()=>{void position.stop();void visibility.stop();});
  const items=nav;
  const lensWidth=()=>Math.max(0,(width()-10)/4);
  const availableWidth=()=>Math.max(0,windowSize().width-safeArea().left-safeArea().right);
  return wide()?<View testID="main-navigation" class="w-[210px] gap-2 p-3" style={{backgroundColor:palette().block+(preferences().sidebarBlur?"d9":"ff"),backdropFilter:preferences().sidebarBlur?"blur(16px)":undefined}}>
    <Text class={"text-xl font-semibold p-3 "+ink}>Relay</Text>
    {items.map(item=><NavItem item={item} selected={()=>navSelected(item.page)} desktop={true}/>)}
  </View>:<View testID="navigation-chrome" class="absolute bottom-0 left-0 right-0 items-center" accessibilityElementsHidden={!shown()}
    style={{paddingBottom:safeArea().bottom+(preferences().floating?12:0),
      backgroundColor:preferences().floating?"transparent":palette().surface,
      pointerEvents:shown()?"box-none":"none",opacity:visibility,transform:[{translateY:visibility.mul(-1).add(1).mul(84+safeArea().bottom)}]}}>
    <View testID="main-navigation" class={"h-[62px] flex-row relative p-1 "+(preferences().floating?"rounded-full":"")+" "+(preferences().glass==="none"||!preferences().floating?"bg-card":"")}
      style={{width:preferences().floating?Math.min(360,Math.max(0,availableWidth()-42)):availableWidth(),
        backgroundColor:preferences().glass==="none"||!preferences().floating?palette().surface:palette().surface+(preferences().glass==="ultra"?"b8":"e0"),
        borderColor:preferences().glass!=="none"&&preferences().floating?palette().outline:"transparent",borderWidth:1,
        boxShadow:preferences().floating?"0 2px 7px #00000016, 0 7px 18px #00000020":"0 -1px 7px #00000010",
        backdropFilter:preferences().floating&&preferences().glass!=="none"?`blur(${preferences().glass==="ultra"?24:12}px)`:undefined}}
      onLayout={({bounds})=>width.set(bounds.size.width)}>
      <View testID="dock-selection" class="absolute top-1 left-1 h-[52px] rounded-full bg-accent" style={{width:lensWidth(),pointerEvents:"none",transform:[{translateX:position.mul(lensWidth())}]}}/>
      {items.map(item=><NavItem item={item} selected={()=>navSelected(item.page)} desktop={false}/>)}
    </View>
  </View>;
}
function Screen(props: { value: Page }) {
  // Simple scroll pages run beneath the header. Multi-control pages keep
  // search/filter controls pinned, but their list still runs beneath the dock.
  const overlaysHeader=()=>["dashboard","profiles","tools","network","dns","geo","theme","about","edit"].includes(props.value);
  const headerHeight=signal(0);
  const chrome={
    top:()=>overlaysHeader()?((headerHeight()||safeArea().top+60)+12):0,
    bottom:()=>{
      if(!wide()&&isTop(props.value))return preferences().floating?safeArea().bottom+78:0;
      return safeArea().bottom;
    },
  };
  const heading=()=> <View testID="header-chrome" style={{paddingTop:safeArea().top,pointerEvents:"box-none"}}
      onLayout={({bounds})=>headerHeight.set(bounds.size.height)}>
    {overlaysHeader()?<View class="absolute top-0 left-0 right-0" style={{bottom:-12,pointerEvents:"none",backdropFilter:"blur(8px)",backgroundImage:
      `linear-gradient(180deg, ${palette().page}ed 0%, ${palette().page}d9 75%, ${palette().page}00 100%)`,
      maskImage:"linear-gradient(180deg, black 0%, black 78%, transparent 100%)"}}/>:null}
    <Header value={props.value}/>
    {props.value === page() && failure() ? <View class="mx-3 mb-2 rounded-xl bg-[#ffddd9] dark:bg-[#522521] p-3 gap-2"><Text class="text-sm text-[#842820] dark:text-[#ffe2dd]">{failure()}</Text><Action label="重试" onPress={refresh}/></View> : null}
    {props.value === page() && notice() ? <View class={inset + " mx-3 mb-2 px-3 py-2 " + line}><Text class={"text-sm flex-1 " + ink}>{notice()}</Text><Button onPress={() => notice.set("")}><Text class={accent}>关闭</Text></Button></View> : null}
  </View>;
  return <View class="flex-1 min-h-0 relative">
    {!overlaysHeader()?heading():null}
    <PageChrome.Provider value={chrome}>
      <View class="flex-1 min-h-0">
    {props.value === "dashboard" ? <Dashboard/> : props.value === "proxies" ? <Proxies/> : props.value === "profiles" ? <Profiles/> : props.value === "tools" ? <ToolsPage {...toolProps}/> : props.value === "connections" ? <RequestsPage {...requestProps} active={()=>page()==="connections"}/> : props.value === "logs" ? <LogsPage {...requestProps} logs={logs} active={()=>page()==="logs"}/> : props.value === "rules" ? <RulesPage {...toolProps}/> : props.value === "edit" ? <Edit/> : props.value === "access" ? <AccessPage {...accessProps} active={()=>page()==="access"}/> : <ToolSettingsPage {...toolProps} value={props.value}/>}
      </View>
    </PageChrome.Provider>
    {overlaysHeader()?<View class="absolute top-0 left-0 right-0" style={{pointerEvents:"box-none",zIndex:10}}>{heading()}</View>:null}
  </View>;
}
function PageLayer(props:{value:Page}) {
  const motion=getPageMotion(props.value);
  const gestureOffset=computed(()=>{
    const state=preview();
    if(!state||props.value!==state.from&&props.value!==state.next)return null;
    if(state.kind==="back")return props.value===state.from?backProgress.mul(state.direction*state.width*.16):null;
    const drag=tabDrag.interpolate({inputRange:[-state.width,0,state.width],outputRange:state.direction===1?[-state.width,0,0]:[0,0,state.width]});
    return props.value===state.from?drag:drag.add(state.direction*state.width);
  });
  const gestureScale=computed(()=>{
    const state=preview();
    if(state?.kind!=="back")return null;
    if(props.value===state.from)return backProgress.interpolate({inputRange:[0,1],outputRange:[1,.88]});
    if(props.value===state.next)return backProgress.interpolate({inputRange:[0,1],outputRange:[.96,1]});
    return null;
  });
  return <View testID={"page-"+props.value} class="absolute inset-0 bg-background"
    accessibilityElementsHidden={props.value!==page()} importantForAccessibility={props.value===page()?"auto":"no-hide-descendants"}
    style={{display:visibleLayers().includes(props.value)?"flex":"none",opacity:motion.opacity,
      transform:platform.os==="linux"?(linuxSlide()?[{translateX:motion.offset}]:undefined):[{translateX:gestureOffset()??motion.offset},{scale:gestureScale()??motion.scale}],
      pointerEvents:props.value===page()?"auto":"none",paddingBottom:!wide()&&isTop(props.value)&&!preferences().floating?safeArea().bottom+62:0,zIndex:visibleLayers().indexOf(props.value)}}>
    <Screen value={props.value}/>
  </View>;
}
function App() {
  if (desktop) currentWindow().set({title:"Relay"});
  effect(() => {
    untracked(() => { void refresh(); void restoreToolTheme(); void Storage.getItem("tab-animation").then(value=>{if(value==="slide"||value==="fade")tabAnimation.set(value);}); });
    let ticks=0;
    const timer = setInterval(() => {if(page()==="connections"||page()==="logs"||++ticks%3===0)void refresh();}, 1000);
    const off = host.on("refresh", () => void refresh());
    cleanup(() => { clearInterval(timer); off(); });
  });
  if(isAndroid) effect(()=>{
    if(page()==="dashboard")return;
    const press=BackHandler.on("press",()=>{
      if(isTop(page()))go("dashboard");else back();
      return true;
    });
    const progress=canPreviewBack()?BackHandler.on("progress",predictiveBack):undefined;
    cleanup(()=>{press();progress?.();});
  });
  effect(()=>{
    const dark=colorScheme()==="dark", background=palette().page;
    if(isAndroid)void host.call("app.chrome",{dark,background}).catch(()=>{});
  });
  return <View class="flex-1 bg-background pl-[env(safe-area-inset-left)] pr-[env(safe-area-inset-right)]">
    <View class={wide() ? "flex-1 min-h-0 flex-row" : "flex-1 min-h-0"}>{wide() ? <Nav/> : null}
      <View class="flex-1 min-h-0 min-w-0 relative overflow-hidden" testID="page-stack"
        pan={wholeTabSwipe()?{x:tabDrag}:undefined} panActivation={wholeTabSwipe()?swipeActivation:undefined}
        onPanStart={wholeTabSwipe()?beginTabSwipe:undefined} onPanEnd={wholeTabSwipe()?endTabSwipe:undefined}>
        <Each of={mountedPages()} key={value => value}>
          {value => <PageLayer value={value()}/>}
        </Each>
      </View>
      {wide()?null:<Nav/>}
    </View>
  </View>;
}
mount(App);
