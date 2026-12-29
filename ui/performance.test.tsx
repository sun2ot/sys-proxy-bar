import { expect, open, test } from "nsh/test";

test("Linux route motion keeps the work of off-screen lists bounded", async () => {
  const groups=Array.from({length:12},(_,g)=>({name:"group-"+g,type:"Selector",selectable:true,now:"node-"+g+"-0",all:Array.from({length:120},(_,n)=>({name:"node-"+g+"-"+n,type:"Direct",delay:n+1}))}));
  const profiles=Array.from({length:8},(_,i)=>({id:"p"+i,name:"profile-"+i,remote:false,active:i===0}));
  const logs=Array.from({length:400},(_,i)=>({text:`time="2026-12-28T06:50:00Z" level=info msg="[TCP] 192.0.2.9:57603(Browser) --> fixture-${i}.invalid:443 match DomainSuffix(fixture.invalid) using Proxy group[Node A]"`}));
  let poll=0;
  const calls:string[]=[];
  const snapshot=()=>({
    status:{ running:true, profiles, port:7890 },
    runtime:{ mode:"rule",version:"fixture",memory:41943040,uptimeSeconds:poll,
      proxies:groups,proxyError:null,traffic:{up:poll,down:poll*2,uploadTotal:poll*3,downloadTotal:poll*4},logs,
      connections:Array.from({length:700},(_,i)=>({id:"c"+i,metadata:{host:"fixture-"+i+".invalid",network:"tcp",process:"Browser"},rule:"MATCH",chains:["DIRECT"],start:"2026-12-28T06:50:00Z",upload:1024+poll,download:2048+poll})),
      connectionCount:700,groupSummaries:groups.map(({name,now})=>({name,now}))
    }
  });
  const app=await open("./native.tsx",{platform:"linux",width:1120,height:760,clock:{},host:{handlers:{
    "client.command":(payload:unknown)=>{
      const call=payload as {command:string;params:Record<string,unknown>};
      if(call.command==="exit-ip")return {ip:"198.51.100.1",route:"mihomo"};
      if(call.command==="startup-read")return {enabled:false};
      if(call.command==="log-level-read")return {level:"info",inherited:true};
      if(call.command==="snapshot"){
        poll++;
        calls.push(String(call.params.scope??"full"));
      }
      return snapshot();
    },
    "desktop.state":()=>({proxy:false,tun:false})
  }}});
  await app.waitFor("text:运行中");
  // Visit both large reactive lists, so inactive route trees exist in the baseline.
  await app.press("label:工具");
  await app.press("text:请求");
  await app.waitFor("id:requests-list");
  await app.wait(400);
  await app.press("label:返回");
  await app.wait(400);
  await app.press("text:日志");
  await app.waitFor("id:logs-list");
  await app.wait(400);
  await app.press("label:返回");
  await app.wait(400);
  await app.press("text:关于");
  await app.waitFor("id:about-github");
  await app.wait(450);
  const before=app.workCounts();
  await app.wait(9000);
  const after=app.workCounts();
  console.log("PERF quiet-before-after",JSON.stringify({before,after,calls}));
  // Polling keeps sampling the live connections/traffic but an unchanged
  // visible tool page must produce no render/layout work in dormant pages.
  expect(after).toEqual(before);
  expect(calls.filter(scope=>scope==="connections").length).toBeGreaterThanOrEqual(3);
  expect(calls).not.toContain("full");
  const beforeNav=app.workCounts();
  for(let i=0;i<3;i++){
    await app.press("label:返回");
    await app.wait(400);
    await app.press("text:关于");
    await app.wait(400);
  }
  const afterNav=app.workCounts();
  console.log("PERF navigation-before-after",JSON.stringify({beforeNav,afterNav}));
  expect(afterNav.ops-beforeNav.ops).toBeLessThan(1400);
  expect(afterNav.mountItems-beforeNav.mountItems).toBeLessThan(1800);
  expect(afterNav.layouts-beforeNav.layouts).toBeLessThan(1000);
  expect(app.shows("id:about-github")).toBe(true);
  await app.press("label:返回");
  await app.wait(400);
  const beforeRequests=app.workCounts(), callsBefore=calls.length;
  app.clock!.pause();
  await app.press("text:请求");
  // The real connection history is already populated while on Tools/About.
  // No immediate redundant fetch or mutation of the large list during fade.
  const openingRequests=app.workCounts();
  console.log("PERF requests entry",JSON.stringify({beforeRequests,openingRequests,callsBefore,callsDuring:calls.length}));
  expect(calls.length).toBe(callsBefore);
  await app.clock!.runFor(400);
  app.clock!.resume();
  await app.waitFor("id:connection-c1");
  expect(calls.length).toBeGreaterThan(callsBefore);
  console.log("PERF requests settled",JSON.stringify(app.workCounts()));
},60000);


test("Scoped snapshots retain background connection history and load proxy and log data on demand",async()=>{
  const calls:string[]=[];
  const groups=[{name:"Group A",now:"Real node",type:"Selector",selectable:true,all:[{name:"Real node",type:"Direct"}]}];
  let connections=[{id:"before",metadata:{host:"before.fixture.invalid"},upload:10,download:20}];
  const app=await open("./native.tsx",{platform:"linux",width:1080,height:780,reducedMotion:true,clock:{},host:{handlers:{
    "client.command":(payload:unknown)=>{
      const request=payload as {command:string;params:Record<string,unknown>};
      if(request.command==="startup-read")return {enabled:false};
      if(request.command==="exit-ip")return {ip:"198.51.100.1",route:"mihomo"};
      if(request.command==="log-level-read")return {level:"info",inherited:true};
      const scope=String(request.params.scope??"full");
      calls.push(scope);
      return {status:{running:true,profiles:[{id:"p",name:"Profile",active:true,remote:false}]},runtime:{
        mode:"rule",version:"fixture",memory:1048576,uptimeSeconds:30,traffic:{up:10,down:20,uploadTotal:30,downloadTotal:40},
        connections,connectionCount:connections.length,proxyError:null,
        ...(scope==="proxies"?{proxies:groups}:{}),
        ...(scope==="summary"||scope==="proxies"?{groupSummaries:groups.map(({name,now})=>({name,now}))}:{}),
        ...(scope==="logs"?{logs:[{text:"actual scoped log",type:"info"}]}:{})
      }};
    },
    "desktop.state":()=>({proxy:false,tun:false})
  }}});
  await app.waitFor("text:运行中");
  expect(app.texts()).toContain("1.0 MB");
  expect(app.shows("id:dashboard-group-count")).toBe(true);
  expect(calls).toContain("summary");
  expect(calls).not.toContain("proxies");
  await app.press("label:代理");
  await app.waitFor("text:Real node");
  expect(calls).toContain("proxies");
  await app.press("label:工具");
  await app.press("text:关于");
  await app.waitFor("id:about-github");
  connections=[{id:"after",metadata:{host:"after.fixture.invalid"},upload:30,download:40}];
  await app.wait(4000);
  await app.press("label:返回");
  await app.press("text:请求");
  await app.waitFor("id:connection-after");
  expect(app.shows("id:connection-before")).toBe(true);
  await app.press("label:连接状态筛选");
  await app.press("label:已关闭");
  expect(app.shows("id:connection-before")).toBe(true);
  expect(app.shows("id:connection-after")).toBe(false);
  await app.press("label:返回");
  await app.press("text:日志");
  await app.waitFor("text:actual scoped log");
  expect(calls).toContain("logs");
  await app.press("label:返回");
  await app.press("text:请求");
  await app.waitFor("id:connection-before");
  expect(app.shows("id:connection-after")).toBe(false);
  expect(calls).not.toContain("full");
});
