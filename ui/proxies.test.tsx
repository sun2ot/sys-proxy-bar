import { expect, open, test } from "nsh/test";
import type { ProxyGroup } from "./proxies";

const tabStorage={"relay-proxy-style":JSON.stringify({style:"tab"})};

type Request = { command: string; params: Record<string, unknown> };

function relay(longNames = false, running = true) {
  let mode = "rule";
  const commands: Request[] = [];
  const groups: ProxyGroup[] = [
    {name: "流媒体", type: "Selector", selectable: true, now: "视频·慢线", all: [
      {name: "视频·慢线", type: "SS", delay: 412},
      {name: "视频·快线", type: "VMess", delay: 82},
      {name: "视频·旧线", type: "Trojan", delay: 0, alive: false},
    ]},
    {name: "工作", type: "Selector", selectable: true, now: "工作·现用", all: [
      {name: "工作·现用", type: "VMess", delay: 130},
      {name: "工作·备用", type: "SS"},
    ]},
    {name: "自动选择", type: "URLTest", selectable: true, now: "自动·当前", fixed: "自动·当前", all: [
      {name: "自动·当前", type: "SS", delay: 76},
      {name: "自动·备用", type: "Trojan", delay: 92},
    ]},
    {name: "负载组", type: "LoadBalance", selectable: false, all: [{name: "负载·节点", type: "SS", delay: 96}]},
    {name: "隐藏组", type: "Selector", selectable: true, hidden: true, all: [{name: "隐藏节点", type: "SS"}]},
    {name: "GLOBAL", type: "Selector", selectable: true, now: "DIRECT", all: [{name: "DIRECT", type: "Direct"}, {name: "流媒体", type: "Selector", now: "视频·快线"}]},
  ];
  if (longNames) groups.splice(0, 0, ...Array.from({length: 12}, (_, i): ProxyGroup => ({
    name: "长代理组名称用于验证窄屏切换-" + (i + 1), type: "Selector", selectable: true,
    now: "测试节点 " + (i + 1), all: [{name: "测试节点 " + (i + 1), type: "SS"},{name:"备用节点 "+(i+1),type:"VMess"}],
  })));
  const runtime = () => ({
    mode, proxies: mode === "global" ? groups.filter(group => group.name === "GLOBAL") :
      mode === "direct" ? [] : groups.filter(group => group.name !== "GLOBAL"),
    traffic: {}, connections: [], rules: [], logs: [],
  });
  const handlers = {
    "client.command": (value: unknown) => {
      const request = value as Request;
      commands.push(request);
      const group = groups.find(group => group.name === request.params.group);
      if (request.command === "mode-set") mode = String(request.params.mode);
      if (request.command === "proxy-select" && group) group.now = String(request.params.name);
      if (request.command === "proxy-unfix" && group) group.fixed = null;
      if (request.command === "proxy-node-delay" && group) {
        const node = group.all.find(node => node.name === request.params.name);
        if (node) node.delay = 64;
        return runtime();
      }
      if (request.command === "proxy-delay" && group) {
        group.all[0].delay = 53;
        return runtime();
      }
      if (request.command === "exit-ip") return {ip: "198.51.100.7", countryCode: null, route: "mihomo"};
      return {status: {running, profiles: [{id: "p", name: "测试配置", active: true}]}, runtime: runtime()};
    },
    "vpn.state": () => ({connected: false, state: "off"}),
    "desktop.state": () => ({proxy: false, tun: false}),
  };
  return {handlers, commands};
}

test("rule tabs and the all-groups selector keep independent selections and real delay operations", async () => {
  const host = relay();
  const app = await open("./native.tsx", {platform: "android", width: 360, height: 700, storage:tabStorage, host: {handlers: host.handlers}});
  await app.press("label:代理");
  await app.waitFor("text:视频·慢线");
  expect(app.shows("id:proxy-group-heading")).toBe(false);
  expect(app.shows("text:GLOBAL")).toBe(false);
  expect(app.shows("label:代理组 隐藏组")).toBe(false);
  expect(app.layout("id:proxy-nodes")!.height).toBeGreaterThan(360);
  expect(app.accessibility("id:proxy-card-视频·慢线")!.selected).toBe(true);
  expect(app.layout("id:proxy-card-视频·慢线")!.y).toBe(app.layout("id:proxy-card-视频·快线")!.y);
  await app.press("label:测试节点 视频·快线");
  await app.waitFor("text:64 ms");
  expect(host.commands.find(c => c.command === "proxy-node-delay")?.params).toEqual({group: "流媒体", name: "视频·快线"});
  expect(host.commands.filter(c => c.command === "proxy-select").length).toBe(0);
  expect(app.accessibility("id:proxy-card-视频·慢线")!.selected).toBe(true);
  await app.press("text:视频·快线");
  expect(host.commands.find(c => c.command === "proxy-select")?.params).toEqual({group: "流媒体", name: "视频·快线"});

  await app.press("label:所有代理组");
  await app.waitFor("label:打开代理组 工作");
  expect(app.shows("id:proxy-group-check-流媒体")).toBe(true);
  expect(app.shows("id:proxy-group-check-工作")).toBe(false);
  await app.press("label:打开代理组 工作");
  await app.waitFor("text:工作·现用");
  expect(app.accessibility("id:proxy-card-工作·现用")!.selected).toBe(true);
  await app.press("label:测试延迟");
  await app.waitFor("text:53 ms");
  expect(host.commands.find(c => c.command === "proxy-delay")?.params).toEqual({group: "工作"});
  await app.press("text:工作·备用");
  expect(host.commands.filter(c => c.command === "proxy-select").map(c => c.params)).toEqual([
    {group: "流媒体", name: "视频·快线"}, {group: "工作", name: "工作·备用"},
  ]);

  await app.press("label:代理组 流媒体");
  expect(app.accessibility("id:proxy-card-视频·快线")!.selected).toBe(true);
  await app.press("label:代理显示选项");
  await app.press("label:排序");
  await app.press("label:延迟排序");
  expect(app.layout("id:proxy-card-视频·快线")!.x).toBeLessThan(app.layout("id:proxy-card-视频·慢线")!.x);
  await app.press("label:代理显示选项");
  await app.press("label:布局");
  await app.press("label:宽松布局");
  expect(app.layout("id:proxy-card-视频·快线")!.y).toBeLessThan(app.layout("id:proxy-card-视频·慢线")!.y);

  const touch = async (x: number, y: number) => app.touch([{id: 1, actions: [
    {type: "down", target: "id:proxy-nodes", position: {x: 220, y: 48}},
    {type: "move", position: {x: 220 + x / 2, y: 48 + y / 2}},
    {type: "move", position: {x: 220 + x, y: 48 + y}},
    {type: "up"},
  ]}]);
  await touch(-24, 95);
  expect(app.shows("text:视频·快线")).toBe(true);
  await touch(-130, 12);
  await app.waitFor("text:工作·备用");
  expect(app.accessibility("id:proxy-card-工作·备用")!.selected).toBe(true);
});

test("mode-specific groups, automatic preference, and readonly results are not fake selectors", async () => {
  const host = relay();
  const app = await open("./native.tsx", {platform: "linux", width: 1100, height: 720, storage:tabStorage, host: {handlers: host.handlers}});
  await app.press("label:代理");
  await app.waitFor("text:视频·慢线");
  expect(app.shows("id:proxy-group-heading")).toBe(true);
  await app.press("label:代理组 自动选择");
  await app.waitFor("label:恢复自动");
  await app.press("label:恢复自动");
  expect(host.commands.find(c => c.command === "proxy-unfix")?.params).toEqual({group: "自动选择"});
  await app.press("label:代理组 负载组");
  await app.waitFor("text:负载·节点");
  expect(app.accessibility("id:proxy-card-负载·节点")?.role).not.toBe("button");

  await app.press("label:仪表盘");
  await app.press("text:全局");
  await app.press("label:代理");
  await app.waitFor("text:DIRECT");
  expect(app.shows("label:代理组 工作")).toBe(false);
  expect(app.shows("text:GLOBAL")).toBe(true);

  await app.press("label:仪表盘");
  await app.press("text:直连");
  await app.press("label:代理");
  await app.waitFor("text:直连模式不使用代理组");
  expect(app.shows("label:测试延迟")).toBe(false);
});

test("long group names leave a visible picker, bounded horizontal tabs, and independently reachable nodes at narrow Android widths", async () => {
  for (const width of [320,393]) {
    const host = relay(true, false);
    const app = await open("./native.tsx", {platform: "android", width, height: 700, fontScale: 1.3, storage:tabStorage, host: {handlers: host.handlers}});
    await app.press("label:代理");
    await app.waitFor("label:代理组 长代理组名称用于验证窄屏切换-1");
    const strip = app.layout("id:proxy-group-tabs")!;
    const picker = app.layout("id:proxy-group-picker")!;
    expect(strip.width).toBeGreaterThan(150);
    expect(strip.x + strip.width).toBeLessThanOrEqual(picker.x);
    expect(picker.x + picker.width).toBeLessThanOrEqual(width);
    expect(picker.height).toBeGreaterThanOrEqual(44);
    expect(app.layout("id:proxy-nodes")!.height).toBeGreaterThan(300);
    expect(picker.clipped).toBe(false);
    async function openPicker() {
      const position = app.layout("id:proxy-group-picker")!;
      expect(position.x).toBe(picker.x);
      expect(position.y).toBe(picker.y);
      expect(position.clipped).toBe(false);
      await app.press("id:proxy-group-picker", {position:{x:position.width/2,y:position.height/2}});
      const search = app.layout("text:搜索代理组")!;
      expect(search.y).toBeGreaterThanOrEqual(position.y+position.height+8);
      expect(search.x).toBeGreaterThanOrEqual(12);
      expect(search.x+search.width).toBeLessThanOrEqual(width-12);
    }
    await openPicker();
    await app.back();
    await app.scroll("id:proxy-group-tabs", 180);
    const nextTab = app.layout("label:代理组 长代理组名称用于验证窄屏切换-3")!;
    expect(nextTab.x).toBeLessThan(picker.x);
    expect(nextTab.x + nextTab.width).toBeGreaterThan(strip.x);
    await app.scroll("id:proxy-group-tabs", 10000);
    await openPicker();
    await app.type("text:搜索代理组","切换-12");
    await app.press("label:打开代理组 长代理组名称用于验证窄屏切换-12");
    await app.waitFor("text:测试节点 12");
    await app.wait(230);
    const selectedTab = app.layout("label:代理组 长代理组名称用于验证窄屏切换-12")!;
    expect(selectedTab.x).toBeLessThan(picker.x);
    expect(selectedTab.x + selectedTab.width).toBeGreaterThan(strip.x);
    const node = app.layout("id:proxy-card-测试节点 12")!;
    const delay = app.layout("id:proxy-delay-备用节点 12")!;
    expect(node.y + node.height).toBeLessThanOrEqual(delay.y);
    expect(delay.x + delay.width).toBeLessThanOrEqual(width);
    expect(delay.height).toBeGreaterThanOrEqual(44);
    expect(delay.clipped).toBe(false);
    await app.press("id:proxy-delay-备用节点 12",{position:{x:delay.width/2,y:delay.height/2}});
    await app.waitFor("text:64 ms");
    expect(host.commands.find(c => c.command === "proxy-node-delay")?.params).toEqual({group: "长代理组名称用于验证窄屏切换-12", name: "备用节点 12"});
    expect(host.commands.filter(c => c.command === "proxy-select").length).toBe(0);
    expect(app.accessibility("id:proxy-card-测试节点 12")!.selected).toBe(true);
    const stillSelected = app.layout("label:代理组 长代理组名称用于验证窄屏切换-12")!;
    expect(stillSelected.x).toBeLessThan(picker.x);
    expect(stillSelected.x + stillSelected.width).toBeGreaterThan(strip.x);
    await app.press("id:proxy-card-备用节点 12");
    expect(app.accessibility("id:proxy-card-备用节点 12")!.selected).toBe(true);
    expect(host.commands.filter(c => c.command === "proxy-select").length).toBe(1);
    expect(host.commands.some(c=>c.command==="start")).toBe(false);
  }
});

test("proxy overflow contains real FlClash hierarchy and list style preserves group-specific operations",async()=>{
  const host=relay(false,false);
  const app=await open("./native.tsx",{platform:"android",width:393,height:780,host:{handlers:host.handlers}});
  await app.press("label:代理");
  await app.waitFor("id:proxy-card-视频·慢线");
  expect(app.shows("label:代理组 工作")).toBe(true);
  expect(app.shows("id:proxy-card-工作·备用")).toBe(false);
  expect(app.shows("text:默认")).toBe(false);
  expect(app.shows("text:列表")).toBe(false);
  await app.press("label:代理显示选项");
  await app.waitFor("label:排序");
  expect(app.shows("label:风格")).toBe(true);
  expect(app.shows("label:图标样式")).toBe(true);
  expect(app.shows("label:名称排序")).toBe(false);
  await app.press("label:排序");
  await app.waitFor("label:名称排序");
  expect(app.accessibility("label:默认排序")?.checked).toBe("true");
  expect(app.accessibility("label:延迟排序")?.checked).toBe("false");
  expect(app.accessibility("label:名称排序")?.checked).toBe("false");
  expect(app.shows("id:proxy-option-check-default")).toBe(true);
  expect(app.shows("id:proxy-option-check-delay")).toBe(false);
  expect(app.shows("id:proxy-option-check-name")).toBe(false);
  await app.press("label:延迟排序");
  expect(app.layout("id:proxy-card-视频·快线")!.x).toBeLessThan(app.layout("id:proxy-card-视频·慢线")!.x);
  await app.press("label:代理显示选项");
  expect(app.shows("id:proxy-option-check-timeout")).toBe(false);
  await app.press("label:隐藏超时代理");
  expect(app.shows("id:proxy-card-视频·旧线")).toBe(false);
  await app.press("label:代理组 工作");
  await app.waitFor("id:proxy-card-工作·备用");
  await app.press("label:测试节点 工作·备用");
  await app.waitFor("text:64 ms");
  expect(host.commands.find(c=>c.command==="proxy-node-delay")?.params).toEqual({group:"工作",name:"工作·备用"});
  expect(host.commands.some(c=>c.command==="proxy-select")).toBe(false);
  expect(app.accessibility("id:proxy-card-工作·现用")?.selected).toBe(true);
  await app.press("id:proxy-card-工作·备用");
  expect(host.commands.find(c=>c.command==="proxy-select")?.params).toEqual({group:"工作",name:"工作·备用"});
  await app.press("label:折叠分组 工作");
  expect(app.shows("id:proxy-card-工作·备用")).toBe(false);
  await app.press("label:代理显示选项");
  expect(app.shows("id:proxy-option-check-timeout")).toBe(true);
  await app.press("label:风格");
  expect(app.shows("id:proxy-option-check-list")).toBe(true);
  expect(app.shows("id:proxy-option-check-tab")).toBe(false);
  await app.press("text:标签页");
  expect(app.shows("id:proxy-group-tabs")).toBe(true);
  await app.press("label:代理显示选项");
  expect(app.shows("label:图标样式")).toBe(false);
  await app.back();
  expect(JSON.parse(app.storage()["relay-proxy-style"])).toEqual({style:"tab",sort:"delay",layout:"standard",size:"standard",iconStyle:"filled",hideTimeout:true});
});

test("only the current option has a drawn check in every display submenu",async()=>{
  const host=relay(false,false);
  const app=await open("./native.tsx",{platform:"android",width:393,height:780,host:{handlers:host.handlers}});
  await app.press("label:代理");
  await app.waitFor("id:proxy-card-视频·慢线");
  for(const entry of [
    {menu:"排序", options:["default","delay","name"], labels:["默认排序","延迟排序","名称排序"], selected:0, replacement:1},
    {menu:"布局", options:["loose","standard","tight"], labels:["宽松布局","标准布局","紧凑布局"], selected:1, replacement:2},
    {menu:"尺寸", options:["loose","standard","compact"], labels:["宽松尺寸","标准尺寸","紧凑尺寸"], selected:1, replacement:2},
    {menu:"图标样式", options:["filled","plain","hidden"], labels:["色块","纯图标","隐藏"], selected:0, replacement:1},
    {menu:"风格", options:["tab","list"], labels:["标签页","列表"], selected:1, replacement:0},
  ]) {
    for(const current of [entry.selected,entry.replacement]) {
      await app.press("label:代理显示选项");
      await app.press("label:"+entry.menu);
      await app.waitFor("label:"+entry.labels[current]);
      entry.options.forEach((id,index)=>{
        expect(app.shows("id:proxy-option-check-"+id)).toBe(index===current);
        expect(app.accessibility("label:"+entry.labels[index])?.checked).toBe(index===current?"true":"false");
      });
      if(current===entry.selected)await app.press("label:"+entry.labels[entry.replacement]);
      if(current===entry.replacement)await app.press("label:"+entry.labels[current]);
    }
  }
});

test("desktop submenu density, size, icon style and saved preferences affect actual list layout",async()=>{
  const host=relay();
  const app=await open("./native.tsx",{platform:"windows",width:1050,height:760,reducedMotion:true,host:{handlers:host.handlers}});
  await app.press("label:代理");
  await app.waitFor("id:proxy-card-视频·慢线");
  const initialWidth=app.layout("id:proxy-card-视频·慢线")!.width;
  const initialHeight=app.layout("id:proxy-card-视频·慢线")!.height;
  await app.press("label:代理显示选项");
  await app.press("label:布局");
  const choice=app.layout("label:宽松布局")!;
  expect(choice.x>=0&&choice.x+choice.width<=1050).toBe(true);
  await app.press("label:宽松布局");
  expect(app.layout("id:proxy-card-视频·慢线")!.width).toBeGreaterThan(initialWidth);
  await app.press("label:代理显示选项");
  await app.press("label:尺寸");
  await app.press("label:紧凑尺寸");
  expect(app.layout("id:proxy-card-视频·慢线")!.height).toBeLessThan(initialHeight);
  await app.press("label:代理显示选项");
  await app.press("label:图标样式");
  await app.press("text:隐藏");
  expect(app.shows("text:流")).toBe(false);
  await app.press("label:代理组 工作");
  await app.waitFor("id:proxy-card-工作·备用");
  await app.press("label:测试延迟 工作");
  await app.waitFor("text:53 ms");
  expect(host.commands.find(c=>c.command==="proxy-delay")?.params).toEqual({group:"工作"});
  await app.press("label:定位当前节点 工作");
  expect(host.commands.some(c=>c.command==="proxy-select")).toBe(false);
  expect(JSON.parse(app.storage()["relay-proxy-style"])).toEqual({style:"list",sort:"default",layout:"loose",size:"compact",iconStyle:"hidden",hideTimeout:false});
});
