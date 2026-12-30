// Single entry point rendering JARVIS's face in whichever skin is active
// (either passed explicitly via `skin` or read from `usePrefs`). The running
// tool's activity is held a moment so quick calls don't flicker.

import { usePrefs } from "../../store/prefs";
import { AmberSkin } from "./AmberSkin";
import { HeroSkin } from "./HeroSkin";
import { MercurySkin } from "./MercurySkin";
import { PixelSkin } from "./PixelSkin";
import { type EyesProps, normalizeSkin } from "./types";
import { useSteadyActivity } from "./useSteadyActivity";

export function JarvisFace(input: EyesProps) {
  const prefSkin = usePrefs((s) => s.skin);
  const skin = input.skin ? normalizeSkin(input.skin) : prefSkin;
  const props = { ...input, activity: useSteadyActivity(input.activity) };
  if (skin === "amber") return <AmberSkin {...props} />;
  if (skin === "pixel") return <PixelSkin {...props} />;
  if (skin === "mercury") return <MercurySkin {...props} />;
  return <HeroSkin {...props} hero={skin} />;
}
