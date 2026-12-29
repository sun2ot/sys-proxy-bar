import {expect,open,test} from "nsh/test";

test("tools navigation exposes network, appearance and DNS with no general page",async()=>{
  const commands:{command:string;params:Record<string,unknown>}[]=[];
  let connected=false;
  const snapshot=()=>({status:{running:true,port:7890,profiles:[]},runtime:{mode:"rule",proxies:[],version:"fixture",connections:[],rules:[],logs:[]}});
  const app=await open("./native.tsx",{platform:"android",width:393,height:850,host:{handlers:{
    "client.command":(payload:unknown)=>{
      const call=payload as {command:string;params:Record<string,unknown>};
      commands.push(call);
      if(call.command==="dns-read")return {overrides:{strategy:"inherit",appendSystemDns:null,dns:{}},effective:{},vpnRequired:connected,ipv6Managed:connected,systemServers:[]};
      if(call.command==="exit-ip")return {ip:"198.51.100.1",countryCode:"US",country:"美国",organization:"fixture",source:"fixture",route:"mihomo"};
      return snapshot();
    },
    "vpn.state":()=>({connected,state:connected?"connected":"off"}),
    "vpn.toggle":()=>{connected=!connected;return {connected,state:connected?"connected":"off"};}
  }}});
  await app.press("label:工具");
  await app.waitFor("text:核心");
  expect(app.texts()).not.toContain("zashboard");
  expect(app.texts()).not.toContain("多端同步");
  expect(app.texts()).not.toContain("通用");
  await app.press("label:网络");
  await app.press("label:VPN");
  expect(connected).toBe(true);
  await app.press("label:返回");
  await app.press("label:主题");
  await app.press("label:深色");
  await app.press("text:水平滑动");
  await app.press("label:返回");
  await app.press("label:DNS");
  await app.waitFor("id:page-dns");
  expect(commands.some(c=>c.command==="dns-read")).toBe(true);
});

test("about shows the shipped icon, app version and actual repository link",async()=>{
  const app=await open("./native.tsx",{platform:"android",width:320,height:720,reducedMotion:true,
    host:{handlers:{"client.command":()=>({status:{},runtime:{version:"fixture"}}),"vpn.state":()=>({connected:false}),"app.chrome":()=>true}}});
  await app.press("label:工具");
  await app.press("label:关于");
  await app.waitFor("id:about-relay-icon");
  await app.waitFor("id:about-app-version");
  expect(app.texts()).toContain("github.com/sun2ot/sys-proxy-bar");
  expect(app.texts()).toContain("0.2.13");
  await app.press("id:about-github");
  expect(app.openedUrls()).toEqual(["https://github.com/sun2ot/sys-proxy-bar"]);
});

test("Linux tools expose the real user-service autostart setting",async()=>{
  let enabled=false;
  const commands:{command:string;params:Record<string,unknown>}[]=[];
  const snapshot=()=>({status:{running:true,port:7890,profiles:[]},runtime:{mode:"rule",proxies:[],version:"fixture",connections:[],rules:[],logs:[]}});
  const app=await open("./native.tsx",{platform:"linux",width:393,height:850,host:{handlers:{
    "client.command":(payload:unknown)=>{
      const call=payload as {command:string;params:Record<string,unknown>};
      commands.push(call);
      if(call.command==="startup-read")return {enabled};
      if(call.command==="startup-save"){enabled=call.params.enabled===true;return {enabled};}
      if(call.command==="exit-ip")return {ip:"198.51.100.1",countryCode:"US",country:"美国",organization:"fixture",source:"fixture",route:"mihomo"};
      return snapshot();
    },
    "desktop.state":()=>({proxy:false,tun:false})
  }}});
  await app.press("label:工具");
  await app.waitFor("text:开机自启动");
  await app.press("label:开机自启动");
  expect(enabled).toBe(true);
  expect(commands.some(call=>call.command==="startup-read")).toBe(true);
  expect(commands.some(call=>call.command==="startup-save"&&call.params.enabled===true)).toBe(true);
});
