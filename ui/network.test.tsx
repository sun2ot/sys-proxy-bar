import { expect,open,test } from "nsh/test";

function fixture() {
  let connected=false;
  let system=false;
  let running=false;
  let settings:Record<string,unknown>={vpnSystemProxy:false,bypassDomain:["localhost"],allowBypass:false,inet4Address:"",ipv6:true,coreIpv6:null,inet6Address:"",dnsHijacking:true,mtu:1500,congestionController:"cubic",bypassPrivateRoute:false,
    routeAddress:[],routeExcludeAddress:[],pacMode:false,pacScript:"function FindProxyForURL(url,host){return 'DIRECT';}",interfaceNameMode:"clear",interfaceName:"",tunOverrides:{},disableKeepAlive:null,keepAliveIdle:null,keepAliveInterval:null,routingMark:null};
  const calls:{command:string;params:Record<string,unknown>}[]=[];
  const response=()=>({settings,effectiveIpv6:settings.coreIpv6??false,vpnAddresses:{ipv4:settings.inet4Address||"172.19.0.1/30",ipv6:settings.inet6Address||"fdfe:dcba:9876::1/126",dns4:"172.19.0.2",dns6:"fdfe:dcba:9876::2"},routeExcludes:[]});
  const snapshot=()=>({status:{running,tun:false,port:7890,profiles:[]},runtime:{mode:"rule",proxies:[],connections:[],rules:[],logs:[]}});
  return {calls, getSettings:()=>settings,handlers:{
    "client.command": (payload:unknown)=>{
      const call=payload as {command:string;params:Record<string,unknown>};
      calls.push(call);
      if(call.command==="start")running=true;
      if(call.command==="stop")running=false;
      if(call.command==="network-read")return response();
      if(call.command==="network-save"){settings={...settings,...call.params};return response();}
      if(call.command==="exit-ip")return {ip:"198.51.100.1",countryCode:"US",country:"美国",organization:"fixture",source:"fixture",route:"direct"};
      return snapshot();
    },
    "vpn.state":()=>({connected,state:connected?"connected":"off"}),
    "vpn.toggle":()=>{connected=!connected;return {connected,state:connected?"connected":"off"};},
    "desktop.state":()=>({proxy:system,tun:false}),
    "desktop.toggle-proxy":()=>{system=!system;return {proxy:system,tun:false};},
    "desktop.toggle-tun":()=>({proxy:system,tun:true})
  }};
}
test("Android network preference changes reach the host at narrow width",async()=>{
  const f=fixture();
  const app=await open("./native.tsx",{platform:"android",width:320,height:780,fontScale:1.3,host:{handlers:f.handlers}});
  await app.press("label:工具");
  await app.press("label:网络");
  await app.waitFor("label:允许绕过 VPN");
  expect(app.shows("label:通用")).toBe(false);
  await app.press("label:运行核心");
  expect(f.calls.some(c=>c.command==="start")).toBe(true);
  await app.press("label:运行核心");
  expect(f.calls.some(c=>c.command==="stop")).toBe(true);
  await app.press("label:IPv6");
  expect(f.getSettings().ipv6).toBe(false);
  await expect(app.press("label:IPv6 地址")).rejects.toMatchObject({code:"ERR_NSH_TEST_DISABLED"});
  await app.press("label:允许绕过 VPN");
  expect(f.getSettings().allowBypass).toBe(true);
  await app.press("label:IPv4 地址");
  await app.type("label:设置值","10.9.0.1/30");
  await app.press("text:保存");
  expect(f.getSettings().inet4Address).toBe("10.9.0.1/30");
  await app.scroll("id:network-settings-scroll",950);
  await app.press("label:MTU");
  await app.clear("label:设置值");
  await app.type("label:设置值","2400");
  await app.press("text:保存");
  expect(f.getSettings().mtu).toBe(2400);
  await app.scroll("id:network-settings-scroll",-1200);
  await app.press("label:VPN");
  await app.waitFor("text:断开 VPN 后可修改网络设置");
  expect(app.layout("label:允许绕过 VPN")!.width>0).toBe(true);
  await expect(app.press("label:允许绕过 VPN")).rejects.toMatchObject({code:"ERR_NSH_TEST_DISABLED"});
});

test("Linux network overrides and PAC use real host commands",async()=>{
  const f=fixture();
  const app=await open("./native.tsx",{platform:"linux",width:1080,height:750,host:{handlers:f.handlers}});
  await app.press("label:工具");
  await app.press("label:网络");
  await app.waitFor("label:PAC 模式");
  await app.press("label:IPv6");
  await app.press("label:启用");
  expect(f.getSettings().coreIpv6).toBe(true);
  await app.press("label:IPv6");
  await app.press("label:随配置");
  expect(f.getSettings().coreIpv6).toBe(null);
  await app.press("label:PAC 模式");
  expect(f.getSettings().pacMode).toBe(true);
  await app.waitFor("label:PAC 脚本");
  await app.press("label:接口名称模式");
  await app.press("text:自定义");
  await app.type("label:设置值","eth0");
  await app.press("text:保存");
  expect(f.getSettings().interfaceName).toBe("eth0");
  expect(f.getSettings().interfaceNameMode).toBe("custom");
  await app.scroll("id:network-settings-scroll",900);
  await app.press("label:UDP 超时（秒）");
  await app.type("label:设置值","180");
  await app.press("text:保存");
  expect((f.getSettings().tunOverrides as Record<string,unknown>)["udp-timeout"]).toBe(180);
});
