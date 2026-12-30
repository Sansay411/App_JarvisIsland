// A row wider than the island scrolls sideways with an ordinary wheel, and the
// swipe between tabs does not see that wheel.

import { useRef, type WheelEvent } from "react";
import { rowCapturesWheel } from "../dragGuard";

export function useRowWheel() {
  const ref = useRef<HTMLDivElement>(null);
  const onWheel = (e: WheelEvent<HTMLDivElement>) => {
    const el = ref.current;
    if (!el || !rowCapturesWheel(el.scrollWidth, el.clientWidth)) return;
    e.stopPropagation();
    if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) el.scrollLeft += e.deltaY;
  };
  return { ref, onWheel };
}
