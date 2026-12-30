import { Canvas, Clipboard, List, Scroll, computed, effect, host, platform, signal, Text, View, windowSize } from "nsh";
import { FloatingDialog } from "./floating-dialog";
import { palette } from "./theme";
import { pagePadding } from "./chrome";
import { popupMotion } from "./popup-motion";
import { LiquidMenu as Menu } from "./popup-content";
import { AlertDialog, Button, Input, MenuItem } from "nsh/base";
import type { JSX } from "nsh/jsx-runtime";

type Metadata = {
  host?: string; destinationIP?: string; destinationPort?: string | number;
  sourceIP?: string; sourcePort?: string | number; network?: string; type?: string;
  process?: string; processPath?: string; uid?: number; dnsMode?: string;
  destinationGeoIP?: string[]; destinationIPASN?: string; remoteDestination?: string;
  inboundIP?: string; inboundPort?: string | number; inboundName?: string; specialProxy?: string; specialRules?: string;
};
export type Connection = {
  id: string; metadata?: Metadata; rule?: string; rulePayload?: string; chains?: string[];
  upload?: number; download?: number; start?: string;
};
export type LogRecord = { text?: string; type?: string | null; time?: string | null; source?: string | null; message?: string | null };
type ObservedConnection = {
  connection: Connection; firstSeen: number; lastSeen: number; endedObserved?: number;
  up?: number; down?: number;
};
type Props = {
  busy: () => boolean;
  mutate: (name: string, params?: Record<string, unknown>, success?: string) => Promise<unknown>;
  onNotice: (text: string) => void;
  command: <T>(name: string, params?: Record<string, unknown>) => Promise<T>;
};
const HISTORY_LIMIT = 1000;
const observed = signal<ObservedConnection[]>([]);

// The official controller reports currently open trackers only. Keep a bounded
// in-memory history of observed trackers, never invent a missed event or exact
// close time. UUID, not destination, identifies a connection.
export function recordConnections(connections: Connection[], at = Date.now()) {
  const previousRecords = observed();
  if (!connections.length && previousRecords.every(record=>record.endedObserved!=null)) return;
  const old = new Map(previousRecords.map(r => [r.connection.id, r]));
  const current = new Set(connections.map(c => c.id));
  const live = connections.map(c => {
    const previous = old.get(c.id);
    const seconds = previous && !previous.endedObserved ? (at - previous.lastSeen) / 1000 : 0;
    const rate = (key: "upload" | "download") => {
      const before = previous?.connection[key], now = c[key];
      if (seconds <= 0 || before == null || now == null || now < before) return undefined;
      return (now - before) / seconds;
    };
    return {
      connection: c, firstSeen: previous?.firstSeen ?? at, lastSeen: at,
      up: rate("upload"), down: rate("download"),
    };
  });
  const closed = previousRecords.filter(r => !current.has(r.connection.id))
    .map(r => r.endedObserved != null ? r : {...r, endedObserved: at, up: undefined, down: undefined})
    .sort((a,b) => b.endedObserved! - a.endedObserved! || connectionTime(b) - connectionTime(a))
    .slice(0, Math.max(0,HISTORY_LIMIT - live.length));
  observed.set([...live, ...closed]);
}

const ink = "text-foreground";
const muted = "text-muted-foreground";
const accent = "text-primary";
const card = "bg-card rounded-[16px] overflow-hidden";
const row = "flex-row items-center gap-3 min-w-0 w-full";
const popup = "rounded-[24px] corner-squircle p-2 bg-card min-w-[180px]";
const sheet = "p-4 gap-3";
const buttonStyle = "min-h-11 rounded-full px-3 items-center justify-center shrink-0 active:opacity-70";

function bytes(value?: number) {
  if (value == null) return "—";
  const order = Math.min(4, Math.max(0, Math.floor(Math.log(Math.max(1,value))/Math.log(1024))));
  return (value / 1024 ** order).toFixed(order ? 1 : 0) + " " + ["B","KB","MB","GB","TB"][order];
}
function rate(value?: number) {
  return value == null ? "—" : bytes(value) + "/s";
}
function time(value?: string | number | null, full = false) {
  if (value == null) return "";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return String(value);
  const pad=(part:number)=>String(part).padStart(2,"0");
  const clock=[date.getHours(),date.getMinutes(),date.getSeconds()].map(pad).join(":");
  return full ? [date.getFullYear(),pad(date.getMonth()+1),pad(date.getDate())].join("-")+" "+clock : clock;
}
function connectionTime(record:ObservedConnection) {
  return Date.parse(record.connection.start??"")||record.firstSeen;
}
function endpoint(address?: string, port?: string | number) {
  return address ? (port ? (address.includes(":") ? "["+address+"]" : address) + ":" + port : address) : "";
}
function title(c: Connection) {
  return c.metadata?.host || endpoint(c.metadata?.destinationIP,c.metadata?.destinationPort) || "未知目标";
}
function rule(c: Connection) {
  return [c.rule, c.rulePayload].filter(Boolean).join(", ");
}
function process(c: Connection) {
  return c.metadata?.process || c.metadata?.processPath || "";
}
function summary(r: ObservedConnection) {
  const c = r.connection, m = c.metadata;
  return [
    ["主机", m?.host], ["进程", process(c)], ["来源", endpoint(m?.sourceIP,m?.sourcePort)],
    ["目标", endpoint(m?.destinationIP,m?.destinationPort)], ["规则",rule(c)],
    ["代理路径", [...(c.chains ?? [])].reverse().join(" → ")],
    ["网络",m?.network], ["类型",m?.type], ["创建时间",c.start],
    ["最近观测",time(r.lastSeen,true)], ["结束已检测",r.endedObserved != null ? time(r.endedObserved,true) : ""],
    ["上传",bytes(c.upload)], ["下载",bytes(c.download)], ["连接 ID",c.id],
  ].filter(entry => entry[1]).map(entry => entry.join("：")).join("\n");
}
async function copy(props: Props, value: string, label = "已复制") {
  const result = await Clipboard.writeText(value);
  props.onNotice(result === "failed" ? "复制失败" : label);
}
function Chip(props: {text: string; tone?: "error" | "warning" | "accent"}) {
  const color = props.tone === "error" ? "bg-red-100 text-red-800 dark:bg-red-950 dark:text-red-200" :
    props.tone === "warning" ? "bg-amber-100 text-amber-900 dark:bg-amber-950 dark:text-amber-200" :
    props.tone === "accent" ? "bg-accent text-primary" : "bg-muted text-muted-foreground";
  const parts = color.split(" ");
  return <View class={"rounded-md px-1.5 py-0.5 shrink-0 " + parts.filter(p => p.includes("bg-")).join(" ")}><Text class={"text-xs font-medium " + parts.filter(p => p.includes("text-")).join(" ")}>{props.text}</Text></View>;
}
function Glyph(props:{name:string; highlighted?:boolean}) {
  return <Canvas style={{width:20,height:20}} draw={(cx,size)=>{
    cx.scale(size.width/20,size.height/20);
    const colors=palette();
    cx.strokeStyle=props.highlighted?colors.primary:colors.ink;
    cx.fillStyle=cx.strokeStyle;cx.lineWidth=1.6;cx.lineCap="round";cx.lineJoin="round";
    const line=(points:number[][])=>{cx.beginPath();points.forEach(([x,y],i)=>i?cx.lineTo(x,y):cx.moveTo(x,y));cx.stroke();};
    if(props.name==="⋯"){for(const x of [4,10,16]){cx.beginPath();cx.arc(x,10,1.4,0,Math.PI*2);cx.fill();}return;}
    if(props.name==="Ⅱ"){line([[6,4],[6,16]]);line([[14,4],[14,16]]);return;}
    if(props.name==="▶"){cx.beginPath();cx.moveTo(6,3);cx.lineTo(16,10);cx.lineTo(6,17);cx.closePath();cx.fill();return;}
    if(props.name==="×"){line([[5,5],[15,15]]);line([[15,5],[5,15]]);return;}
    cx.beginPath();cx.roundRect(6,5,10,12,2);cx.stroke();line([[12,2],[4,2],[3,3],[3,12]]);
  }}/>;
}
function Tool(props: {label:string; text:string; action?:()=>void; selected?:boolean; disabled?:boolean}) {
  return <Button class={buttonStyle + (props.selected?" bg-accent":"")} accessibilityLabel={props.label} selected={props.selected} disabled={props.disabled} onPress={props.action}>
    {["⋯","Ⅱ","▶","×"].includes(props.text)?<Glyph name={props.text} highlighted={props.selected}/>:<Text class={"text-sm font-medium " + (props.selected ? accent : ink)}>{props.text}</Text>}
  </Button>;
}
function Choice(props: {label:string; action:()=>void; selected?:boolean; disabled?:boolean}) {
  return <MenuItem accessibilityLabel={props.label} disabled={props.disabled} onSelect={props.action} class="min-h-11 px-3 rounded-xl active:bg-muted flex-row items-center gap-2">
    <Text class={"flex-1 text-sm " + ink}>{props.label}</Text>{props.selected ? <Text class={accent}>✓</Text> : null}
  </MenuItem>;
}
function Search(props:{value:()=>string; onChange:(value:string)=>void; placeholder:string}) {
  return <Input testID="page-search" accessibilityLabel={props.placeholder} class="flex-1 min-w-0 h-11 rounded-xl bg-muted px-3 text-sm text-foreground" placeholder={props.placeholder} value={props.value()} onChange={({value})=>props.onChange(value)}/>;
}
function Section(props:{title:string; children:JSX.Element}) {
  return <View class="gap-1.5"><Text class={"text-xs font-medium px-2 " + muted}>{props.title}</Text><View class={card}>{props.children}</View></View>;
}
function Details(props: {entries: [string,string][]; onCopy?: (value:string)=>void}) {
  return <View >{props.entries.filter(([,value])=>value).map(([label,value])=>
    <View class="flex-row min-h-11 items-start gap-3 px-3 py-3 min-w-0">
      <Text class={"text-sm w-[90px] shrink-0 " + muted}>{label}</Text>
      <View class="flex-1 min-w-0" selectable><Text class={"text-sm " + ink}>{value}</Text></View>
      {props.onCopy ? <Button accessibilityLabel={"复制字段 "+label} onPress={()=>props.onCopy?.(value)} class="w-10 items-center justify-center min-h-10 shrink-0"><Glyph name="copy" highlighted/></Button> : null}
    </View>)}</View>;
}
function Rail(props:{entries:{kind:string;title:string;at?:string;note?:string}[]}) {
  return <View class="px-3">{props.entries.map((entry,index)=><View class="flex-row min-h-[62px] gap-3">
    <View class="w-6 items-center shrink-0">
      <View class={"w-px h-4 " +(index ? "bg-border":"")}/>
      <View class={"rounded-full w-3 h-3 border-2 "+(index===props.entries.length-1?"bg-primary border-primary":"border-border bg-card")}/>
      <View class={"w-px flex-1 " +(index===props.entries.length-1?"":"bg-border")}/>
    </View>
    <View class="flex-1 min-w-0 py-2 gap-1"><View class="flex-row gap-2 items-center">
      <Text class={"flex-1 min-w-0 text-sm font-medium "+ink}>{entry.title}</Text>
      {entry.at?<Text class={"text-xs shrink-0 "+muted}>{entry.at}</Text>:null}
      </View>
      <Text class={"text-xs "+muted}>{entry.kind}{entry.note ? " · "+entry.note : ""}</Text>
    </View>
  </View>)}</View>;
}
function DetailTitle(props:{label:string; close:()=>void}) {
  return <View class={row}><Text class={"text-lg font-semibold flex-1 min-w-0 "+ink}>{props.label}</Text><Tool label="关闭详情" text="×" action={props.close}/></View>;
}
function ConnectionDetail(props:Props&{record:()=>ObservedConnection; close:()=>void; tab:ReturnType<typeof signal<"info"|"timeline">>}) {
  const tab=props.tab;
  const record=props.record, c=()=>record().connection, m=()=>c().metadata;
  const traffic=()=>[{label:"上传",total:c().upload,rate:record().up},{label:"下载",total:c().download,rate:record().down}];
  const route=()=>[
    ...(process(c()) ? [{kind:"应用",title:process(c())}] : []),
    ...(rule(c()) ? [{kind:"规则",title:rule(c())}] : []),
    ...[...(c().chains ?? [])].reverse().map((name,i,all)=>({kind:i===all.length-1?"出口节点":"代理组",title:name})),
  ];
  const timeline=()=>[
    ...(c().start ? [{kind:"核心创建时间",title:"创建连接",at:time(c().start),note:time(c().start,true)}] : []),
    {kind:"控制器观测",title:"发现连接",at:time(record().firstSeen)},
    ...route(),
    {kind:"控制器观测",title:record().endedObserved != null?"已检测到关闭":"活动连接",at:time(record().endedObserved ?? record().lastSeen),
      note:record().endedObserved != null?"检测时刻，非精确关闭时刻":"最近观测"},
  ];
  return <View class="flex-1 min-h-0 gap-3">
    <DetailTitle label="连接详情" close={props.close}/>
    <View class="gap-1 px-1"><Text class={"text-lg font-semibold "+ink} style={{numberOfLines:2}}>{title(c())}</Text>
      <View class="flex-row flex-wrap items-center gap-1"><Chip text={record().endedObserved != null?"已关闭":"活动"} tone={record().endedObserved != null?undefined:"accent"}/>{m()?.network?<Chip text={m()!.network!.toUpperCase()}/>:null}{m()?.type?<Chip text={m()!.type!}/>:null}</View>
    </View>
    <View class="flex-row flex-wrap gap-1"><Tool label="复制主机" text="复制主机" disabled={!m()?.host} action={()=>void copy(props,m()!.host!,"已复制主机")}/>
      <Tool label="复制摘要" text="复制摘要" action={()=>void copy(props,summary(record()),"已复制摘要")}/>
      <Tool label="复制目标地址" text="复制地址" disabled={!m()?.destinationIP} action={()=>void copy(props,endpoint(m()?.destinationIP,m()?.destinationPort),"已复制目标地址")}/>
    </View>
    <View class="bg-muted rounded-xl flex-row p-1 gap-1">
      <Button selected={tab()==="info"} onPress={()=>tab.set("info")} class={"flex-1 min-h-10 rounded-lg items-center justify-center "+(tab()==="info"?"bg-card":"")}><Text class={ink}>信息</Text></Button>
      <Button selected={tab()==="timeline"} onPress={()=>tab.set("timeline")} class={"flex-1 min-h-10 rounded-lg items-center justify-center "+(tab()==="timeline"?"bg-card":"")}><Text class={ink}>时间线</Text></Button>
    </View>
    <Scroll testID="connection-detail" scrollbar={platform.desktop} class="flex-1 min-h-0" contentClass="gap-3 pb-4">
      {tab()==="timeline" ? <Section title="连接时间线"><Rail entries={timeline()}/></Section> :
      <View class="gap-3">
        {route().length ? <Section title="连接路径"><Rail entries={route()}/></Section> : null}
        <Section title="流量"><View class="flex-row gap-2 p-3">
          {traffic().map(t=><View class="flex-1 min-w-0 rounded-xl bg-muted p-3 gap-1"><Text class={"text-xs "+muted}>{t.label}</Text><Text class={"text-base font-semibold "+ink}>{bytes(t.total)}</Text>{t.rate!=null?<Text class={"text-xs "+accent}>{bytes(t.rate)}/s</Text>:null}</View>)}
        </View></Section>
        <Section title="地址"><Details onCopy={value=>void copy(props,value)} entries={[
          ["来源",endpoint(m()?.sourceIP,m()?.sourcePort)],["目标",endpoint(m()?.destinationIP,m()?.destinationPort)],
          ["主机",m()?.host??""],["远程目标",m()?.remoteDestination??""],["国家/地区",m()?.destinationGeoIP?.join(" ")??""],
          ["ASN",m()?.destinationIPASN??""],["入站",m()?.inboundName??""],["入站地址",endpoint(m()?.inboundIP,m()?.inboundPort)],
        ]}/></Section>
        <Section title="详细信息"><Details entries={[
          ["进程",process(c())],["UID",m()?.uid ? String(m()?.uid):""],["网络",m()?.network??""],["类型",m()?.type??""],
          ["DNS 模式",m()?.dnsMode??""],["特殊代理",m()?.specialProxy??""],["特殊规则",m()?.specialRules??""],
          ["创建时间",c().start?time(c().start,true):""],["最近观测",time(record().lastSeen,true)],
          ["结束已检测",record().endedObserved!=null?time(record().endedObserved,true):""],["连接 ID",c().id],
        ]}/></Section>
      </View>}
    </Scroll>
    {record().endedObserved==null?<Button disabled={props.busy()} class="min-h-11 rounded-xl bg-muted items-center justify-center" onPress={()=>void props.mutate("connection-close",{id:c().id})}><Text class="text-red-700 dark:text-red-300 font-medium">关闭连接</Text></Button>:null}
  </View>;
}
const statuses = ["全部","活动","已关闭"] as const;
type SortColumn = "time" | "target" | "upload" | "uploadSpeed" | "download" | "downloadSpeed";
type SortDirection = "asc" | "desc";
type SortState = {column: SortColumn; direction: SortDirection};
const columnWidths: Record<SortColumn,string> = {
  time:"w-[70px] shrink-0",
  upload:"w-[88px] shrink-0",uploadSpeed:"w-[88px] shrink-0",
  download:"w-[88px] shrink-0",downloadSpeed:"w-[88px] shrink-0",
  target:"flex-1 min-w-[170px]",
};

function SortArrows(props: {active: boolean; direction: SortDirection}) {
  return <Canvas style={{width:12,height:18}} draw={(cx,size)=>{
    cx.scale(size.width/12,size.height/18);
    const colors=palette();
    const triangle=(y:number,up:boolean,selected:boolean)=>{
      cx.fillStyle=selected?colors.primary:colors.muted;
      cx.beginPath();
      if(up){cx.moveTo(6,y);cx.lineTo(1.5,y+5);cx.lineTo(10.5,y+5);}
      else {cx.moveTo(1.5,y);cx.lineTo(10.5,y);cx.lineTo(6,y+5);}
      cx.closePath();cx.fill();
    };
    triangle(1,true,props.active&&props.direction==="asc");
    triangle(12,false,props.active&&props.direction==="desc");
  }}/>
}
function SortHeader(props: {column: SortColumn; label: string; sort: () => SortState; onPress: (column: SortColumn) => void}) {
  const active=()=>props.sort().column===props.column;
  const direction=()=>active()?props.sort().direction:"desc" as SortDirection;
  const next=()=>active()&&props.sort().direction==="desc"?"asc":"desc";
  return <Button testID={"connection-sort-"+props.column} accessibilityLabel={`按${props.label}${next()==="asc"?"升序":"降序"}排列`} selected={active()}
    class={columnWidths[props.column]+" min-h-10 relative rounded-lg px-4 items-center justify-center active:bg-card"} onPress={()=>props.onPress(props.column)}>
    <Text testID={"connection-heading-"+props.column} class={"w-full text-center text-xs font-semibold min-w-0 "+(active()?accent:muted)} adjustsFontSizeToFit minimumFontScale={.65} style={{numberOfLines:1}}>{props.label}</Text>
    <View class="absolute right-1 top-0 bottom-0 justify-center" style={{pointerEvents:"none"}}><SortArrows active={active()} direction={direction()}/></View>
  </Button>;
}
function ConnectionHeader(props: {sort: () => SortState; onSort: (column: SortColumn) => void}) {
  return <View testID="connection-header" class="min-w-[680px] flex-row items-center min-h-11 px-2 bg-muted rounded-xl">
    <SortHeader column="time" label="时间" sort={props.sort} onPress={props.onSort}/>
    <SortHeader column="upload" label="上传量" sort={props.sort} onPress={props.onSort}/>
    <SortHeader column="uploadSpeed" label="上传速度" sort={props.sort} onPress={props.onSort}/>
    <SortHeader column="download" label="下载量" sort={props.sort} onPress={props.onSort}/>
    <SortHeader column="downloadSpeed" label="下载速度" sort={props.sort} onPress={props.onSort}/>
    <SortHeader column="target" label="域名/IP" sort={props.sort} onPress={props.onSort}/>
    <View class="w-11 shrink-0"/>
  </View>;
}

const requestFilters={
  search:signal(""), status:signal<typeof statuses[number]>("全部"), sort:signal<SortState>({column:"time",direction:"desc"}),
  processFilter:signal(""), hiddenHost:signal("")
};
export function RequestsPage(props:Props&{active:()=>boolean}) {
  const {search,status,sort,processFilter,hiddenHost}=requestFilters;
  const selected=signal<ObservedConnection|null>(null);
  const detailOpen=signal(false);
  const detailTab=signal<"info"|"timeline">("info");
  const selectedRecord=computed(()=>observed().find(r=>r.connection.id===selected()?.connection.id)??selected());
  const follow=signal(true);
  const paused=signal<ObservedConnection[]>([]);
  const tableWidth=signal(0);
  effect(()=>{
    if(props.active())return;
    detailOpen.set(false);
    selected.set(null);
    detailTab.set("info");
    follow.set(true);
    paused.set([]);
  });
  const all=()=>follow()?observed():paused();
  const active=computed(()=>observed().filter(r=>r.endedObserved==null).length);
  const shown=computed(()=>{
    const term=search().trim().toLowerCase(), selectedStatus=status(), selectedProcess=processFilter(), excludedHost=hiddenHost();
    const current=sort(), direction=current.direction==="asc"?1:-1;
    return all().filter(r=>{
      const c=r.connection;
      if(selectedStatus==="活动" && r.endedObserved!=null || selectedStatus==="已关闭" && r.endedObserved==null) return false;
      if(selectedProcess && process(c)!==selectedProcess || excludedHost && title(c)===excludedHost) return false;
      return !term || [title(c),process(c),c.metadata?.destinationIP,rule(c),...(c.chains??[])].join(" ").toLowerCase().includes(term);
    }).sort((a,b)=>{
      if(current.column==="target")return direction*title(a.connection).localeCompare(title(b.connection),undefined,{numeric:true,sensitivity:"base"});
      if(current.column==="upload")return direction*((a.connection.upload??0)-(b.connection.upload??0));
      if(current.column==="uploadSpeed")return direction*((a.up??0)-(b.up??0));
      if(current.column==="download")return direction*((a.connection.download??0)-(b.connection.download??0));
      if(current.column==="downloadSpeed")return direction*((a.down??0)-(b.down??0));
      return direction*(connectionTime(a)-connectionTime(b));
    });
  });
  function changeSort(column: SortColumn) {
    const current=sort();
    sort.set({column,direction:current.column===column&&current.direction==="desc"?"asc":"desc"});
  }
  const split=()=>windowSize().width >= 980;
  async function closeAll(){
    const result=await AlertDialog.show({title:"关闭全部活动连接",description:"正在传输的数据可能中断。",actions:[{id:"cancel",label:"取消",role:"cancel"},{id:"close",label:"确认",role:"destructive"}]});
    if(result.action==="close")await props.mutate("connections-close");
  }
  return <View class="flex-1 min-h-0 min-w-0 flex-row px-3 gap-3">
    <View class="flex-1 min-w-0 min-h-0 gap-2">
      <View class={row}><Search value={search} onChange={search.set} placeholder="搜索连接"/>
        <Menu presentation="popover" align="end" offset={8} margin={16} popupClass={popup} {...popupMotion()} trigger={<Tool label="连接操作" text="⋯"/>}>
          <Choice label="关闭全部活动连接" disabled={props.busy()||!active()} action={()=>void closeAll()}/>
        </Menu>
      </View>
      <View class="flex-row gap-1 items-center min-w-0">
        <Menu presentation="popover" align="start" offset={8} margin={16} popupClass={popup} {...popupMotion("top left")} trigger={<Tool label="连接状态筛选" text={status()+" ▾"} selected={status()!=="全部"}/>}>
          {statuses.map(value=><Choice label={value} selected={status()===value} action={()=>status.set(value)}/>)}
        </Menu>
        <Text class={"flex-1 min-w-0 text-xs "+muted} style={{numberOfLines:1}}>{shown().length} 条 · {active()} 活动</Text>
        <Tool label={follow()?"暂停刷新":"继续刷新"} text={follow()?"Ⅱ":"▶"} selected={!follow()} action={()=>{if(follow())paused.set(observed());follow.set(!follow());}}/>
      </View>
      {processFilter()||hiddenHost()?<View class="flex-row gap-1 flex-wrap">
        {processFilter()?<Tool label="清除应用筛选" text="指定应用 ×" action={()=>processFilter.set("")}/>:null}
        {hiddenHost()?<Tool label="清除主机排除" text="隐藏指定主机 ×" action={()=>hiddenHost.set("")}/>:null}
      </View>:null}
      <View testID="connection-table-viewport" class="flex-1 min-h-0 min-w-0 overflow-hidden" onLayout={({bounds})=>tableWidth.set(bounds.size.width)}>
        <Scroll testID="connection-table-scroll" horizontal scrollbar={false} fadingEdgeLength={24} class="flex-1 min-h-0 min-w-0" style={{width:tableWidth()||undefined}}>
          <View class="flex-1 min-h-0 min-w-[680px]">
            {shown().length?<ConnectionHeader sort={sort} onSort={changeSort}/>:null}
            <List testID="requests-list" scrollbar={platform.desktop} class="flex-1 min-h-0" contentClass="pb-4 gap-1" contentStyle={{...pagePadding(0,16),gap:4}} each={shown()} keyExtractor={r=>r.connection.id} estimatedItemSize={72}
              empty={()=><View class="items-center py-16"><Text class={muted}>{search()?"无匹配连接":"暂无连接"}</Text></View>}>
              {item=>{
                const record=item, c=()=>record().connection;
                const target=()=>endpoint(c().metadata?.destinationIP,c().metadata?.destinationPort);
                const secondary=()=>[target()!==title(c())?target():"",process(c()),rule(c())].filter(Boolean).join(" · ");
                return <View class={card+" min-w-[680px] flex-row p-0"}>
                  <Button testID={"connection-"+c().id} class="flex-1 min-w-0 flex-row items-center px-2 py-2 active:bg-muted" onPress={()=>{selected.set(record());detailTab.set("info");detailOpen.set(true);}}>
                    <View testID={"connection-cell-time-"+c().id} class={columnWidths.time+" min-w-0 items-center justify-center gap-0.5"}>
                      <Text class={"w-full text-center text-xs font-medium "+ink} adjustsFontSizeToFit minimumFontScale={.7} style={{numberOfLines:1}}>{record().endedObserved!=null?"已关闭":time(c().start??record().firstSeen)}</Text>
                      <Text class={"w-full text-center text-[10px] "+muted} style={{numberOfLines:1}}>{c().metadata?.network?.toUpperCase()??""}</Text>
                    </View>
                    <View testID={"connection-cell-upload-"+c().id} class={columnWidths.upload+" min-w-0 items-center justify-center"}>
                      <Text class={"w-full text-center text-xs font-medium "+ink} adjustsFontSizeToFit minimumFontScale={.65} style={{numberOfLines:1}}>{bytes(c().upload)}</Text>
                    </View>
                    <View testID={"connection-cell-uploadSpeed-"+c().id} class={columnWidths.uploadSpeed+" min-w-0 items-center justify-center"}>
                      <Text class={"w-full text-center text-xs font-medium "+accent} adjustsFontSizeToFit minimumFontScale={.65} style={{numberOfLines:1}}>{rate(record().up)}</Text>
                    </View>
                    <View testID={"connection-cell-download-"+c().id} class={columnWidths.download+" min-w-0 items-center justify-center"}>
                      <Text class={"w-full text-center text-xs font-medium "+ink} adjustsFontSizeToFit minimumFontScale={.65} style={{numberOfLines:1}}>{bytes(c().download)}</Text>
                    </View>
                    <View testID={"connection-cell-downloadSpeed-"+c().id} class={columnWidths.downloadSpeed+" min-w-0 items-center justify-center"}>
                      <Text class={"w-full text-center text-xs font-medium "+accent} adjustsFontSizeToFit minimumFontScale={.65} style={{numberOfLines:1}}>{rate(record().down)}</Text>
                    </View>
                    <View testID={"connection-cell-target-"+c().id} class={columnWidths.target+" items-center justify-center gap-0.5"}>
                      <Text class={"w-full text-center text-sm font-medium "+ink} style={{numberOfLines:1}}>{title(c())}</Text>
                      <Text class={"w-full text-center text-[10px] "+muted} style={{numberOfLines:1}}>{secondary()||c().metadata?.type||""}</Text>
                    </View>
                  </Button>
                  <View class="w-11 shrink-0 items-center justify-center">
                    <Menu presentation="popover" align="end" offset={8} margin={16} popupClass={popup} {...popupMotion()} trigger={<Tool label={"连接操作 "+title(c())} text="⋯"/>}>
                      <Choice label="复制主机" disabled={!c().metadata?.host} action={()=>void copy(props,c().metadata!.host!,"已复制主机")}/>
                      <Choice label="复制摘要" action={()=>void copy(props,summary(record()),"已复制摘要")}/>
                      {process(c())?<Choice label="仅此应用" action={()=>processFilter.set(process(c()))}/>:null}
                      <Choice label="隐藏此主机" action={()=>hiddenHost.set(title(c()))}/>
                      {record().endedObserved==null?<Choice label="关闭连接" disabled={props.busy()} action={()=>void props.mutate("connection-close",{id:c().id})}/>:null}
                    </Menu>
                  </View>
                </View>;
              }}
            </List>
          </View>
        </Scroll>
      </View>
    </View>
    {split()&&detailOpen()&&selected()?<View class="w-[44%] min-w-0 min-h-0 p-3 bg-card rounded-[20px]"><ConnectionDetail {...props} record={()=>selectedRecord()!} tab={detailTab} close={()=>detailOpen.set(false)}/></View>:null}
    {!split()? <FloatingDialog open={detailOpen()} accessibilityLabel="连接详情" contentClass={sheet} scroll={false} closeOnEscape closeOnBackdropPress onOpenChange={({open})=>{if(!open)detailOpen.set(false);}}>
      {selected()?<View style={{height:Math.min(580,Math.max(120,windowSize().height*.72))}}><ConnectionDetail {...props} record={()=>selectedRecord()!} tab={detailTab} close={()=>detailOpen.set(false)}/></View>:null}
    </FloatingDialog>:null}
  </View>;
}

type LogRoute = {source:string;app?:string;destination:string;rule?:string;proxy:string;error?:string};
type ParsedLog = {id:string;text:string;level:string;time:string;source:string;message:string;route?:LogRoute};
const endpointPattern="((?:\\[[^\\]]+\\]|[^\\s\\[\\]()]+):\\d+|concord)(?:\\((.*?)\\))?";
const sentRoute=new RegExp("^"+endpointPattern+" --> (\\S+) (?:(?:match (.+?)|(doesn't match any rule)) )?using (.+)$");
const failedRoute=new RegExp("^dial (.+?) (?:\\(match (.+?)\\) )?"+endpointPattern+" --> (\\S+) error: (.+)$","s");
function logRoute(message:string):LogRoute|undefined {
  const body=message.replace(/^\[[^\]]+\]\s+/,"");
  // Mihomo tunnel success and dial-error log formats. Keep other lines intact.
  const sent=body.match(sentRoute);
  if(sent)return {source:sent[1],app:sent[2],destination:sent[3],rule:sent[4]??sent[5],proxy:sent[6]};
  const failed=body.match(failedRoute);
  if(failed)return {source:failed[3],app:failed[4],destination:failed[5],rule:failed[2],proxy:failed[1],error:failed[6]};
  return undefined;
}
const levels = ["error","warning","info","debug","silent"];
function parseLog(log:LogRecord,index:number):ParsedLog {
  const text=log.text??log.message??"";
  const captured=text.match(/^time="([^"]+)"\s+level=(\w+)\s+msg=(.*)$/);
  const rawMessage=captured?.[3]??text;
  // Logrus quote escapes are JSON-compatible for the common log line format.
  const message=log.message??rawMessage.replace(/^"(.*)"$/,"$1").replace(/\\(["\\])/g,"$1").replace(/\\n/g,"\n");
  const timestamp=log.time??captured?.[1]??"";
  return {id:String(index)+":"+timestamp+":"+text, text, level:log.type??captured?.[2]??"", time:timestamp, source:log.source??message.match(/^\[([^\]]+)\]/)?.[1]??"",message,route:logRoute(message)};
}
function LogDetail(props:Props&{log:ParsedLog;close:()=>void}) {
  return <View class="gap-3 flex-1 min-h-0">
    <DetailTitle label="日志详情" close={props.close}/>
    <Tool label="复制日志" text="复制日志" action={()=>void copy(props,props.log.text,"已复制日志")}/>
    <Scroll scrollbar={platform.desktop} class="flex-1 min-h-0" contentClass="gap-3 pb-4">
      <Section title="基本信息"><Details entries={[["时间",time(props.log.time,true)],["级别",props.log.level],["来源",props.log.source]]}/></Section>
      {props.log.route?<Section title="连接"><Details entries={[
        ["来源",props.log.route.source],["应用",props.log.route.app??""],["目标",props.log.route.destination],
        ["规则",props.log.route.rule??""],["出口",props.log.route.proxy],["错误",props.log.route.error??""],
      ]} onCopy={value=>void copy(props,value)}/></Section>:null}
      <Section title="内容"><View selectable><Text class={"text-sm p-4 "+ink}>{props.log.message}</Text></View></Section>
      {props.log.text!==props.log.message?<Section title="原始记录"><View selectable><Text class={"text-xs p-4 "+muted}>{props.log.text}</Text></View></Section>:null}
    </Scroll>
  </View>;
}
type LogLevel = {level:string;inherited:boolean};
const logFilters={search:signal(""),filter:signal(""),sourceFilter:signal(""),following:signal(true),paused:signal<ParsedLog[]>([])};
export function LogsPage(props:Props&{logs:()=>LogRecord[];active:()=>boolean}) {
  const {search,filter,sourceFilter,following,paused}=logFilters;
  const selected=signal<ParsedLog|null>(null), detailOpen=signal(false);
  const logs=computed(()=>props.logs().map(parseLog).reverse());
  const source=()=>following()?logs():paused();
  const sources=computed(()=>Array.from(new Set(source().map(log=>log.route?.app||log.source).filter(Boolean))));
  const hasSources=computed(()=>sources().length>0);
  const visible=computed(()=>{
    const term=search().trim().toLowerCase(), selectedLevel=filter(), selectedSource=sourceFilter();
    return source().filter(log=>(!selectedLevel||log.level===selectedLevel) && (!selectedSource||log.source===selectedSource||log.route?.app===selectedSource) &&
      (!term||[log.message,log.level,log.source,log.time].join(" ").toLowerCase().includes(term)));
  });
  const level=signal<LogLevel|null>(null);
  async function readLevel() {
    try {
      level.set(await props.command<LogLevel>("log-level-read"));
    } catch(error) { props.onNotice(error instanceof Error?error.message:String(error)); }
  }
  effect(()=>{if(props.active()){void readLevel();return;}detailOpen.set(false);selected.set(null);});
  async function changeLevel(chosen:string|null) {
    const applied=await props.mutate("log-level-save",{level:chosen},"已更新日志级别") as LogLevel|undefined;
    if(applied)level.set(applied);
  }
  async function exportLogs() {
    try {
      const result=await host.call("logs.export",{text:[...source()].reverse().map(log=>log.text).join("\n")+"\n"},{timeout:180000});
      if(result===true)props.onNotice("日志导出成功");
    } catch(error) { props.onNotice(error instanceof Error?error.message:String(error)); }
  }
  return <View class="flex-1 min-h-0 min-w-0 px-3 gap-2">
    <View class="flex-row items-center gap-1 min-w-0 w-full"><Search value={search} onChange={search.set} placeholder="搜索日志"/>
      <Menu presentation="popover" placement="bottom" align="end" offset={8} margin={16}
        popupClass={popup} {...popupMotion()}
        trigger={<Tool label="核心日志级别" text={"核心 "+(level()?.level??"级别")+" ▾"} selected={!level()?.inherited&&level()!==null} disabled={props.busy()}/>}>
        <View class="px-3 pt-2 pb-1"><Text class="text-xs text-muted-foreground">核心日志级别</Text></View>
        <Choice label="随配置" selected={level()?.inherited} disabled={props.busy()} action={()=>void changeLevel(null)}/>
        {levels.map(value=><Choice label={value} selected={level()?.level===value&&!level()?.inherited} disabled={props.busy()} action={()=>void changeLevel(value)}/>)}
      </Menu>
      <Menu presentation="popover" align="end" offset={8} margin={16} popupClass={popup} {...popupMotion()} trigger={<Tool label="日志操作" text="⋯"/>}>
        <Choice label="导出日志" disabled={!source().length} action={()=>void exportLogs()}/>
        <Choice label="复制筛选日志" disabled={!visible().length} action={()=>void copy(props,[...visible()].reverse().map(log=>log.text).join("\n"),"已复制日志")}/>
      </Menu>
    </View>
    <View class="flex-row min-w-0 items-center gap-1">
      <Menu presentation="popover" align="start" offset={8} margin={16} popupClass={popup} {...popupMotion("top left")} trigger={<Tool label="日志级别筛选" text={(filter()||"全部")+" ▾"} selected={!!filter()}/>}>
        <Choice label="全部" selected={!filter()} action={()=>filter.set("")}/>
        {levels.filter(level=>level!=="silent").map(level=><Choice label={level} selected={filter()===level} action={()=>filter.set(level)}/>)}
      </Menu>
      {hasSources()?<Menu presentation="popover" align="start" offset={8} margin={16} popupClass={popup} {...popupMotion("top left")} trigger={<Tool label="日志来源筛选" text={sourceFilter()? "已筛选 ▾":"来源 ▾"} selected={!!sourceFilter()}/>}>
        <Choice label="全部来源" selected={!sourceFilter()} action={()=>sourceFilter.set("")}/>
        {sources().map(value=><Choice label={value} selected={sourceFilter()===value} action={()=>sourceFilter.set(value)}/>)}
      </Menu>:null}
      <Text class={"flex-1 min-w-0 text-xs "+muted} style={{numberOfLines:1}}>{visible().length} 条</Text>
      <Tool label={following()?"暂停日志刷新":"继续日志刷新"} text={following()?"Ⅱ":"▶"} selected={!following()} action={()=>{if(following())paused.set(logs());following.set(!following());}}/>
    </View>
    <List testID="logs-list" scrollbar={platform.desktop} class="flex-1 min-h-0" contentClass="gap-1 pb-4" contentStyle={{...pagePadding(0,16),gap:4}} each={visible()} keyExtractor={log=>log.id} estimatedItemSize={76} empty={()=><View class="items-center py-16"><Text class={muted}>{search()||filter()?"无匹配日志":"暂无日志"}</Text></View>}>
      {log=><Button class={card+" px-3 py-3 gap-1.5 min-w-0 active:bg-muted"} onPress={()=>{selected.set(log());detailOpen.set(true);}}>
        <View class="flex-row items-center gap-2 min-w-0"><Text class={"text-xs shrink-0 "+muted}>{time(log().time)}</Text>
          {log().level?<Chip text={log().level} tone={log().level==="error"?"error":log().level==="warning"?"warning":undefined}/>:null}
          <Text class={"flex-1 min-w-0 text-right text-xs "+muted} style={{numberOfLines:1}}>{log().route?.app||log().source}</Text>
        </View>
        {log().route?<View class="gap-1 min-w-0">
          <Text class={"text-sm font-medium "+ink} style={{numberOfLines:1}}>{log().route!.destination}</Text>
          {log().route!.error?<Text class="text-xs text-red-700 dark:text-red-300" style={{numberOfLines:2}}>{log().route!.error}</Text>:null}
          <Text class={"text-xs "+accent} style={{numberOfLines:1}}>{[log().route!.rule,log().route!.proxy].filter(Boolean).join(" → ")}</Text>
        </View>:<Text class={"text-sm "+ink} style={{numberOfLines:3}}>{log().message}</Text>}
      </Button>}
    </List>
    <FloatingDialog open={detailOpen()} accessibilityLabel="日志详情" contentClass={sheet} scroll={false} closeOnEscape closeOnBackdropPress onOpenChange={({open})=>{if(!open)detailOpen.set(false);}}>
      {selected()?<View style={{height:Math.min(500,Math.max(120,windowSize().height*.67))}}><LogDetail {...props} log={selected()!} close={()=>detailOpen.set(false)}/></View>:null}
    </FloatingDialog>
  </View>;
}
