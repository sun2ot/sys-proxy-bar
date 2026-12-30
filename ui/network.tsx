import { platform, Scroll, signal, Text, View } from "nsh";
import { FloatingDialog } from "./floating-dialog";
import { Button, Input, Switch } from "nsh/base";
import type { JSX } from "nsh/jsx-runtime";
import type { ToolProps } from "./tools";
import { pagePadding } from "./chrome";

type T = string | number | boolean | string[] | number[] | null;
type Settings = {
  vpnSystemProxy: boolean; bypassDomain: string[]; allowBypass: boolean;
  inet4Address: string; ipv6: boolean; coreIpv6:boolean|null; inet6Address: string; dnsHijacking: boolean;
  mtu: number; congestionController: string; bypassPrivateRoute: boolean;
  routeAddress: string[]; routeExcludeAddress: string[];
  pacMode: boolean; pacScript: string; interfaceNameMode: string; interfaceName: string;
  tunOverrides: Record<string,T>; disableKeepAlive: boolean|null;
  keepAliveIdle: number|null; keepAliveInterval: number|null; routingMark: number|null;
};
type Data = {settings:Settings;effectiveIpv6:boolean;vpnAddresses:{ipv4:string;ipv6:string;dns4:string;dns6:string};routeExcludes:string[]};
type Choice = {label:string;value:T};
type Editor = {title:string;key:keyof Settings| string;override?:boolean;value:T;kind:"text"|"lines"|"number"|"numbers"|"options";options?:Choice[];reset?:T;placeholder?:string;min?:number;max?:number};
const data=signal<Data|null>(null);
const editor=signal<Editor|null>(null);
const draft=signal("");
const invalid=signal("");
const android=platform.os==="android";
const linux=platform.os==="linux";
const windows=platform.os==="windows";
const row="min-h-14 px-4 py-2.5 flex-row items-center gap-3";
const field="min-h-12 rounded-xl bg-muted px-3 py-3 text-foreground";
const inherited="随配置";
const defaultPac='function FindProxyForURL(url, host) {\n  if (isPlainHostName(host)) return "DIRECT";\n  return "PROXY 127.0.0.1:%mixed-port%; SOCKS5 127.0.0.1:%mixed-port%; DIRECT";\n}\n';
export async function openNetwork(props:ToolProps) {
  editor.set(null);
  data.set(null);
  props.go("network");
  const value=await props.run(()=>props.command<Data>("network-read"));
  if(value?.settings) data.set(value);
}
async function save(props:ToolProps, changes:Record<string,unknown>) {
  const value=await props.mutate("network-save",changes,"已应用网络设置") as Data|undefined;
  if(value?.settings) {data.set(value);return true;}
  return false;
}
function Section(props:{title?:string;children:JSX.Element}) {
  return <View class="gap-1.5">{props.title?<Text class="text-xs text-primary font-semibold px-4">{props.title}</Text>:null}<View class="bg-card rounded-[20px] overflow-hidden">{props.children}</View></View>;
}
function Toggle(props:{label:string;value:boolean;change:(value:boolean)=>void;disabled?:boolean}) {
  return <View class={row}><Text class="flex-1 min-w-0 text-base text-foreground">{props.label}</Text><Switch accessibilityLabel={props.label} checked={props.value} disabled={props.disabled} onChange={({checked})=>props.change(checked)}
    trackClass="w-12 h-7 rounded-full bg-muted checked:bg-primary p-1" thumbClass="w-5 h-5 rounded-full bg-card checked:bg-primary-foreground checked:translate-x-5 transition-transform duration-200"/></View>;
}
function Entry(props:{label:string;summary?:string;action:()=>void;disabled?:boolean}) {
  return <Button accessibilityLabel={props.label} disabled={props.disabled} class={row+" active:bg-accent active:scale-[0.985] transition-transform duration-150 motion-reduce:transition-none"} onPress={props.action}><View class="flex-1 min-w-0 gap-1"><Text class="text-base text-foreground">{props.label}</Text>{props.summary?<Text class="text-sm text-muted-foreground" style={{numberOfLines:2}}>{props.summary}</Text>:null}</View><Text class="text-xl text-muted-foreground">›</Text></Button>;
}
function openField(value:Editor) {
  draft.set(Array.isArray(value.value)?value.value.join("\n"):value.value===null?"":String(value.value));
  invalid.set("");editor.set(value);
}
function describe(value:T, empty="默认") {
  if(value===null) return inherited;
  if(typeof value==="boolean")return value?"启用":"关闭";
  if(Array.isArray(value))return value.length?value.join(", "):"未设置";
  return String(value)||empty;
}
function EditField(props:ToolProps&{item:Editor;disabled?:boolean;summary?:string}) {
  return <Entry label={props.item.title} disabled={props.disabled} summary={props.summary??(props.item.kind==="options"?(props.item.options?.find(choice=>choice.value===props.item.value)?.label??describe(props.item.value)):describe(props.item.value))} action={()=>openField(props.item)}/>;
}
function EditorSheet(props:ToolProps) {
  const dismiss=()=>{editor.set(null);invalid.set("");};
  async function commit(value:T) {
    const active=editor();
    const current=data()?.settings;
    if(!active||!current)return;
    if(active.key==="interfaceNameMode"&&value==="custom"&&!current.interfaceName){openField({title:"接口名称",key:"interfaceName",value:"",kind:"text"});return;}
    const changes=active.key==="interfaceName"?{interfaceName:value,interfaceNameMode:"custom"}:active.override?{tunOverrides:{...current.tunOverrides,[active.key]:value}}:{[active.key]:value};
    if(await save(props,changes)) dismiss();
  }
  async function submit() {
    const active=editor();
    if(!active)return;
    const value=draft().trim();
    const lines=value.split(/\r?\n/).map(line=>line.trim()).filter(Boolean);
    if(active.kind==="number"||active.kind==="numbers") {
      const entries=active.kind==="number"?[value]:lines;
      if(entries.some(item=>!/^\d+$/.test(item)||Number(item)<(active.min??0)||Number(item)>(active.max??4294967295))) {invalid.set("请输入有效的数字");return;}
      await commit(active.kind==="number"?Number(value):entries.map(Number));return;
    }
    await commit(active.kind==="lines"?lines:value);
  }
  const action="flex-1 min-h-11 rounded-full justify-center items-center active:scale-[0.96] transition-transform duration-150 motion-reduce:transition-none";
  return <FloatingDialog open={editor()!==null} accessibilityLabel={editor()?.title} contentClass="px-5 pt-5 pb-6 gap-4" closeOnBackdropPress={!props.busy()} closeOnEscape={!props.busy()} onOpenChange={({open})=>{if(!open&&!props.busy())dismiss();}}>
    <Text class="text-xl font-semibold text-foreground">{editor()?.title??""}</Text>
    {editor()?.kind==="options"?<View class="gap-1">{editor()?.options?.map(choice=><Button accessibilityLabel={choice.label} class={"min-h-12 rounded-xl px-3 flex-row items-center justify-between "+(choice.value===editor()?.value?"bg-accent":"")} disabled={props.busy()} onPress={()=>void commit(choice.value)}><Text class="text-foreground text-base">{choice.label}</Text>{choice.value===editor()?.value?<Text class="text-primary text-lg">✓</Text>:null}</Button>)}</View>:<View class="gap-2"><Input accessibilityLabel="设置值" scrollbar={platform.desktop} multiline={editor()?.kind==="lines"||editor()?.kind==="numbers"||editor()?.key==="pacScript"} class={field+(editor()?.kind==="lines"||editor()?.kind==="numbers"||editor()?.key==="pacScript"?" min-h-[154px]":"")} value={draft()} placeholder={editor()?.placeholder??(editor()?.kind==="lines"||editor()?.kind==="numbers"?"每行一项":"")} onChange={({value})=>{draft.set(value);invalid.set("");}}/>{invalid()?<Text class="text-destructive text-sm">{invalid()}</Text>:null}</View>}
    <View class="flex-row gap-2">{editor()?.reset!==undefined?<Button class={action+" bg-muted"} disabled={props.busy()} onPress={()=>void commit(editor()!.reset!)}><Text class="text-foreground">重置</Text></Button>:null}<Button class={action+" bg-muted"} disabled={props.busy()} onPress={dismiss}><Text class="text-foreground">取消</Text></Button>{editor()?.kind!=="options"?<Button class={action+" bg-primary"} disabled={props.busy()} onPress={()=>void submit()}><Text class="text-primary-foreground font-semibold">保存</Text></Button>:null}</View>
  </FloatingDialog>;
}
const choices=(...items:string[]):Choice[]=>items.map(value=>({label:value,value}));
const overrideChoices:Choice[]=[{label:inherited,value:null},{label:"启用",value:true},{label:"关闭",value:false}];
type Key = keyof Settings;
function AndroidFields(props:ToolProps&{settings:Settings;details:Data}) {
  const disabled=()=>props.busy()||props.vpnConnected();
  const toggle=(key:Key,label:string)=><Toggle label={label} disabled={disabled()} value={Boolean(props.settings[key])} change={value=>void save(props,{[key]:value})}/>;
  const field=(item:Editor,summary?:string,isDisabled=false)=><EditField {...props} item={item} summary={summary} disabled={disabled()||isDisabled}/>;
  return <View class="gap-4">
    <Section><Toggle label="VPN" value={props.vpnConnected()} disabled={props.busy()} change={props.toggleVpn}/></Section>
    {props.vpnConnected()?<Text class="px-4 text-sm text-muted-foreground">断开 VPN 后可修改网络设置</Text>:null}
    <Section title="VPN"><View>
      {toggle("vpnSystemProxy","系统代理")}
      {field({title:"绕过域名",key:"bypassDomain",value:props.settings.bypassDomain,kind:"lines"},undefined,!props.settings.vpnSystemProxy)}
      {toggle("allowBypass","允许绕过 VPN")}
      {field({title:"IPv4 地址",key:"inet4Address",value:props.settings.inet4Address,kind:"text",reset:"",placeholder:"172.19.0.1/30"},props.details.vpnAddresses.ipv4)}
      {toggle("ipv6","IPv6")}
      {field({title:"IPv6 地址",key:"inet6Address",value:props.settings.inet6Address,kind:"text",reset:"",placeholder:"fdfe:dcba:9876::1/126"},props.details.vpnAddresses.ipv6,!props.settings.ipv6)}
      {toggle("dnsHijacking","DNS 劫持")}
    </View></Section>
    <Section title="TUN"><View>
      {field({title:"MTU",key:"mtu",value:props.settings.mtu,kind:"number",min:1280,max:65535,reset:1500})}
      {field({title:"拥塞控制",key:"congestionController",value:props.settings.congestionController,kind:"options",options:choices("cubic","reno","bbr")})}
      {toggle("bypassPrivateRoute","绕过私有网络")}
      {field({title:"路由地址",key:"routeAddress",value:props.settings.routeAddress,kind:"lines",reset:[]})}
      {field({title:"排除路由地址",key:"routeExcludeAddress",value:props.settings.routeExcludeAddress,kind:"lines",reset:[]})}
    </View></Section>
  </View>;
}
function DesktopFields(props:ToolProps&{settings:Settings;effectiveIpv6:boolean}) {
  const sysLocked=()=>props.busy()||props.systemProxy();
  const field=(item:Editor,disabled=props.busy())=><EditField {...props} item={item} disabled={disabled}/>;
  const override=(title:string,key:string,kind:Editor["kind"],opts?:Choice[],min?:number,max?:number)=>field({title,key,override:true,value:props.settings.tunOverrides[key]??null,kind,options:opts,min,max,reset:null});
  const options=(title:string,key:Key)=>field({title,key,value:props.settings[key] as T,kind:"options",options:overrideChoices});
  const number=(title:string,key:Key)=>field({title,key,value:props.settings[key] as T,kind:"number",reset:null});
  return <View class="gap-4">
    <Section title="系统"><View>
      <Toggle label="系统代理" value={props.systemProxy()} disabled={props.busy()} change={()=>props.toggleDesktop("proxy")}/>
      {props.systemProxy()?<Text class="px-4 py-2 text-xs text-muted-foreground">关闭系统代理后可修改 PAC 和绕过域名</Text>:null}
      <Toggle label="PAC 模式" value={props.settings.pacMode} disabled={sysLocked()} change={value=>void save(props,{pacMode:value})}/>
      {props.settings.pacMode?field({title:"PAC 脚本",key:"pacScript",value:props.settings.pacScript,kind:"text",reset:defaultPac},sysLocked()):field({title:"绕过域名",key:"bypassDomain",value:props.settings.bypassDomain,kind:"lines"},sysLocked())}
      {windows?<Entry label="UWP 回环豁免" disabled={props.busy()} action={()=>void openLoopback(props)}/>:null}
    </View></Section>
    <Section title="选项"><View>
      <EditField {...props} item={{title:"IPv6",key:"coreIpv6",value:props.settings.coreIpv6,kind:"options",options:overrideChoices}} summary={props.settings.coreIpv6===null?inherited+" · "+(props.effectiveIpv6?"启用":"关闭"):undefined} disabled={props.busy()}/>
      <Toggle label="TUN" value={props.tun()} disabled={props.busy()} change={()=>props.toggleDesktop("tun")}/>
      {field({title:"接口名称模式",key:"interfaceNameMode",value:props.settings.interfaceNameMode,kind:"options",options:[{label:"清除",value:"clear"},{label:"随配置",value:"follow"},{label:"自定义",value:"custom"}]})}
      {props.settings.interfaceNameMode==="custom"?field({title:"接口名称",key:"interfaceName",value:props.settings.interfaceName,kind:"text"}):null}
    </View></Section>
    <Section title="TUN"><View>
      {override("MTU","mtu","number",undefined,1280,65535)}
      {override("拥塞控制","congestion-controller","options",[{label:inherited,value:null},...choices("cubic","reno","bbr")])}
      {override("严格路由","strict-route","options",overrideChoices)}
      <Toggle label="绕过私有网络" value={props.settings.bypassPrivateRoute} disabled={props.busy()} change={value=>void save(props,{bypassPrivateRoute:value})}/>
      {override("路由地址","route-address","lines")}
      {override("排除路由地址","route-exclude-address","lines")}
      {override("DNS 劫持","dns-hijack","lines")}
      {override("UDP 超时（秒）","udp-timeout","number",undefined,1)}
      {override("禁用 ICMP 转发","disable-icmp-forwarding","options",overrideChoices)}
      {linux?<View>{override("包含接口","include-interface","lines")}{override("排除接口","exclude-interface","lines")}{override("包含 UID","include-uid","numbers")}{override("排除 UID","exclude-uid","numbers")}{override("排除源端口","exclude-src-port","numbers",undefined,1,65535)}{override("排除目标端口","exclude-dst-port","numbers",undefined,1,65535)}</View>:null}
    </View></Section>
    <Section title="出站"><View>{options("禁用 TCP Keep-Alive","disableKeepAlive")}{number("Keep-Alive 空闲时间（秒）","keepAliveIdle")}{number("Keep-Alive 间隔（秒）","keepAliveInterval")}{linux?number("路由标记","routingMark"):null}</View></Section>
  </View>;
}
const loopback=signal(false);
const packages=signal("");
const packageName=signal("");
async function openLoopback(props:ToolProps) {
  const value=await props.run(()=>props.command<{output:string}>("network-loopback-read"));
  if(value){packages.set(value.output);packageName.set("");loopback.set(true);}
}
function LoopbackSheet(props:ToolProps) {
  async function change(action:"add"|"remove") {
    if(!packageName().trim())return;
    const value=await props.run(()=>props.command<{output:string}>("network-loopback-change",{action,packageName:packageName().trim()}));
    if(value)packages.set(value.output);
  }
  return <FloatingDialog open={loopback()} accessibilityLabel="UWP 回环豁免" contentClass="p-4 gap-3" onOpenChange={({open})=>loopback.set(open)}>
    <Text class="text-xl text-foreground font-semibold">UWP 回环豁免</Text>
    <Scroll scrollbar={platform.desktop} class="max-h-[260px]" contentClass="gap-2"><Text class="text-sm text-muted-foreground">{packages()}</Text></Scroll>
    <Input accessibilityLabel="应用包系列名称" class={field} value={packageName()} placeholder="Package Family Name" onChange={({value})=>packageName.set(value)}/>
    <View class="flex-row gap-2">{(["add","remove"] as const).map(action=><Button disabled={props.busy()} class="flex-1 min-h-12 rounded-full bg-muted items-center justify-center" onPress={()=>void change(action)}><Text class="text-foreground">{action==="add"?"添加豁免":"删除豁免"}</Text></Button>)}</View>
  </FloatingDialog>;
}
export function NetworkPage(props:ToolProps) {
  return <View class="flex-1 min-h-0">
    <Scroll scrollbar={platform.desktop} testID="network-settings-scroll" class="flex-1 min-h-0" contentClass="px-3 pb-6 gap-4" contentStyle={{...pagePadding(0,24),paddingLeft:12,paddingRight:12,gap:16}}>
      <Section title="代理核心"><Toggle label="运行核心" value={props.running()} disabled={props.busy()||props.vpnConnected()||props.tun()||props.systemProxy()} change={value=>void props.mutate(value?"start":"stop")}/></Section>
      {data()?.settings?(android?<AndroidFields {...props} settings={data()!.settings} details={data()!}/>:<DesktopFields {...props} settings={data()!.settings} effectiveIpv6={data()!.effectiveIpv6}/>):<View class="gap-3"><Section><Toggle label={android?"VPN":"系统代理"} value={android?props.vpnConnected():props.systemProxy()} disabled={props.busy()} change={android?props.toggleVpn:()=>props.toggleDesktop("proxy")}/></Section><Button class="min-h-12 items-center justify-center" disabled={props.busy()} onPress={()=>void openNetwork(props)}><Text class="text-primary">{props.busy()?"正在读取设置":"重新读取设置"}</Text></Button></View>}
    </Scroll><EditorSheet {...props}/>{windows?<LoopbackSheet {...props}/>:null}
  </View>;
}
