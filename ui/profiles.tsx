import { FloatingDialog } from "./floating-dialog";
import { pagePadding } from "./chrome";
import { popupMotion } from "./popup-motion";
import { LiquidContextMenu as ContextMenu, LiquidMenu as Menu } from "./popup-content";
import { Clipboard, host, List, platform, Scroll, signal, Text, View } from "nsh";
import { AlertDialog, Button, Input, MenuItem, Switch } from "nsh/base";

type Usage = { upload?: number | null; download?: number | null; total?: number | null; expire?: number | null };
export type Profile = { id: string; name: string; active?: boolean; remote?: boolean; draft?: boolean; updatedAt?: number | null; usage?: Usage | null };
type Draft = { id: string; revision: string; name: string; yaml: string; subscription?: string };
export type ProfileProps = {
  profiles: () => Profile[];
  busy: () => boolean;
  command: <T>(name: string, params?: Record<string, unknown>) => Promise<T>;
  mutate: (name: string, params?: Record<string, unknown>, success?: string) => Promise<unknown>;
  run: <T>(work: () => Promise<T>, success?: string) => Promise<T | undefined>;
  onNotice: (text: string) => void;
  onEditor: (id: string) => void;
};

const ink = "text-foreground";
const muted = "text-muted-foreground";
const accent = "text-primary";
const fill = "bg-primary";
const fillInk = "text-primary-foreground";
const button = "min-h-11 px-4 rounded-full items-center justify-center active:scale-[0.97] transition-transform duration-150 ease-out motion-reduce:transition-none active:opacity-75";
const surface = "bg-card";
const field = "min-h-12 rounded-xl px-3 py-3 bg-muted " + ink;
const menuStyle = "rounded-[24px] corner-squircle min-w-[175px] p-2 " + surface;
const menuMotion = (origin = "top right") => ({popupClass:menuStyle,offset:8,margin:16,...popupMotion(origin)});
const menuRow = "min-h-11 px-3 flex-row items-center gap-3 rounded-[16px] active:bg-muted transition-colors duration-150 motion-reduce:transition-none";
const sheetStyle = "p-4 gap-4";
const sheet = signal<"link" | "edit" | "sort" | "custom" | null>(null);
const name = signal("");
const url = signal("");
const reveal = signal(false);
const editing = signal<Draft | null>(null);
const ordered = signal<Profile[]>([]);
const yaml = signal("mode: rule\nrules:\n  - MATCH,DIRECT\n");

function dismiss() {
  sheet.set(null);
  name.set("");
  url.set("");
  reveal.set(false);
  editing.set(null);
}
function open(kind: "link" | "custom") { dismiss(); sheet.set(kind); }
function heading(label: string, glyph: string, action: () => void, disabled = false) {
  return <Button accessibilityLabel={label} class="w-10 h-11 rounded-full items-center justify-center active:opacity-70" disabled={disabled} onPress={action}><Text class={"text-2xl " + ink}>{glyph}</Text></Button>;
}
function item(label: string, glyph: string, select: () => void, disabled = false, destructive = false) {
  return <MenuItem accessibilityLabel={label} disabled={disabled} destructive={destructive} class={menuRow} onSelect={select}>
    <Text class={"w-6 text-lg text-center " + (destructive ? accent : muted)}>{glyph}</Text>
    <Text class={"text-base " + (destructive ? accent : ink)}>{label}</Text>
  </MenuItem>;
}
async function approve(title: string, message: string, destructive = false) {
  return (await AlertDialog.show({ title, description: message, actions: [{id:"cancel",label:"取消",role:"cancel"}, {id:"ok",label:"确认",role:destructive?"destructive":"default"}]})).action === "ok";
}
function bytes(value: number) {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let index = 0, amount = value;
  while (amount >= 1024 && index < units.length - 1) { amount /= 1024; index++; }
  return amount.toFixed(index ? 1 : 0) + " " + units[index];
}
function subtitle(profile: Profile) {
  const usage = profile.usage;
  if (usage && usage.upload != null && usage.download != null && usage.total != null && usage.total > 0) {
    return bytes(usage.upload + usage.download) + " / " + bytes(usage.total);
  }
  return profile.remote ? "远程" : "本地";
}
function lastUpdate(ts?: number | null) {
  if (!ts) return "";
  const elapsed = Math.max(0, Math.floor(Date.now() / 1000 - ts));
  if (elapsed < 60) return "刚刚";
  if (elapsed < 3600) return Math.floor(elapsed / 60) + " 分钟前";
  if (elapsed < 86400) return Math.floor(elapsed / 3600) + " 小时前";
  return Math.floor(elapsed / 86400) + " 天前";
}
async function importFile(props: ProfileProps) {
  const file = await props.run(() => host.call("profile.pick-file", {}, { timeout: 0 }) as Promise<{ name: string; yaml: string } | null>);
  if (!file) return;
  await props.mutate("profile-create", { name: file.name.replace(/\.ya?ml$/i, ""), source: "local", yaml: file.yaml }, "已导入配置");
}
async function updateProfile(props: ProfileProps, profile: Profile) {
  if (profile.draft && !await approve("更新配置", "覆盖尚未启用的修改？")) return;
  if (await props.mutate("profile-refresh", {id:profile.id}) === undefined) return;
  if (profile.active) { await props.mutate("profile-activate", {id:profile.id}, "已更新配置"); return; }
  props.onNotice("已更新配置");
}
async function updateAll(props: ProfileProps) {
  for (const profile of props.profiles().filter(p => p.remote)) await updateProfile(props, profile);
}
async function editProfile(props: ProfileProps, profile: Profile) {
  const data = await props.run(() => props.command<Draft>("profile-read", {id:profile.id}));
  if (!data) return;
  dismiss();
  editing.set(data);
  name.set(data.name);
  url.set(data.subscription ?? "");
  sheet.set("edit");
}
async function copyLink(props: ProfileProps, profile: Profile) {
  const data = await props.run(() => props.command<Draft>("profile-read", {id:profile.id}));
  if (!data?.subscription) return;
  const result = await Clipboard.writeText(data.subscription);
  props.onNotice(result === "failed" ? "复制失败" : "已复制链接");
}
async function remove(props: ProfileProps, profile: Profile) {
  if (!await approve("删除配置", "确定删除 " + profile.name + "？", true)) return;
  await props.mutate("profile-delete", {id:profile.id}, "已删除配置");
}

function AddMenu(props: ProfileProps & {empty?: boolean}) {
  return <Menu presentation="popover" align="end" {...menuMotion()}
    trigger={props.empty ? <Button accessibilityLabel="添加配置" class={button + " " + fill} disabled={props.busy()}><Text class={fillInk}>＋ 添加配置</Text></Button> : heading("添加配置", "+", () => {}, props.busy())}>
    {item("文件", "↥", () => void importFile(props))}
    {item("链接", "↗", () => open("link"))}
    {item("自定义配置", "✎", () => open("custom"))}
  </Menu>;
}
export function ProfileHeaderActions(props: ProfileProps) {
  return <View class="flex-row items-center gap-1">
    {props.profiles().some(p => p.remote) ? heading("更新配置", "↻", () => void updateAll(props), props.busy()) : null}
    {props.profiles().length > 1 ? heading("配置排序", "⇅", () => { ordered.set([...props.profiles()]); sheet.set("sort"); }, props.busy()) : null}
    <AddMenu {...props}/>
  </View>;
}
function ProfileCard(props: ProfileProps & {profile: () => Profile}) {
  const profile = props.profile;
  const actions = () => <View class="gap-0.5">
    {item("编辑", "✎", () => void editProfile(props, profile()))}
    {profile().remote ? item("更新", "↻", () => void updateProfile(props, profile())) : null}
    {item("编辑 YAML", "≡", () => props.onEditor(profile().id))}
    {profile().remote ? item("复制链接", "⧉", () => void copyLink(props, profile())) : null}
    {item("删除", "×", () => void remove(props, profile()), !!profile().active, true)}
  </View>;
  const activate = () => { if (!profile().active || profile().draft) void props.mutate("profile-activate", {id:profile().id}, "已选择配置"); };
  return <View testID={"profile-card-"+profile().id} class={"flex-row items-stretch rounded-[20px] corner-squircle min-h-[96px] pl-4 pr-2 w-full min-w-0 flex-none overflow-hidden " + (profile().active ? "bg-accent" : surface)}>
    <ContextMenu class="flex-1 min-w-0" disabled={props.busy()} {...menuMotion("top left")} presentation="popover"
      trigger={<Button class="items-start justify-center gap-1 min-h-[96px] w-full min-w-0 py-2 pr-2" accessibilityLabel={profile().name} selected={!!profile().active} disabled={props.busy()} onPress={activate}>
        <Text class={"w-full text-base font-semibold " + ink} style={{numberOfLines:1}}>{profile().name}</Text>
        <Text class={"w-full text-xs " + muted} style={{numberOfLines:1}}>{subtitle(profile())}{profile().draft ? " · 待应用" : ""}</Text>
        {profile().updatedAt||profile().usage?.expire?<View class="flex-row items-center gap-2 w-full min-w-0">
          {profile().updatedAt?<Text class={"text-xs shrink-0 " + muted} style={{numberOfLines:1}}>{lastUpdate(profile().updatedAt)}</Text>:null}
          {profile().usage?.expire ? <Text class={"text-[10px] flex-1 min-w-0 " + muted} style={{numberOfLines:1}}>{new Date(profile().usage!.expire! * 1000).toLocaleDateString()} 到期</Text> : null}
        </View>:null}
      </Button>}>
      {actions()}
    </ContextMenu>
    <View class="w-14 shrink-0 self-stretch py-1 items-center justify-between">
      <Menu align="end" {...menuMotion()} presentation="popover" trigger={heading(profile().name + " 更多", "⋯", () => {}, props.busy())}>{actions()}</Menu>
      <Switch testID={"profile-enable-"+profile().id} accessibilityLabel={"启用配置 "+profile().name}
        accessibilityHint={profile().active?"当前配置已启用；选择其他配置即可切换":undefined}
        class="w-14 h-11 items-center justify-center" checked={!!profile().active} disabled={props.busy()||!!profile().active}
        onChange={({checked})=>{if(checked)activate();}}
        trackClass={"w-12 h-7 rounded-full p-1 "+(profile().active?fill:"bg-muted")}
        thumbClass={"w-5 h-5 rounded-full transition-transform duration-200 motion-reduce:transition-none "+(profile().active?"bg-primary-foreground translate-x-5":surface)}/>
    </View>
  </View>;
}
async function save(props: ProfileProps) {
  const draft = editing();
  const kind = sheet();
  const label = name().trim(), link = url().trim();
  if (!label && kind !== "link") { props.onNotice("请输入配置名称"); return; }
  if ((kind === "link" || (kind === "edit" && draft?.subscription)) && !/^https?:\/\//i.test(link)) { props.onNotice("请输入 HTTP(S) 订阅链接"); return; }
  if (kind === "edit" && draft) {
    const profile = props.profiles().find(p => p.id === draft.id);
    if (profile?.draft && link !== draft.subscription && !await approve("更新配置", "覆盖尚未启用的修改？")) return;
    if (await props.mutate("profile-meta-save", {id:draft.id,revision:draft.revision,name:label,subscription:link}, "已保存配置") === undefined) return;
    dismiss();
    if (profile?.active && link !== (draft.subscription ?? "")) await props.mutate("profile-activate", {id:draft.id});
    return;
  }
  if (kind === "sort") return;
  if (await props.mutate("profile-create", kind === "link" ? {name:label || "未命名",source:"subscription",url:link} : {name:label,source:"local",yaml:yaml()}, "已添加配置") !== undefined) dismiss();
}
function move(index: number, offset: number) {
  const values = [...ordered()];
  const target = index + offset;
  if (target < 0 || target >= values.length) return;
  const value = values.splice(index,1)[0];
  values.splice(target,0,value);
  ordered.set(values);
}
function ProfileSheet(props: ProfileProps) {
  return <FloatingDialog open={sheet() !== null} accessibilityLabel={sheet() === "sort" ? "配置排序" : sheet() === "edit" ? "编辑配置" : "添加配置"} contentClass={sheetStyle}
    closeOnBackdropPress={!props.busy()} closeOnEscape={!props.busy()} onOpenChange={({open}) => { if (!open && !props.busy()) dismiss(); }}>
    <View class="flex-row items-center justify-between">
      <Text class={"font-semibold text-xl " + ink}>{sheet() === "sort" ? "配置排序" : sheet() === "edit" ? "编辑配置" : sheet() === "custom" ? "自定义配置" : "从链接导入"}</Text>
      <Button accessibilityLabel="关闭" disabled={props.busy()} class={button} onPress={dismiss}><Text class={"text-xl " + muted}>×</Text></Button>
    </View>
    {sheet() === "sort" ? <Scroll scrollbar={platform.desktop} class="max-h-[400px]" contentClass="gap-1">{ordered().map((p,index) => <View class="flex-row items-center gap-2 min-h-12"><Text class={"flex-1 " + ink}>{p.name}</Text>{heading("上移 " + p.name,"↑",()=>move(index,-1),index===0)}{heading("下移 " + p.name,"↓",()=>move(index,1),index===ordered().length-1)}</View>)}</Scroll> :
      <View class="gap-3">
        <Text class={"text-sm " + muted}>名称</Text>
        <Input accessibilityLabel="名称" class={field} value={name()} placeholder={sheet()==="link"?"可选":"配置名称"} onChange={({value})=>name.set(value)}/>
        {sheet()==="link" || (sheet()==="edit" && !!editing()?.subscription) ? <View class="gap-2">
          <Text class={"text-sm " + muted}>链接</Text>
          <View class="flex-row items-center gap-2"><Input class={field+" flex-1"} accessibilityLabel="订阅链接" autoComplete="off" autoCapitalize="none" autoCorrect={false} masked={!reveal()} value={url()} placeholder="https://…" onChange={({value})=>url.set(value)}/>
            {heading(reveal()?"隐藏链接":"显示链接",reveal()?"◉":"◎",()=>reveal.set(!reveal()))}
          </View>
        </View> : null}
        {sheet()==="custom" ? <Input scrollbar={platform.desktop} multiline class={field+" min-h-[130px]"} value={yaml()} onChange={({value})=>yaml.set(value)}/> : null}
      </View>}
    <Button class={button+" "+fill} disabled={props.busy()} onPress={async () => {
      if (sheet()==="sort") {
        if (await props.mutate("profile-reorder",{ids:ordered().map(p=>p.id)},"已保存顺序") !== undefined) dismiss();
        return;
      }
      await save(props);
    }}><Text class={"font-semibold "+fillInk}>{sheet()==="link"?"导入":"保存"}</Text></Button>
  </FloatingDialog>;
}
export function ProfilesPage(props: ProfileProps) {
  const width=signal(0);
  return <View class="flex-1 min-h-0 min-w-0" onLayout={({bounds})=>width.set(bounds.size.width)}>
    <List testID="profiles-list" scrollbar={platform.desktop} class="flex-1 min-h-0" contentClass="px-3 pb-3 gap-2" contentStyle={{...pagePadding(0,12),paddingLeft:12,paddingRight:12,gap:8}} each={props.profiles()} keyExtractor={p=>p.id} estimatedItemSize={96} numColumns={Math.max(1,Math.floor((width()-24)/340))}
      empty={()=><View class="items-center justify-center flex-1 py-16 gap-4">
        <View class="w-28 h-28 rounded-[28px] corner-squircle items-center justify-center bg-accent"><Text class={"text-5xl "+accent}>▤</Text></View>
        <Text class={"text-lg font-semibold "+ink}>暂无配置</Text><Text class={"text-sm "+muted}>添加配置以开始使用</Text><AddMenu {...props} empty/>
      </View>}>
      {profile=><ProfileCard {...props} profile={profile}/>}
    </List>
    <ProfileSheet {...props}/>
  </View>;
}
