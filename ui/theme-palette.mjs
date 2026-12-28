// Seeded HCT scheme follows the surface hierarchy and four styles of Prism UI.
// Material Color Utilities (Apache 2.0) supplies the color-space calculations.
import { Hct, argbFromHex, hexFromArgb, SchemeContent, SchemeTonalSpot, SchemeMonochrome } from "@material/material-color-utilities";

export function makePalette(seed, style, dark, pureBlack) {
  const source = Hct.fromInt(argbFromHex(seed));
  const scheme = style === "monochrome" ? new SchemeMonochrome(source, dark, 0) :
    style === "soft" ? new SchemeTonalSpot(source, dark, 0) : new SchemeContent(source, dark, 0);
  const hue = scheme.neutralPalette.hue;
  const chroma = style === "tinted" ? Math.min(source.chroma / 6, 10) : Math.min(scheme.neutralPalette.chroma, 3);
  const tone = (h, c, t) => hexFromArgb(Hct.from(h, c, t).toInt());
  const neutral = t => tone(hue, chroma, t);
  const rgb = n => hexFromArgb(n);
  const accentTone = dark ? Math.min(75, Math.max(50, source.tone + 3)) : Math.min(60, Math.max(35, source.tone));
  const prominent = style === "vivid" || style === "tinted";
  const primary = prominent ? tone(source.hue, source.chroma, accentTone) : rgb(scheme.primary);
  // Ensure primary text and controls have readable contrast rather than
  // blindly using white for a bright custom seed.
  const onPrimary = prominent ? accentTone <= 52 ? "#ffffff" : tone(source.hue, source.chroma, 10) : rgb(scheme.onPrimary);
  const page = dark ? pureBlack ? "#000000" : neutral(6) : neutral(94);
  const surface = dark ? neutral(pureBlack ? 10 : 15) : neutral(98);
  const block = dark ? neutral(pureBlack ? 17 : 21) : neutral(94);
  const inset = dark ? neutral(pureBlack ? 23 : 27) : neutral(90);
  const selected = tone(scheme.primaryPalette.hue, Math.min(scheme.primaryPalette.chroma, 48), dark ? 30 : 90);
  return {page,surface,block,inset,primary,onPrimary,selected,ink:dark?neutral(97):neutral(10),
    muted:rgb(scheme.onSurfaceVariant),outline:neutral(dark?38:82),error:rgb(scheme.error),
    errorContainer:rgb(scheme.errorContainer),onErrorContainer:rgb(scheme.onErrorContainer)};
}
