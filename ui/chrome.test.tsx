import { expect, open, test } from "nsh/test";

const config = Array.from({length:24},(_,i)=>({id:`p${i}`,name:`本地配置 ${String(i+1).padStart(2,"0")}`,active:i===0,remote:false}));
const nodes = Array.from({length:40},(_,i)=>({name:`节点 ${String(i+1).padStart(2,"0")}`,type:"Direct"}));
const snapshot={status:{running:false,port:7890,profiles:config},runtime:{mode:"rule",proxies:[{name:"策略组",type:"Selector",selectable:true,now:nodes[0].name,all:nodes}],rules:[],logs:[],connections:[]}};
const handlers={
  "client.command":()=>snapshot,
  "vpn.state":()=>({connected:false,state:"off"}),
  "app.chrome":()=>true,
};

test("floating chrome overlays full scroll viewport without obscuring first or last items",async()=>{
  for(const width of [320,393]){
    const app=await open("./native.tsx",{platform:"android",width,height:760,colorScheme:width===320?"light":"dark",safeArea:{top:28,bottom:32,left:0,right:0},fontScale:1.3,reducedMotion:true,
      storage:{"relay-theme":JSON.stringify({floating:true,glass:"standard"})},host:{handlers}});
    await app.waitFor("text:未运行");
    const header=app.layout("id:page-header")!,nav=app.layout("id:main-navigation")!,viewport=app.layout("id:dashboard-scroll")!;
    expect(header.y>=28).toBe(true);
    expect(nav.y+nav.height<=760-32).toBe(true);
    expect(viewport.y).toBe(0);
    expect(viewport.y+viewport.height).toBe(760);
    await app.press("label:配置");
    await app.waitFor("id:profile-card-p0");
    const list=app.layout("id:profiles-list")!,first=app.layout("id:profile-card-p0")!;
    expect(list.y).toBe(0);
    expect(list.y+list.height).toBe(760);
    expect(first.y>=header.y+header.height).toBe(true);
    await app.scroll("id:profiles-list",10000);
    await app.waitFor("id:profile-card-p23");
    const last=app.layout("id:profile-card-p23")!;
    expect(last.y+last.height<=nav.y).toBe(true);
    await app.scroll("id:profiles-list",-10000);
    await app.waitFor("id:profile-card-p0");
    await app.press("label:代理");
    await app.waitFor("id:proxy-nodes");
    expect(app.layout("id:proxy-nodes")!.y+app.layout("id:proxy-nodes")!.height).toBe(760);
    await app.scroll("id:proxy-nodes",10000);
    await app.waitFor("id:proxy-delay-节点 40");
    // The first scroll reaches the virtual list's estimated end. Once the
    // final rows are measured, scroll to the actual end before checking it.
    await app.scroll("id:proxy-nodes",10000);
    const delay=app.layout("id:proxy-delay-节点 40")!;
    expect(delay.y+delay.height<=nav.y).toBe(true);
  }
});

test("fixed navigation reserves only its dock and gesture inset, header remains over scroller",async()=>{
  const app=await open("./native.tsx",{platform:"android",width:393,height:760,safeArea:{top:28,bottom:32,left:0,right:0},reducedMotion:true,
    storage:{"relay-theme":JSON.stringify({floating:false})},host:{handlers}});
  await app.press("label:配置");
  await app.waitFor("id:profile-card-p0");
  const list=app.layout("id:profiles-list")!,dock=app.layout("id:main-navigation")!;
  expect(list.y).toBe(0);
  expect(list.y+list.height).toBe(dock.y);
  expect(dock.width).toBe(393);
  expect(dock.y+dock.height).toBe(728);
  await app.scroll("id:profiles-list",10000);
  await app.waitFor("id:profile-card-p23");
  const last=app.layout("id:profile-card-p23")!;
  expect(last.y+last.height<=dock.y).toBe(true);
});

test("the mobile selection pill is centered on both axes for every navigation style",async()=>{
  for(const width of [320,393,430]) for(const floating of [true,false]) {
    const app=await open("./native.tsx",{platform:"android",width,height:760,fontScale:1.3,
      safeArea:{top:28,bottom:32,left:0,right:0},reducedMotion:true,
      storage:{"relay-theme":JSON.stringify({floating,glass:"standard"})},host:{handlers}});
    const dock=app.layout("id:main-navigation")!;
    for(const label of ["仪表盘","代理","配置","工具"]){
      await app.press("label:"+label);
      const pill=app.layout("id:dock-selection")!,target=app.layout("label:"+label)!;
      expect(Math.abs((pill.y-dock.y)-(dock.y+dock.height-pill.y-pill.height))).toBeLessThanOrEqual(1);
      expect(Math.abs(pill.height-target.height)).toBeLessThanOrEqual(1);
      // Animated transforms do not affect the base layout, so measure the
      // slot width and vertical alignment; the active transform is tested separately.
      expect(Math.abs(pill.width-target.width)).toBeLessThanOrEqual(1);
      expect(Math.abs(pill.y-target.y)).toBeLessThanOrEqual(1);
    }
  }
});
