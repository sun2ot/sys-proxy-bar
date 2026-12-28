import { Canvas, signal, Text, View } from "nsh";
import { Button, Editor, type EditorRef, type EditorSearchResult, Input, MenuItem, MenuSeparator } from "nsh/base";
import { pagePadding } from "./chrome";
import { popupMotion } from "./popup-motion";
import { LiquidMenu as Menu } from "./popup-content";
import { palette } from "./theme";

type Props = {
  name: string;
  yaml: string;
  busy: () => boolean;
  onSave: (yaml: string) => Promise<void>;
  onDirtyChange?: (dirty: boolean) => void;
};

type IconName = "search" | "more" | "save" | "close" | "up" | "down";
function EditorIcon(props: { name: IconName; primary?: boolean }) {
  return <Canvas style={{width:22,height:22}} draw={(cx,size)=>{
    cx.scale(size.width/24,size.height/24);
    cx.strokeStyle=props.primary?palette().onPrimary:palette().ink;
    cx.fillStyle=cx.strokeStyle;
    cx.lineWidth=1.8;
    cx.lineCap="round";
    cx.lineJoin="round";
    const path=(points:number[][])=>{cx.beginPath();points.forEach(([x,y],i)=>i?cx.lineTo(x,y):cx.moveTo(x,y));cx.stroke();};
    switch(props.name){
      case "search":
        cx.beginPath();cx.arc(10,10,6,0,Math.PI*2);cx.stroke();path([[14.5,14.5],[20,20]]);break;
      case "more":
        for(const x of [5,12,19]){cx.beginPath();cx.arc(x,12,1.5,0,Math.PI*2);cx.fill();}break;
      case "save":path([[4,12],[10,18],[20,6]]);break;
      case "close":path([[6,6],[18,18]]);path([[6,18],[18,6]]);break;
      case "up":path([[6,15],[12,9],[18,15]]);break;
      case "down":path([[6,9],[12,15],[18,9]]);break;
    }
  }}/>;
}

function IconButton(props: {name:IconName;label:string;onPress:()=>void;disabled?:boolean;primary?:boolean}) {
  return <Button accessibilityLabel={props.label} disabled={props.disabled} class={"w-11 h-11 shrink-0 rounded-full items-center justify-center active:opacity-70 disabled:opacity-35 "+(props.primary?"bg-primary":"")} onPress={props.onPress}>
    <EditorIcon name={props.name} primary={props.primary}/>
  </Button>;
}

const menuRow="min-h-11 px-3 flex-row items-center gap-3 rounded-xl active:bg-muted";
const field="flex-1 min-w-0 h-11 rounded-xl bg-muted px-3 text-foreground text-sm";

export function ProfileEditor(props: Props) {
  // The page mounts one editor per opened profile, with an independent undo history.
  const original=props.yaml;
  const initial=original.replace(/\r\n|\r/g,"\n");
  const lineEndings=original.match(/\r\n|\r|\n/g)??[];
  const firstEnding=lineEndings[0]??"\n";
  const separator=lineEndings.every(ending=>ending===firstEnding)?firstEnding:"\n";
  const dirty=signal(false);
  const saving=signal(false);
  const canUndo=signal(false), canRedo=signal(false);
  const wrapping=signal(false);
  const fontSize=signal(13);
  const findOpen=signal(false), replaceOpen=signal(false);
  const query=signal(""), replacement=signal("");
  const matches=signal<EditorSearchResult>({count:0});
  let editor:EditorRef|undefined;

  const disabled=()=>props.busy()||saving();
  async function updateHistory() {
    if(!editor)return;
    const [undo,redo]=await Promise.all([editor.canUndo(),editor.canRedo()]);
    canUndo.set(undo);canRedo.set(redo);
  }
  function edited(value:string) {
    const changed=value!==initial;
    dirty.set(changed);
    props.onDirtyChange?.(changed);
  }
  async function save() {
    if(!editor||disabled()||!dirty())return;
    saving.set(true);
    try{
      const value=await editor.value();
      // Keep original CRLF/CR style where applicable; do not format or serialize YAML.
      await props.onSave(separator==="\n"?value:value.replace(/\n/g,separator));
    }finally{
      saving.set(false);
    }
  }
  function openSearch(replace=false) {
    findOpen.set(true);
    replaceOpen.set(replace);
  }
  function closeSearch() {
    findOpen.set(false);
    replaceOpen.set(false);
    query.set("");
    replacement.set("");
  }
  function menuItem(label:string,glyph:string,onSelect:()=>void,disabled=false) {
    return <MenuItem accessibilityLabel={label} class={menuRow} disabled={disabled} onSelect={onSelect}>
      <Text class="w-6 text-lg text-center text-muted-foreground">{glyph}</Text>
      <Text class="text-foreground text-base">{label}</Text>
    </MenuItem>;
  }
  return <View testID="profile-editor-page" class="flex-1 min-h-0 min-w-0 bg-background" style={pagePadding(0,0)}>
    <View testID="editor-toolbar" class="flex-none flex-row items-center gap-1 px-3 pb-2">
      <Text class="flex-1 min-w-0 font-semibold text-foreground text-base" style={{numberOfLines:1}}>{props.name}</Text>
      <IconButton name="search" label="查找" onPress={()=>findOpen()?closeSearch():openSearch()} disabled={disabled()}/>
      <Menu presentation="popover" align="end" offset={8} margin={12}
        popupClass="rounded-[24px] corner-squircle min-w-[190px] bg-card p-2" {...popupMotion()}
        onOpen={()=>void updateHistory()} trigger={<Button accessibilityLabel="编辑器选项" disabled={disabled()} class="w-11 h-11 items-center justify-center rounded-full"><EditorIcon name="more"/></Button>}>
        {menuItem("撤销","↶",()=>editor?.run("undo"),!canUndo())}
        {menuItem("重做","↷",()=>editor?.run("redo"),!canRedo())}
        {menuItem("查找和替换","⇄",()=>openSearch(true))}
        <MenuSeparator class="my-1 bg-border"/>
        <MenuItem accessibilityLabel="自动换行" checked={wrapping()} class={menuRow} onSelect={()=>wrapping.set(!wrapping())}>
          <Text class="w-6 text-lg text-center text-muted-foreground">↵</Text><Text class="flex-1 text-base text-foreground">自动换行</Text>{wrapping()?<Text class="text-primary">✓</Text>:null}
        </MenuItem>
        {menuItem("增大字体","A+",()=>fontSize.set(Math.min(21,fontSize()+2)),fontSize()>=21)}
        {menuItem("缩小字体","A−",()=>fontSize.set(Math.max(11,fontSize()-2)),fontSize()<=11)}
        <MenuSeparator class="my-1 bg-border"/>
        {menuItem("折叠全部","⌃",()=>editor?.run("foldAll"))}
        {menuItem("展开全部","⌄",()=>editor?.run("unfoldAll"))}
      </Menu>
      <IconButton name="save" label="保存修改" primary onPress={()=>void save()} disabled={disabled()||!dirty()}/>
    </View>
    {findOpen()?<View testID="editor-search" class="flex-none gap-1 px-3 pb-2">
      <View class="flex-row items-center gap-1">
        <Input accessibilityLabel="查找文本" class={field} value={query()} placeholder="查找" autoFocus autoCapitalize="none" autoCorrect={false} onChange={({value})=>query.set(value)} onSubmit={()=>editor?.run("findNext")}/>
        {query()?<Text testID="editor-matches" class="text-xs text-muted-foreground shrink-0">{(matches().current??-1)+1}/{matches().count}</Text>:null}
        <IconButton name="up" label="上一个匹配项" onPress={()=>editor?.run("findPrevious")} disabled={!matches().count}/>
        <IconButton name="down" label="下一个匹配项" onPress={()=>editor?.run("findNext")} disabled={!matches().count}/>
        <IconButton name="close" label="关闭查找" onPress={closeSearch}/>
      </View>
      {replaceOpen()?<View class="flex-row items-center gap-2">
        <Input accessibilityLabel="替换为" class={field} value={replacement()} placeholder="替换为" autoCapitalize="none" autoCorrect={false} onChange={({value})=>replacement.set(value)}/>
        <Button accessibilityLabel="替换当前匹配项" class="min-h-11 px-3 justify-center rounded-full bg-muted" disabled={!matches().count||disabled()} onPress={()=>editor?.replace(replacement())}><Text class="text-foreground">替换</Text></Button>
        <Button accessibilityLabel="全部替换" class="min-h-11 px-3 justify-center rounded-full bg-muted" disabled={!matches().count||disabled()} onPress={()=>void editor?.replaceAll(replacement())}><Text class="text-foreground">全部</Text></Button>
      </View>:null}
    </View>:null}
    <View class="flex-1 min-h-0 min-w-0 border-t border-border">
      <Editor ref={ref=>{editor=ref;}} testID="yaml-editor" accessibilityLabel="YAML 配置编辑器"
        defaultValue={initial} onChange={({value})=>edited(value)} language="yaml" highlighting
        lineNumbers softWrap={wrapping()} folding indentGuides autoIndent autoClose tabSize={2} hardTabs={false}
        fontSize={fontSize()} lineHeight={Math.ceil(fontSize()*1.55)} readOnly={disabled()}
        scrollBeyondLastLine={false} search={findOpen()&&query()?{query:query()}:null}
        onSearchChange={({result})=>matches.set(result)}
        onFindWithSelection={({query:value})=>{query.set(value);openSearch();}}
        class="flex-1 min-w-0 min-h-0 bg-background"
        classes={{gutter:"bg-muted/60",lineNumber:"text-muted-foreground",activeLineNumber:"text-foreground",content:"bg-background"}}/>
    </View>
  </View>;
}
