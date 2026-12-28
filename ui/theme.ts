import { accentColor, colorScheme, effect, setColorScheme, setFontScale, setTheme, signal, Storage } from "nsh";
import { makePalette, type Palette } from "./theme-palette.bundle.js";

export type ThemeMode = "system" | "light" | "dark";
export type ColorStyle = "vivid" | "tinted" | "soft" | "monochrome";
export type Glass = "none" | "standard" | "ultra";
type Preferences = {mode:ThemeMode; seed:string|null; colors:string[]; colorStyle:ColorStyle; pureBlack:boolean; floating:boolean; glass:Glass; filledIcons:boolean; font:string; scale:number|"system"; sidebarBlur:boolean};
export const primaryColors=["#f44847","#007aff","#cb30e0","#ff2d55","#ff8d28","#ffcc00","#34c759","#8e8e93"];
const defaults:Preferences={mode:"system",seed:primaryColors[0],colors:primaryColors,colorStyle:"vivid",pureBlack:false,floating:true,glass:"none",filledIcons:false,font:"system",scale:"system",sidebarBlur:false};
export const preferences=signal<Preferences>(defaults);
const cache=new Map<string,Palette>();
function seeded(seed:string,style:ColorStyle,dark:boolean,pureBlack:boolean) {
  const key=JSON.stringify([seed,style,dark,pureBlack]);
  const previous=cache.get(key);
  if(previous)return previous;
  const result=makePalette(seed,style,dark,pureBlack);
  if(cache.size>=48)cache.delete(cache.keys().next().value!);
  cache.set(key,result);return result;
}
const defaultLight=seeded(defaults.seed!,defaults.colorStyle,false,false),defaultDark=seeded(defaults.seed!,defaults.colorStyle,true,false);
const schemes=signal({light:defaultLight,dark:defaultDark});
export const palette=()=>schemes()[colorScheme()==="dark"?"dark":"light"];
export const previewPalette=(dark:boolean,black=preferences().pureBlack)=>seeded(preferences().seed??(accentColor()?.slice(0,7)||primaryColors[0]),preferences().colorStyle,dark,black);
function tokens(p:Palette) {
  return {background:p.page,foreground:p.ink,card:p.surface,"card-foreground":p.ink,popover:p.surface,"popover-foreground":p.ink,
    primary:p.primary,"primary-foreground":p.onPrimary,secondary:p.block,"secondary-foreground":p.ink,muted:p.inset,"muted-foreground":p.muted,
    accent:p.selected,"accent-foreground":p.ink,border:p.outline,input:p.outline,ring:p.primary,
    destructive:p.error,"chart-1":p.primary,sidebar:p.block,"sidebar-foreground":p.ink,"sidebar-primary":p.primary,
    "sidebar-primary-foreground":p.onPrimary,"sidebar-accent":p.selected,"sidebar-accent-foreground":p.ink,
    "sidebar-border":p.outline,"sidebar-ring":p.primary};
}
function apply(value:Preferences) {
  const seed=value.seed??(accentColor()?.slice(0,7)||primaryColors[0]);
  const light=seeded(seed,value.colorStyle,false,value.pureBlack),dark=seeded(seed,value.colorStyle,true,value.pureBlack);
  schemes.set({light,dark});
  setTheme({cssVars:{theme:{radius:"16px","font-sans":value.font==="system"?"system-ui":value.font},light:tokens(light),dark:tokens(dark)}});
  setColorScheme(value.mode);
  setFontScale(value.scale);
}
apply(defaults);
let previousAccent=accentColor();
effect(()=>{const nextAccent=accentColor();if(nextAccent===previousAccent)return;previousAccent=nextAccent;if(preferences().seed===null)apply(preferences());});
export function setPreference<K extends keyof Preferences>(key:K,value:Preferences[K]) {
  const next={...preferences(),[key]:value};
  preferences.set(next);
  apply(next);
  void Storage.setItem("relay-theme",JSON.stringify(next));
}
export function resetColors() {
  const next={...preferences(),seed:defaults.seed,colors:defaults.colors,colorStyle:defaults.colorStyle};
  preferences.set(next);apply(next);void Storage.setItem("relay-theme",JSON.stringify(next));
}
export function addColor(color:string) {
  const hex=color.slice(0,7).toLowerCase();
  const next={...preferences(),seed:hex,colors:[...new Set([...preferences().colors,hex])]};
  preferences.set(next);apply(next);void Storage.setItem("relay-theme",JSON.stringify(next));
}
export function removeColor(color:string) {
  const next={...preferences(),seed:preferences().seed===color?defaults.seed:preferences().seed,colors:preferences().colors.filter(value=>value!==color)};
  preferences.set(next);apply(next);void Storage.setItem("relay-theme",JSON.stringify(next));
}
export async function restoreToolTheme() {
  const raw=await Storage.getItem("relay-theme");
  const previous=await Storage.getItem("tool-theme");
  const mode=previous==="light"||previous==="dark"||previous==="system"?previous:defaults.mode;
  if(!raw){const next={...defaults,mode};preferences.set(next);apply(next);return;}
  try {
    const value=JSON.parse(raw) as Partial<Preferences>;
    const next={...defaults,...value};
    if(!["system","light","dark"].includes(next.mode)||!(next.seed===null||/^#[\da-f]{6}$/i.test(next.seed))||
      !["vivid","tinted","soft","monochrome"].includes(next.colorStyle)||!["none","standard","ultra"].includes(next.glass)||
      !(next.scale==="system"||(typeof next.scale==="number"&&next.scale>=.8&&next.scale<=1.4))||
      !Array.isArray(next.colors)||next.colors.some(color=>!/^#[\da-f]{6}$/i.test(color))||typeof next.font!=="string")return;
    preferences.set(next);apply(next);
  }catch{ /* storage is an external boundary; keep defaults on corrupt data */ }
}
