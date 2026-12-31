import { expect, open, test } from "nsh/test";

test("desktop rule, log and profile popups open, dismiss and reopen without leaving work behind", async()=>{
  const original=Array.from({length:240},(_,i)=>"DOMAIN,rule-"+i+".invalid,DIRECT");
  const logs=Array.from({length:400},(_,i)=>({type:"info",text:"fixture-log-"+i}));
  const profiles=[{id:"p",name:"配置甲",active:true,remote:true}];
  const snapshot={status:{running:true,profiles},runtime:{mode:"rule",logs,proxies:[]}};
  const rules={id:"p",configured:true,revision:"r1",original,effective:original,
    overlay:{prepend:[],append:[],delete:[],replace:{}},policies:["DIRECT","REJECT"],ruleSets:[],subRules:[],providers:[]};
  for(const [platform,reducedMotion] of [["linux",false],["linux",true],["windows",false]] as const){
    const app=await open("./native.tsx",{platform,width:1120,height:760,reducedMotion,clock:{},host:{handlers:{
      "client.command":(value:unknown)=>{
        const request=value as {command:string};
        if(request.command==="rules-read")return rules;
        if(request.command==="startup-read")return {enabled:false};
        if(request.command==="log-level-read")return {level:"info",inherited:true};
        if(request.command==="exit-ip")return {ip:"198.51.100.1",route:"mihomo",countryCode:"US"};
        return snapshot;
      },
      "desktop.state":()=>({proxy:false,tun:false})
    }}});
    await app.waitFor("text:运行中");
    await app.press("label:工具");
    await app.press("text:规则");
    await app.waitFor("text:rule-0.invalid");

    async function checkMenu(trigger:string,item:string) {
      await app.press(trigger);
      await app.waitFor(item);
      await app.wait(250);
      const bounds=app.layout(item)!;
      expect(bounds.x>=0&&bounds.y>=0&&bounds.x+bounds.width<=1120&&bounds.y+bounds.height<=760).toBe(true);
      await app.back();
      await app.waitUntil(()=>!app.shows(item));
      await app.press(trigger);
      await app.waitFor(item);
      await app.back();
      await app.waitUntil(()=>!app.shows(item));
    }
    await checkMenu("label:规则页操作","label:恢复原始规则");
    await checkMenu("label:规则操作 "+original[0],"label:移至前置");
    await app.press("label:添加规则");
    await app.waitFor("id:floating-dialog-panel");
    await checkMenu("label:代理策略","label:REJECT");
    await app.back();
    await app.waitUntil(()=>!app.shows("id:floating-dialog-panel"));
    await app.press("label:返回");
    await app.press("text:日志");
    await app.waitFor("text:fixture-log-399");
    await checkMenu("label:日志操作","label:导出日志");
    await checkMenu("label:核心日志级别","label:debug");
    await app.press("label:配置");
    await app.waitFor("id:profile-card-p");
    await checkMenu("label:配置甲 更多","label:编辑 YAML");
    await checkMenu("label:添加配置","label:自定义配置");
    await app.longPress("label:配置甲");
    await app.waitFor("label:编辑 YAML");
    await app.back();
    await app.waitUntil(()=>!app.shows("label:编辑 YAML"));
    await app.wait(500);
    const before=app.workCounts();
    await app.wait(3500);
    expect(app.workCounts()).toEqual(before);
    expect(app.shows("id:profile-card-p")).toBe(true);
  }
}, 90000);
