import { Canvas, cleanup, createAnimatedValue, effect, Image, reduceMotion, signal, Text, untracked, View, colorScheme } from "nsh";
import { Button } from "nsh/base";
import { flags } from "./flags";
import { palette } from "./theme";

// FlClash's bloom timing (500 ms opening, 40 ms delayed inner disc,
// 420 ms closing). Native animated coordinates morph the actual outline.
export function BloomPower(props: {visible: () => boolean; active: () => boolean; disabled: () => boolean; label: () => string; toggle: () => void}) {
  const shape = createAnimatedValue(props.active() ? 1 : 0);
  const disc = createAnimatedValue(props.active() ? 1 : 0);
  const glow = createAnimatedValue(props.active() ? 1 : 0);
  const press = createAnimatedValue(1);
  let last = props.active();
  effect(() => {
    const active = props.active(), visible=props.visible(), reduced=reduceMotion();
    if (!visible||reduced) {
      last=active;
      shape.set(+active); disc.set(+active); glow.set(+active); press.set(1);
      return;
    }
    if (active === last) return;
    last = active;
    untracked(() => {
      const curve: [number,number,number,number] = active ? [0.3,1.25,0.5,1] : [0.2,0,0.2,1];
      void shape.timing(+active,{duration:active?500:420,easing:curve});
      void disc.timing(+active,{duration:active?500:420,delay:active?40:0,easing:curve});
      void glow.timing(+active,{duration:active?700:420,easing:[0.2,0.9,0.3,1]});
    });
  });
  cleanup(()=>{void shape.stop();void disc.stop();void glow.stop();void press.stop();});
  return <Button accessibilityLabel={props.label()} disabled={props.disabled()} class="w-[116px] h-[116px] items-center justify-center shrink-0 relative"
    onPress={() => {
      if (!reduceMotion()) void press.keyframes([1,.91,1.04,1],{duration:350,easing:"easeOut"});
      props.toggle();
    }}>
    <View class="absolute w-[116px] h-[116px] rounded-full" style={{pointerEvents:"none",opacity:glow.interpolate({inputRange:[0,1],outputRange:[.35,.85]}),scale:glow.interpolate({inputRange:[0,1],outputRange:[.84,1.3]}),backgroundImage:`radial-gradient(${palette().primary}1f, ${palette().primary}08 55%, ${palette().primary}00 72%)`}}/>
    <View class="w-[106px] h-[106px]" style={{scale:press}}>
      <Canvas class="w-full h-full" draw={(cx,size)=>{
        const colors=palette(), tint=colors.primary, surface=colors.surface;
        const center=size.width/2, r=size.width*.45;
        cx.save();cx.translate(center,center);cx.rotate(shape.mul(Math.PI/12));
        cx.fillStyle=tint;cx.beginPath();
        for(let n=0;n<=72;n++){
          const a=n*Math.PI/36;
          const radius=shape.mul(r*(.065+.075*Math.cos(a*9))).add(r);
          const x=radius.mul(Math.cos(a)),y=radius.mul(Math.sin(a));
          if(n===0)cx.moveTo(x,y);else cx.lineTo(x,y);
        }
        cx.closePath();cx.fill();cx.restore();
        cx.fillStyle=surface;cx.shadowColor="#00000024";cx.shadowBlur=4;cx.shadowOffsetY=2;
        cx.beginPath();cx.arc(center,center,disc.mul(size.width*.33),0,Math.PI*2);cx.fill();
        cx.shadowColor="transparent";cx.lineWidth=2.7;cx.lineCap="round";
        const glyph=(color:string,alpha:typeof shape|ReturnType<typeof shape.interpolate>)=>{
          cx.strokeStyle=color;cx.globalAlpha=alpha;
          const radius=size.width*.115;
          cx.beginPath();cx.arc(center,center+2,radius,-.88,Math.PI*1.28);cx.stroke();
          cx.beginPath();cx.moveTo(center,center-radius-6);cx.lineTo(center,center-1);cx.stroke();
        };
        glyph(colors.onPrimary,disc.interpolate({inputRange:[0,.6,1],outputRange:[1,0,0]}));
        glyph(tint,disc.interpolate({inputRange:[0,.6,1],outputRange:[0,1,1]}));
      }}/>
    </View>
  </Button>;
}

// A rotating globe, not a card shrinking to a line. The circle retains its
// silhouette; sixteen vertical bands map the near/far flag textures across a
// rotating hemisphere and are driven exclusively by native AnimatedNodes.
// The native 2D approximation omits the Flutter fragment shader's vertical
// curvature, but preserves its delayed turn, texture continuity and lift.
const ticks=Array.from({length:33},(_,i)=>i/32);
function springAt(t:number,frequency:number,ratio:number) {
  if(t<=0)return 0;
  const d=frequency*Math.sqrt(1-ratio*ratio);
  return 1-Math.exp(-ratio*frequency*t)*(Math.cos(d*t)+ratio*frequency/d*Math.sin(d*t));
}
const angleAt=(t:number)=>Math.PI*Math.min(1,Math.max(0,springAt(t*1.008-.08,9,.853)));
export function ExitGlobe(props:{visible:()=>boolean;country:()=>string;countryLabel:()=>string;checking:()=>boolean;refresh:()=>void}) {
  const shown=signal(props.country());
  const incoming=signal("");
  const progress=createAnimatedValue(1);
  const lift=progress.interpolate({inputRange:[0,.16,.36,.67,.86,1],outputRange:[1,1.10,1.12,1.02,.995,1]});
  const shade=progress.interpolate({inputRange:[0,.2,.55,.8,1],outputRange:[0,.7,1,.5,0]});
  let inFlight=false, started=false, generation=0;
  cleanup(()=>{generation++;void progress.stop();});
  function settle(code:string) {
    generation++;
    progress.set(1);
    shown.set(code);
    incoming.set("");inFlight=false;started=false;
  }
  function finish(ticket:number) {
    if(ticket!==generation)return;
    settle(incoming());
    take(props.country());
  }
  function take(code:string) {
    if(!props.visible()||reduceMotion()||!flags[code]||!flags[shown()]) {
      settle(code);
      return;
    }
    if(code===shown()||inFlight)return;
    inFlight=true;progress.set(0);incoming.set(code);
  }
  effect(()=>{
    const code=props.country(), visible=props.visible(), reduced=reduceMotion();
    untracked(()=>{if(!visible||reduced)settle(code);else take(code);});
  });
  const start=()=>{
    if(!inFlight||!incoming()||started)return;
    started=true;
    const ticket=++generation;
    void progress.timing(1,{duration:1008,easing:"linear"}).then(result=>{if(result.finished)finish(ticket);});
  };
  // Animation begins after the next flag has decoded; the old badge stays visible.
  return <Button testID="exit-flag" accessibilityLabel={(props.countryLabel()||"出口地区")+"，刷新出口 IP"} disabled={props.checking()}
    onPress={props.refresh} class="w-14 h-14 rounded-full items-center justify-center shrink-0 relative">
    <View class="w-12 h-12 rounded-full overflow-hidden relative bg-muted" style={{scale:lift,boxShadow:"0 2px 5px #00000022"}}>
      {flags[shown()]?<Image src={flags[shown()]} fadeDuration={0} class="absolute inset-0 w-12 h-12"/>:<View class="flex-1 items-center justify-center"><Text class="text-2xl text-muted-foreground">◎</Text></View>}
      {incoming()?<>
        <Image src={flags[incoming()]} fadeDuration={0} class="absolute inset-0 w-12 h-12" style={{opacity:.004}} onLoad={start} onError={()=>{if(inFlight)settle(incoming());}}/>
        <Canvas class="absolute inset-0" draw={(cx,size)=>{
          const from=flags[shown()], to=flags[incoming()];
          const side=size.width, strips=16, band=side/strips;
          cx.beginPath();cx.arc(side/2,side/2,side/2,0,Math.PI*2);cx.clip();
          for(let i=0;i<strips;i++){
            const x=(i+.5)*2/strips-1, a=Math.asin(x);
            const sample=ticks.map(t=>Math.sin(a+angleAt(t)));
            const facing=ticks.map(t=>Math.cos(a+angleAt(t)));
            const front=progress.interpolate({inputRange:ticks,outputRange:facing.map(z=>Math.max(0,Math.min(1,(z+.08)/.16)))});
            const source=(back:boolean)=>progress.interpolate({inputRange:ticks,outputRange:sample.map(u=>Math.max(0,Math.min(180,(1+(back?-u:u))*96-6)))});
            cx.globalAlpha=front;cx.drawImage(from,source(false),0,12,192,i*band,0,band+.25,side);
            cx.globalAlpha=front.mul(-1).add(1);cx.drawImage(to,source(true),0,12,192,i*band,0,band+.25,side);
          }
          cx.globalAlpha=shade;const gloss=cx.createRadialGradient(side*.28,side*.19,0,side*.42,side*.37,side*.83);
          gloss.addColorStop(0,"#ffffff55");gloss.addColorStop(.43,"#ffffff00");gloss.addColorStop(1,"#00000050");
          cx.fillStyle=gloss;cx.fillRect(0,0,side,side);
        }}/>
      </>:null}
    </View>
    {props.visible()&&props.checking()? <View class="absolute inset-0 rounded-full border-2 border-[#9d4148] dark:border-[#ffb2b7]" style={{opacity:.55,animationName:reduceMotion()?"none":"pulse",animationDuration:1000,animationIterationCount:"infinite"}}/>:null}
  </Button>;
}
