import { expect, open, test } from "nsh/test";

test("A deferred subscription refresh keeps navigation and polling live and commits after stale polls",async()=>{
  let releaseUpdate:(()=>void)|undefined;
  let releasePoll:(()=>void)|undefined;
  let holdPoll=false, updated=false, polls=0;
  const commands:string[]=[];
  function snapshot() {
    return {status:{running:true,port:7890,profiles:[
      {id:"local",name:"Local",active:true,remote:false},
      {id:"remote",name:updated?"New subscription":"Old subscription",active:false,remote:true}
    ]},runtime:{mode:"rule",version:"fixture",memory:updated?2097152:1048576,uptimeSeconds:polls,
      connections:[],connectionCount:0,groupSummaries:[],proxies:[],traffic:{up:polls,down:polls}}};
  }
  const app=await open("./native.tsx",{platform:"linux",width:1120,height:850,reducedMotion:true,clock:{},host:{handlers:{
    "client.command":(data:unknown)=>{
      const request=data as {command:string;params:Record<string,unknown>};
      commands.push(request.command);
      if(request.command==="exit-ip")return {ip:"198.51.100.1",route:"mihomo"};
      if(request.command==="profile-refresh")return new Promise<unknown>(resolve=>{
        releaseUpdate=()=>{updated=true;resolve({ok:true});};
      });
      if(request.command==="snapshot"){
        polls++;
        const value=snapshot();
        if(holdPoll){
          holdPoll=false;
          return new Promise<unknown>(resolve=>{releasePoll=()=>resolve(value);});
        }
        return value;
      }
      return {};
    },
    "desktop.state":()=>({proxy:false,tun:false})
  }}});
  await app.waitFor("text:运行中");
  await app.press("label:配置");
  await app.waitFor("text:Old subscription");
  await app.press("label:更新配置");
  expect(commands).toContain("profile-refresh");
  await app.press("label:仪表盘");
  await app.waitFor("text:1.0 MB");
  const before=polls;
  await app.wait(4000);
  expect(polls).toBeGreaterThan(before);
  expect(app.accessibility("label:停止核心")?.disabled).toBe(true);
  holdPoll=true;
  await app.wait(4000); // a regular poll started before the subscription commit
  expect(typeof releasePoll).toBe("function");
  releaseUpdate!();
  await app.wait(100);
  expect(app.shows("text:2.0 MB")).toBe(false);
  releasePoll!();
  await app.waitFor("text:2.0 MB");
  expect(app.accessibility("label:停止核心")?.disabled).toBe(false);
  await app.press("label:配置");
  await app.waitFor("text:New subscription");
  expect(commands.filter(value=>value==="profile-refresh").length).toBe(1);
});
