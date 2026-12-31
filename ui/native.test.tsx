import { expect, open, test } from "nsh/test";

type Request = { command: string; params: Record<string, unknown> };
function fixture(remote=false, manyGroups=false) {
  let running = true, connected = false, mode = "rule", selected = "DIRECT";
  let connections = [{ id: "conn", metadata: { host: "fixture.invalid" }, rule: "MATCH", upload: 100, download: 200 }];
  const commands: Request[] = [];
  const geoResources = [{id:"geoip",file:"GeoIP.dat",present:true,size:1024},{id:"geosite",file:"GeoSite.dat",present:false,size:null},{id:"country",file:"Country.mmdb",present:true,size:2048},{id:"asn",file:"GeoLite2-ASN.mmdb",present:true,size:4096}];
  const profiles = [{ id: "p1", name: "测试配置", active: true, remote, ...(remote?{updatedAt:1798000000,usage:{upload:1400,download:3120,total:1048576}}:{}) }];
  const snapshot = () => ({ status: { running, port: 7890, profiles, ports: {} }, runtime: {
    mode, version: "fixture", uptimeSeconds: 12, memory: 41943040,
    proxies: mode === "direct" ? [] : [{ name: mode === "global" ? "GLOBAL" : "代理选择", selectable: true, type: "Selector", now: selected, all: [{ name: "DIRECT", type: "Direct" }, { name: "测试节点", type: "Socks5", delay: 127 }] }, ...(manyGroups?Array.from({length:8},(_,i)=>({name:"另一代理组-"+i,type:"Selector",selectable:true,now:"其他节点-"+i,all:[{name:"其他节点-"+i,type:"Direct"}]})):[])],
    connections,
    rules: [{type:"MATCH",payload:"fixture-rule",proxy:"DIRECT"}],
    logs: [{type:"info",text:"fixture-log"}],
    traffic: { up: 1024, down: 2048, uploadTotal: 4096, downloadTotal: 8192 },
  } });
  const handlers = {
    "client.command": (payload: unknown) => {
      const request = payload as Request;
      commands.push(request);
      if (request.command === "exit-ip") return mode === "global" ?
        { ip: "203.0.113.4", countryCode: "JP", country: "日本", organization: "示例代理", source: "fixture", route: "mihomo" } :
        { ip: "198.51.100.7", countryCode: "US", country: "美国", organization: "示例网络", source: "fixture", route: "mihomo" };
      if (request.command === "mode-set") mode = String(request.params.mode);
      if (request.command === "proxy-select") selected = String(request.params.name);
      if (request.command === "start") running = true;
      if (request.command === "stop") running = false;
      if (request.command === "rules-read") return {configured:true,id:"p1",revision:"r1",original:["DOMAIN,fixture-rule,DIRECT","MATCH,DIRECT"],effective:["DOMAIN,fixture-rule,DIRECT","MATCH,DIRECT"],overlay:{prepend:[],append:[],delete:[],replace:{}},policies:["DIRECT","REJECT"],ruleSets:[],subRules:[],providers:[]};
      if (request.command === "geo-read" || request.command === "geo-update") return { resources: geoResources };
      if (request.command === "profile-read") return { id: "p1", name: "测试配置", yaml: "mode: rule", revision: "r1" };
      if (request.command === "profile-create") profiles.push({ id: "p2", name: String(request.params.name), active: false, remote: false });
      return snapshot();
    },
    "vpn.state": () => ({ connected, state: connected ? "connected" : "off" }),
    "vpn.toggle": () => { connected = !connected; return { connected, state: connected ? "connected" : "off" }; },
    "desktop.state": () => ({ proxy: false, tun: false }),
    "desktop.toggle-proxy": () => ({ proxy: true, tun: false }),
    "desktop.toggle-tun": () => ({ proxy: false, tun: true }),
    "profile.pick-file": () => ({ name: "本地.yaml", yaml: "mode: rule\nrules:\n - MATCH,DIRECT" }),
  };
  return { handlers, commands, replaceConnection:()=>{connections=[{ id:"next", metadata:{host:"fresh.invalid"}, rule:"MATCH",upload:10,download:20 }];} };
}
test("Android dashboard, real host actions and tabs stay reactive", async () => {
  const mock = fixture();
  const app = await open("./native.tsx", { platform: "android", width: 393, height: 850, safeArea: {top:24,bottom:24,left:0,right:0}, host: { handlers: mock.handlers } });
  await app.waitFor("text:核心就绪");
  await app.press("label:连接 VPN");
  await app.waitFor("label:断开 VPN");
  await app.press("text:全局");
  expect(mock.commands.some(c => c.command === "mode-set" && c.params.mode === "global")).toBe(true);
  await app.press("label:代理");
  await app.waitFor("text:测试节点");
  await app.press("text:测试节点");
  expect(mock.commands.some(c => c.command === "proxy-select" && c.params.name === "测试节点")).toBe(true);
  await app.press("label:配置");
  await app.waitFor("text:测试配置");
  await app.press("label:添加配置");
  await app.press("text:文件");
  await app.waitFor("text:本地");
  expect(mock.commands.some(c => c.command === "profile-create" && c.params.name === "本地")).toBe(true);
  await app.press("label:工具");
  await app.press("text:请求");
  await app.waitFor("text:fixture.invalid");
});
test("Desktop rail and real controller connection list", async () => {
  const mock = fixture();
  const app = await open("./native.tsx", { platform: "linux", width: 1120, height: 720, host: { handlers: mock.handlers } });
  await app.waitFor("text:运行中");
  await app.press("text:系统代理");
  expect(app.shows("label:活动连接")).toBe(false);
  await app.press("label:工具");
  await app.press("text:请求");
  await app.waitFor("text:fixture.invalid");
  await app.press("id:connection-conn");
  await app.waitFor("text:连接详情");
  await app.press("label:代理");
  await app.waitFor("text:测试节点");
  mock.replaceConnection();
  const callsBefore=mock.commands.filter(c=>c.command==="snapshot").length;
  await app.press("label:工具");
  await app.press("text:请求");
  await app.waitFor("text:fresh.invalid");
  expect(mock.commands.filter(c=>c.command==="snapshot").length).toBeGreaterThan(callsBefore);
  expect(app.shows("text:连接详情")).toBe(false);
});
test("Windows dashboard uses desktop host without Android VPN actions", async () => {
  const mock = fixture();
  const app = await open("./native.tsx", { platform: "windows", width: 1080, height: 780, host: { handlers: mock.handlers } });
  await app.waitFor("text:运行中");
  await app.press("text:系统代理");
  await app.press("label:代理");
  await app.waitFor("text:测试节点");
  await app.press("text:测试节点");
  expect(mock.commands.some(c => c.command === "proxy-select")).toBe(true);
});
test("desktop Geo resources read status and update an individual file", async () => {
  const mock = fixture();
  const app = await open("./native.tsx", { platform: "linux", width: 393, height: 850, host: { handlers: mock.handlers } });
  await app.waitFor("text:运行中");
  await app.press("label:工具");
  await app.press("text:Geo 资源");
  await app.waitFor("text:Country MMDB");
  await app.press("label:更新 GeoSite");
  expect(mock.commands.some(c => c.command === "geo-read")).toBe(true);
  expect(mock.commands.some(c => c.command === "geo-update" && c.params.id === "geosite")).toBe(true);
});
test("compact Android viewport retains controls in dark mode", async () => {
  const mock = fixture();
  const app = await open("./native.tsx", { platform: "android", width: 360, height: 700,
    safeArea: {top:24,bottom:24,left:0,right:0}, colorScheme: "dark", host: { handlers: mock.handlers } });
  await app.waitFor("text:核心就绪");
  const nav = app.layout("id:main-navigation")!;
  expect(nav.y + nav.height <= 676).toBe(true);
  expect(nav.height >= 54).toBe(true);
  await app.press("label:代理");
  await app.waitFor("text:测试节点");
  const grid = app.layout("id:proxy-nodes")!;
  expect(grid.height > 240).toBe(true);
  await app.press("label:代理显示选项");
  await app.press("label:布局");
  await app.press("label:宽松布局");
  await app.press("text:测试节点");
  expect(mock.commands.some(c => c.command === "proxy-select")).toBe(true);
});
test("resizing a desktop window switches rail to bottom navigation", async () => {
  const mock = fixture();
  const app = await open("./native.tsx", { platform: "linux", width: 1120, height: 720, host: { handlers: mock.handlers } });
  await app.waitFor("text:运行中");
  expect(app.layout("id:main-navigation")!.width).toBe(210);
  await app.setViewport(560,720);
  expect(app.layout("id:main-navigation")!.width >= 320).toBe(true);
  await app.press("label:代理");
  await app.waitFor("text:测试节点");
  await app.setViewport(1120,720);
  expect(app.layout("id:main-navigation")!.width).toBe(210);
  await app.waitFor("text:测试节点");
});

test("rules and logs keep compact search and list space at 393x850", async () => {
  const mock = fixture();
  const app = await open("./native.tsx", { platform: "android", width: 393, height: 850,
    safeArea: {top:24,bottom:24,left:0,right:0}, host: { handlers: mock.handlers } });
  await app.waitFor("text:核心就绪");
  await app.press("label:工具");
  await app.press("text:规则");
  await app.waitFor("text:fixture-rule");
  const search = app.layout("id:page-search")!;
  const list = app.layout("id:rules-list")!;
  expect(search.height <= 48).toBe(true);
  expect(list.y - (search.y + search.height) <= 76).toBe(true);
  expect(list.height > 420).toBe(true);
  await app.press("label:返回");
  await app.press("text:日志");
  await app.waitFor("text:fixture-log");
  expect(app.layout("id:page-search")!.height <= 48).toBe(true);
  expect(app.layout("id:logs-list")!.height > 480).toBe(true);
});
test("dashboard shows routed exit, refreshes after mode change, and keeps animation navigation current", async () => {
  const mock = fixture();
  const app = await open("./native.tsx", { platform: "android", width: 393, height: 850,
    host: { handlers: mock.handlers } });
  await app.waitFor("text:198.51.100.7");
  expect(app.texts()).not.toContain("127.0.0.1:7890");
  expect(app.texts()).toContain("示例网络");
  await app.press("text:全局");
  await app.waitFor("text:203.0.113.4");
  expect(app.texts()).toContain("示例代理");
  await app.press("label:代理");
  await app.press("label:配置");
  await app.press("label:工具");
  await app.waitFor("text:请求");
  await app.press("label:仪表盘");
  await app.waitFor("text:203.0.113.4");
});

test("reduced motion, persisted slide choice and nested back navigation", async () => {
  const mock = fixture();
  const app = await open("./native.tsx", {platform:"android",width:393,height:850,reducedMotion:true,
    storage:{"tab-animation":"slide"},host:{handlers:mock.handlers}});
  await app.waitFor("text:核心就绪");
  await app.press("label:工具");
  await app.press("text:主题");
  await app.waitFor("text:标签页动画");
  expect(app.accessibility("label:仪表盘")).toBe(null);
  await app.press("text:淡入淡出");
  expect(app.storage()["tab-animation"]).toBe("fade");
  await app.press("label:返回");
  await app.waitFor("text:请求");
  await app.press("label:代理");
  await app.waitFor("text:测试节点");
  expect(app.shows("id:page-dashboard")).toBe(false);
  await app.press("label:配置");
  await app.waitFor("text:测试配置");
  await app.press("label:代理");
  await app.waitFor("text:测试节点");
  expect(app.count("id:proxy-nodes")).toBe(1);
});

test("real feedback: compact dashboard cards keep intrinsic height and content within bounds", async()=>{
  const groups=Array.from({length:12},(_,index)=>({name:["🚀 节点选择","🎯 全球直连","💬 AI 服务","📺 油管视频"][index]??"另一个很长的策略组 "+index,
    type:"Selector",selectable:true,now:"节点 01",all:[{name:"节点 01"}]}));
  const profile={id:"long",name:"config-1216 一个特别长的订阅名称，用于检验小屏边界",active:true,remote:true,updatedAt:1798000000,usage:{upload:1400,download:3120,total:1048576,expire:1800000000}};
  for(const width of [320,393]){
    const app=await open("./native.tsx",{platform:"android",width,height:874,fontScale:1.3,safeArea:{top:24,bottom:24,left:0,right:0},reducedMotion:true,host:{handlers:{
      "client.command":(payload:unknown)=>{
        const call=payload as Request;
        if(call.command==="exit-ip")return {ip:"198.51.100.1",countryCode:"US",country:"美国",organization:"超长的测试网络组织名称",route:"mihomo"};
        return {status:{running:true,profiles:[profile]},runtime:{mode:"rule",proxies:groups}};
      },
      "vpn.state":()=>({connected:false,state:"off"})
    }}});
    await app.waitFor("text:核心就绪");
    await app.scroll("id:dashboard-scroll",1200);
    await app.waitFor("id:dashboard-group-count");
    const status=app.layout("id:dashboard-status-card")!;
    const speed=app.layout("id:dashboard-speed-card")!;
    expect(status.width<=width-20&&speed.width<=width-20).toBe(true);
    expect(speed.y>=status.y+status.height).toBe(true);
    expect(status.height>100&&speed.height>100).toBe(true);
    const config=app.layout("id:dashboard-profile-card")!;
    const group=app.layout("id:dashboard-groups-card")!;
    const name=app.layout("id:dashboard-profile-name")!;
    const usage=app.layout("id:dashboard-profile-usage")!;
    const badges=app.layout("id:dashboard-group-badges")!;
    expect(config.width<=width-20).toBe(true);
    expect(config.height<230).toBe(true);
    expect(group.height<180).toBe(true);
    expect(group.y>=config.y+config.height).toBe(true);
    expect(name.x>=config.x).toBe(true);
    expect(name.x+name.width<=config.x+config.width).toBe(true);
    expect(usage.y+usage.height<=config.y+config.height).toBe(true);
    expect(badges.x+badges.width<=group.x+group.width).toBe(true);
    expect(badges.y+badges.height<=group.y+group.height).toBe(true);
    await app.press("label:配置");
    await app.waitFor("id:profile-card-long");
    const row=app.layout("id:profile-card-long")!;
    const menu=app.layout("label:"+profile.name+" 更多")!;
    expect(row.x>=0&&row.x+row.width<=width).toBe(true);
    expect(menu.x>=row.x&&menu.x+menu.width<=row.x+row.width).toBe(true);
  }
});

test("dashboard memory is available on every platform, both rows of wide cards align", async()=>{
  for(const platform of ["android","windows","linux"] as const){
    const mock=fixture(true);
    const app=await open("./native.tsx",{platform,width:platform==="android"?393:1120,height:850,reducedMotion:true,host:{handlers:mock.handlers}});
    await app.waitFor("text:测试配置");
    if(platform==="android")await app.scroll("id:dashboard-scroll",1000);
    await app.waitFor("text:核心内存");
    expect(app.texts()).toContain("40.0 MB");
    if(platform==="android")continue;
    const status=app.layout("id:dashboard-status-card")!;
    const speed=app.layout("id:dashboard-speed-card")!;
    expect(Math.abs(status.y-speed.y)).toBeLessThanOrEqual(1);
    expect(Math.abs(status.height-speed.height)).toBeLessThanOrEqual(1);
    expect(Math.abs(status.width-speed.width)).toBeLessThanOrEqual(1);
    const config=app.layout("id:dashboard-profile-card")!;
    const groups=app.layout("id:dashboard-groups-card")!;
    expect(Math.abs(config.y-groups.y)).toBeLessThanOrEqual(1);
    expect(Math.abs(config.height-groups.height)).toBeLessThanOrEqual(1);
    expect(Math.abs(config.width-groups.width)).toBeLessThanOrEqual(1);
  }
});

test("desktop and Android tabs retain both layers during motion and commit the newest page",async()=>{
  for(const platform of ["android","windows","linux"] as const){
    const mock=fixture();
    const app=await open("./native.tsx",{platform,width:platform==="android"?393:1080,height:780,clock:{},host:{handlers:mock.handlers}});
    await app.waitFor("text:测试配置");
    app.clock!.pause();
    await app.press("label:配置");
    await app.clock!.runFor(100);
    expect(app.shows("id:page-dashboard")).toBe(true);
    expect(app.shows("id:page-profiles")).toBe(true);
    await app.press("label:工具");
    await app.clock!.runFor(450);
    expect(app.viewStyle("id:page-tools")?.opacity).toBe(1);
    expect(app.shows("id:page-profiles")).toBe(false);
    expect(app.shows("id:page-dashboard")).toBe(false);
  }
});

test("Android swipes browse top-level pages while vertical drag and short drags keep the current page", async()=>{
  const mock=fixture();
  const app=await open("./native.tsx",{platform:"android",width:393,height:700,clock:{},host:{handlers:mock.handlers}});
  await app.waitFor("text:核心就绪");
  const beforeScroll=app.layout("id:dashboard-profile-card")!.y;
  await app.drag("id:dashboard-scroll",{x:3,y:-180});
  await app.wait(300);
  expect(app.shows("id:page-dashboard")).toBe(true);
  expect(app.shows("id:page-proxies")).toBe(false);
  expect(app.layout("id:dashboard-profile-card")!.y).toBeLessThan(beforeScroll);
  await app.drag("id:dashboard-scroll",{x:-20,y:0});
  await app.wait(300);
  expect(app.shows("id:page-dashboard")).toBe(true);
  await app.dragAndHold("id:dashboard-scroll",{x:-175,y:0});
  expect(app.shows("id:page-dashboard")).toBe(true);
  expect(app.shows("id:page-proxies")).toBe(true);
  await app.drop();
  await app.wait(350);
  await app.waitFor("text:测试节点");
  expect(app.shows("id:page-dashboard")).toBe(false);
  await app.drag("id:page-stack",{x:-180,y:1});
  await app.wait(350);
  await app.waitFor("id:profile-card-p1");
  await app.drag("id:page-stack",{x:-180,y:0});
  await app.wait(350);
  await app.waitFor("text:请求");
  await app.drag("id:page-stack",{x:180,y:0});
  await app.wait(350);
  await app.waitFor("id:profile-card-p1");
});

test("Android back closes the connection dialog first, then returns to its parent and root",async()=>{
  const mock=fixture();
  const app=await open("./native.tsx",{platform:"android",width:393,height:850,reducedMotion:true,host:{handlers:mock.handlers}});
  await app.waitFor("text:核心就绪");
  await app.press("label:工具");
  await app.press("text:请求");
  await app.waitFor("id:connection-conn");
  await app.press("id:connection-conn");
  await app.waitFor("text:连接详情");
  await app.back();
  expect(app.shows("text:连接详情")).toBe(false);
  expect(app.shows("id:page-connections")).toBe(true);
  await app.back();
  await app.waitFor("id:page-tools");
  await app.back();
  await app.waitFor("id:page-dashboard");
  await expect(app.back()).rejects.toMatchObject({code:"ERR_NSH_TEST_NO_BACK"});
});

test("Android proxy group-strip and node-grid gestures remain local, header browses tabs",async()=>{
  const mock=fixture(false,true);
  const app=await open("./native.tsx",{platform:"android",width:393,height:850,clock:{},storage:{"relay-proxy-style":JSON.stringify({style:"tab"})},host:{handlers:mock.handlers}});
  await app.waitFor("text:核心就绪");
  await app.press("label:代理");
  await app.wait(400);
  await app.waitFor("text:测试节点");
  await app.drag("id:proxy-group-tabs",{x:-150,y:0});
  expect(app.shows("id:page-proxies")).toBe(true);
  expect(app.shows("id:page-profiles")).toBe(false);
  await app.drag("id:proxy-nodes",{x:-160,y:0});
  await app.wait(400);
  await app.waitFor("text:其他节点-0");
  expect(app.shows("id:page-proxies")).toBe(true);
  expect(app.shows("id:page-profiles")).toBe(false);
  await app.drag("id:page-header",{x:-160,y:0});
  await app.wait(350);
  await app.waitFor("id:profile-card-p1");
});

test("Android reduced motion still permits tab swipes without an animated preview",async()=>{
  const mock=fixture();
  const app=await open("./native.tsx",{platform:"android",width:393,height:850,reducedMotion:true,host:{handlers:mock.handlers}});
  await app.waitFor("text:核心就绪");
  await app.dragAndHold("id:dashboard-scroll",{x:-170,y:0});
  expect(app.shows("id:page-dashboard")).toBe(true);
  expect(app.shows("id:page-proxies")).toBe(false);
  await app.drop();
  await app.waitFor("text:测试节点");
  expect(app.shows("id:page-dashboard")).toBe(false);
});
