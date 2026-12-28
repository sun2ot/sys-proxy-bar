import { expect, open, test } from "nsh/test";

type Overlay={prepend:string[];append:string[];delete:string[];replace:Record<string,string>};
type Call={command:string;params:Record<string,unknown>};
function fixture() {
  const calls:Call[]=[];
  const original=["DOMAIN,original.fixture.invalid,DIRECT","RULE-SET,fixture,REJECT","MATCH,DIRECT"];
  let overlay:Overlay={prepend:[],append:[],delete:[],replace:{}};
  let revision=0;
  const providers=[{name:"fixture",ruleCount:123,vehicleType:"HTTP",behavior:"domain",format:"yaml",updatedAt:"2026-12-28T08:00:00Z"},{name:"第二个规则集",ruleCount:12,vehicleType:"HTTP",behavior:"classical"}];
  const data=()=>({id:"p",configured:true,revision:String(revision),original,effective:[...overlay.prepend,...original.filter(rule=>!overlay.delete.includes(rule)).map(rule=>overlay.replace[rule]??rule),...overlay.append],overlay,policies:["DIRECT","REJECT","测试策略组"],ruleSets:["fixture","第二个规则集"],subRules:[],providers});
  return {calls,handlers:{
    "client.command":(args:unknown)=>{
      const call=args as Call;calls.push(call);
      if(call.command==="rules-read")return data();
      if(call.command==="rules-save"){overlay=call.params.overlay as Overlay;revision++;return data();}
      if(call.command==="rules-provider-update")return {results:[{name:call.params.name,ok:true}],providers};
      if(call.command==="rules-providers-update")return {results:providers.map(entry=>({name:entry.name,ok:true})),providers};
      if(call.command==="exit-ip")return {ip:"192.0.2.1",route:"direct"};
      return {status:{running:false,profiles:[{id:"p",name:"fixture",active:true}]},runtime:{proxies:[],rules:[],connections:[],traffic:{},logs:[],mode:"rule"}};
    },
    "vpn.state":()=>({state:"off",connected:false}),
    "desktop.state":()=>({proxy:false,tun:false}),
  }};
}
test("rules GUI on 320dp with large font edits priority rules without replacing raw profile",async()=>{
  const mock=fixture();
  const app=await open("./native.tsx",{platform:"android",width:320,height:720,fontScale:1.3,safeArea:{top:24,bottom:24,left:0,right:0},host:{handlers:mock.handlers}});
  await app.press("label:工具");await app.press("text:规则");
  await app.waitFor("text:original.fixture.invalid");
  expect(app.layout("id:page-search")!.height<=48).toBe(true);
  expect(app.layout("id:rules-list")!.height>400).toBe(true);
  await app.press("label:添加规则");
  await app.waitFor("label:规则类型");
  await app.press("label:规则类型");await app.press("label:DOMAIN");
  await app.type("label:规则内容","new.fixture.invalid");
  await app.press("label:代理策略");await app.press("label:测试策略组");
  await app.press("label:保存规则");
  await app.waitFor("text:new.fixture.invalid");
  expect(mock.calls.filter(call=>call.command==="rules-save")[0].params.overlay).toEqual({prepend:["DOMAIN,new.fixture.invalid,测试策略组"],append:[],delete:[],replace:{}});
  await app.press("label:编辑规则 DOMAIN,new.fixture.invalid,测试策略组");
  await app.type("label:规则内容","-edited");
  await app.press("label:保存规则");
  await app.waitFor("text:new.fixture.invalid-edited");
  await app.press("label:规则操作 DOMAIN,original.fixture.invalid,DIRECT");
  await app.press("label:删除");
  await app.waitFor("text:已移除");
  await app.press("label:规则操作 DOMAIN,original.fixture.invalid,DIRECT");
  await app.press("label:恢复规则");
  expect(mock.calls.filter(call=>call.command==="rules-save").at(-1)?.params.overlay).toEqual({prepend:["DOMAIN,new.fixture.invalid-edited,测试策略组"],append:[],delete:[],replace:{}});
});
test("provider list single/all updates use actual controller host commands and names",async()=>{
  const mock=fixture();
  const app=await open("./native.tsx",{platform:"android",width:393,height:850,host:{handlers:mock.handlers}});
  await app.press("label:工具");await app.press("text:规则");
  await app.waitFor("text:original.fixture.invalid");
  await app.press("label:规则集");
  await app.waitFor("label:更新规则集 第二个规则集");
  expect(app.layout("label:更新规则集 第二个规则集")!.x+app.layout("label:更新规则集 第二个规则集")!.width<=393).toBe(true);
  await app.press("label:更新规则集 第二个规则集");
  await app.waitFor("text:更新成功");
  await app.press("label:更新全部规则集");
  expect(mock.calls.filter(call=>call.command==="rules-provider-update").map(call=>call.params)).toEqual([{name:"第二个规则集"}]);
  expect(mock.calls.filter(call=>call.command==="rules-providers-update").length).toBe(1);
});
