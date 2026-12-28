import { pagePadding } from "./chrome";
import { Canvas, Clipboard, computed, effect, host, Image, List, reduceMotion, signal, Storage, Text, untracked, View } from "nsh";
import { AlertDialog, Button, Input, Menu, MenuItem, MenuSeparator } from "nsh/base";
import { palette } from "./theme";

type Mode = "ALLOW" | "EXCLUDE";
type Sort = "default" | "name" | "time";
type App = { packageName: string; label: string; system: boolean; internet: boolean; lastUpdateTime: number };
type Policy = { enabled: boolean; preferredMode: Mode; allowed: string[]; excluded: string[] };
type AccessData = Policy & { apps: App[]; permissionGranted: boolean };
type Filter = { sort: Sort; system: boolean; nonNetwork: boolean; selectedOnly: boolean };
export type AccessProps = { onNotice: (text: string) => void; onSaved: () => void };
const defaults: Filter = { sort: "default", system: false, nonNetwork: false, selectedOnly: false };
const empty: Policy = { enabled: false, preferredMode: "EXCLUDE", allowed: [], excluded: [] };
const policy = signal<Policy>(empty);
const saved = signal<Policy>(empty);
const apps = signal<App[]>([]);
const permission = signal(true);
const filter = signal<Filter>(defaults);
const query = signal("");
const loading = signal(false);
const working = signal(false);
const initialized = signal(false);
const pinned = signal<string[]>([]);
const row = "flex-row items-center min-h-[72px] px-4 gap-3";
const iconClass = "w-10 h-11 rounded-full items-center justify-center active:opacity-65 shrink-0";
const action = "min-h-11 px-4 rounded-full justify-center items-center active:opacity-70";
const menuRow = "flex-row items-center gap-3 min-h-11 px-3 rounded-xl active:bg-muted";
const popup = "rounded-[20px] bg-card p-1.5 min-w-[200px] shadow-lg transition-all duration-150";
const packagePattern = /^[a-zA-Z][\w]*(?:\.[a-zA-Z][\w]*)+$/;
const icons = new Map<string, Promise<string>>();
const currentList = () => policy().preferredMode === "ALLOW" ? policy().allowed : policy().excluded;
const currentSet = computed(() => new Set(currentList()));
const modeText = computed(() => policy().preferredMode === "ALLOW" ? "白名单模式" : "黑名单模式");
const disabled = () => loading() || working();
const selectedCount = computed(() => apps().filter(app => currentSet().has(app.packageName)).length);
const visibleSource = computed(() => apps().filter(app => (filter().system || !app.system) && (filter().nonNetwork || app.internet)));
const visible = computed(() => {
  const term = query().trim().toLocaleLowerCase();
  const pin = new Set(pinned());
  const items = visibleSource().filter(app => (!filter().selectedOnly || currentSet().has(app.packageName)) &&
    (app.label + " " + app.packageName).toLocaleLowerCase().includes(term));
  return items.slice().sort((a, b) => {
    const rank = Number(pin.has(b.packageName)) - Number(pin.has(a.packageName));
    if (rank || filter().sort === "default") return rank;
    if (filter().sort === "time") return b.lastUpdateTime - a.lastUpdateTime;
    return a.label.localeCompare(b.label);
  });
});
const allSelected = computed(() => visible().length > 0 && visible().every(app => currentSet().has(app.packageName)));

function policyFrom(value: AccessData | Policy): Policy {
  return { enabled: value.enabled, preferredMode: value.preferredMode, allowed: [...value.allowed].sort(), excluded: [...value.excluded].sort() };
}
export function accessDirty() {
  return JSON.stringify(policyFrom(policy())) !== JSON.stringify(saved());
}
function pin() { pinned.set([...currentList()]); }
function updateFilter(value: Partial<Filter>) {
  filter.set({ ...filter(), ...value });
  pin();
  void Storage.setItem("access-list-filter", JSON.stringify(filter()));
}
function modifyList(names: string[]) {
  policy.set({ ...policy(), [policy().preferredMode === "ALLOW" ? "allowed" : "excluded"]: [...new Set(names)].sort() });
}
function setMode(mode: Mode) {
  policy.set({ ...policy(), preferredMode: mode });
  pin();
}
function enable(enabled: boolean) {
  policy.set({ ...policy(), enabled });
}
function choose(name: string) {
  if (!policy().enabled || disabled()) return;
  const next = new Set(currentList());
  if (!next.delete(name)) next.add(name);
  modifyList([...next]);
}
function selectAll() {
  const names = new Set(currentList());
  const remove = allSelected();
  for (const app of visible()) {
    if (remove) names.delete(app.packageName);
    if (!remove) names.add(app.packageName);
  }
  modifyList([...names]);
}
function errorText(error: unknown) { return error instanceof Error ? error.message : String(error); }
async function load(props: AccessProps, reset = false) {
  if (loading() || working()) return;
  loading.set(true);
  try {
    const result = await host.call("app-routing.read", {}) as AccessData;
    apps.set(result.apps);
    permission.set(result.permissionGranted);
    if (reset || !initialized()) {
      const next = policyFrom(result);
      policy.set(next);
      saved.set(next);
      initialized.set(true);
      pin();
    }
  } catch (error) { props.onNotice(errorText(error)); }
  finally { loading.set(false); }
}
async function save(props: AccessProps) {
  if (disabled()) return false;
  working.set(true);
  try {
    const result = await host.call("app-routing.save", policy(), { timeout: 180000 }) as Policy;
    const next = policyFrom(result);
    saved.set(next);
    policy.set(next);
    pin();
    props.onNotice("已保存访问控制");
    props.onSaved();
    return true;
  } catch (error) {
    props.onNotice(errorText(error));
    return false;
  } finally { working.set(false); }
}
export async function confirmAccessExit(props: AccessProps) {
  if (working()) return false;
  if (!accessDirty()) return true;
  const result = await AlertDialog.show({
    title: "保存修改？",
    actions: [{id:"cancel",label:"继续编辑",role:"cancel"},{id:"discard",label:"放弃修改",role:"destructive"},{id:"save",label:"保存"}]
  });
  if (result.action === "save") return save(props);
  if (result.action !== "discard") return false;
  policy.set(saved());
  return true;
}
async function authorize(props: AccessProps) {
  working.set(true);
  try {
    const granted = await host.call("app-routing.permission", {}, { timeout: 0 });
    permission.set(Boolean(granted));
    if (!granted) props.onNotice("未授予应用列表权限，可在系统设置中授权");
  } catch (error) { props.onNotice(errorText(error)); }
  finally { working.set(false); }
  await load(props);
}
async function smartSelect(props: AccessProps) {
  working.set(true);
  try {
    const source = new Set(visibleSource().map(app => app.packageName));
    const domestic = new Set(await host.call("app-routing.classify", { packages: [...source] }, { timeout: 120000 }) as string[]);
    const nextAllowed = policy().allowed.filter(name => !source.has(name));
    const nextExcluded = policy().excluded.filter(name => !source.has(name));
    for (const name of source) (domestic.has(name) ? nextExcluded : nextAllowed).push(name);
    policy.set({ ...policy(), allowed: [...new Set(nextAllowed)].sort(), excluded: [...new Set(nextExcluded)].sort() });
    pin();
    props.onNotice("已更新名单，请检查后保存");
  } catch (error) { props.onNotice(errorText(error)); }
  finally { working.set(false); }
}
async function importList(props: AccessProps) {
  try {
    const text = await Clipboard.readText();
    const names = text.split(/\r?\n/).map(name => name.trim()).filter(name => packagePattern.test(name));
    if (!names.length) { props.onNotice("剪贴板没有有效包名"); return; }
    modifyList(names);
    pin();
    props.onNotice("已导入名单");
  } catch (error) { props.onNotice(errorText(error)); }
}
async function exportList(props: AccessProps) {
  try {
    const result = await Clipboard.writeText(currentList().join("\n"));
    props.onNotice(result === "failed" ? "复制失败" : "已复制名单");
  } catch (error) { props.onNotice(errorText(error)); }
}
function Icon(props: {name: string; selected?: boolean}) {
  return <Canvas style={{width:22,height:22}} draw={(cx,size)=>{
    cx.scale(size.width/24,size.height/24);
    cx.strokeStyle = props.selected ? palette().primary : palette().muted;
    cx.lineWidth=1.8; cx.lineCap="round"; cx.lineJoin="round";
    const draw=(points:number[][])=>{cx.beginPath();points.forEach((p,i)=>i?cx.lineTo(p[0],p[1]):cx.moveTo(p[0],p[1]));cx.stroke();};
    switch(props.name){
      case "check":draw([[5,12],[10,17],[19,7]]);break;
      case "all":
      case "none":draw([[9,3],[3,3],[3,9]]);draw([[15,3],[21,3],[21,9]]);draw([[3,15],[3,21],[9,21]]);draw([[21,15],[21,21],[15,21]]);
        draw(props.name==="all"?[[8,12],[11,15],[16,9]]:[[8,12],[16,12]]);break;
      case "more":for(const y of [5,12,19]) {cx.beginPath();cx.arc(12,y,.8,0,Math.PI*2);cx.stroke();}break;
      case "search":cx.beginPath();cx.arc(10,10,6,0,Math.PI*2);cx.stroke();draw([[14.5,14.5],[20,20]]);break;
      case "apps":for(const x of [3,14])for(const y of [3,14]){cx.beginPath();cx.roundRect(x,y,7,7,1.5);cx.stroke();}break;
      default:draw([[9,6],[15,12],[9,18]]);
    }
  }}/>;
}
function iconButton(label: string, glyph: string, onPress: () => void, blocked=false) {
  return <Button accessibilityLabel={label} disabled={blocked} class={iconClass} onPress={onPress}><Icon name={glyph} selected={glyph==="check"}/></Button>;
}
function Item(props: {label: string; onSelect: () => void; checked?: boolean; blocked?: boolean; keepOpen?: boolean; next?: boolean}) {
  return <MenuItem accessibilityLabel={props.label} disabled={props.blocked} closeOnSelect={!props.keepOpen} class={menuRow} onSelect={props.onSelect}>
    <Text class="flex-1 text-sm text-foreground">{props.label}</Text>
    {props.next ? <Icon name="chevron"/> : props.checked !== undefined ? <Text class="w-5 text-sm text-primary">{props.checked ? "✓" : ""}</Text> : null}
  </MenuItem>;
}
export function AccessHeaderActions(props: AccessProps) {
  const pane=signal<"root"|"settings"|"actions">("root");
  return <View class="flex-row items-center">
    {accessDirty() ? iconButton("保存访问控制", "check", () => void save(props), disabled()) : null}
    <Menu align="end" placement="bottom" offset={8} margin={12} presentation="popover" popupClass={popup}
      popupStartingClass={reduceMotion()?"":"opacity-0 scale-95"} popupEndingClass={reduceMotion()?"":"opacity-0 scale-95"}
      onOpenChange={({open})=>{if(!open)pane.set("root");}}
      trigger={iconButton("访问控制选项", "more", () => {}, disabled())}>
      {pane()==="root" ? <>
        <Item label="开启访问控制" checked={policy().enabled} onSelect={()=>enable(true)}/>
        <Item label="关闭访问控制" checked={!policy().enabled} onSelect={()=>enable(false)}/>
        <MenuSeparator/>
        <Item label="设置" next keepOpen onSelect={()=>pane.set("settings")}/>
        <Item label="操作" next keepOpen onSelect={()=>pane.set("actions")}/>
        <Item label="刷新应用列表" onSelect={()=>void load(props)}/>
      </> : pane()==="settings" ? <>
        <Item label="‹　设置" keepOpen onSelect={()=>pane.set("root")}/>
        <MenuSeparator/>
        <Text class="text-xs text-muted-foreground px-3 py-2">模式</Text>
        <Item label="白名单模式" checked={policy().preferredMode==="ALLOW"} onSelect={()=>setMode("ALLOW")}/>
        <Item label="黑名单模式" checked={policy().preferredMode==="EXCLUDE"} onSelect={()=>setMode("EXCLUDE")}/>
        <MenuSeparator/>
        <Text class="text-xs text-muted-foreground px-3 py-2">排序</Text>
        {([{id:"default",label:"默认"},{id:"name",label:"名称"},{id:"time",label:"更新时间"}] as const).map(sort=><Item label={sort.label} checked={filter().sort===sort.id} onSelect={()=>updateFilter({sort:sort.id})}/>)}
        <MenuSeparator/>
        <Text class="text-xs text-muted-foreground px-3 py-2">来源</Text>
        <Item label="系统应用" checked={filter().system} keepOpen onSelect={()=>updateFilter({system:!filter().system})}/>
        <Item label="无网络权限的应用" checked={filter().nonNetwork} keepOpen onSelect={()=>updateFilter({nonNetwork:!filter().nonNetwork})}/>
        <Item label="仅已选应用" checked={filter().selectedOnly} keepOpen onSelect={()=>updateFilter({selectedOnly:!filter().selectedOnly})}/>
      </> : <>
        <Item label="‹　操作" keepOpen onSelect={()=>pane.set("root")}/>
        <MenuSeparator/>
        <Item label="智能选择" onSelect={()=>void smartSelect(props)}/>
        <Item label="从剪贴板导入" onSelect={()=>void importList(props)}/>
        <Item label="导出到剪贴板" onSelect={()=>void exportList(props)}/>
      </>}
    </Menu>
  </View>;
}
function AppRow(props:{app:()=>App}) {
  const src = signal("");
  effect(()=>{
    const app = props.app();
    const key = app.packageName + ":" + app.lastUpdateTime;
    src.set("");
    let pending=icons.get(key);
    if(!pending) {
      pending=host.call("app-routing.icon",{packageName:app.packageName}).then(value=>String(value));
      icons.set(key,pending);
    }
    void pending.then(image=>{if(props.app().packageName===app.packageName)src.set(image);},()=>{icons.delete(key);});
  });
  const selected = () => currentSet().has(props.app().packageName);
  return <Button role="checkbox" accessibilityState={{checked:selected()}} accessibilityLabel={props.app().label + " " + props.app().packageName}
    testID={"access-app-"+props.app().packageName} disabled={!policy().enabled||disabled()} class={row+" active:bg-muted"}
    onPress={()=>choose(props.app().packageName)}>
    <View class="w-12 h-12 rounded-2xl bg-muted items-center justify-center shrink-0">
      {src() ? <Image src={src()} class="w-12 h-12" fadeDuration={120} style={{objectFit:"contain"}}/> : <Icon name="apps"/>}
    </View>
    <View class="flex-1 min-w-0 gap-1">
      <Text class="text-base font-medium text-foreground" style={{numberOfLines:1}}>{props.app().label}</Text>
      <Text class="text-xs text-muted-foreground" style={{numberOfLines:1}}>{props.app().packageName}</Text>
    </View>
    <View class={"w-6 h-6 shrink-0 rounded-md items-center justify-center border-2 " + (selected()?"bg-primary border-primary":"border-border")}>
      {selected()?<Text class="text-primary-foreground font-bold">✓</Text>:null}
    </View>
  </Button>;
}
function FootBar(props:AccessProps) {
  return <View class="mx-3 mb-3 min-h-[56px] rounded-[24px] bg-card p-2 pl-4 flex-row items-center gap-3" style={{boxShadow:"0 4px 16px #00000015",marginBottom:pagePadding(0,12).paddingBottom}}>
    <Icon name="apps"/>
    <View class="flex-1 min-w-0">
      <Text class="text-sm font-semibold text-foreground">{policy().enabled ? modeText() : "访问控制未开启"}</Text>
      <Text class="text-xs text-muted-foreground" style={{numberOfLines:2}}>{policy().enabled ? policy().preferredMode==="ALLOW" ? "仅所选应用通过 VPN" : "所选应用绕过 VPN" : "所有应用均通过 VPN"}</Text>
    </View>
    {policy().enabled ? <View class="bg-accent rounded-full px-3 py-2 shrink-0"><Text class="text-sm font-semibold text-primary">已选 {selectedCount()}</Text></View> :
        <Button class={action+" bg-primary shrink-0"} disabled={disabled()} onPress={()=>enable(true)}><Text class="text-primary-foreground text-sm font-semibold">开启</Text></Button>}
  </View>;
}
export function AccessPage(props:AccessProps & {active:()=>boolean}) {
  effect(()=>{
    if(!props.active()) return;
    untracked(()=>{
      query.set("");
      void Storage.getItem("access-list-filter").then(value=>{
        if(value) try{filter.set({...defaults,...JSON.parse(value)});}catch{filter.set(defaults);}
      });
      void load(props,true);
    });
  });
  return <View class="flex-1 min-h-0 min-w-0">
    <View class="mx-3 mb-2 rounded-[20px] px-3 h-12 flex-row items-center bg-muted gap-2">
      <Icon name="search"/>
      <Input accessibilityLabel="搜索应用" value={query()} class="flex-1 min-w-0 text-base text-foreground" placeholder="名称或包名" onChange={({value})=>{query.set(value);pin();}}/>
      {query()?<Button accessibilityLabel="清空搜索" onPress={()=>{query.set("");pin();}} class={iconClass}><Text class="text-xl text-muted-foreground">×</Text></Button>:null}
      {policy().enabled ? iconButton(allSelected() ? "取消全选" : "全选可见应用", allSelected() ? "none" : "all", selectAll, disabled() || visible().length === 0) : null}
    </View>
    {!permission()?<View class="mx-3 mb-2 p-3 rounded-2xl bg-card flex-row items-center gap-2">
      <Text class="flex-1 min-w-0 text-sm text-foreground">需要应用列表权限才能显示全部应用</Text>
      <Button class={action+" bg-primary"} disabled={disabled()} onPress={()=>void authorize(props)}><Text class="text-primary-foreground">授权</Text></Button>
      <Button class="min-h-11 justify-center" onPress={()=>void host.call("app-routing.settings",{})}><Text class="text-primary">设置</Text></Button>
    </View>:null}
    <View class="flex-1 min-h-0" style={{opacity:policy().enabled ? 1 : .5}}>
      <List testID="access-app-list" each={visible()} keyExtractor={app=>app.packageName} estimatedItemSize={72}
        class="flex-1 min-h-0 min-w-0"
        empty={()=><View class="items-center justify-center py-16 gap-3"><Icon name="apps"/><Text class="text-sm text-muted-foreground">{loading()?"正在读取应用":query()?"没有匹配的应用":"暂无应用"}</Text></View>}>
        {app=><AppRow app={app}/>}
      </List>
    </View>
    <FootBar {...props}/>
  </View>;
}
