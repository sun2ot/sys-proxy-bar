import {expect,open,test} from "nsh/test";
import {makePalette} from "./theme-palette.bundle.js";

test("Prism-style palette has distinct styles and pure-black page",async()=>{
  const normal=makePalette("#007aff","vivid",false,false);
  const tinted=makePalette("#007aff","tinted",false,false);
  const soft=makePalette("#007aff","soft",false,false);
  const mono=makePalette("#007aff","monochrome",false,false);
  expect(normal.surface===normal.page).toBe(false);
  expect(tinted.page===normal.page).toBe(false);
  expect(soft.primary===normal.primary).toBe(false);
  expect(mono.primary===normal.primary).toBe(false);
  expect(makePalette("#007aff","vivid",true,true).page).toBe("#000000");
});
test("appearance applies globally and keeps settings in storage",async()=>{
  const app=await open("./native.tsx",{platform:"android",width:393,height:874,reducedMotion:true,host:{handlers:{
    "client.command":()=>({status:{running:false,profiles:[]},runtime:{mode:"rule",proxies:[]}}),
    "vpn.state":()=>({connected:false,state:"off"})
  }}});
  await app.press("label:工具");
  await app.press("label:主题");
  await app.waitFor("text:主题模式");
  await app.press("label:深色");
  await app.press("label:纯黑");
  await app.press("label:#007aff");
  await app.press("text:柔和");
  await app.press("label:固定");
  const stored=JSON.parse(app.storage()["relay-theme"]!);
  expect(stored.mode).toBe("dark");
  expect(stored.pureBlack).toBe(true);
  expect(stored.seed).toBe("#007aff");
  expect(stored.colorStyle).toBe("soft");
  expect(stored.floating).toBe(false);
  await app.press("label:返回");
  await app.waitFor("label:工具");
  expect(app.layout("id:main-navigation")!.width>=390).toBe(true);
});
