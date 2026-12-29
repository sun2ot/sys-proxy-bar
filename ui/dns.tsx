import { platform, Scroll, signal, Text, View } from "nsh";
import { FloatingDialog } from "./floating-dialog";
import { Button, Input } from "nsh/base";
import type { JSX } from "nsh/jsx-runtime";
import type { ToolProps } from "./tools";
import { pagePadding } from "./chrome";

type Policy=Record<string,string|string[]>;
type Field=string|boolean|string[]|Policy|null;
type Fields=Record<string,Field|Record<string,Field>>;
type Overrides={strategy:"inherit"|"enable"|"builtin"|"disable";appendSystemDns:boolean|null;dns:Fields};
type State={overrides:Overrides;effective:Fields;vpnRequired:boolean;ipv6Managed:boolean;systemServers:string[]};
type Choice={label:string;value:string|boolean|null};
type Editor={key:string;label:string;kind:"options"|"text"|"lines"|"policy";choices?:Choice[];placeholder?:string;fallback?:boolean};
const state=signal<State|null>(null);
const loading=signal(false);
const error=signal("");
const editor=signal<Editor|null>(null);
const draft=signal("");
const invalid=signal("");
const section="gap-1.5";
const card="bg-card rounded-[20px] overflow-hidden";
const row="min-h-14 px-4 py-2.5 flex-row gap-3 items-center";
const item="min-h-11 rounded-full items-center justify-center active:scale-[0.96] transition-transform duration-150 motion-reduce:transition-none";
const booleans:Choice[]=[{label:"随配置",value:null},{label:"启用",value:true},{label:"关闭",value:false}];
const strategies:Choice[]=[{label:"随配置",value:"inherit"},{label:"强制启用",value:"enable"},{label:"使用内置 DNS",value:"builtin"},{label:"关闭",value:"disable"}];
const opts=(...values:string[]):Choice[]=>[{label:"随配置",value:null},...values.map(value=>({label:value,value}))];
const presets=[
  {label:"国内 DNS",server:["223.5.5.5","119.29.29.29"],bootstrap:["223.5.5.5","119.29.29.29"]},
  {label:"Cloudflare DoH",server:["https://1.1.1.1/dns-query","https://1.0.0.1/dns-query"],bootstrap:["1.1.1.1","1.0.0.1"]},
  {label:"Google DoH",server:["https://dns.google/dns-query"],bootstrap:["8.8.8.8","8.8.4.4"]},
  {label:"Quad9 DoT",server:["tls://9.9.9.9","tls://149.112.112.112"],bootstrap:["9.9.9.9","149.112.112.112"]},
];
async function read(props:ToolProps) {
  if(loading())return;
  loading.set(true);error.set("");
  try {
    const value=await props.command<State>("dns-read");
    if(!value.overrides||!value.effective)throw new Error("DNS 设置读取失败");
    state.set(value);
  } catch (err) {
    error.set(err instanceof Error?err.message:String(err));
  } finally {loading.set(false);}
}
export async function openDns(props:ToolProps) {
  state.set(null);editor.set(null);props.go("dns");await read(props);
}
async function save(props:ToolProps, next:Overrides) {
  const result=await props.mutate("dns-save",next,"已应用 DNS 设置") as State|undefined;
  if(!result)return false;
  state.set(result);
  return true;
}
function showValue(value:Field|Record<string,Field>|undefined):string {
  if(value===null||value===undefined)return "随配置";
  if(typeof value==="boolean")return value?"启用":"关闭";
  if(Array.isArray(value))return value.length?value.join("，"):"空列表";
  if(typeof value==="object")return Object.keys(value).length+" 项";
  return value||"关闭";
}
function valueFor(field:Editor):Field|null {
  const current=state()!.overrides;
  if(field.key==="strategy")return current.strategy;
  if(field.key==="appendSystemDns")return current.appendSystemDns;
  if(field.fallback)return ((current.dns["fallback-filter"]??{}) as Record<string,Field>)[field.key]??null;
  return current.dns[field.key] as Field??null;
}
function effectiveFor(field:Editor) {
  const current=state()!.effective;
  if(field.fallback)return ((current["fallback-filter"]??{}) as Record<string,Field>)[field.key];
  return current[field.key];
}
function openField(field:Editor) {
  const value=valueFor(field);
  invalid.set("");
  draft.set(value==null?"":Array.isArray(value)?value.join("\n"):typeof value==="object"?Object.entries(value).map(([key,entry])=>key+" => "+(Array.isArray(entry)?entry.join(", "):entry)).join("\n"):String(value));
  editor.set(field);
}
function Section(props:{title:string;children:JSX.Element}) {
  return <View class={section}><Text class="text-xs text-primary font-semibold px-4">{props.title}</Text><View class={card}>{props.children}</View></View>;
}
function Entry(props:{field:Editor;disabled:boolean}) {
  const value=()=>valueFor(props.field);
  const effective=()=>effectiveFor(props.field);
  const summary=()=>props.field.choices?.find(choice=>choice.value===value())?.label??showValue(value());
  return <Button accessibilityLabel={props.field.label} disabled={props.disabled} onPress={()=>openField(props.field)} class={row+" active:bg-muted"}>
    <View class="flex-1 min-w-0 gap-1">
      <Text class="text-base text-foreground">{props.field.label}</Text>
      <Text class="text-xs text-muted-foreground" style={{numberOfLines:2}}>{summary()}{value()===null&&effective()!==undefined?" · "+showValue(effective()):""}</Text>
    </View><Text class="text-lg text-muted-foreground">›</Text>
  </Button>;
}
function EditorSheet(props:ToolProps) {
  async function apply(value:Field) {
    const current=state()?.overrides;
    const field=editor();
    if(!current||!field)return;
    const next:Overrides={...current,dns:{...current.dns}};
    if(field.key==="strategy")next.strategy=value as Overrides["strategy"];
    else if(field.key==="appendSystemDns")next.appendSystemDns=value as boolean|null;
    else if(field.fallback)next.dns["fallback-filter"]={...current.dns["fallback-filter"] as Record<string,Field>,[field.key]:value};
    else next.dns[field.key]=value;
    if(await save(props,next))editor.set(null);
  }
  function submit() {
    const field=editor();
    if(!field)return;
    const lines=draft().split(/\r?\n/).map(line=>line.trim()).filter(Boolean);
    if(field.kind==="policy") {
      const values:Policy={};
      for(const line of lines) {
        const [key,...rest]=line.split("=>");
        const servers=rest.join("=>").split(",").map(v=>v.trim()).filter(Boolean);
        if(!key.trim()||!servers.length){invalid.set("每行使用 域名 => 服务器[, 服务器]");return;}
        values[key.trim()]=servers.length===1?servers[0]:servers;
      }
      void apply(values);return;
    }
    void apply(field.kind==="lines"?lines:draft().trim());
  }
  return <FloatingDialog open={editor()!==null} accessibilityLabel={editor()?.label} closeOnEscape={!props.busy()} closeOnBackdropPress={!props.busy()} onOpenChange={({open})=>{if(!open&&!props.busy())editor.set(null);}} contentClass="px-5 pt-5 pb-6 gap-3">
    <Text class="font-semibold text-xl text-foreground">{editor()?.label}</Text>
    {editor()?.kind==="options"?<Scroll scrollbar={platform.desktop} class="max-h-[340px]" contentClass="gap-1">
      {editor()?.choices?.map(choice=><Button accessibilityLabel={choice.label} disabled={props.busy()} class={"min-h-12 rounded-xl px-3 flex-row items-center justify-between "+(valueFor(editor()!)===choice.value?"bg-accent":"")} onPress={()=>void apply(choice.value)}><Text class="text-base text-foreground">{choice.label}</Text>{valueFor(editor()!)===choice.value?<Text class="text-primary">✓</Text>:null}</Button>)}
    </Scroll>:<View class="gap-2"><Input accessibilityLabel="DNS 设置值" scrollbar={platform.desktop} multiline={editor()?.kind!=="text"} class={"min-h-12 bg-muted rounded-xl text-foreground px-3 py-3 "+(editor()?.kind!=="text"?"min-h-[148px]":"")} placeholder={editor()?.placeholder??(editor()?.kind==="policy"?"example.com => https://1.1.1.1/dns-query":"每行一个项目")} value={draft()} onChange={({value})=>{draft.set(value);invalid.set("");}}/>{invalid()?<Text class="text-sm text-destructive">{invalid()}</Text>:null}
      <View class="flex-row gap-2"><Button accessibilityLabel="随配置" disabled={props.busy()} class={item+" flex-1 bg-muted"} onPress={()=>void apply(null)}><Text class="text-foreground">随配置</Text></Button><Button disabled={props.busy()} class={item+" flex-1 bg-primary"} onPress={submit}><Text class="text-primary-foreground font-semibold">保存</Text></Button></View>
    </View>}
  </FloatingDialog>;
}
export function DnsPage(props:ToolProps) {
  const disabled=()=>props.busy();
  const entry=(key:string,label:string,kind:Editor["kind"],choices?:Choice[],placeholder?:string,fallback=false,locked=false)=><Entry disabled={disabled()||locked} field={{key,label,kind,choices,placeholder,fallback}}/>;
  async function preset(server:string[],bootstrap:string[]) {
    const current=state()?.overrides;
    if(!current)return;
    await save(props,{...current,strategy:"enable",dns:{...current.dns,nameserver:server,"default-nameserver":bootstrap}});
  }
  return <View class="flex-1 min-h-0">
    <Scroll scrollbar={platform.desktop} testID="dns-settings-scroll" class="flex-1 min-h-0" contentStyle={{...pagePadding(0,24),paddingLeft:12,paddingRight:12,gap:16}}>
      {state()?<>
        <Section title="DNS 快速设置"><View class="p-3 gap-3">
          <View class="flex-row gap-2 flex-wrap">
            {presets.map(value=><Button accessibilityLabel={value.label} disabled={disabled()} class={item+" bg-muted min-w-[126px] flex-1 px-3"} onPress={()=>void preset(value.server,value.bootstrap)}><Text class="text-sm text-foreground">{value.label}</Text></Button>)}
          </View>
          <Button accessibilityLabel="还原 DNS 覆写" disabled={disabled()} class={item+" bg-muted"} onPress={()=>void save(props,{strategy:"inherit",appendSystemDns:null,dns:{}})}><Text class="text-primary">还原 DNS 覆写</Text></Button>
        </View></Section>
        <Section title="覆写策略">
          {entry("strategy","DNS 策略","options",strategies)}
          {state()!.vpnRequired?<Text class="px-4 pb-3 text-xs text-muted-foreground">VPN/TUN 强制 DNS 劫持</Text>:null}
          {entry("prefer-h3","优先 HTTP/3","options",booleans)}
          {entry("listen","DNS 监听","text",undefined,"127.0.0.1:1053")}
          {entry("appendSystemDns","追加系统 DNS","options",booleans)}
          {state()!.overrides.appendSystemDns===true&&state()!.systemServers.length?<Text class="px-4 pb-2 text-xs text-muted-foreground">{state()!.systemServers.join("，")}</Text>:null}
          {entry("ipv6","DNS AAAA 查询","options",booleans,undefined,false,state()!.ipv6Managed)}
          {state()!.ipv6Managed?<Text class="px-4 pb-2 text-xs text-muted-foreground">由网络设置管理</Text>:null}
          {entry("use-hosts","使用 Hosts","options",booleans)}
          {entry("use-system-hosts","使用系统 Hosts","options",booleans)}
          {entry("enhanced-mode","增强模式","options",[{label:"随配置",value:null},{label:"Normal",value:"normal"},{label:"Fake IP",value:"fake-ip"},{label:"Redir Host",value:"redir-host"}])}
          {entry("respect-rules","遵循代理规则","options",booleans)}
        </Section>
        <Section title="域名解析服务器">
          {entry("nameserver","主 DNS 服务器","lines")}
          {entry("fallback","备用 DNS 服务器","lines")}
          {entry("default-nameserver","引导 DNS 服务器","lines")}
          {entry("proxy-server-nameserver","代理节点 DNS","lines")}
          {entry("direct-nameserver","直连 DNS","lines")}
          {entry("direct-nameserver-follow-policy","直连 DNS 遵循策略","options",booleans)}
          {entry("nameserver-policy","域名解析策略","policy")}
          {entry("proxy-server-nameserver-policy","代理节点解析策略","policy")}
        </Section>
        <Section title="Fake IP">
          {entry("fake-ip-range","Fake IP 地址范围","text",undefined,"198.18.0.1/16")}
          {entry("fake-ip-range6","Fake IPv6 地址范围","text",undefined,"fc00::/18")}
          {entry("fake-ip-filter-mode","Fake IP 过滤模式","options",opts("blacklist","whitelist","rule"))}
          {entry("fake-ip-filter","Fake IP 过滤列表","lines")}
        </Section>
        <Section title="备用 DNS 过滤">
          {entry("geoip","GeoIP 过滤","options",booleans,undefined,true)}
          {entry("geoip-code","GeoIP 国家或地区","text",undefined,"CN",true)}
          {entry("domain","域名过滤","lines",undefined,"每行一个域名",true)}
          {entry("ipcidr","IP CIDR 过滤","lines",undefined,"每行一个 CIDR",true)}
          {entry("geosite","GeoSite 过滤","lines",undefined,"每行一个 GeoSite",true)}
        </Section>
      </>:<View class="py-6 items-center gap-3"><Text class="text-muted-foreground">{loading()?"正在读取 DNS":error()||"DNS 设置未载入"}</Text><Button accessibilityLabel="重新读取 DNS" class={item+" bg-muted px-5"} disabled={loading()} onPress={()=>void read(props)}><Text class="text-primary">重新读取</Text></Button></View>}
    </Scroll><EditorSheet {...props}/>
  </View>;
}
