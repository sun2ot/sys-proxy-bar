import { reduceMotion } from "nsh";
import type { MenuProps } from "nsh/base";

type PopupMotion = Pick<MenuProps, "popupStyle" | "popupStartingStyle" | "popupEndingStyle">;

// Prism's anchored popup grows from a droplet with a 400/.754 spring, then
// returns toward the anchor at 80% scale. NSH animates the native surface and
// its corner radii, without changing layout or re-rendering rows per frame.
export function popupMotion(origin = "top right"): PopupMotion {
  const resting = {
    boxShadow: "0 4px 20px #00000026",
    borderRadius: 24,
    borderCurve: "continuous" as const,
    transformOrigin: origin,
  };
  if (reduceMotion()) return { popupStyle: { ...resting, transitionProperty: "none" } };
  return {
    popupStyle: {
      ...resting,
      opacity: 1,
      transform: [{scaleX: 1}, {scaleY: 1}],
      transitionProperty: "opacity, transform, border-radius",
      transitionTimingFunction: "spring(400, 30.16, 1)",
    },
    popupStartingStyle: {
      opacity: 0,
      transform: [{scaleX: .26}, {scaleY: .20}],
      borderRadius: 80,
    },
    popupEndingStyle: {
      opacity: 0,
      transform: [{scaleX: .8}, {scaleY: .8}],
      borderRadius: 32,
      transitionTimingFunction: "ease-out",
      transitionDuration: 200,
    },
  };
}
