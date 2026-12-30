import { expect, open, test } from "nsh/test";
import type { Connection } from "./requests";

type Request = { command:string; params:Record<string,unknown> };
function fixtures() {
  const commands:Request[]=[];
  const exports:string[]=[];
  const common={metadata:{host:"same.fixture.invalid",destinationIP:"203.0.113.12",destinationPort:"443",sourceIP:"192.0.2.9",sourcePort:"57603",network:"tcp",type:"Tun",process:"Browser"},rule:"DomainSuffix",rulePayload:"fixture.invalid",chains:["Node A","Proxy group"],start:"2026-12-28T06:50:00Z",upload:1024,download:4096};
  let connections:Connection[]=[{...common,id:"first"},{...common,id:"second",download:6144}];
  const logs=[
    {type:"info",text:'time="2026-12-28T06:50:00Z" level=info msg="Mihomo loaded"'},
    {type:"warning",text:'time="2026-12-28T06:50:02Z" level=warning msg="[TCP] same.fixture.invalid connect timeout"'},
    {type:"info",text:'time="2026-12-28T06:50:04Z" level=info msg="[TCP] 192.0.2.9:57603(Browser) --> routed.fixture.invalid:443 match DomainSuffix(fixture.invalid) using Proxy group[Node A]"'},
    {type:"error",text:'time="2026-12-28T06:50:06Z" level=error msg="[DNS] resolver failed"'}
  ];
  let level:string|null=null;
  const configuredLevel=()=>({level:level??"info",inherited:level===null});
  function snapshot() {
    return {status:{running:true,profiles:[]},runtime:{proxies:[],connections,logs,rules:[],traffic:{},mode:"rule"}};
  }
  return {commands,exports,setConnections:(next:Connection[])=>{connections=next;}, handlers:{
    "client.command": (args:unknown)=>{
      const request=args as Request;
      commands.push(request);
      if(request.command==="exit-ip")return {ip:"198.51.100.2",route:"mihomo"};
      if(request.command==="connection-close"){connections=connections.filter(c=>c.id!==request.params.id);return snapshot().runtime;}
      if(request.command==="connections-close"){connections=[];return snapshot().runtime;}
      if(request.command==="log-level-read")return configuredLevel();
      if(request.command==="log-level-save"){level=request.params.level as string|null;return configuredLevel();}
      return snapshot();
    },
    "logs.export":(args:unknown)=>{exports.push((args as {text:string}).text);return true;},
    "vpn.state":()=>({connected:false,state:"off"}),
    "desktop.state":()=>({proxy:false,tun:false}),
  }};
}

test("requests distinguish same-host IDs, show factual timeline, copy exact data and retain observed closed connection",async()=>{
  const fixture=fixtures();
  const app=await open("./native.tsx",{platform:"android",width:320,height:720,fontScale:1.3,host:{handlers:fixture.handlers}});
  await app.press("label:工具");
  await app.press("text:请求");
  await app.waitFor("id:connection-first");
  expect(app.shows("id:connection-second")).toBe(true);
  expect(app.shows("id:connection-header")).toBe(true);
  expect(app.layout("id:connection-table-viewport")!.width).toBeLessThanOrEqual(320);
  expect(app.shows("text:上传量")).toBe(true);
  expect(app.shows("text:上传速度")).toBe(true);
  expect(app.shows("text:下载量")).toBe(true);
  expect(app.shows("text:下载速度")).toBe(true);
  await app.press("label:按上传量降序排列");
  await app.waitFor("label:按上传量升序排列");
  await app.press("label:按下载量降序排列");
  await app.waitFor("label:按下载量升序排列");
  expect(app.layout("id:connection-second")!.y).toBeLessThan(app.layout("id:connection-first")!.y);
  await app.press("label:按下载量升序排列");
  await app.waitFor("label:按下载量降序排列");
  expect(app.layout("id:connection-first")!.y).toBeLessThan(app.layout("id:connection-second")!.y);
  await app.press("label:按域名/IP降序排列");
  await app.waitFor("label:按域名/IP升序排列");
  await app.press("id:connection-first");
  await app.waitFor("text:连接详情");
  const panel=app.layout("id:floating-dialog-panel")!;
  expect(panel.x>=12&&panel.x+panel.width<=320-12).toBe(true);
  expect(panel.y>12&&panel.y+panel.height<720-12).toBe(true);
  await app.back();
  expect(app.shows("text:连接详情")).toBe(false);
  expect(app.shows("id:connection-first")).toBe(true);
  await app.press("id:connection-first");
  await app.waitFor("text:连接详情");
  await app.press("label:复制主机");
  expect(app.clipboard()).toBe("same.fixture.invalid");
  await app.press("label:复制摘要");
  expect(app.clipboard()??"").toContain("连接 ID：first");
  expect(app.clipboard()??"").toContain("规则：DomainSuffix, fixture.invalid");
  await app.press("text:时间线");
  await app.waitFor("text:创建连接");
  expect(app.shows("text:发现连接")).toBe(true);
  expect(app.shows("text:握手")).toBe(false);
  await app.press("text:关闭连接");
  await app.waitFor("text:已检测到关闭");
  expect(fixture.commands.filter(c=>c.command==="connection-close").map(c=>c.params)).toEqual([{id:"first"}]);
  await app.press("label:关闭详情");
  await app.press("label:连接状态筛选");
  await app.press("label:已关闭");
  expect(app.shows("id:connection-first")).toBe(true);
  expect(app.shows("id:connection-second")).toBe(false);
});

test("logs expose level and source, raw detail/copy, pause filtering, real export and level change",async()=>{
  const fixture=fixtures();
  const app=await open("./native.tsx",{platform:"android",width:320,height:850,fontScale:1.3,host:{handlers:fixture.handlers}});
  await app.press("label:工具");
  await app.press("text:日志");
  await app.waitFor("text:[DNS] resolver failed");
  const levelControl=app.layout("label:核心日志级别")!;
  expect(levelControl.x+levelControl.width).toBeLessThanOrEqual(320);
  await app.press("label:日志级别筛选");
  await app.press("label:error");
  expect(app.shows("text:[TCP] same.fixture.invalid connect timeout")).toBe(false);
  await app.press("text:[DNS] resolver failed");
  await app.waitFor("text:日志详情");
  await app.press("label:复制日志");
  expect(app.clipboard()??"").toContain('level=error msg="[DNS] resolver failed"');
  await app.press("label:关闭详情");
  await app.press("label:日志级别筛选");
  await app.press("label:全部");
  await app.press("label:日志来源筛选");
  await app.press("label:Browser");
  await app.waitFor("text:routed.fixture.invalid:443");
  await app.press("text:routed.fixture.invalid:443");
  await app.waitFor("text:Proxy group[Node A]");
  await app.press("label:关闭详情");
  await app.press("label:暂停日志刷新");
  expect(app.shows("label:继续日志刷新")).toBe(true);
  await app.press("label:日志操作");
  await app.press("label:导出日志");
  expect(fixture.exports.length).toBe(1);
  expect(fixture.exports[0]).toContain("Mihomo loaded");
  await app.press("label:核心日志级别");
  await app.press("label:debug");
  await app.waitFor("text:核心 debug ▾");
  expect(fixture.commands.filter(c=>c.command==="log-level-save").map(c=>c.params)).toEqual([{level:"debug"}]);
  await app.press("label:核心日志级别");
  await app.press("label:随配置");
  await app.waitFor("text:核心 info ▾");
  expect(fixture.commands.filter(c=>c.command==="log-level-save").map(c=>c.params)).toEqual([{level:"debug"},{level:null}]);
});


test("request header and cell centers stay aligned as the horizontal table scrolls",async()=>{
  for(const [platform,width] of [["android",320],["android",393],["linux",1120]] as const){
    const fixture=fixtures();
    const app=await open("./native.tsx",{platform,width,height:760,fontScale:1.3,clock:{},host:{handlers:fixture.handlers}});
    await app.press("label:工具");
    await app.press("text:请求");
    await app.waitFor("id:connection-first");
    await app.wait(400);
    const checkAlignment=()=>{
      for(const column of ["time","upload","uploadSpeed","download","downloadSpeed","target"]){
        const header=app.layout("id:connection-sort-"+column)!;
        const heading=app.layout("id:connection-heading-"+column)!;
        const body=app.layout("id:connection-cell-"+column+"-first")!;
        expect(Math.abs(header.x-body.x)).toBeLessThan(1.1);
        expect(Math.abs(header.width-body.width)).toBeLessThan(1.1);
        expect(Math.abs(heading.x+heading.width/2-body.x-body.width/2)).toBeLessThan(1.1);
      }
    };
    checkAlignment();
    if(platform==="android"){
      const first=app.layout("id:connection-sort-time")!.x;
      await app.scroll("id:connection-table-scroll",160);
      expect(app.layout("id:connection-sort-time")!.x).toBeLessThan(first-100);
      checkAlignment();
      await app.scroll("id:connection-table-scroll",10000);
      expect(app.layout("id:connection-sort-target")!.clipped).toBe(false);
      checkAlignment();
      await app.scroll("id:connection-table-scroll",-10000);
      expect(Math.abs(app.layout("id:connection-sort-time")!.x-first)).toBeLessThan(1.1);
      checkAlignment();
    }
  }
});

test("live polling keeps every active connection and evicts only the oldest closed records after resuming",async()=>{
  const fixture=fixtures();
  const initial=Array.from({length:1001},(_,i):Connection=>({
    id:"history-"+i,start:new Date(Date.UTC(2026,11,28,6,50,i)).toISOString(),
    metadata:{host:(i<3?"check-retention-":"history-")+i+".invalid",network:"tcp"},
  }));
  fixture.setConnections(initial);
  const app=await open("./native.tsx",{platform:"android",width:393,height:800,clock:{},host:{handlers:fixture.handlers}});
  await app.press("label:工具");
  await app.press("text:请求");
  await app.waitFor("text:1001 条 · 1001 活动");
  await app.press("label:暂停刷新");
  const next={id:"new-live",start:"2026-12-28T07:50:00Z",metadata:{host:"check-retention-live.invalid",network:"tcp"},upload:1024};
  fixture.setConnections([next]);
  await app.wait(1100);
  await app.waitFor("text:1001 条 · 1 活动");
  expect(app.shows("label:继续刷新")).toBe(true);
  await app.press("label:继续刷新");
  await app.waitFor("text:1000 条 · 1 活动");
  await app.type("id:page-search","check-retention");
  await app.waitFor("text:2 条 · 1 活动");
  expect(app.shows("id:connection-history-0")).toBe(false);
  expect(app.shows("id:connection-history-1")).toBe(false);
  expect(app.shows("id:connection-history-2")).toBe(true);
  expect(app.shows("id:connection-new-live")).toBe(true);
  expect(app.shows("text:1.0 KB")).toBe(true);
  fixture.setConnections([{...next,upload:4096}]);
  await app.wait(1100);
  await app.waitFor("text:4.0 KB");
  expect(app.shows("text:1.0 KB")).toBe(false);
  // Same row ID, fresh traffic data; a recycled cell must never preserve an
  // old record when filtering, sorting or opening its detail.
  await app.press("id:connection-new-live");
  await app.waitFor("text:连接详情");
  await app.press("label:复制摘要");
  expect(app.clipboard()??"").toContain("上传：4.0 KB");
});
