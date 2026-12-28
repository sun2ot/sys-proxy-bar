import { expect, open, test } from "nsh/test";

test("profile import, selection and metadata edit use native commands", async () => {
  const calls: {command:string;params:Record<string,unknown>}[] = [];
  const profiles: { id:string; name:string; active:boolean; remote:boolean; updatedAt?:number; usage?:{upload:number;download:number;total:number} }[] = [
    {id:"a",name:"订阅甲",active:true,remote:true,updatedAt:1800000000,usage:{upload:1024,download:2048,total:1048576}},
    {id:"b",name:"本地乙",active:false,remote:false},
  ];
  const state = () => ({status:{running:true,profiles},runtime:{mode:"rule",proxies:[]}});
  const handlers = {
    "client.command": (value:unknown) => {
      const call = value as {command:string;params:Record<string,unknown>};
      calls.push(call);
      if(call.command==="exit-ip") return {ip:"198.51.100.7",countryCode:"US",country:"美国",organization:"fixture",source:"fixture",route:"mihomo"};
      if(call.command==="profile-read") return {id:"a",name:profiles[0].name,revision:"r1",subscription:"https://fixture.invalid/private-token",yaml:"mode: rule"};
      if(call.command==="profile-create") profiles.push({id:"c",name:String(call.params.name),active:false,remote:false});
      if(call.command==="profile-activate") profiles.forEach(p=>p.active=p.id===call.params.id);
      if(call.command==="profile-meta-save") profiles[0].name=String(call.params.name);
      return state();
    },
    "vpn.state": () => ({connected:false,state:"off"}),
    "profile.pick-file": () => ({name:"导入.yaml",yaml:"mode: rule"}),
  };
  const app = await open("./native.tsx",{platform:"android",width:393,height:850,host:{handlers}});
  await app.press("label:配置");
  await app.waitFor("text:订阅甲");
  await app.waitFor("text:3.0 KB / 1.0 MB");
  await app.press("label:添加配置");
  await app.press("text:文件");
  await app.waitFor("text:导入");
  expect(calls.some(c=>c.command==="profile-create"&&c.params.name==="导入")).toBe(true);
  await app.press("label:本地乙");
  expect(calls.some(c=>c.command==="profile-activate"&&c.params.id==="b")).toBe(true);
  await app.press("label:订阅甲 更多");
  await app.press("text:编辑");
  await app.waitFor("label:订阅链接");
  await app.type("label:名称","更名");
  await app.press("text:保存");
  await app.waitFor("text:订阅甲更名");
  expect(calls.some(c=>c.command==="profile-meta-save"&&c.params.name==="订阅甲更名"&&c.params.revision==="r1")).toBe(true);
});
