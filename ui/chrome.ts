import { context } from "nsh";

// Page headers/docks overlay the viewport; only the scrollable content reserves
// room at its endpoints. The default keeps isolated pages/tests independent.
export const PageChrome = context<{top:()=>number;bottom:()=>number}>({top:()=>0,bottom:()=>0});

export function pagePadding(topBase=0,bottomBase=0) {
  const chrome=PageChrome();
  return {paddingTop:chrome.top()+topBase,paddingBottom:chrome.bottom()+bottomBase};
}
