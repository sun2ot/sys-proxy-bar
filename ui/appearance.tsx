import { pagePadding } from "./chrome";
import { FloatingDialog } from "./floating-dialog";
import { platform, colorScheme, cleanup, createAnimatedValue, effect, fontScale, reduceMotion, Scroll, signal, Text, View } from "nsh";
import { Button, ColorArea, ColorField, ColorPicker, ColorSlider, Slider, Switch } from "nsh/base";
import type { JSX } from "nsh/jsx-runtime";
import { addColor, palette, preferences, previewPalette, primaryColors, removeColor, resetColors, setPreference, type ColorStyle, type Glass, type ThemeMode } from "./theme";
import type { Palette } from "./theme-palette.bundle.js";

const press="active:scale-[0.97] transition-transform duration-150 ease-out motion-reduce:transition-none";
const card="bg-card rounded-[20px] corner-squircle";
const choice="min-h-[54px] w-full px-3 py-2 flex-row items-center gap-3 active:bg-muted transition-colors duration-150 motion-reduce:transition-none";
function Section(props:{title:string;children:JSX.Element;action?:JSX.Element}) {
  return <View class="gap-2 flex-none"><View class="px-2 flex-row items-center justify-between"><Text class="text-sm font-semibold text-foreground">{props.title}</Text>{props.action}</View>{props.children}</View>;
}
function Choice<T>(props:{value:T;selected:T;label:string;change:(value:T)=>void;children?:JSX.Element}) {
  return <Button selected={props.selected===props.value} accessibilityLabel={props.label} class={choice} onPress={()=>props.change(props.value)}>
    <View class="w-[46px] h-8 rounded-lg overflow-hidden">{props.children}</View><Text class="flex-1 text-base text-foreground">{props.label}</Text>
    {props.selected===props.value?<View class="w-6 h-6 rounded-full bg-primary items-center justify-center"><Text class="text-sm text-primary-foreground">✓</Text></View>:null}
  </Button>;
}
function MiniScreen(props:{colors:Palette;floating?:boolean;glass?:Glass;selected?:number;previous?:number;motion?:ReturnType<typeof createAnimatedValue>;animation?:"fade"|"slide";onSelect?:(index:number)=>void;large?:boolean}) {
  const p=()=>props.colors;
  const h=()=>props.large?168:94;
  const selected=()=>props.selected??0;
  const preview=(index:number)=> <View class="flex-1 min-h-0 gap-1">
    <View class="flex-row items-center justify-between"><View class="h-2 w-1/3 rounded-full" style={{backgroundColor:p().ink}}/><View class="w-3 h-3 rounded-full" style={{backgroundColor:p().surface}}/></View>
    {index===0?<><View class="rounded-lg flex-row items-center p-1 gap-1 flex-1" style={{backgroundColor:p().surface}}><View class="flex-1 gap-1"><View class="h-1.5 w-2/3 rounded-full" style={{backgroundColor:p().ink}}/><View class="h-1 w-1/2 rounded-full" style={{backgroundColor:p().muted}}/></View><View class="w-5 h-5 rounded-full" style={{backgroundColor:p().primary}}/></View><View class="flex-row gap-1 flex-1">{[0,1].map(i=><View class="flex-1 p-1 gap-1 rounded-md" style={{backgroundColor:p().surface}}><View class="w-1/2 h-1 rounded-full" style={{backgroundColor:p().muted}}/><View class="h-2 rounded-md" style={{backgroundColor:i===0?p().selected:p().primary}}/></View>)}</View></>:<View class="flex-1 gap-1">{Array.from({length:3},(_,i)=><View class="flex-1 flex-row items-center p-1 gap-1 rounded-md" style={{backgroundColor:p().surface}}><View class="w-2.5 h-2.5 rounded-full" style={{backgroundColor:i===0?p().primary:p().inset}}/><View class="w-1/2 h-1 rounded-full" style={{backgroundColor:p().muted}}/></View>)}</View>}
  </View>;
  if(!props.large)return <View class="w-full h-full rounded-md p-1 gap-0.5" style={{backgroundColor:p().page}}>
    <View class="flex-1 rounded-sm p-0.5 gap-0.5" style={{backgroundColor:p().surface}}><View class="h-1 w-2/3 rounded-full" style={{backgroundColor:p().muted}}/><View class="flex-row gap-0.5"><View class="h-1.5 flex-1 rounded-sm" style={{backgroundColor:p().inset}}/><View class="flex-1 h-1.5 rounded-sm" style={{backgroundColor:p().selected}}/></View></View>
    <View class={"h-2 flex-row items-center justify-around "+(props.floating===false?"":"mx-1 rounded-full")} style={{backgroundColor:p().surface,borderWidth:props.glass!=="none"&&props.glass?1:0,borderColor:p().outline}}>{[0,1,2,3].map(i=><View class="w-1 h-1 rounded-full" style={{backgroundColor:i===0?p().primary:p().muted}}/>)}</View>
  </View>;
  return <View class="w-full rounded-xl corner-squircle p-2 overflow-hidden" style={{height:h(),backgroundColor:p().page}}>
    <View class="flex-1 min-h-0 relative overflow-hidden" style={{marginBottom:props.floating===false?24:14}}>
      {props.previous!=null&&props.motion?<View class="absolute inset-0" style={{opacity:props.animation==="fade"?props.motion.mul(-1).add(1):1,transform:[{translateX:props.animation==="slide"?props.motion.mul(props.previous>selected()?65:-65):0}]}}>{preview(props.previous)}</View>:null}
      <View class="absolute inset-0" style={{opacity:props.motion&&props.animation==="fade"?props.motion:1,transform:[{translateX:props.previous!=null&&props.motion&&props.animation==="slide"?props.motion.mul(props.previous>selected()?65:-65).add(props.previous>selected()?-65:65):0}]}}>{preview(selected())}</View>
    </View>
    <View class={"absolute bottom-1 flex-row items-center "+(props.floating===false?"left-0 right-0 h-5":"left-2 right-2 h-5 rounded-full")} style={{backgroundColor:props.glass&&props.glass!=="none"&&props.floating!==false?p().surface+"d9":p().surface,borderWidth:1,borderColor:p().outline}}>
      {[0,1,2,3].map(i=><Button class="flex-1 h-5 items-center justify-center" onPress={()=>props.onSelect?.(i)} accessibilityLabel={"预览标签 "+(i+1)}><View class="w-2 h-2 rounded-full" style={{backgroundColor:selected()===i?p().primary:p().muted}}/></Button>)}
    </View>
  </View>;
}
function ThemePreview(props:{animation:()=>"fade"|"slide"}) {
  const current=signal(0),previous=signal<number|undefined>(undefined);
  const animation=createAnimatedValue(1);
  let turn=0;
  cleanup(()=>{turn++;void animation.stop();});
  function choose(value:number) {
    if(value===current())return;
    const ticket=++turn;
    previous.set(reduceMotion()?undefined:current());current.set(value);animation.set(reduceMotion()?1:0);
    if(!reduceMotion())void animation.timing(1,{duration:220,easing:"easeInOut"}).then(result=>{
      if(ticket===turn&&result.finished)previous.set(undefined);
    });
  }
  return <View class={card+" flex-row p-4 gap-4 items-center"}><View class="w-[106px]"><MiniScreen colors={palette()} floating={preferences().floating} glass={preferences().glass} selected={current()} previous={previous()} motion={animation} animation={props.animation()} onSelect={choose} large/></View><View class="flex-1 min-w-0 gap-2">
    <Text class="text-[32px] font-semibold text-foreground">Aa</Text><Text class="text-sm text-muted-foreground" style={{numberOfLines:1}}>{preferences().font==="system"?"系统字体":preferences().font}</Text>
    <View class="flex-row flex-wrap gap-2"><View class="rounded-full bg-secondary px-2 py-1 flex-row items-center gap-1"><View class="w-3 h-3 rounded-full bg-primary"/><Text class="text-xs text-foreground">{styleLabel(preferences().colorStyle)}</Text></View><View class="rounded-full bg-secondary px-2 py-1"><Text class="text-xs text-foreground">{preferences().floating?"悬浮":"固定"}</Text></View><View class="rounded-full bg-secondary px-2 py-1"><Text class="text-xs text-foreground">{Math.round(fontScale()*100)}%</Text></View></View>
  </View></View>;
}
const styleLabel=(value:ColorStyle)=>({vivid:"鲜艳",tinted:"色调",soft:"柔和",monochrome:"单色"}[value]);
export function AppearancePage(props:{animation:()=>"fade"|"slide";setAnimation:(value:"fade"|"slide")=>void;desktop:boolean}) {
  const editing=signal(false),custom=signal("#f44847");
  const scale=signal(1);
  effect(()=>{const value=preferences().scale;scale.set(value==="system"?fontScale():value);});
  const saveCustom=()=>{addColor(custom());editing.set(false);};
  return <Scroll scrollbar={platform.desktop} class="flex-1 min-h-0" contentClass="px-3 pb-6 gap-5" contentStyle={{...pagePadding(0,24),paddingLeft:12,paddingRight:12,gap:20}}>
    <ThemePreview animation={props.animation}/>
    <Section title="主题模式"><View class={card+" overflow-hidden"}>
      {(["system","light","dark"] as ThemeMode[]).map(value=><Choice value={value} selected={preferences().mode} label={value==="system"?"跟随系统":value==="light"?"浅色":"深色"} change={mode=>setPreference("mode",mode)}>
        <MiniScreen colors={previewPalette(value==="dark"||(value==="system"&&colorScheme()==="dark"))} floating={preferences().floating} glass={preferences().glass}/>
      </Choice>)}
    </View></Section>
    <Section title="纯黑模式"><View class={card+" overflow-hidden"}>{[false,true].map(value=><Choice value={value} selected={preferences().pureBlack} label={value?"纯黑":"标准"} change={enabled=>setPreference("pureBlack",enabled)}><MiniScreen colors={previewPalette(true,value)} floating={preferences().floating}/></Choice>)}</View></Section>
    <Section title="主题颜色" action={<Button accessibilityLabel="重置颜色" onPress={resetColors} class="min-h-10 px-2 justify-center"><Text class="text-primary text-sm">重置</Text></Button>}>
      <View class={card+" p-3 gap-3"}>
        <View class="flex-row flex-wrap gap-2">
          <Button accessibilityLabel="系统主题色" selected={preferences().seed===null} class={"w-12 h-12 rounded-full border-2 items-center justify-center "+press+" "+(preferences().seed===null?"border-primary":"border-transparent")} onPress={()=>setPreference("seed",null)}><Text class="text-xl text-primary">◐</Text></Button>
          {preferences().colors.map(color=><Button accessibilityLabel={color} selected={preferences().seed===color} class={"w-12 h-12 rounded-full border-2 p-1 items-center justify-center "+press+" "+(preferences().seed===color?"border-primary":"border-transparent")} onPress={()=>setPreference("seed",color)}><View class="flex-1 w-full rounded-full items-center justify-center" style={{backgroundColor:color}}>{preferences().seed===color?<Text class="font-bold text-white">✓</Text>:null}</View></Button>)}
          <Button accessibilityLabel="自定义颜色" class={"w-12 h-12 rounded-full bg-muted items-center justify-center "+press} onPress={()=>{custom.set(preferences().seed??primaryColors[0]);editing.set(true);}}><Text class="text-2xl text-foreground">+</Text></Button>
        </View>
        <View class="flex-row flex-wrap gap-2">{(["vivid","tinted","soft","monochrome"] as ColorStyle[]).map(value=><Button selected={preferences().colorStyle===value} class={"flex-1 min-w-[58px] h-11 rounded-full justify-center items-center "+press+" "+(preferences().colorStyle===value?"bg-accent":"bg-secondary")} onPress={()=>setPreference("colorStyle",value)}><Text class="text-xs text-foreground">{styleLabel(value)}</Text></Button>)}</View>
      </View>
    </Section>
    <Section title="导航栏样式"><View class={card+" overflow-hidden"}>{[true,false].map(value=><Choice value={value} selected={preferences().floating} label={value?"悬浮":"固定"} change={floating=>setPreference("floating",floating)}><MiniScreen colors={palette()} floating={value} glass={preferences().glass}/></Choice>)}</View></Section>
    <Section title="标签页动画"><View class={card+" overflow-hidden"}>{(["slide","fade"] as const).map(value=><Choice value={value} selected={props.animation()} label={value==="slide"?"水平滑动":"淡入淡出"} change={props.setAnimation}><View class="h-8 w-full rounded-lg bg-secondary flex-row items-center justify-center gap-1"><View class="w-1/3 h-5 rounded-md bg-primary" style={{opacity:value==="fade"?.35:1}}/><View class="w-1/3 h-5 rounded-md bg-primary" style={{opacity:.7}}/></View></Choice>)}</View></Section>
    <Section title="液态玻璃"><View class={card+" overflow-hidden"}>{(["none","standard","ultra"] as Glass[]).map(value=><Choice value={value} selected={preferences().glass} label={value==="none"?"关闭":value==="standard"?"标准":"增强"} change={glass=>setPreference("glass",glass)}><MiniScreen colors={palette()} floating glass={value}/></Choice>)}</View></Section>
    {props.desktop?<Section title="侧栏"><View class={card+" flex-row items-center px-4 py-3"}><Text class="flex-1 text-base text-foreground">背景模糊</Text><Switch accessibilityLabel="背景模糊" checked={preferences().sidebarBlur} onChange={({checked})=>setPreference("sidebarBlur",checked)}/></View></Section>:null}
    <Section title="列表图标"><View class={card+" flex-row items-center px-4 py-3"}><Text class="flex-1 text-base text-foreground">填充图标</Text><Switch accessibilityLabel="填充图标" checked={preferences().filledIcons} onChange={({checked})=>setPreference("filledIcons",checked)}/></View></Section>
    <Section title="字体"><View class={card+" flex-row flex-wrap gap-2 p-3"}>{[["system","默认"],["serif","衬线"],["monospace","等宽"]].map(([value,label])=><Button selected={preferences().font===value} class={"flex-1 min-h-12 rounded-xl justify-center items-center "+press+" "+(preferences().font===value?"bg-accent":"bg-secondary")} onPress={()=>setPreference("font",value)}><Text style={{fontFamily:value==="system"?undefined:value}} class="text-lg text-foreground">Aa</Text><Text class="text-xs text-muted-foreground">{label}</Text></Button>)}</View></Section>
    <Section title="文字大小"><View class={card+" p-3 gap-3"}>
      <View class="flex-row items-center"><Text class="flex-1 text-base text-foreground">自定义大小</Text><Switch accessibilityLabel="自定义文字大小" checked={preferences().scale!=="system"} onChange={({checked})=>setPreference("scale",checked?1:"system")}/></View>
      <View class="flex-row items-center gap-2"><Text class="text-xs text-muted-foreground">A</Text><Slider accessibilityLabel="文字大小" class="flex-1 h-8" trackClass="h-2 rounded-full bg-muted" rangeClass="h-2 rounded-full bg-primary" thumbClass="w-5 h-5 rounded-full bg-primary" value={scale()} min={.8} max={1.4} step={.05} disabled={preferences().scale==="system"} onChange={({value})=>scale.set(value as number)} onChangeEnd={({value})=>setPreference("scale",value as number)}/><Text class="text-xl text-muted-foreground">A</Text></View>
      <View class="flex-row items-center justify-between"><Text class="text-foreground" style={{fontSize:16*scale()/(fontScale()||1)}}>文字大小预览</Text><Text class="text-sm text-muted-foreground">{Math.round(scale()*100)}%</Text></View>
    </View></Section>
    <FloatingDialog open={editing()} accessibilityLabel="自定义主题颜色" onOpenChange={({open})=>editing.set(open)} contentClass="p-4 gap-4">
      <Text class="text-lg font-semibold text-foreground">自定义颜色</Text>
      <ColorPicker value={custom()} format="hex" onChange={({value})=>custom.set(value)}><View class="gap-3"><ColorArea accessibilityLabel="饱和度和亮度" class="h-[180px] rounded-xl"/><ColorSlider accessibilityLabel="色相" colorSpace="hsb" channel="hue" class="h-10"/><ColorField accessibilityLabel="HEX" format="hex" class="bg-muted min-h-12 rounded-xl px-3 text-foreground"/></View></ColorPicker>
      <View class="flex-row gap-2"><Button class="flex-1 min-h-12 rounded-full bg-secondary items-center justify-center" onPress={()=>editing.set(false)}><Text class="text-foreground">取消</Text></Button><Button class="flex-1 min-h-12 rounded-full bg-primary items-center justify-center" onPress={saveCustom}><Text class="text-primary-foreground">保存</Text></Button></View>
      {preferences().seed&&!primaryColors.includes(preferences().seed!)?<Button class="min-h-10 justify-center items-center" onPress={()=>{removeColor(preferences().seed!);editing.set(false);}}><Text class="text-destructive">删除当前自定义颜色</Text></Button>:null}
    </FloatingDialog>
  </Scroll>;
}
