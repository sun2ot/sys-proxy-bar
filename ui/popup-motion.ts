import { platform, reduceMotion } from "nsh";
import type { MenuProps } from "nsh/base";

type PopupMotion = Pick<MenuProps, "popupStyle" | "popupStartingStyle" | "popupEndingStyle">;

// The start outline is the smooth union of a small anchor drop and the
// emerging platter. Sample its contour once; NSH interpolates the matching
// polygon vertices on the UI thread, not by relaying layout every frame.
const directions = Array.from({length:48},(_,index)=>({
  x:Math.cos(index*Math.PI/24), y:Math.sin(index*Math.PI/24),
}));
function dropDistance(x:number,y:number) {
  const platter=Math.hypot(x-37,y-39)-26;
  const drop=Math.hypot(x-17,y-17)-16;
  const blend=Math.max(12-Math.abs(platter-drop),0)/12;
  return Math.min(platter,drop)-3*blend*blend;
}
const dropOutline=directions.map(direction=>{
  let low=0, high=64;
  for(let step=0;step<12;step++) {
    const middle=(low+high)/2;
    const distance=dropDistance(37+direction.x*middle,39+direction.y*middle);
    if(distance<0)low=middle;
    if(distance>=0)high=middle;
  }
  return {x:37+direction.x*low,y:39+direction.y*low};
});
const rectangleOutline=directions.map(direction=>{
  const scale=.5/Math.max(Math.abs(direction.x),Math.abs(direction.y));
  return {x:.5+direction.x*scale,y:.5+direction.y*scale};
});
const round=(value:number)=>Math.round(value*100)/100;
function farEdge(point:number) {return `calc(100% - ${round(point)}px)`;}
function outerEdge(fraction:number) {
  const offset=(fraction*2-1)*28;
  return `calc(${round(fraction*100)}% ${offset<0?"-":"+"} ${round(Math.abs(offset))}px)`;
}
function clipShape(origin:string,resting:boolean) {
  const left=origin.includes("left"), top=!origin.includes("bottom");
  const outline=resting?rectangleOutline:dropOutline;
  return "polygon("+outline.map(point=>resting
    ? `${outerEdge(left?point.x:1-point.x)} ${outerEdge(top?point.y:1-point.y)}`
    : `${left?`${round(point.x)}px`:farEdge(point.x)} ${top?`${round(point.y)}px`:farEdge(point.y)}`
  ).join(", ")+")";
}
const clips=Object.fromEntries(["top left","top right","bottom left","bottom right"].map(origin=>[origin,{start:clipShape(origin,false),end:clipShape(origin,true)}]));

export function popupMotion(origin = "top right"): PopupMotion {
  const resting = {
    boxShadow: "0 4px 20px #00000026",
    borderRadius: 24,
    borderCurve: "continuous" as const,
    transformOrigin: origin,
  };
  if (reduceMotion()) return { popupStyle: { ...resting, transitionProperty: "none" } };
  // GTK rebuilds an animated polygon's path and renders full-surface blur
  // offscreen; Direct2D also rebuilds path geometry on every frame. Keep
  // the desktop menu's anchored fade/grow, without those two extra passes.
  if (platform.desktop) return {
    popupStyle: {
      ...resting,
      opacity: 1,
      transform: [{scale: 1}],
      transitionProperty: "opacity, transform",
      transitionDuration: 180,
      transitionTimingFunction: "ease-out",
    },
    popupStartingStyle: {
      opacity: .25,
      transform: [{scale: .92}],
    },
    popupEndingStyle: {
      opacity: 0,
      transform: [{scale: .94}],
      transitionDuration: 140,
      transitionTimingFunction: "ease-in",
    },
  };
  const clip=clips[origin]??clips["top right"];
  const dip=origin.includes("bottom")?1:-1;
  return {
    popupStyle: {
      ...resting,
      opacity: 1,
      transform: [{translateY: 0}, {scaleX: 1}, {scaleY: 1}],
      clipPath: clip.end,
      filter: "none",
      transitionProperty: "opacity, transform, clip-path, filter",
      transitionTimingFunction: "spring(400, 30.16, 1)",
    },
    popupStartingStyle: {
      opacity: .30,
      transform: [{translateY: 12*dip}, {scaleX: .84}, {scaleY: .70}],
      clipPath: clip.start,
      filter: "blur(4px)",
    },
    popupEndingStyle: {
      opacity: 0,
      transform: [{translateY: 8*dip}, {scaleX: .87}, {scaleY: .74}],
      clipPath: clip.start,
      filter: "blur(3px)",
      transitionTimingFunction: "cubic-bezier(0.4, 0, 0.2, 1)",
      transitionDuration: 200,
    },
  };
}
