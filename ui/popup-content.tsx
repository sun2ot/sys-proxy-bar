import { cleanup, computed, createAnimatedValue, effect, platform, reduceMotion, ShaderEffect, shadersAvailable, signal } from "nsh";
import { ContextMenu, Menu, type ContextMenuProps, type MenuProps } from "nsh/base";
import type { JSX } from "nsh/jsx-runtime";
import { popupMotion } from "./popup-motion";

// The surface itself is clipped by popupMotion. Sample its row content
// through this non-affine, damped field while that surface emerges, so the
// travelling drop bends and focuses the text rather than just scaling it.
const LIQUID_CONTENT = /* wgsl */ `
struct Uniforms {
  anchor: vec2f,
}

fn premultiply(color: vec4f) -> vec4f {
  return vec4f(color.rgb * color.a, color.a);
}

fn shade(uv: vec2f) -> vec4f {
  let t = clamp(nsh.progress, 0.0, 1.0);
  if t >= 0.999 { return sample_content(uv); }
  let seconds = 0.45 * t;
  let spring = 1.0 - exp(-15.08 * seconds) * (cos(13.14 * seconds) + 1.148 * sin(13.14 * seconds));
  let settled = clamp(spring, 0.0, 1.0);
  let elastic = 1.0 - settled;
  let p = (uv - uniforms.anchor) * nsh.size;
  let reach = max(nsh.size.x, nsh.size.y);
  let distance = length(p) / max(reach, 1.0);
  let pull = exp(-2.4 * distance * distance) * 0.32 * elastic;
  let wave = sin(8.0 * distance - 12.0 * t) * sin(3.14159265 * t) * elastic * 0.09;
  let warped = uv + (p * (pull + wave)) / max(nsh.size, vec2f(1.0));
  let blur = vec2f(3.0 * elastic) / max(nsh.size, vec2f(1.0));
  var color = premultiply(sample_content(warped)) * 0.40;
  color += premultiply(sample_content(warped + vec2f(blur.x, 0.0))) * 0.15;
  color += premultiply(sample_content(warped - vec2f(blur.x, 0.0))) * 0.15;
  color += premultiply(sample_content(warped + vec2f(0.0, blur.y))) * 0.15;
  color += premultiply(sample_content(warped - vec2f(0.0, blur.y))) * 0.15;
  let visible = smoothstep(0.05, 0.60, settled);
  return vec4f(color.rgb / max(color.a, 0.0001), color.a * visible);
}`;

function LiquidContent(props:{open:()=>boolean; anchor:()=>[number,number]; children?:JSX.Element}) {
  const progress = createAnimatedValue(0);
  const active = signal(false);
  let generation = 0;
  const enabled = () => platform.os === "android" && shadersAvailable() && !reduceMotion();
  effect(() => {
    const open = props.open();
    const ticket = ++generation;
    if (!enabled()) {
      progress.set(1);
      active.set(false);
      return;
    }
    active.set(true);
    void progress.timing(+open, {duration:open?450:200,easing:"linear"}).then(result => {
      if (ticket === generation && result.finished) active.set(false);
    });
  });
  cleanup(() => { generation++; void progress.stop(); });
  return <ShaderEffect source={enabled()&&active()?LIQUID_CONTENT:undefined} progress={progress}
    uniforms={{anchor:props.anchor()}} class="self-stretch">{props.children}</ShaderEffect>;
}

// NSH still owns focus, dismissal, layout, selection and accessibility.
// Its renderer reports shader support; unsupported devices draw ordinary
// menu content inside the same native spring/clipping transition.
export function LiquidMenu(props:MenuProps) {
  if (props.presentation !== "popover") return <Menu {...props}/>;
  const open=signal(props.defaultOpen??false);
  const raised=signal(props.placement==="top");
  const motion=computed(()=>popupMotion(`${raised()?"bottom":"top"} ${props.align==="end"?"right":"left"}`));
  return <Menu {...props}
    popupStyle={motion().popupStyle} popupStartingStyle={motion().popupStartingStyle} popupEndingStyle={motion().popupEndingStyle}
    onOpenChange={event=>{open.set(event.open);props.onOpenChange?.(event);}}
    onPosition={event=>{raised.set(event.placement==="top");props.onPosition?.(event);}}>
    {platform.os==="android"?<LiquidContent open={()=>props.open??open()} anchor={()=>[props.align==="end"?1:0,raised()?1:0]}>{props.children}</LiquidContent>:props.children}
  </Menu>;
}

export function LiquidContextMenu(props:ContextMenuProps) {
  if (props.presentation !== "popover") return <ContextMenu {...props}/>;
  const open=signal(false);
  const raised=signal(false);
  const motion=computed(()=>popupMotion(`${raised()?"bottom":"top"} left`));
  return <ContextMenu {...props}
    popupStyle={motion().popupStyle} popupStartingStyle={motion().popupStartingStyle} popupEndingStyle={motion().popupEndingStyle}
    onOpenChange={event=>{open.set(event.open);props.onOpenChange?.(event);}}
    onPosition={event=>{raised.set(event.placement==="top");props.onPosition?.(event);}}>
    {platform.os==="android"?<LiquidContent open={()=>props.open??open()} anchor={()=>[0,raised()?1:0]}>{props.children}</LiquidContent>:props.children}
  </ContextMenu>;
}
