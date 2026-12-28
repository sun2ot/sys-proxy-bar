import { expect, open, test } from "nsh/test";

type Request = {command:string;params:Record<string,unknown>};

function fixture(longDocument=false, failFirst=false) {
  const yamlA=[
    "# 保留注释",
    "mode: rule",
    'mixed-port: 7890',
    'proxies: [{ name: "节点 # 注释不是", type: socks5, server: fixture.invalid, port: 1080 }]',
    "rules:",
    "  - MATCH,DIRECT",
    ...(longDocument?Array.from({length:2500},(_,index)=>"# line "+index):[]),
    ...(longDocument?["# tail-marker"]:[]),
    "",
  ].join("\r\n");
  const yamlB="mode: global\nrules:\n  - MATCH,DIRECT\n";
  const drafts={
    a:{id:"a",name:"测试配置甲",revision:"a1",yaml:yamlA},
    b:{id:"b",name:"测试配置乙",revision:"b1",yaml:yamlB},
  };
  const profiles=[
    {id:"a",name:"测试配置甲",active:true,remote:false},
    {id:"b",name:"测试配置乙",active:false,remote:false},
  ];
  const snapshot={status:{running:false,profiles},runtime:{mode:"rule",proxies:[]}};
  const writes:Request[]=[];
  const handlers={
    "client.command":(payload:unknown)=>{
      const request=payload as Request;
      if(request.command==="profile-read")return drafts[request.params.id as keyof typeof drafts];
      if(request.command==="profile-save"){
        writes.push(request);
        if(failFirst&&writes.length===1)throw new Error("配置写入失败");
        return {...drafts[request.params.id as keyof typeof drafts],yaml:request.params.yaml,revision:"saved"};
      }
      if(request.command==="exit-ip")return {ip:"198.51.100.5",countryCode:"US",country:"美国",organization:"fixture",source:"fixture",route:"direct"};
      return snapshot;
    },
    "vpn.state":()=>({connected:false,state:"off"}),
    "desktop.state":()=>({proxy:false,tun:false}),
  };
  return {handlers,writes,yamlA,yamlB};
}

test("native YAML editor searches, edits and saves complete original content with CRLF",async()=>{
  const mock=fixture();
  const app=await open("./native.tsx",{platform:"android",width:320,height:650,fontScale:1.3,safeArea:{top:24,bottom:24,left:0,right:0},reducedMotion:true,host:{handlers:mock.handlers}});
  await app.press("label:配置");
  await app.press("label:测试配置甲 更多");
  await app.press("label:编辑 YAML");
  await app.waitFor("id:yaml-editor");
  const layout=app.layout("id:yaml-editor")!;
  expect(layout.width>=300&&layout.height>=360&&!layout.clipped).toBe(true);
  expect(app.enabled("label:保存修改")).toBe(false);
  await app.press("label:查找");
  await app.type("label:查找文本","fixture.invalid");
  await app.waitUntil(()=>app.texts("id:editor-matches").some(text=>text.endsWith("/1")));
  await app.press("label:关闭查找");
  await app.paste("id:yaml-editor",{text:"# appended\n"});
  await app.waitUntil(()=>app.enabled("label:保存修改"));
  await app.press("label:保存修改");
  await app.waitFor("id:profiles-list");
  expect(mock.writes.length).toBe(1);
  expect(mock.writes[0].params.id).toBe("a");
  expect(mock.writes[0].params.revision).toBe("a1");
  expect(mock.writes[0].params.yaml).toBe("# appended\r\n"+mock.yamlA);
  await app.press("label:测试配置乙 更多");
  await app.press("label:编辑 YAML");
  await app.waitFor("id:yaml-editor");
  expect(app.enabled("label:保存修改")).toBe(false);
  expect(app.shows("id:editor-search")).toBe(false);
  await app.paste("id:yaml-editor",{text:"# second\n"});
  await app.press("label:保存修改");
  await app.waitFor("id:profiles-list");
  expect(mock.writes[1].params.id).toBe("b");
  expect(mock.writes[1].params.yaml).toBe("# second\n"+mock.yamlB);
});

test("desktop editor replace and undo operate on native editor content",async()=>{
  const mock=fixture();
  const app=await open("./native.tsx",{platform:"windows",width:1100,height:730,reducedMotion:true,host:{handlers:mock.handlers}});
  await app.press("label:配置");
  await app.press("label:测试配置甲 更多");
  await app.press("label:编辑 YAML");
  await app.waitFor("id:yaml-editor");
  expect(app.layout("id:yaml-editor")!.height>=500).toBe(true);
  await app.press("label:编辑器选项");
  await app.press("label:查找和替换");
  await app.type("label:查找文本","fixture.invalid");
  await app.waitUntil(()=>app.texts("id:editor-matches").some(text=>text.endsWith("/1")));
  await app.type("label:替换为","replacement.invalid");
  await app.press("label:全部替换");
  await app.waitUntil(()=>app.enabled("label:保存修改"));
  await app.press("label:关闭查找");
  await app.press("label:编辑器选项");
  await app.waitUntil(()=>app.enabled("label:撤销"));
  await app.press("label:撤销");
  await app.waitUntil(()=>!app.enabled("label:保存修改"));
  await app.press("label:编辑器选项");
  await app.waitUntil(()=>app.enabled("label:重做"));
  await app.press("label:重做");
  await app.waitUntil(()=>app.enabled("label:保存修改"));
  await app.press("label:保存修改");
  expect(mock.writes[0].params.yaml).toBe(mock.yamlA.replace("fixture.invalid","replacement.invalid"));
});

test("large YAML remains editable after failed save and retries without losing its tail",async()=>{
  const mock=fixture(true,true);
  const app=await open("./native.tsx",{platform:"android",width:393,height:850,reducedMotion:true,host:{handlers:mock.handlers}});
  await app.press("label:配置");
  await app.press("label:测试配置甲 更多");
  await app.press("label:编辑 YAML");
  await app.waitFor("id:yaml-editor");
  await app.press("label:编辑器选项");
  await app.press("label:查找和替换");
  await app.type("label:查找文本","tail-marker");
  await app.waitUntil(()=>app.texts("id:editor-matches").some(text=>text.endsWith("/1")));
  await app.type("label:替换为","updated-marker");
  await app.press("label:全部替换");
  await app.press("label:关闭查找");
  await app.press("label:保存修改");
  await app.waitUntil(()=>mock.writes.length===1);
  await app.waitUntil(()=>app.enabled("label:保存修改"));
  expect(app.shows("id:yaml-editor")).toBe(true);
  const expected=mock.yamlA.replace("tail-marker","updated-marker");
  expect(mock.writes[0].params.yaml).toBe(expected);
  await app.press("label:保存修改");
  await app.waitFor("id:profiles-list");
  expect(mock.writes[1].params.yaml).toBe(expected);
});

test("cancelled editor discard keeps the page and draft on mobile and desktop; confirmed discard resets the session",async()=>{
  for(const platform of ["android","windows"] as const){
    const mock=fixture();
    const app=await open("./native.tsx",{platform,width:platform==="android"?393:1100,height:850,reducedMotion:true,host:{handlers:mock.handlers}});
    await app.press("label:配置");
    await app.press("label:测试配置甲 更多");
    await app.press("label:编辑 YAML");
    await app.waitFor("id:yaml-editor");
    await app.paste("id:yaml-editor",{text:"# discard me\n"});
    await app.waitUntil(()=>app.enabled("label:保存修改"));
    const destination=platform==="android"?"label:返回":"label:代理";
    app.onDialog(()=> "取消");
    await app.press(destination);
    expect(app.dialogs()[0]?.title).toBe("放弃修改");
    expect(app.shows("id:yaml-editor")).toBe(true);
    expect(app.enabled("label:保存修改")).toBe(true);
    app.onDialog(()=> "确认");
    await app.press(destination);
    await app.waitFor(platform==="android"?"id:profiles-list":"id:page-proxies");
    expect(mock.writes.length).toBe(0);
    if(platform==="windows")await app.press("label:配置");
    await app.press("label:测试配置甲 更多");
    await app.press("label:编辑 YAML");
    await app.waitFor("id:yaml-editor");
    expect(app.enabled("label:保存修改")).toBe(false);
    await app.press("label:编辑器选项");
    expect(app.enabled("label:撤销")).toBe(false);
    await app.back();
    await app.paste("id:yaml-editor",{text:"# persisted\n"});
    await app.press("label:保存修改");
    await app.waitFor("id:profiles-list");
    expect(mock.writes[0].params.yaml).toBe("# persisted\r\n"+mock.yamlA);
  }
});
