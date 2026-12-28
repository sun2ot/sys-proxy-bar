export type Palette = { page:string; surface:string; block:string; inset:string; primary:string; onPrimary:string; selected:string; ink:string; muted:string; outline:string; error:string; errorContainer:string; onErrorContainer:string };
export function makePalette(seed:string,style:"vivid"|"tinted"|"soft"|"monochrome",dark:boolean,pureBlack:boolean):Palette;
