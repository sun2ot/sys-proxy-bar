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

test("profile context popup remains inside safe bounds, dismisses and reopens without selecting the profile", async () => {
  for (const reducedMotion of [false, true]) {
    const calls:string[]=[];
    const profiles=[{id:"active",name:"当前配置",active:true,remote:true}, {id:"other",name:"测试配置",active:false,remote:true}];
    const snapshot={status:{running:false,profiles},runtime:{mode:"rule",proxies:[]}};
    const handlers={
      "client.command":(value:unknown)=>{calls.push((value as {command:string}).command);return snapshot;},
      "vpn.state":()=>({connected:false,state:"off"}),
    };
    const app=await open("./native.tsx",{platform:"android",width:320,height:650,safeArea:{top:24,bottom:24,left:0,right:0},fontScale:1.3,reducedMotion,host:{handlers}});
    await app.press("label:配置");
    await app.waitFor("label:测试配置");
    await app.longPress("label:测试配置");
    await app.waitFor("label:编辑 YAML");
    const edit=app.layout("label:编辑 YAML")!;
    expect(edit.x>=16&&edit.x+edit.width<=304).toBe(true);
    expect(edit.y>=24&&edit.y+edit.height<=626).toBe(true);
    expect(edit.clipped).toBe(false);
    expect(calls.includes("profile-activate")).toBe(false);
    await app.back();
    await app.waitUntil(()=>!app.shows("label:编辑 YAML"));
    await app.press("label:测试配置 更多");
    await app.waitFor("label:删除");
    expect(app.enabled("label:删除")).toBe(true);
    await expect(app.press("label:工具")).rejects.toMatchObject({code:"ERR_NSH_TEST_COVERED"});
    await app.back();
    await app.waitUntil(()=>!app.shows("label:删除"));
    await app.press("label:工具");
    await app.waitFor("id:page-tools");
    await app.press("label:配置");
    await app.waitFor("label:测试配置");
    expect(app.shows("label:删除")).toBe(false);
    await app.press("label:测试配置");
    expect(calls.includes("profile-activate")).toBe(true);
  }
});

test("profile menu and switch fit the card and use the current validated host selection",async()=>{
  for (const [platform,width] of [["android",320],["android",393],["linux",1120]] as const) {
    const names=["当前配置","这里是一份名称很长的远程测试配置"];
    const attempts:string[]=[];
    let active="first",draft=true,failNext=true;
    const snapshot=()=>({status:{running:false,profiles:[
      {id:"first",name:names[0],active:active==="first",draft,remote:true},
      {id:"second",name:names[1],active:active==="second",remote:true,updatedAt:1800000000,usage:{upload:1024,download:2048,total:1048576,expire:1830000000}},
    ]},runtime:{mode:"rule",proxies:[]}});
    const app=await open("./native.tsx",{platform,width,height:760,fontScale:1.3,reducedMotion:true,host:{handlers:{
      "client.command":(value:unknown)=>{
        const request=value as {command:string;params:Record<string,unknown>};
        if(request.command==="profile-activate"){
          const id=String(request.params.id);
          attempts.push(id);
          if(id==="second"&&failNext){failNext=false;throw new Error("配置校验失败");}
          active=id;
          if(id==="first")draft=false;
        }
        return snapshot();
      },
      "vpn.state":()=>({connected:false,state:"off"}),
      "desktop.state":()=>({proxy:false,tun:false}),
    }}});
    await app.press("label:配置");
    await app.waitFor("id:profile-enable-second");
    const card=app.layout("id:profile-card-second")!;
    const menu=app.layout("label:"+names[1]+" 更多")!;
    const toggle=app.layout("id:profile-enable-second")!;
    expect(menu.x>=card.x+card.width/2&&menu.x+menu.width<=card.x+card.width).toBe(true);
    expect(toggle.x>=card.x+card.width/2&&toggle.x+toggle.width<=card.x+card.width).toBe(true);
    expect(menu.y>=card.y&&menu.y+menu.height<=toggle.y&&toggle.y+toggle.height<=card.y+card.height).toBe(true);
    expect(toggle.width>=48&&toggle.height>=44&&!toggle.clipped).toBe(true);
    expect(app.accessibility("id:profile-enable-first")?.checked).toBe("true");
    expect(app.accessibility("id:profile-enable-second")?.checked).toBe("false");
    await expect(app.press("id:profile-enable-first")).rejects.toMatchObject({code:"ERR_NSH_TEST_DISABLED"});
    expect(attempts).toEqual([]);
    await app.press("label:"+names[0]); // re-apply an active draft using the card
    await app.waitUntil(()=>!app.shows("text:远程 · 待应用"));
    expect(attempts).toEqual(["first"]);
    await app.press("id:profile-enable-second");
    await app.waitUntil(()=>app.enabled("id:profile-enable-second"));
    expect(attempts).toEqual(["first","second"]);
    expect(app.accessibility("id:profile-enable-first")?.checked).toBe("true");
    expect(app.accessibility("id:profile-enable-second")?.checked).toBe("false");
    await app.press("id:profile-enable-second");
    await app.waitUntil(()=>app.accessibility("id:profile-enable-second")?.checked==="true");
    expect(attempts).toEqual(["first","second","second"]);
    expect(app.accessibility("id:profile-enable-first")?.checked).toBe("false");
    expect(app.enabled("id:profile-enable-first")).toBe(true);
    expect(app.enabled("id:profile-enable-second")).toBe(false);
  }
});

test("a profile long press near the lower edge opens above its anchor and releases outside hit targets on close",async()=>{
  const profiles=Array.from({length:8},(_,index)=>({id:String(index),name:`配置 ${index+1}`,active:index===0,remote:true}));
  const snapshot={status:{running:false,profiles},runtime:{mode:"rule",proxies:[]}};
  const app=await open("./native.tsx",{platform:"android",width:320,height:650,safeArea:{top:24,bottom:24,left:0,right:0},host:{handlers:{"client.command":()=>snapshot,"vpn.state":()=>({connected:false,state:"off"})}}});
  await app.press("label:配置");
  await app.waitFor("label:配置 1");
  await app.scroll("id:profiles-list",1000);
  await app.waitFor("label:配置 8");
  const anchor=app.layout("label:配置 8")!;
  await app.longPress("label:配置 8");
  await app.waitFor("label:编辑 YAML");
  const item=app.layout("label:编辑 YAML")!;
  expect(item.y+item.height<anchor.y+anchor.height/2).toBe(true);
  expect(item.x>=16&&item.x+item.width<=304&&item.y>=24).toBe(true);
  await app.back();
  await app.waitUntil(()=>!app.shows("label:编辑 YAML"));
  await app.press("label:工具");
  await app.waitFor("id:page-tools");
});
