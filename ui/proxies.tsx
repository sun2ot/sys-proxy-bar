import { pagePadding } from "./chrome";
import { Canvas, cleanup, computed, createMotion, effect, List, PanResponder, platform, reduceMotion, Scroll, signal, Storage, Text, untracked, View } from "nsh";
import { palette } from "./theme";
import { popupMotion } from "./popup-motion";
import { LiquidMenu as Menu } from "./popup-content";
import { Button, Input, MenuItem, MenuSeparator } from "nsh/base";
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
  loading?:()=>boolean;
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
const styles = [{id:"tab",label:"标签页"},{id:"list",label:"列表"}] as const;
const layouts = [{id:"loose",label:"宽松"},{id:"standard",label:"标准"},{id:"tight",label:"紧凑"}] as const;
const sizes = [{id:"loose",label:"宽松"},{id:"standard",label:"标准"},{id:"compact",label:"紧凑"}] as const;
const iconStyles = [{id:"filled",label:"色块"},{id:"plain",label:"纯图标"},{id:"hidden",label:"隐藏"}] as const;
type Sort = typeof sorts[number]["id"];
type Style = typeof styles[number]["id"];
type Layout = typeof layouts[number]["id"];
type Size = typeof sizes[number]["id"];
type IconStyle = typeof iconStyles[number]["id"];
type ProxyStyle = {style:Style;sort:Sort;layout:Layout;size:Size;iconStyle:IconStyle;hideTimeout:boolean};
const defaultStyle:ProxyStyle = {style:"list",sort:"default",layout:"standard",size:"standard",iconStyle:"filled",hideTimeout:false};
const menuRow = "min-h-11 px-3 rounded-xl flex-row items-center gap-3 active:bg-muted hover:bg-muted focus:bg-muted";
const isTimeout = (node:ProxyNode) => node.alive === false || (node.delay != null && node.delay <= 0);
type ProxyGlyphName = "more"|"styles"|"sort"|"layout"|"size"|"tile"|"eyeOff"|"locate"|"bolt"|"down"|"right"|"back"|"check";
function ProxyGlyph(props:{name:ProxyGlyphName; highlighted?:boolean; size?:number}) {
  return <Canvas style={{width:props.size??20,height:props.size??20}} draw={(cx,size)=>{
    cx.scale(size.width/24,size.height/24);
    cx.strokeStyle=props.highlighted?palette().primary:palette().ink;
    cx.fillStyle=props.highlighted?palette().primary:palette().ink;
    cx.lineWidth=1.8;cx.lineCap="round";cx.lineJoin="round";
    const line=(points:number[][])=>{cx.beginPath();points.forEach((p,i)=>i?cx.lineTo(p[0],p[1]):cx.moveTo(p[0],p[1]));cx.stroke();};
    const circle=(x:number,y:number,r:number,filled=false)=>{cx.beginPath();cx.arc(x,y,r,0,Math.PI*2);if(filled)cx.fill();if(!filled)cx.stroke();};
    const rect=(x:number,y:number,w:number,h:number)=>{cx.beginPath();cx.roundRect(x,y,w,h,1.8);cx.stroke();};
    switch(props.name){
      case "more": for(const x of [5,12,19])circle(x,12,1.5,true);break;
      case "styles": for(const y of [4,11,18]){rect(3,y,4,3);line([[11,y+1.5],[21,y+1.5]]);}break;
      case "sort":line([[4,5],[20,5]]);line([[4,12],[15,12]]);line([[4,19],[10,19]]);break;
      case "layout":for(const x of [3,13])for(const y of [3,13])rect(x,y,8,8);break;
      case "size":line([[2,18],[7,6],[12,18]]);line([[4,14],[10,14]]);line([[13,18],[17.5,10],[22,18]]);line([[15,15],[20,15]]);break;
      case "tile":rect(3,3,18,18);circle(12,12,4);break;
      case "eyeOff":cx.beginPath();cx.moveTo(2,12);cx.quadraticCurveTo(12,-2,22,12);cx.quadraticCurveTo(12,26,2,12);cx.stroke();circle(12,12,4);line([[3,3],[21,21]]);break;
      case "locate":circle(12,12,7);circle(12,12,2,true);for(const points of [[[12,1],[12,5]],[[12,19],[12,23]],[[1,12],[5,12]],[[19,12],[23,12]]])line(points);break;
      case "bolt":line([[13,2],[5,13],[11,13],[10,22],[19,10],[13,10],[13,2]]);break;
      case "down":line([[6,9],[12,15],[18,9]]);break;
      case "right":line([[9,6],[15,12],[9,18]]);break;
      case "back":line([[15,6],[9,12],[15,18]]);break;
      case "check":line([[5,12],[10,17],[20,7]]);break;
    }
  }}/>;
}
function IconTool(props:{glyph:ProxyGlyphName;label:string;disabled?:boolean;loading?:boolean;onPress:()=>void}) {
  return <Button accessibilityLabel={props.label} class={"w-11 h-11 shrink-0 rounded-full items-center justify-center active:scale-[0.96] transition-transform duration-150 ease-out motion-reduce:transition-none disabled:opacity-40 "+tonal}
    disabled={props.disabled} onPress={props.onPress}>
    {props.loading?<Text class={"text-base font-semibold "+accent}>…</Text>:<ProxyGlyph name={props.glyph} size={22}/>}
  </Button>;
}
function OptionRow(props:{label:string;glyph:ProxyGlyphName;onPress:()=>void}) {
  return <MenuItem accessibilityLabel={props.label} class={menuRow} closeOnSelect={false} onSelect={props.onPress}>
    <ProxyGlyph name={props.glyph}/><Text class={"flex-1 min-w-0 text-sm "+ink}>{props.label}</Text><ProxyGlyph name="right" size={15}/>
  </MenuItem>;
}
function Options<T extends string>(props:{label:string;options:readonly {id:T;label:string}[];value:T;onSelect:(value:T)=>void;onBack:()=>void;labelOf?:(label:string)=>string}) {
  return <>
    <MenuItem accessibilityLabel="返回显示选项" closeOnSelect={false} class={menuRow} onSelect={props.onBack}>
      <ProxyGlyph name="back"/><Text class={"flex-1 text-sm font-semibold "+ink}>{props.label}</Text>
    </MenuItem>
    <MenuSeparator class="h-px my-1 bg-border"/>
    {props.options.map(option=><MenuItem accessibilityLabel={props.labelOf?.(option.label)??option.label} checked={props.value===option.id} role="menuitemradio"
      class={menuRow}
      onSelect={()=>props.onSelect(option.id)}>
      <Text class={"flex-1 min-w-0 text-sm "+ink}>{option.label}</Text>
      {props.value===option.id?<View testID={"proxy-option-check-"+option.id}><ProxyGlyph name="check" highlighted size={18}/></View>:null}
    </MenuItem>)}
  </>;
}


function Tool(props: { text: string; label?: string; disabled?: boolean; active?: boolean; onPress: () => void }) {
  return <Button accessibilityLabel={props.label ?? props.text} disabled={props.disabled}
    selected={props.active} class={"h-11 px-3 rounded-full items-center justify-center shrink-0 active:opacity-70 " + (props.active ? selected : tonal)}
    onPress={props.onPress}>
    <Text class={"text-xs font-semibold " + (props.active ? accent : ink)}>{props.text}</Text>
  </Button>;
}

function ProxyCard(props: {node: ProxyNode; group: ProxyGroup; size: Size; grouped?:boolean; disabled: boolean; testing: boolean; select: (group: string, name: string) => void | Promise<unknown>; test: (group: string, name: string) => void | Promise<unknown>}) {
  const chosen = () => props.group.now === props.node.name;
  const pinned = () => props.group.fixed === props.node.name;
  const title = () => props.node.name;
  const latency = () => props.node.delay;
  const unreachable = () => isTimeout(props.node);
  const delayText = () => props.testing ? "…" : unreachable() ? "超时" : latency() == null ? "" : latency() + " ms";
  const delayColor = () => props.testing || latency() == null ? accent : unreachable() ? "text-[#aa3838] dark:text-[#ffaead]" :
    latency()! < 300 ? "text-[#1d7544] dark:text-[#90da9d]" : "text-[#865719] dark:text-[#ffd196]";
  const heading = () => <View class="flex-row items-start justify-between gap-1">
    <Text class={"flex-1 min-w-0 text-sm font-semibold " + (chosen() ? accent : ink)} style={{numberOfLines: props.size==="compact"?1:2}}>{title()}</Text>
    {chosen() || pinned() ? <View class={"w-5 h-5 rounded-full items-center justify-center shrink-0 " + (chosen() ? "bg-primary" : tonal)}>
      <Text class={"text-xs font-semibold " + (chosen() ? "text-primary-foreground" : accent)}>{chosen() ? "✓" : "◆"}</Text>
    </View> : null}
  </View>;
  const isSelectable = () => props.group.selectable ?? ["Selector", "URLTest", "Fallback"].includes(props.group.type ?? "");
  return <View class={"rounded-[16px] corner-squircle min-w-0 px-3 pt-2 pb-1 justify-between active:opacity-85 transition-colors duration-150 motion-reduce:transition-none " + (chosen() ? selected : props.grouped?tonal:panel)}>
    {isSelectable()
      ? <Button testID={"proxy-card-" + title()} class={(props.size==="compact"?"min-h-11":"min-h-[52px]")+" justify-center active:opacity-70 w-full"} selected={chosen()} disabled={props.disabled}
          onPress={() => props.select(props.group.name, title())}>{heading()}</Button>
      : <View testID={"proxy-card-" + title()} class={(props.size==="compact"?"min-h-11":"min-h-[52px]")+" justify-center w-full"}>{heading()}</View>}
    <View class={(props.size==="loose"?"items-start":"flex-row items-center justify-between")+" gap-1 min-w-0"}>
      <Text class={"text-xs min-w-0 "+(props.size==="loose"?"w-full":"flex-1")+" "+subtle} style={{numberOfLines: 1}}>{props.node.now || props.node.type || ""}{props.size==="loose"&&props.node.provider?" · "+props.node.provider:""}</Text>
      <Button accessibilityLabel={"测试节点 " + title()} testID={"proxy-delay-" + title()}
        class="min-w-[44px] min-h-[44px] justify-center items-end shrink-0 active:opacity-60"
        disabled={props.disabled || props.testing} onPress={() => props.test(props.group.name,title())}>
        {latency()==null&&!props.testing&&!unreachable()?<ProxyGlyph name="bolt" highlighted/>:<Text class={"font-semibold text-xs "+delayColor()} style={{fontVariant:["tabular-nums"],numberOfLines:1}}>{delayText()}</Text>}
      </Button>
    </View>
  </View>;
}

export function ProxyPage(props: ProxyPageProps) {
  const search = signal("");
  const groupSearch = signal("");
  const appearance = signal<ProxyStyle>(defaultStyle);
  const overview = signal(false);
  const tabStyle = () => appearance().style==="tab";
  const expanded = signal<Set<string>>(new Set());
  const width = signal(0);
  const checking = signal("");
  const nodeChecking = signal("");
  const stripWidth = signal(0);
  const motion = createMotion();
  const optionMotion=createMotion();
  const optionsOpen=signal(false);
  const optionLevel=signal<"style"|"sort"|"layout"|"size"|"iconStyle"|null>(null);
  function showOptions(level:ReturnType<typeof optionLevel>){
    optionLevel.set(level);
    if(!reduceMotion())void optionMotion.play({keyframes:{scale:[.9,1],opacity:[.6,1]},duration:200,easing:"easeOut"});
  }
  cleanup(()=>void optionMotion.stop());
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
  const columns = computed(() => {
    const base = Math.max(2, Math.ceil((width()-(tabStyle()?0:16))/250));
    const offset = appearance().layout==="loose"?-1:appearance().layout==="tight"?1:0;
    // Preserve independent 44dp node-delay targets at compact widths.
    return Math.max(1,Math.min(base+offset,Math.max(2,Math.floor((width()-(tabStyle()?0:16))/110)),6));
  });
  function matchingNodes(group: ProxyGroup) {
    const term=search().trim().toLocaleLowerCase(), style=appearance();
    const matching=term||style.hideTimeout?group.all.filter(node=>(!style.hideTimeout||!isTimeout(node))&&
      (!term||(group.name+" "+node.name+" "+(node.type??"")+" "+(node.provider??"")).toLocaleLowerCase().includes(term))):group.all;
    if(style.sort==="name")return [...matching].sort((a,b)=>a.name.localeCompare(b.name));
    if(style.sort==="delay") {
      const rank=(node:ProxyNode)=>isTimeout(node)?Number.MAX_SAFE_INTEGER:node.delay??Number.MAX_SAFE_INTEGER-1;
      return [...matching].sort((a,b)=>rank(a)-rank(b));
    }
    return matching;
  }
  const nodes = computed(() => {const group=active();return group?matchingNodes(group):[];});
  const isExpanded = (group:string) => expanded().has(group)||Boolean(search().trim());
  type GroupRow = {group:ProxyGroup;nodes:ProxyNode[]|null;last:boolean};
  const groupRows = computed(()=>{
    const result:GroupRow[]=[];
    const term=search().trim().toLocaleLowerCase();
    for(const group of groups()){
      const expanded=isExpanded(group.name);
      const matching=expanded||term?matchingNodes(group):[];
      if(term&&!matching.length&&!group.name.toLocaleLowerCase().includes(term))continue;
      const open=expanded&&matching.length>0;
      result.push({group,nodes:null,last:!open});
      if(open){
        for(let index=0;index<matching.length;index+=columns()){
          result.push({group,nodes:matching.slice(index,index+columns()),last:index+columns()>=matching.length});
        }
      }
    }
    return result;
  });
  function updateAppearance<K extends keyof ProxyStyle>(key:K,value:ProxyStyle[K]) {
    const next={...appearance(),[key]:value};
    restored=true;
    appearance.set(next);
    void Storage.setItem("relay-proxy-style",JSON.stringify(next));
  }
  let restored = false;
  void Storage.getItem("relay-proxy-style").then(raw=>{
    if(!raw||restored)return;
    try{
      const saved=JSON.parse(raw) as Partial<ProxyStyle>;
      const next={...defaultStyle,...saved};
      if(styles.some(option=>option.id===next.style)&&sorts.some(option=>option.id===next.sort)&&layouts.some(option=>option.id===next.layout)&&
        sizes.some(option=>option.id===next.size)&&iconStyles.some(option=>option.id===next.iconStyle)&&typeof next.hideTimeout==="boolean")appearance.set(next);
    }catch{ /* malformed local preferences remain at defaults */ }
  });
  cleanup(()=>{restored=true;});
  effect(()=>{
    const name=activeName();
    if(name)untracked(()=>expanded.set(new Set([...expanded(),name])));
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
      if(!tabStyle()){
        const index=groupRows().findIndex(row=>row.group.name===next&&row.nodes===null);
        if(index>=0)list?.scrollToIndex({index,animated:!reduceMotion()});
        return;
      }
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

  async function testGroup(group: string) {
    if (blocked() || checking() || nodeChecking()) return;
    checking.set(group);
    try { await props.onDelay(group); }
    finally { checking.set(""); }
  }

  async function testNode(group: string, name: string) {
    if (blocked() || nodeChecking() || checking()) return;
    nodeChecking.set(JSON.stringify([group,name]));
    try { await props.onNodeDelay(group,name); }
    finally { nodeChecking.set(""); }
  }

  function locate(group: ProxyGroup) {
    const index=tabStyle()?nodes().findIndex(node=>node.name===group.now):
      groupRows().findIndex(row=>row.group.name===group.name&&row.nodes?.some(node=>node.name===group.now));
    if(index>=0)list?.scrollToIndex({index,viewPosition:.35,animated:!reduceMotion()});
  }
  function toggleGroup(group:string) {
    const next=new Set(expanded());
    if(next.has(group)){
      next.delete(group);
      expanded.set(next);
      return;
    }
    next.add(group);
    expanded.set(next);
  }
  const busyTesting=()=>blocked()||Boolean(checking())||Boolean(nodeChecking());
  function GroupHeader(header:{group:ProxyGroup;last:boolean}) {
    const open=()=>isExpanded(header.group.name);
    return <View class={"bg-card px-2 pt-2 pb-2 flex-row min-w-0 items-center gap-1 rounded-t-[20px] corner-squircle "+(header.last?"rounded-b-[20px]":"")}>
      <Button accessibilityLabel={"代理组 "+header.group.name} accessibilityState={{expanded:open()}} onPress={()=>toggleGroup(header.group.name)}
        class="flex-1 min-w-0 flex-row items-center gap-2 active:opacity-70 min-h-12">
        {appearance().iconStyle!=="hidden"?<View class={"w-10 h-10 items-center justify-center rounded-xl shrink-0 "+(appearance().iconStyle==="filled"?tonal:"")}>
          <Text class={"text-lg font-bold "+(appearance().iconStyle==="filled"?ink:accent)} style={{numberOfLines:1}}>{Array.from(header.group.name.trim())[0]??"◎"}</Text>
        </View>:null}
        <View class="flex-1 min-w-0 gap-1">
          <Text class={"text-sm font-semibold "+ink} style={{numberOfLines:1}}>{header.group.name}</Text>
          <Text class={"text-xs "+subtle} style={{numberOfLines:1}}>{header.group.now||groupTypes[header.group.type??""]||""}</Text>
        </View>
      </Button>
      {open()?<>
        <IconTool glyph="locate" label={"定位当前节点 "+header.group.name} disabled={!matchingNodes(header.group).some(node=>node.name===header.group.now)} onPress={()=>locate(header.group)}/>
        <IconTool glyph="bolt" label={"测试延迟 "+header.group.name} disabled={busyTesting()} loading={checking()===header.group.name} onPress={()=>void testGroup(header.group.name)}/>
      </>:<Text class={"text-xs "+subtle} style={{numberOfLines:1}}>{groupTypes[header.group.type??""]??header.group.type??""}</Text>}
      <Button accessibilityLabel={(open()?"折叠":"展开")+"分组 "+header.group.name} class="w-11 h-11 rounded-full items-center justify-center active:bg-muted shrink-0" onPress={()=>toggleGroup(header.group.name)}>
        <View style={{rotate:open()?180:0,transitionProperty:reduceMotion()?"none":"rotate",transitionDuration:220,transitionTimingFunction:"ease-out"}}><ProxyGlyph name="down"/></View>
      </Button>
    </View>;
  }
  function NodeCard(card:{group:ProxyGroup;node:ProxyNode}) {
    return <ProxyCard node={card.node} group={card.group} grouped={!tabStyle()} size={appearance().size} disabled={busyTesting()} testing={nodeChecking()===JSON.stringify([card.group.name,card.node.name])} select={props.onSelect} test={testNode}/>;
  }
  function empty() {
    return <View class="flex-1 items-center justify-center gap-2 py-10">
      <Text class={"text-sm "+subtle}>{props.loading?.()?"正在载入代理组":active()?(search().trim()?"没有匹配的节点":"此代理组没有节点"):mode()==="direct"?"直连模式不使用代理组":props.error?.()?"无法载入代理组":"当前配置没有代理组"}</Text>
      {!props.loading?.()&&!active()&&mode()!=="direct"?<Tool text="打开配置" onPress={props.onOpenProfiles}/>:null}
      {!active()&&props.error?.()&&props.onRetry?<Tool text="重新载入" disabled={blocked()} onPress={()=>void props.onRetry?.()}/>:null}
    </View>;
  }

  return <View class="flex-1 min-h-0 min-w-0 px-3 gap-2" onLayout={({bounds}) => width.set(Math.max(0, bounds.size.width - 24))}>
    {active()?<View class="flex-row items-center gap-2">
      <Input value={search()} onChange={({value})=>search.set(value)} placeholder="搜索节点" class={"flex-1 min-w-0 "+field}/>
      {tabStyle()?<>
        <IconTool glyph="locate" label="定位当前节点" disabled={!nodes().some(node=>node.name===active()?.now)} onPress={()=>locate(active()!)}/>
        <IconTool glyph="bolt" label="测试延迟" disabled={busyTesting()} loading={checking()===active()?.name} onPress={()=>void testGroup(active()!.name)}/>
      </>:null}
      <Menu open={optionsOpen()} onOpenChange={({open,reason})=>{
          if(!open&&reason==="cancel"&&optionLevel()){showOptions(null);return;}
          optionsOpen.set(open);
          if(!open)optionLevel.set(null);
        }}
        presentation="popover" align="end" placement="bottom" offset={8} margin={12}
        popupClass="rounded-[20px] corner-squircle w-[208px] max-h-[340px] p-1.5 bg-card" {...popupMotion("top right")}
        trigger={<Button accessibilityLabel="代理显示选项" class={"w-11 h-11 shrink-0 rounded-full items-center justify-center active:opacity-70 "+tonal}><ProxyGlyph name="more" size={24}/></Button>}>
        <View style={optionMotion.style}>
          {optionLevel()==="style"?<Options label="风格" options={styles} value={appearance().style} onSelect={value=>updateAppearance("style",value)} onBack={()=>showOptions(null)}/>:
            optionLevel()==="sort"?<Options label="排序" options={sorts} value={appearance().sort} onSelect={value=>updateAppearance("sort",value)} labelOf={label=>label+"排序"} onBack={()=>showOptions(null)}/>:
            optionLevel()==="layout"?<Options label="布局" options={layouts} value={appearance().layout} onSelect={value=>updateAppearance("layout",value)} labelOf={label=>label+"布局"} onBack={()=>showOptions(null)}/>:
            optionLevel()==="size"?<Options label="尺寸" options={sizes} value={appearance().size} onSelect={value=>updateAppearance("size",value)} labelOf={label=>label+"尺寸"} onBack={()=>showOptions(null)}/>:
            optionLevel()==="iconStyle"?<Options label="图标样式" options={iconStyles} value={appearance().iconStyle} onSelect={value=>updateAppearance("iconStyle",value)} onBack={()=>showOptions(null)}/>:
            <>
              <OptionRow label="风格" glyph="styles" onPress={()=>showOptions("style")}/>
              <OptionRow label="排序" glyph="sort" onPress={()=>showOptions("sort")}/>
              <OptionRow label="布局" glyph="layout" onPress={()=>showOptions("layout")}/>
              <OptionRow label="尺寸" glyph="size" onPress={()=>showOptions("size")}/>
              {!tabStyle()?<OptionRow label="图标样式" glyph="tile" onPress={()=>showOptions("iconStyle")}/>:null}
              <MenuSeparator class="h-px my-1 bg-border"/>
              <MenuItem accessibilityLabel="隐藏超时代理" checked={appearance().hideTimeout} class={menuRow} onSelect={()=>updateAppearance("hideTimeout",!appearance().hideTimeout)}>
                <ProxyGlyph name="eyeOff"/><Text class={"flex-1 min-w-0 text-sm "+ink}>隐藏超时代理</Text>
                {appearance().hideTimeout?<View testID="proxy-option-check-timeout"><ProxyGlyph name="check" highlighted size={18}/></View>:null}
              </MenuItem>
            </>}
        </View>
      </Menu>
    </View>:null}

    {tabStyle()&&active()&&(platform.desktop||groupNames().length===1)?<View testID="proxy-group-heading" class="min-w-0 gap-1 px-1">
      <Text class={"text-sm font-semibold "+ink} style={{numberOfLines:1}}>{active()?.name}</Text>
      <Text class={"text-xs "+subtle} style={{numberOfLines:1}}>{groupTypes[active()?.type??""]??active()?.type??""}{mode()?" · "+(modes[mode()]??mode()):""}</Text>
    </View>:null}
    {tabStyle()&&groupNames().length > 1 ? <View class="flex-row h-12 flex-none min-w-0 items-center gap-2" testID="proxy-group-row">
      <View class="flex-1 h-12 min-w-0 overflow-hidden" onLayout={({bounds}) => stripWidth.set(bounds.size.width)}>
        <Scroll ref={node => { tabs = node; }} horizontal scrollbar={false} fadingEdgeLength={24} class="h-12 flex-none" style={{width: stripWidth() || undefined}}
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
        {...popupMotion("top right")}
        trigger={<Button accessibilityLabel="所有代理组" testID="proxy-group-picker" class={"w-12 h-12 shrink-0 rounded-full items-center justify-center active:opacity-70 " + tonal}
          onPress={() => {groupSearch.set("");overview.set(true);}}>
          <ProxyGlyph name="down" size={22}/>
        </Button>}>
        <Input value={groupSearch()} onChange={({value}) => groupSearch.set(value)} placeholder="搜索代理组" class={field}/>
        {groupsInPicker().map(name=><MenuItem accessibilityLabel={"打开代理组 "+name}
          checked={activeName()===name} role="menuitemradio" class={"min-h-[48px] rounded-xl px-3 flex-row items-center gap-2 active:opacity-70 "+(activeName()===name?selected:"")}
          onSelect={()=>choose(name)}>
          <Text class={"text-sm flex-1 min-w-0 "+ink} style={{numberOfLines:1}}>{name}</Text>
          {activeName()===name?<View testID={"proxy-group-check-"+name}><ProxyGlyph name="check" highlighted size={18}/></View>:null}
        </MenuItem>)}
        {groupsInPicker().length===0?<Text class={"p-3 text-sm "+subtle}>没有匹配的代理组</Text>:null}
      </Menu>
    </View> : null}

    {tabStyle()&&active()?.fixed && props.onUnfix ? <View class="flex-row items-center gap-2">
      <Text class={"flex-1 min-w-0 text-xs " + subtle} style={{numberOfLines: 1}}>{"已固定：" + active()?.fixed}</Text>
      <Tool text="恢复自动" disabled={blocked()} onPress={() => { const group = active(); if (group) void props.onUnfix?.(group.name); }}/>
    </View> : null}

    {tabStyle()?<View class="flex-1 min-h-0 overflow-hidden" {...(!platform.desktop ? pan.panHandlers : {})}>
      <View class="flex-1 min-h-0" style={motion.style}>
        <List scrollbar={platform.desktop} testID="proxy-nodes" ref={node=>{list=node;}} each={rows()} keyExtractor={row=>JSON.stringify([row.group.name,row.node.name])}
          numColumns={columns()} estimatedItemSize={appearance().size==="loose"?130:112} class="flex-1 min-h-0" contentClass="gap-2 pb-3" contentStyle={{...pagePadding(0,24),gap:8}}
          empty={empty}>{item=><NodeCard group={item().group} node={item().node}/>}</List>
      </View>
    </View>:<List scrollbar={platform.desktop} testID="proxy-nodes" ref={node=>{list=node;}} each={groupRows()} initialScrollIndex={Math.max(0,groupRows().findIndex(row=>row.group.name===activeName()&&row.nodes===null))}
      keyExtractor={row=>JSON.stringify([row.group.name,row.nodes?.[0]?.name??null])}
      estimatedItemSize={100} class="flex-1 min-h-0" contentStyle={pagePadding(0,24)}
      empty={empty}>{item=><View class={item().last?"mb-2":""}>
        {item().nodes===null?<View>
          <GroupHeader group={item().group} last={item().last}/>
          {isExpanded(item().group.name)&&item().group.fixed&&props.onUnfix?<View class="bg-card flex-row items-center gap-2 px-3 pb-2">
            <Text class={"text-xs flex-1 min-w-0 "+subtle} style={{numberOfLines:1}}>{"已固定："+item().group.fixed}</Text>
            <Tool text="恢复自动" disabled={blocked()} onPress={()=>void props.onUnfix?.(item().group.name)}/>
          </View>:null}
        </View>:<View class={"bg-card px-2 pb-2 flex-row items-stretch gap-2 min-w-0 "+(item().last?"rounded-b-[20px] corner-squircle":"")}>
          {item().nodes!.map(node=><View class="flex-1 min-w-0"><NodeCard group={item().group} node={node}/></View>)}
          {Array.from({length:columns()-item().nodes!.length},() => <View class="flex-1 min-w-0"/>)}
        </View>}
      </View>}</List>}
  </View>;
}
