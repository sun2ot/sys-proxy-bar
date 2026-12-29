import { expect, open, test } from "nsh/test";

type Policy = {enabled:boolean;preferredMode:"ALLOW"|"EXCLUDE";allowed:string[];excluded:string[]};
function fixture(unavailable: string[] = []) {
  let state:Policy={enabled:false,preferredMode:"EXCLUDE",allowed:["com.fixture.browser"],excluded:[]};
  const saves:Policy[]=[];
  const classes:string[][]=[];
  const apps=[
    {packageName:"com.fixture.browser",label:"浏览器",system:false,internet:true,lastUpdateTime:2},
    {packageName:"com.fixture.chat",label:"非常长的聊天应用名称用于检查窄屏布局",system:false,internet:true,lastUpdateTime:3},
    {packageName:"com.fixture.system",label:"系统组件",system:true,internet:true,lastUpdateTime:4},
    {packageName:"com.fixture.notes",label:"离线笔记",system:false,internet:false,lastUpdateTime:1}
  ];
  const snapshot=()=>({status:{running:true,port:7890,profiles:[]},runtime:{mode:"rule",proxies:[],connections:[],logs:[],rules:[]}});
  const handlers={
    "client.command":(data:unknown)=>{
      const req=data as {command:string};
      if(req.command==="exit-ip")return {ip:"198.51.100.1",countryCode:"US",country:"美国",route:"mihomo"};
      return snapshot();
    },
    "vpn.state":()=>({connected:true,state:"connected"}),
    "app-routing.read":()=>({...state,apps,permissionGranted:true}),
    "app-routing.save":(data:unknown)=>{state=JSON.parse(JSON.stringify(data)) as Policy;saves.push(state);return {...state,unavailable};},
    "app-routing.classify":(data:unknown)=>{
      const result=(data as {packages:string[]}).packages;
      classes.push(result);
      return result.filter(name=>name==="com.fixture.chat");
    },
    "app-routing.icon":()=>"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jX2sAAAAASUVORK5CYII="
  };
  return {handlers,saves,classes};
}

test("shared NSH access control preserves independent allow and reject lists and applies through the Android host",async()=>{
  const host=fixture();
  const app=await open("./native.tsx",{platform:"android",width:320,height:720,fontScale:1.3,safeArea:{top:24,bottom:24,left:0,right:0},reducedMotion:true,host:{handlers:host.handlers}});
  await app.press("label:工具");
  await app.press("label:访问控制");
  await app.waitFor("text:浏览器");
  expect(app.shows("text:系统组件")).toBe(false);
  expect(app.shows("text:离线笔记")).toBe(false);
  expect(app.layout("id:access-app-list")!.height).toBeGreaterThan(350);
  expect(app.layout("label:访问控制选项")!.x + app.layout("label:访问控制选项")!.width).toBeLessThan(320);
  await app.press("text:开启");
  await app.press("label:全选可见应用");
  await app.waitFor("text:已选 2");
  await app.press("id:access-app-com.fixture.browser");
  await app.waitFor("text:已选 1");
  await app.press("label:保存访问控制");
  expect(host.saves[0]).toEqual({enabled:true,preferredMode:"EXCLUDE",allowed:["com.fixture.browser"],excluded:["com.fixture.chat"]});
  await app.press("label:访问控制选项");
  await app.press("text:设置");
  await app.press("text:白名单模式");
  await app.waitFor("text:白名单模式");
  await app.press("label:保存访问控制");
  expect(host.saves[1]).toEqual({enabled:true,preferredMode:"ALLOW",allowed:["com.fixture.browser"],excluded:["com.fixture.chat"]});
  await app.press("label:返回");
  await app.press("label:访问控制");
  await app.waitFor("text:白名单模式");
  expect(app.shows("text:已选 1")).toBe(true);
});

test("access control compact search, source filters, smart selection and no auto-save",async()=>{
  const host=fixture();
  const app=await open("./native.tsx",{platform:"android",width:393,height:850,fontScale:1.3,colorScheme:"dark",host:{handlers:host.handlers}});
  await app.press("label:工具");
  await app.press("label:访问控制");
  await app.waitFor("text:浏览器");
  await app.press("text:开启");
  await app.type("label:搜索应用","chat");
  expect(app.shows("text:浏览器")).toBe(false);
  await app.waitFor("text:非常长的聊天应用名称用于检查窄屏布局");
  await app.press("label:清空搜索");
  await app.press("label:访问控制选项");
  await app.press("text:设置");
  await app.press("text:系统应用");
  await app.press("text:无网络权限的应用");
  await app.press("text:更新时间");
  await app.waitFor("text:系统组件");
  expect(app.shows("text:离线笔记")).toBe(true);
  expect(app.layout("id:access-app-com.fixture.system")!.y).toBeLessThan(app.layout("id:access-app-com.fixture.chat")!.y);
  await app.press("label:访问控制选项");
  await app.press("text:操作");
  await app.press("text:智能选择");
  await app.waitFor("text:已选 1");
  expect(host.classes[0].sort()).toEqual(["com.fixture.browser","com.fixture.chat","com.fixture.notes","com.fixture.system"]);
  expect(host.saves.length).toBe(0);
  await app.press("label:保存访问控制");
  expect(host.saves[0]).toEqual({enabled:true,preferredMode:"EXCLUDE",allowed:["com.fixture.browser","com.fixture.notes","com.fixture.system"],excluded:["com.fixture.chat"]});
});

test("adding an app to a running VPN allow-list saves both apps and shows unapplied packages",async()=>{
  const host=fixture(["com.fixture.chat"]);
  const app=await open("./native.tsx",{platform:"android",width:393,height:850,reducedMotion:true,host:{handlers:host.handlers}});
  await app.press("label:工具");
  await app.press("label:访问控制");
  await app.waitFor("text:浏览器");
  await app.press("text:开启");
  await app.press("label:访问控制选项");
  await app.press("text:设置");
  await app.press("text:白名单模式");
  await app.waitFor("text:已选 1");
  await app.press("id:access-app-com.fixture.chat");
  await app.waitFor("text:已选 2");
  expect(host.saves.length).toBe(0);
  await app.press("label:保存访问控制");
  expect(host.saves[0]).toEqual({enabled:true,preferredMode:"ALLOW",allowed:["com.fixture.browser","com.fixture.chat"],excluded:[]});
  await app.waitFor("text:已保存，1 个未安装或不可见的应用未参与代理");
  await app.press("label:返回");
  await app.press("label:访问控制");
  await app.waitFor("text:已选 2");
});
