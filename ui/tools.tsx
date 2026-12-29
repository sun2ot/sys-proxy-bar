import { appInfo, Canvas, effect, Image, platform, Scroll, signal, Text, View } from "nsh";
import { palette, preferences } from "./theme";
import { AppearancePage } from "./appearance";
import { NetworkPage, openNetwork } from "./network";
import { Button, Link, Switch } from "nsh/base";
import relayIcon from "./assets/relay-app.svg";
import { DnsPage, openDns } from "./dns";
import { GeoPage, openGeo } from "./geo";
import { openRules } from "./rules";
import { pagePadding } from "./chrome";
import type { JSX } from "nsh/jsx-runtime";

export type ToolPage = "tools" | "network" | "dns" | "geo" | "theme" | "about";
type Destination = ToolPage | "connections" | "logs" | "rules";
type Animation = "fade" | "slide";
export type ToolProps = {
  go:(page:Destination)=>void;
  busy:()=>boolean;
  running:()=>boolean;
  mode:()=>string|undefined;
  vpnConnected:()=>boolean;
  systemProxy:()=>boolean;
  tun:()=>boolean;
  port:()=>number|undefined;
  version:()=>string|undefined;
  animation:()=>Animation;
  setAnimation:(value:Animation)=>void;
  mutate:(name:string,params?:Record<string,unknown>,success?:string)=>Promise<unknown>;
  toggleVpn:()=>void;
  toggleDesktop:(kind:"proxy"|"tun")=>void;
  appRouting:()=>void;
  command:<T>(name:string,params?:Record<string,unknown>)=>Promise<T>;
  run:<T>(work:()=>Promise<T>,success?:string)=>Promise<T|undefined>;
};

const ink="text-foreground";
const subtle="text-muted-foreground";
const accent="text-primary";
const surface="bg-card";
const row="flex-row items-center min-h-[58px] px-4 gap-3";
const section="rounded-[26px] corner-squircle overflow-hidden "+surface;
const content="px-3 pb-6 gap-4";
const isAndroid=platform.os==="android";
const isDesktop=platform.os==="linux"||platform.os==="windows";
const isLinux=platform.os==="linux";
const startupEnabled=signal<boolean|undefined>(undefined);
const startupLoaded=signal(false);

function Icon(props:{name:string}) {
  return <Canvas style={{width:23,height:23}} draw={(cx,size)=>{
    cx.scale(size.width/24,size.height/24);cx.strokeStyle=props.name==="chevron"?palette().muted:preferences().filledIcons?palette().onPrimary:palette().muted;
    cx.fillStyle=cx.strokeStyle;cx.lineWidth=1.75;cx.lineCap="round";cx.lineJoin="round";
    const path=(points:number[][])=>{cx.beginPath();points.forEach((p,i)=>i?cx.lineTo(p[0],p[1]):cx.moveTo(p[0],p[1]));cx.stroke();};
    const circle=(x:number,y:number,r:number)=>{cx.beginPath();cx.arc(x,y,r,0,Math.PI*2);cx.stroke();};
    switch(props.name){
      case "network":circle(12,12,9);path([[3,12],[21,12]]);cx.beginPath();cx.ellipse(12,12,4,9,0,0,Math.PI*2);cx.stroke();break;
      case "dns":for(const y of [3,12]){cx.beginPath();cx.roundRect(3,y,18,8,2);cx.stroke();circle(7,y+4,1);}break;
      case "geo":circle(12,12,9);path([[3,12],[21,12]]);cx.beginPath();cx.ellipse(12,12,4,9,0,0,Math.PI*2);cx.stroke();break;
      case "access":for(const x of [4,14])for(const y of [4,14]){cx.beginPath();cx.roundRect(x,y,6,6,1);cx.stroke();}break;
      case "theme":circle(12,12,8);path([[12,4],[12,20]]);cx.beginPath();cx.arc(12,12,7,-Math.PI/2,Math.PI/2);cx.closePath();cx.fill();break;
      case "connections":circle(12,4,2);circle(4,19,2);circle(20,19,2);path([[11,6],[5,17]]);path([[13,6],[19,17]]);path([[6,19],[18,19]]);break;
      case "rules":path([[5,3],[19,3],[19,21],[5,21],[5,3]]);for(const y of [8,12,16])path([[8,y],[16,y]]);break;
      case "logs":for(const y of [6,12,18]){circle(4,y,0.5);path([[8,y],[20,y]]);}break;
      case "about":circle(12,12,9);circle(12,7,0.7);path([[12,11],[12,16]]);break;
      case "github":path([[14,3],[21,3],[21,10]]);path([[21,3],[11,13]]);path([[11,3],[3,3],[3,21],[21,21],[21,13]]);break;
      default:path([[9,6],[15,12],[9,18]]);break;
    }
  }}/>;
}
function Section(props:{title?:string;children:JSX.Element}) {
  return <View class="gap-2">{props.title?<Text class={"px-4 text-xs font-semibold "+accent}>{props.title}</Text>:null}<View class={section}>{props.children}</View></View>;
}
function Entry(props:{label:string;icon?:string;value?:string;action:()=>void;disabled?:boolean}) {
  return <Button accessibilityLabel={props.label} class={row+" active:bg-muted transition-colors duration-200 motion-reduce:transition-none"} disabled={props.disabled} onPress={props.action}>
    {props.icon?<View class={"w-9 h-9 items-center justify-center rounded-[10px] "+(preferences().filledIcons?"bg-primary":"")}><Icon name={props.icon}/></View>:null}<Text class={"flex-1 text-base "+ink}>{props.label}</Text>
    {props.value?<Text class={"text-sm "+subtle}>{props.value}</Text>:null}<Icon name="chevron"/>
  </Button>;
}
function Info(props:{label:string;value:string}) {return <View class={row}><Text class={"flex-1 text-base "+ink}>{props.label}</Text><Text class={"text-sm "+subtle}>{props.value}</Text></View>;}
type StartupState={enabled:boolean};
async function readStartup(props:ToolProps) {
  const value=await props.run(()=>props.command<StartupState>("startup-read"));
  if(value&&typeof value.enabled==="boolean")startupEnabled.set(value.enabled);
}
async function saveStartup(props:ToolProps,enabled:boolean) {
  const value=await props.run(()=>props.command<StartupState>("startup-save",{enabled}),"已更新开机自启动设置");
  if(value&&typeof value.enabled==="boolean")startupEnabled.set(value.enabled);
}
function StartupEntry(props:ToolProps) {
  effect(()=>{if(startupLoaded())return;startupLoaded.set(true);void readStartup(props);});
  return <View class={row+" min-h-[68px] py-2.5"}>
    <View class="flex-1 min-w-0 gap-1"><Text class={"text-base "+ink}>开机自启动</Text><Text class={"text-sm "+subtle}>登录桌面时自动启动 Relay</Text></View>
    <Switch accessibilityLabel="开机自启动" checked={startupEnabled()===true} disabled={props.busy()||startupEnabled()===undefined} onChange={({checked})=>void saveStartup(props,checked)} trackClass="w-12 h-7 rounded-full bg-muted checked:bg-primary p-1" thumbClass="w-5 h-5 rounded-full bg-card checked:bg-primary-foreground checked:translate-x-5 transition-transform duration-200"/>
  </View>;
}
export function ToolsPage(props:ToolProps) {
  return <Scroll scrollbar={platform.desktop} class="flex-1 min-h-0" contentClass={content} contentStyle={{...pagePadding(0,24),paddingLeft:12,paddingRight:12,gap:16}}>
    <Section><Entry icon="connections" label="请求" action={()=>props.go("connections")}/><Entry icon="rules" label="规则" action={()=>void openRules(props)}/><Entry icon="logs" label="日志" action={()=>props.go("logs")}/></Section>
    <Section title="核心"><Entry icon="network" label="网络" action={()=>void openNetwork(props)}/><Entry icon="dns" label="DNS" action={()=>void openDns(props)}/>{isDesktop?<Entry icon="geo" label="Geo 资源" action={()=>void openGeo(props)}/>:null}{isAndroid?<Entry icon="access" label="访问控制" action={props.appRouting}/>:null}</Section>
    <Section title="设置"><Entry icon="theme" label="主题" action={()=>props.go("theme")}/>{isLinux?<StartupEntry {...props}/>:null}</Section>
    <Section title="其他"><Entry icon="about" label="关于" action={()=>props.go("about")}/></Section>
  </Scroll>;
}
export function ToolSettingsPage(props:ToolProps&{value:Exclude<ToolPage,"tools">}) {
  if(props.value==="network")return <NetworkPage {...props}/>;
  if(props.value==="dns")return <DnsPage {...props}/>;
  if(props.value==="geo")return <GeoPage {...props}/>;
  if(props.value==="theme")return <AppearancePage animation={props.animation} setAnimation={props.setAnimation} desktop={platform.desktop}/>;
  return <Scroll scrollbar={platform.desktop} class="flex-1 min-h-0" contentClass={content}
    contentStyle={{...pagePadding(0,24),paddingLeft:12,paddingRight:12,gap:16}}>
    <View class="items-center py-8 gap-3">
      <Image testID="about-relay-icon" accessibilityLabel="Relay 图标" src={relayIcon} class="w-24 h-24" fadeDuration={0} style={{objectFit:"contain"}}/>
      <Text class={"text-2xl font-semibold "+ink}>Relay</Text>
      <Text testID="about-app-version" class={"text-sm "+subtle}>{appInfo().version??"—"}</Text>
    </View>
    <Section>
      <Info label="代理核心" value="Mihomo"/>
      <Info label="核心版本" value={props.version()??"—"}/>
      <Info label="界面" value="Native Shell"/>
      <Link href="https://github.com/sun2ot/sys-proxy-bar" accessibilityLabel="GitHub 项目" testID="about-github" class={row+" active:bg-muted"}>
        <View class="flex-1 min-w-0 py-3 gap-1">
          <Text class={"text-base "+ink}>GitHub</Text>
          <Text class={"text-sm "+subtle}>github.com/sun2ot/sys-proxy-bar</Text>
        </View>
        <Icon name="github"/>
      </Link>
    </Section>
  </Scroll>;
}
