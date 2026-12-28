import { computed, List, reduceMotion, Scroll, signal, Text, View, windowSize } from "nsh";
import { AlertDialog, Button, Input, Menu, MenuItem, Sheet, Switch } from "nsh/base";
import type { ToolProps } from "./tools";
import { pagePadding } from "./chrome";

type Overlay = {prepend:string[];append:string[];delete:string[];replace:Record<string,string>};
type Provider = {name:string;behavior?:string;vehicleType?:string;format?:string;ruleCount?:number;updatedAt?:string};
type State = {configured:boolean;id:string|null;revision:string;original:string[];effective:string[];overlay:Overlay;policies:string[];ruleSets:string[];subRules:string[];providers:Provider[];providerError?:string|null};
type RuleRow = {raw:string;source:"prepend"|"original"|"append"|"deleted";index:number;original?:string};
type Editor = {row?:RuleRow;position:"prepend"|"append"};
type ProviderResult = {name:string;ok:boolean;error?:string};
const state=signal<State|null>(null);
const search=signal("");
const editor=signal<Editor|null>(null);
const providerSheet=signal(false);
const providerResults=signal<ProviderResult[]>([]);
const updateInFlight=signal("");
const ruleType=signal("DOMAIN-SUFFIX");
const condition=signal("");
const policy=signal("DIRECT");
const noResolve=signal(false);
const rawMode=signal(false);
const rawText=signal("");
const position=signal<"prepend"|"append">("prepend");
const invalid=signal("");
const types=["DOMAIN","DOMAIN-SUFFIX","DOMAIN-KEYWORD","DOMAIN-REGEX","DOMAIN-WILDCARD","GEOSITE","GEOIP","SRC-GEOIP","IP-ASN","SRC-IP-ASN","IP-CIDR","IP-CIDR6","SRC-IP-CIDR","IP-SUFFIX","SRC-IP-SUFFIX","SRC-PORT","DST-PORT","IN-PORT","DSCP","PROCESS-NAME","PROCESS-PATH","PROCESS-NAME-REGEX","PROCESS-PATH-REGEX","PROCESS-NAME-WILDCARD","PROCESS-PATH-WILDCARD","NETWORK","UID","IN-TYPE","IN-USER","IN-NAME","REMATCH-NAME","SUB-RULE","RULE-SET","AND","OR","NOT","MATCH"];
const resolvingTypes=["GEOIP","IP-ASN","IP-CIDR","IP-CIDR6","IP-SUFFIX","RULE-SET"];
const placeholders:Record<string,string>={"DOMAIN":"example.com","DOMAIN-SUFFIX":"example.com","DOMAIN-KEYWORD":"example","DOMAIN-REGEX":"example.*","GEOSITE":"youtube","GEOIP":"CN","SRC-GEOIP":"CN","IP-ASN":"13335","SRC-IP-ASN":"9808","IP-CIDR":"10.0.0.0/8","IP-CIDR6":"2001:db8::/32","SRC-IP-CIDR":"192.168.1.0/24","IP-SUFFIX":"8.8.8.8/24","SRC-PORT":"443","DST-PORT":"443","IN-PORT":"7890","DSCP":"4","PROCESS-NAME":"curl","PROCESS-PATH":"/usr/bin/curl","NETWORK":"tcp","UID":"1000","AND":"((DOMAIN,example.com),(NETWORK,TCP))","OR":"((DOMAIN,example.com),(NETWORK,UDP))","NOT":"((DOMAIN,example.com))","SUB-RULE":"(NETWORK,tcp)","DOMAIN-WILDCARD":"*.example.com"};
const emptyOverlay=():Overlay=>({prepend:[],append:[],delete:[],replace:{}});
const card="rounded-[20px] bg-card overflow-hidden";
const field="h-11 rounded-xl bg-muted px-3 text-sm text-foreground";
const action="h-11 px-3 items-center justify-center rounded-full shrink-0 bg-muted active:scale-[0.97] transition-transform duration-150 motion-reduce:transition-none";
const menuMotion=()=>({align:"end" as const,placement:"bottom" as const,presentation:"popover" as const,offset:8,margin:12,popupClass:"rounded-[20px] bg-card p-1.5 min-w-[150px] max-h-[340px]",popupStyle:{boxShadow:"0 4px 18px #00000026",transformOrigin:"top right" as const,transitionProperty:reduceMotion()?"none":"opacity, transform",transitionDuration:180,transitionTimingFunction:"ease-out" as const},popupStartingStyle:reduceMotion()?undefined:{opacity:0,transform:[{scale:.84}]},popupEndingStyle:reduceMotion()?undefined:{opacity:0,transform:[{scale:.92}]}});
function splitRule(raw:string) {
  const [kind,...fields]=raw.split(",").map(value=>value.trim());
  const type=kind.toUpperCase();
  if(type==="MATCH")return {type,condition:"",policy:fields[0]??"",flags:fields.slice(1)};
  // Logical and regex payloads may contain commas. Mihomo itself treats
  // their final field as policy; other rule types use field three.
  if(["AND","OR","NOT","SUB-RULE","DOMAIN-REGEX","PROCESS-NAME-REGEX","PROCESS-PATH-REGEX"].includes(type))
    return {type,condition:fields.slice(0,-1).join(","),policy:fields.at(-1)??"",flags:[]};
  return {type,condition:fields[0]??"",policy:fields[1]??"",flags:fields.slice(2)};
}
function rowsFor(data:State):RuleRow[] {
  const overlay=data.overlay;
  const before=overlay.prepend.map((raw,index):RuleRow=>({raw,index,source:"prepend"}));
  const inherited=data.original.filter(raw=>!overlay.delete.includes(raw)).map((original,index):RuleRow=>({raw:overlay.replace[original]??original,index,source:"original",original}));
  const after=overlay.append.map((raw,index):RuleRow=>({raw,index,source:"append"}));
  const fallback=inherited.findIndex(row=>splitRule(row.raw).type.toUpperCase()==="MATCH");
  if(fallback>=0)inherited.splice(fallback,0,...after);
  return [...before,...inherited,...(fallback<0?after:[]),...data.original.filter(raw=>overlay.delete.includes(raw)).map((raw,index):RuleRow=>({raw,index,source:"deleted",original:raw}))];
}
export async function openRules(props:ToolProps) {
  state.set(null);search.set("");editor.set(null);providerSheet.set(false);providerResults.set([]);
  props.go("rules");
  const data=await props.run(()=>props.command<State>("rules-read"));
  if(data?.overlay)state.set(data);
}
async function read(props:ToolProps) {
  const data=await props.run(()=>props.command<State>("rules-read"));
  if(data?.overlay)state.set(data);
}
async function save(props:ToolProps,overlay:Overlay) {
  const data=state();
  if(!data?.configured)return false;
  const value=await props.mutate("rules-save",{id:data.id,revision:data.revision,overlay},"已应用规则") as State|undefined;
  if(!value?.overlay)return false;
  state.set(value);return true;
}
function draftOverlay():Overlay {
  const current=state()!.overlay;
  return {prepend:[...current.prepend],append:[...current.append],delete:[...current.delete],replace:{...current.replace}};
}
function openEditor(row?:RuleRow) {
  const parsed=row?splitRule(row.raw):{type:"DOMAIN-SUFFIX",condition:"",policy:"DIRECT",flags:[]};
  ruleType.set(parsed.type);condition.set(parsed.condition);policy.set(parsed.policy);noResolve.set(parsed.flags.includes("no-resolve"));
  rawText.set(row?.raw??"");rawMode.set(!types.includes(parsed.type)||parsed.flags.some(flag=>flag!=="no-resolve")||(!resolvingTypes.includes(parsed.type)&&parsed.flags.length>0));
  position.set(row?.source==="append"?"append":"prepend");
  invalid.set("");editor.set({row,position:position()});
}
function formattedRule() {
  if(rawMode())return rawText().trim();
  return [ruleType(),...(ruleType()==="MATCH"?[]:[condition().trim()]),policy(),...(resolvingTypes.includes(ruleType())&&noResolve()?["no-resolve"]:[])].join(",");
}
async function commitEditor(props:ToolProps) {
  const data=state(),entry=editor();
  if(!data?.configured||!entry)return;
  const raw=formattedRule();
  if(!raw||(!rawMode()&&(!policy()||(ruleType()!=="MATCH"&&!condition().trim())))){
    invalid.set("请填写规则内容及策略");return;
  }
  const overlay=draftOverlay();
  const row=entry.row;
  if(splitRule(raw).type==="MATCH"&&(!row||splitRule(row.raw).type!=="MATCH")&&data.effective.some(rule=>splitRule(rule).type==="MATCH")){
    invalid.set("已存在 MATCH，请编辑现有兜底规则");return;
  }
  if(!row){
    (position()==="prepend"&&splitRule(raw).type!=="MATCH"?overlay.prepend:overlay.append).push(raw);
  }
  if(row?.source==="original"){
    if(raw===row.original)delete overlay.replace[row.original!];
    else overlay.replace[row.original!]=raw;
  }
  if(row?.source==="prepend"||row?.source==="append"){
    overlay[row.source][row.index]=raw;
  }
  // Mihomo validates the complete rule and applies it transactionally.
  if(await save(props,overlay))editor.set(null);
  else invalid.set("未应用，请检查规则类型、条件和策略");
}
async function remove(props:ToolProps,row:RuleRow) {
  const overlay=draftOverlay();
  if(row.source==="deleted"){
    overlay.delete=overlay.delete.filter(raw=>raw!==row.original);
    await save(props,overlay);return;
  }
  if(row.source==="original"){
    overlay.delete.push(row.original!);
    delete overlay.replace[row.original!];
  }
  if(row.source==="prepend"||row.source==="append")overlay[row.source].splice(row.index,1);
  await save(props,overlay);
}
async function move(props:ToolProps,row:RuleRow,target:"prepend"|"append"|"up"|"down") {
  const overlay=draftOverlay();
  if(target==="up"||target==="down"){
    if(row.source!=="prepend"&&row.source!=="append")return;
    const values=overlay[row.source],index=row.index+(target==="up"?-1:1);
    if(index<0||index>=values.length)return;
    [values[row.index],values[index]]=[values[index],values[row.index]];
    await save(props,overlay);return;
  }
  if(row.source==="original"){overlay.delete.push(row.original!);delete overlay.replace[row.original!];}
  if(row.source==="prepend"||row.source==="append")overlay[row.source].splice(row.index,1);
  if(target==="prepend")overlay.prepend.unshift(row.raw);
  if(target==="append")overlay.append.push(row.raw);
  await save(props,overlay);
}
function ToolButton(props:{label:string;text?:string;primary?:boolean;disabled?:boolean;action:()=>void}) {
  return <Button accessibilityLabel={props.label} onPress={props.action} disabled={props.disabled} class={action+(props.primary?" bg-primary":"")}><Text class={"text-sm font-semibold "+(props.primary?"text-primary-foreground":"text-foreground")}>{props.text??props.label}</Text></Button>;
}
function Item(props:{label:string;action:()=>void;disabled?:boolean;selected?:boolean}) {
  return <MenuItem accessibilityLabel={props.label} disabled={props.disabled} class="min-h-11 px-3 rounded-xl flex-row items-center gap-3 active:bg-muted" onSelect={props.action}><Text class="flex-1 min-w-0 text-sm text-foreground">{props.label}</Text>{props.selected?<Text class="text-primary">✓</Text>:null}</MenuItem>;
}
function Choice(props:{label:string;value:string;values:string[];change:(value:string)=>void;disabled?:boolean}) {
  return <View class="gap-1"><Text class="text-xs text-muted-foreground">{props.label}</Text><Menu {...menuMotion()} align="start" trigger={<Button accessibilityLabel={props.label} disabled={props.disabled} class="min-h-12 rounded-xl bg-muted px-3 flex-row items-center justify-between gap-2"><Text class="flex-1 min-w-0 text-sm text-foreground" style={{numberOfLines:1}}>{props.value||"请选择"}</Text><Text class="text-muted-foreground">⌄</Text></Button>}>{props.values.map(value=><Item label={value} selected={props.value===value} action={()=>props.change(value)}/>)}</Menu></View>;
}
function EditorSheet(props:ToolProps) {
  const close=()=>{editor.set(null);invalid.set("");};
  const configuredSets=()=>ruleType()==="RULE-SET"?state()!.ruleSets:[];
  return <Sheet accessibilityLabel="规则编辑器" open={editor()!==null} popupClass="bg-card rounded-t-[28px] p-4 gap-3" closeOnSwipe closeOnBackdropPress={!props.busy()} closeOnEscape={!props.busy()} onOpenChange={({open})=>{if(!open&&!props.busy())close();}}>
    {editor()?<View class="gap-3"><View class="flex-row items-center justify-between gap-2"><Text class="text-xl font-semibold text-foreground">{editor()?.row?"编辑规则":"添加规则"}</Text><ToolButton label={rawMode()?"可视化":"高级"} action={()=>{if(!rawMode())rawText.set(formattedRule());if(rawMode()){const parsed=splitRule(rawText());if(!types.includes(parsed.type)||parsed.flags.some(flag=>flag!=="no-resolve")||(!resolvingTypes.includes(parsed.type)&&parsed.flags.length>0)){invalid.set("该规则需使用高级模式");return;}ruleType.set(parsed.type);condition.set(parsed.condition);policy.set(parsed.policy);noResolve.set(parsed.flags.includes("no-resolve"));}rawMode.set(!rawMode());invalid.set("");}}/></View>
    <Scroll class="max-h-[420px]" contentClass="gap-3 pb-1" style={{maxHeight:Math.max(160,windowSize().height*.48)}}>
      {rawMode()?<Input multiline accessibilityLabel="规则文本" class="min-h-[100px] rounded-xl bg-muted p-3 text-foreground" value={rawText()} onChange={({value})=>rawText.set(value)} placeholder="DOMAIN-SUFFIX,example.com,DIRECT"/>:<View class="gap-3"><Choice label="规则类型" value={ruleType()} values={types} change={value=>{const wasSub=ruleType()==="SUB-RULE";ruleType.set(value);condition.set("");noResolve.set(false);if(value==="SUB-RULE")policy.set(state()?.subRules[0]??"");if(wasSub&&value!=="SUB-RULE")policy.set("DIRECT");if(value==="MATCH")position.set("append");}}/>
        {ruleType()!=="MATCH"?configuredSets().length>0?<Choice label="规则内容" value={condition()} values={configuredSets()} change={condition.set}/>:<View class="gap-1"><Text class="text-xs text-muted-foreground">规则内容</Text><Input accessibilityLabel="规则内容" class={field} placeholder={placeholders[ruleType()]??"请输入匹配内容"} value={condition()} onChange={({value})=>condition.set(value)}/></View>:null}
        <Choice label={ruleType()==="SUB-RULE"?"目标子规则":"代理策略"} value={policy()} values={[...new Set([policy(),...(ruleType()==="SUB-RULE"?state()?.subRules??[]:state()?.policies??[])])].filter(Boolean)} change={policy.set}/>
        {resolvingTypes.includes(ruleType())?<View class="min-h-11 flex-row items-center justify-between"><Text class="text-sm text-foreground">no-resolve</Text><Switch checked={noResolve()} accessibilityLabel="不解析 DNS" onChange={({checked})=>noResolve.set(checked)} trackClass="w-12 h-7 rounded-full bg-muted checked:bg-primary p-1" thumbClass="w-5 h-5 rounded-full bg-card checked:translate-x-5 transition-transform duration-200"/></View>:null}
      </View>}
      {!editor()?.row?<View class="gap-1"><Text class="text-xs text-muted-foreground">插入位置</Text><View class="flex-row gap-2">{(["prepend","append"] as const).map(value=><Button accessibilityLabel={value==="prepend"?"前置规则":"后置规则"} selected={position()===value} disabled={value==="prepend"&&ruleType()==="MATCH"} onPress={()=>position.set(value)} class={"flex-1 min-h-11 items-center justify-center rounded-xl "+(position()===value?"bg-accent":"bg-muted")}><Text class="text-sm text-foreground">{value==="prepend"?"前置":"后置（兜底前）"}</Text></Button>)}</View></View>:null}
    </Scroll>{invalid()?<Text class="text-sm text-destructive">{invalid()}</Text>:null}<View class="flex-row gap-2"><Button class="flex-1 min-h-12 rounded-full bg-muted justify-center items-center" disabled={props.busy()} onPress={close}><Text class="text-foreground">取消</Text></Button><Button accessibilityLabel="保存规则" class="flex-1 min-h-12 rounded-full bg-primary justify-center items-center" disabled={props.busy()} onPress={()=>void commitEditor(props)}><Text class="font-semibold text-primary-foreground">保存并应用</Text></Button></View></View>:null}
  </Sheet>;
}
async function updateProviders(props:ToolProps,name?:string) {
  updateInFlight.set(name??"*");
  const result=await props.mutate(name?"rules-provider-update":"rules-providers-update",name?{name}:{}) as {results:ProviderResult[];providers:Provider[]}|undefined;
  if(result){providerResults.set(result.results);const data=state();if(data)state.set({...data,providers:result.providers,providerError:null});}
  updateInFlight.set("");
}
function ProviderSheet(props:ToolProps) {
  const providers=()=>state()?.providers??[];
  const result=(name:string)=>providerResults().find(entry=>entry.name===name);
  return <Sheet open={providerSheet()} accessibilityLabel="规则集管理" popupClass="bg-card rounded-t-[28px] p-4 gap-3" closeOnSwipe closeOnEscape={!props.busy()} closeOnBackdropPress={!props.busy()} onOpenChange={({open})=>providerSheet.set(open)}>
    <View class="flex-row items-center gap-2"><Text class="flex-1 min-w-0 font-semibold text-xl text-foreground">规则集</Text><ToolButton label="更新全部规则集" text={updateInFlight()==="*"?"更新中…":"全部更新"} primary disabled={props.busy()||!providers().length} action={()=>void updateProviders(props)}/></View>
    <Scroll class="min-h-12 max-h-[420px]" style={{maxHeight:Math.max(130,windowSize().height*.54)}} contentClass="gap-2">
      {state()?.providerError?<View class="p-3 rounded-xl bg-muted gap-2"><Text class="text-sm text-destructive">{state()?.providerError}</Text><ToolButton label="重试加载规则集" action={()=>void read(props)} disabled={props.busy()}/></View>:null}
      {!providers().length&&!state()?.providerError?<Text class="text-muted-foreground text-sm py-4 text-center">当前配置没有规则集</Text>:null}
      {providers().map(provider=><View class="flex-row items-center gap-2 bg-muted p-3 rounded-xl"><View class="flex-1 min-w-0 gap-1"><Text class="font-semibold text-sm text-foreground">{provider.name}</Text><Text class="text-xs text-muted-foreground">{[provider.behavior,provider.vehicleType,provider.format,typeof provider.ruleCount==="number"?provider.ruleCount+" 条":""].filter(Boolean).join(" · ")}</Text>{provider.updatedAt?<Text class="text-xs text-muted-foreground">{new Date(provider.updatedAt).toLocaleString()}</Text>:null}{result(provider.name)?<Text class={"text-xs "+(result(provider.name)?.ok?"text-primary":"text-destructive")}>{result(provider.name)?.ok?"更新成功":result(provider.name)?.error}</Text>:null}</View><ToolButton label={"更新规则集 "+provider.name} text={updateInFlight()===provider.name||updateInFlight()==="*"?"…":"↻"} disabled={props.busy()} action={()=>void updateProviders(props,provider.name)}/></View>)}
    </Scroll><ToolButton label="关闭规则集" action={()=>providerSheet.set(false)}/>
  </Sheet>;
}
function RuleCard(props:ToolProps&{row:RuleRow}) {
  const parsed=()=>splitRule(props.row.raw);
  const deleted=()=>props.row.source==="deleted";
  const local=()=>props.row.source==="prepend"||props.row.source==="append";
  const origin=()=>deleted()?"已移除":local()?props.row.source==="prepend"?"前置":"后置":props.row.raw!==props.row.original?"已覆写":"";
  return <View class={card+" flex-row gap-1 items-center px-3 py-2 min-h-[68px]"}><Button class="flex-1 min-w-0 gap-1 items-start justify-center min-h-12" accessibilityLabel={"编辑规则 "+props.row.raw} disabled={props.busy()||deleted()} onPress={()=>openEditor(props.row)}>
    <Text class={"font-semibold text-sm "+(deleted()?"text-muted-foreground line-through":"text-foreground")} style={{numberOfLines:2}}>{parsed().condition||parsed().type}</Text><View class="flex-row flex-wrap gap-1 items-center"><Text class="text-xs text-muted-foreground" style={{numberOfLines:1}}>{parsed().type}</Text><Text class={"text-xs px-2 py-0.5 rounded-full "+(parsed().policy.startsWith("REJECT")?"text-destructive bg-muted":"text-primary bg-accent")} style={{numberOfLines:1}}>{parsed().policy}</Text>{origin()?<Text class="text-xs text-muted-foreground">{origin()}</Text>:null}</View>
  </Button><Menu {...menuMotion()} trigger={<Button accessibilityLabel={"规则操作 "+props.row.raw} disabled={props.busy()} class="w-11 h-11 shrink-0 items-center justify-center rounded-full active:bg-muted"><Text class="text-xl text-foreground">⋯</Text></Button>}>
    {deleted()?<Item label="恢复规则" action={()=>void remove(props,props.row)}/>:<View class="gap-1"><Item label="编辑" action={()=>openEditor(props.row)}/>{local()?<><Item label="上移" disabled={parsed().type==="MATCH"||props.row.index===0} action={()=>void move(props,props.row,"up")}/><Item label="下移" disabled={props.row.index>=state()!.overlay[props.row.source as "prepend"|"append"].length-1} action={()=>void move(props,props.row,"down")}/></>:null}<Item label="移至前置" disabled={parsed().type==="MATCH"||props.row.source==="prepend"&&props.row.index===0} action={()=>void move(props,props.row,"prepend")}/><Item label="移至后置" disabled={parsed().type==="MATCH"||props.row.source==="append"} action={()=>void move(props,props.row,"append")}/><Item label="删除" action={()=>void remove(props,props.row)}/></View>}
  </Menu></View>;
}
export function RulesPage(props:ToolProps) {
  const list=computed(()=>{const current=state();if(!current)return [];const query=search().trim().toLowerCase();return rowsFor(current).filter(row=>row.raw.toLowerCase().includes(query));});
  const reset=async()=>{const result=await AlertDialog.show({title:"恢复原始规则",description:"清除本配置的前置、后置、删除和覆写规则？",actions:[{id:"cancel",label:"取消",role:"cancel"},{id:"reset",label:"恢复",role:"destructive"}]});if(result.action==="reset")await save(props,emptyOverlay());};
  return <View class="flex-1 min-h-0 px-3 gap-2">
    <View class="flex-row items-center gap-1"><Input testID="page-search" accessibilityLabel="搜索规则" class={"flex-1 min-w-0 "+field} placeholder="搜索规则" value={search()} onChange={({value})=>search.set(value)}/>
      <ToolButton label="添加规则" text="＋" disabled={props.busy()||!state()?.configured} primary action={()=>openEditor()}/><ToolButton label="规则集" disabled={props.busy()||!state()?.configured} action={()=>{providerResults.set([]);providerSheet.set(true);}}/>
      <Menu {...menuMotion()} trigger={<Button accessibilityLabel="规则页操作" class="w-10 h-11 rounded-full items-center justify-center"><Text class="text-xl text-foreground">⋯</Text></Button>}><Item label="刷新" disabled={props.busy()} action={()=>void read(props)}/><Item label="恢复原始规则" disabled={props.busy()||!state()?.configured} action={()=>void reset()}/></Menu>
    </View>
    <List testID="rules-list" each={list()} keyExtractor={(item,index)=>item.source+"-"+item.index+"-"+index+"-"+item.raw} estimatedItemSize={74} class="flex-1 min-h-0" contentClass="gap-2" contentStyle={{...pagePadding(0,12),gap:8}} empty={()=><View class="items-center gap-3 py-6"><Text class="text-muted-foreground">{state()?.configured?"暂无匹配规则":state()?"请先选择配置":props.busy()?"正在读取规则":"规则加载失败"}</Text>{!state()&&!props.busy()?<ToolButton label="重新读取规则" action={()=>void read(props)}/>:null}</View>}>{row=><RuleCard {...props} row={row()}/>}</List>
    <EditorSheet {...props}/><ProviderSheet {...props}/>
  </View>;
}
