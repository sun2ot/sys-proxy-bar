import { expect,open,test } from "nsh/test";

function fixture(vpn:boolean) {
  let overrides:Record<string,unknown>={strategy:"inherit",appendSystemDns:null,dns:{}};
  const calls:{command:string;params:Record<string,unknown>}[]=[];
  const result=()=>({overrides,effective:{enable:vpn||overrides.strategy!=="disable",...(overrides.dns as Record<string,unknown>)},
    vpnRequired:vpn,ipv6Managed:vpn,systemServers:["192.0.2.53"]});
  return {calls,get:()=>overrides,handlers:{
    "client.command":(payload:unknown)=>{
      const request=payload as {command:string;params:Record<string,unknown>};
      calls.push(request);
      if(request.command==="dns-read")return result();
      if(request.command==="dns-save"){overrides=request.params;return result();}
      if(request.command==="exit-ip")return {ip:"192.0.2.1",route:"direct",countryCode:"US",country:"美国"};
      return {status:{running:vpn,tun:vpn,profiles:[],port:7890},runtime:{proxies:[],connections:[],logs:[],rules:[],mode:"rule"}};
    },
    "vpn.state":()=>({connected:vpn,state:vpn?"connected":"off"})
  }};
}
for(const width of [320,393]) test(`DNS preset, strategy and field edits work at ${width}dp with no profile`,async()=>{
  const vpn=width===320;
  const f=fixture(vpn);
  const app=await open("./native.tsx",{platform:"android",width,height:850,fontScale:1.3,host:{handlers:f.handlers}});
  await app.press("label:工具");
  await app.press("label:DNS");
  await app.waitFor("label:Cloudflare DoH");
  const bounds=app.layout("label:Cloudflare DoH")!;
  expect(bounds.x>=0&&bounds.x+bounds.width<=width).toBe(true);
  await app.press("label:Cloudflare DoH");
  expect(f.get().strategy).toBe("enable");
  expect((f.get().dns as Record<string,unknown>).nameserver).toEqual(["https://1.1.1.1/dns-query","https://1.0.0.1/dns-query"]);
  await app.press("label:DNS 策略");
  await app.waitFor("id:floating-dialog-panel");
  const panel=app.layout("id:floating-dialog-panel")!;
  expect(panel.x>=12&&panel.x+panel.width<=width-12).toBe(true);
  expect(panel.y>12&&panel.y+panel.height<850-12).toBe(true);
  await app.press("label:使用内置 DNS");
  expect(f.get().strategy).toBe("builtin");
  if(vpn) {
    await app.waitFor("text:VPN/TUN 强制 DNS 劫持");
    await expect(app.press("label:DNS AAAA 查询")).rejects.toMatchObject({code:"ERR_NSH_TEST_DISABLED"});
  }
  await app.press("label:优先 HTTP/3");
  await app.press("label:启用");
  expect((f.get().dns as Record<string,unknown>)["prefer-h3"]).toBe(true);
  await app.press("label:主 DNS 服务器");
  await app.clear("label:DNS 设置值");
  await app.type("label:DNS 设置值","223.5.5.5");
  await app.press("text:保存");
  expect((f.get().dns as Record<string,unknown>).nameserver).toEqual(["223.5.5.5"]);
  await app.scroll("id:dns-settings-scroll",900);
  await app.press("label:域名解析策略");
  await app.type("label:DNS 设置值","+.example.com => https://1.1.1.1/dns-query");
  await app.press("text:保存");
  expect((f.get().dns as Record<string,unknown>)["nameserver-policy"]).toEqual({"+.example.com":"https://1.1.1.1/dns-query"});
  await app.scroll("id:dns-settings-scroll",-2600);
  await app.press("label:还原 DNS 覆写");
  expect(f.get()).toEqual({strategy:"inherit",appendSystemDns:null,dns:{}});
  expect(f.calls.some(call=>call.command==="dns-read")).toBe(true);
  expect(f.calls.some(call=>call.command==="profile-tool-save")).toBe(false);
});
