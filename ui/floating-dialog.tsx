import { cleanup, createAnimatedValue, effect, platform, reduceMotion, Scroll, View, windowSize } from "nsh";
import { Dialog, type DialogProps } from "nsh/base";

type FloatingDialogProps = Pick<DialogProps,"open"|"accessibilityLabel"|"closeOnEscape"|"closeOnBackdropPress"|"onOpenChange"|"children"> & {
  contentClass?:string;
  /** Details have their own scrolling content and fixed-height viewport. */
  scroll?:boolean;
};

export function FloatingDialog(props:FloatingDialogProps) {
  const progress=createAnimatedValue(1);
  // GTK's Dialog already fades the entire modal on show and dismiss. Do
  // not scale the nested form subtree too: that queues GTK reallocation
  // each frame and disables its continuous-corner/shadow cache.
  const panelMotion=()=>platform.os!=="linux"&&!reduceMotion();
  effect(()=>{
    if(!props.open||!panelMotion()){progress.set(1);return;}
    progress.set(0);
    void progress.timing(1,{duration:180,easing:"easeOut"});
  });
  cleanup(()=>{void progress.stop();});
  return <Dialog open={props.open} accessibilityLabel={props.accessibilityLabel}
    closeOnEscape={props.closeOnEscape} closeOnBackdropPress={props.closeOnBackdropPress}
    onOpenChange={props.onOpenChange} animation={reduceMotion()?"none":"fade"} backdropClass="bg-black/40"
    style={{margin:"auto",width:Math.min(560,windowSize().width-32),maxWidth:"92%",maxHeight:"90%"}}>
    <View testID="floating-dialog-panel" class="bg-card rounded-[28px] corner-squircle min-h-0 overflow-hidden"
      style={{maxHeight:"100%",scale:panelMotion()?progress.interpolate({inputRange:[0,1],outputRange:[.95,1]}):undefined}}>
      {props.scroll===false?<View class={props.contentClass??"p-4 gap-3"}>{props.children}</View>:
        <Scroll scrollbar={platform.desktop} class="min-h-0" contentClass={props.contentClass??"p-4 gap-3"} keyboardShouldPersistTaps="handled">{props.children}</Scroll>}
    </View>
  </Dialog>;
}
