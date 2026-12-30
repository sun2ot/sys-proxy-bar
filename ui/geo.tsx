import { platform, Scroll, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import type { JSX } from "nsh/jsx-runtime";
import type { ToolProps } from "./tools";
import { pagePadding } from "./chrome";

type Resource = { id:string; file:string; present:boolean; size:number|null };
type State = { resources:Resource[] };

const state=signal<State|null>(null);
const labels:Record<string,string>={geoip:"GeoIP",geosite:"GeoSite",country:"Country MMDB",asn:"ASN MMDB"};
const row="min-h-[68px] px-4 py-3 flex-row items-center gap-3";
const card="rounded-[20px] bg-card overflow-hidden";

function formatBytes(value:number|null) {
  if(value===null)return "";
  const units=["B","KB","MB","GB"];
  let amount=value,unit=0;
  while(amount>=1024&&unit<units.length-1){amount/=1024;unit++;}
  return `${unit===0?Math.round(amount):amount.toFixed(1)} ${units[unit]}`;
}

export async function openGeo(props:ToolProps) {
  state.set(null);
  props.go("geo");
  const value=await props.run(()=>props.command<State>("geo-read"));
  if(value?.resources)state.set(value);
}

async function update(props:ToolProps,id?:string) {
  const value=await props.mutate("geo-update",id?{id}:{},"已更新 Geo 资源") as State|undefined;
  if(value?.resources)state.set(value);
}

function Section(props:{title?:string;children:JSX.Element}) {
  return <View class="gap-2">{props.title?<Text class="px-4 text-xs font-semibold text-primary">{props.title}</Text>:null}<View class={card}>{props.children}</View></View>;
}

export function GeoPage(props:ToolProps) {
  const resources=()=>state()?.resources??[];
  return <Scroll scrollbar={platform.desktop} class="flex-1 min-h-0" contentClass="gap-4" contentStyle={{...pagePadding(0,24),paddingLeft:12,paddingRight:12,gap:16}}>
    <Section>
      <View class="px-4 py-4 gap-2">
        <Text class="text-base font-semibold text-foreground">Geo 数据库</Text>
        <Text class="text-sm text-muted-foreground">用于 GEOIP、GEOSITE 和 IP-ASN 规则。更新后会重启正在运行的核心。</Text>
        <Button accessibilityLabel="更新全部 Geo 资源" class="self-start min-h-11 rounded-full bg-primary px-4 items-center justify-center active:scale-[0.97] transition-transform duration-150 motion-reduce:transition-none" disabled={props.busy()||!state()} onPress={()=>void update(props)}>
          <Text class="text-sm font-semibold text-primary-foreground">更新全部</Text>
        </Button>
      </View>
    </Section>
    <Section title="已安装资源">
      {state()===null?<Text class="px-4 py-5 text-sm text-muted-foreground">正在读取资源状态…</Text>:resources().length?resources().map(resource=><View class={row}>
        <View class="flex-1 min-w-0 gap-1">
          <Text class="text-base text-foreground">{labels[resource.id]??resource.file}</Text>
          <Text class="text-sm text-muted-foreground" style={{numberOfLines:1}}>{resource.file} · {resource.present?`已安装${resource.size===null?"":" · "+formatBytes(resource.size)}`:"缺失"}</Text>
        </View>
        <Button accessibilityLabel={`更新 ${labels[resource.id]??resource.file}`} class="min-h-10 rounded-full bg-muted px-3 items-center justify-center active:scale-[0.97] transition-transform duration-150 motion-reduce:transition-none" disabled={props.busy()} onPress={()=>void update(props,resource.id)}>
          <Text class="text-sm font-semibold text-foreground">更新</Text>
        </Button>
      </View>):<Text class="px-4 py-5 text-sm text-muted-foreground">没有可用资源</Text>}
    </Section>
  </Scroll>;
}
