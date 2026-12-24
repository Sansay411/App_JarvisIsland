import { useCallback, type KeyboardEvent, type KeyboardEventHandler } from "react";

export interface StepSliderOptions {
  min: number;
  max: number;
  step?: number;
  shiftStep?: number;
  largeStep?: number;
  shiftKey?: boolean;
  disabled?: boolean;
}

/**
 * Computes the next slider value for standard ARIA slider keyboard keys.
 * Returns `null` when the key is not a slider navigation key or slider is disabled.
 */
export function stepSliderValue(current: number, key: string, options: StepSliderOptions): number | null {
  if (options.disabled) return null;
  const { min, max } = options;
  const step = options.step ?? 1;
  const arrowStep = options.shiftKey && options.shiftStep !== undefined ? options.shiftStep : step;
  const largeStep = options.largeStep ?? Math.max(step * 5, 1);

  let next: number;
  switch (key) {
    case "ArrowRight":
    case "ArrowUp":
      next = current + arrowStep;
      break;
    case "ArrowLeft":
    case "ArrowDown":
      next = current - arrowStep;
      break;
    case "PageUp":
      next = current + largeStep;
      break;
    case "PageDown":
      next = current - largeStep;
      break;
    case "Home":
      next = min;
      break;
    case "End":
      next = max;
      break;
    default:
      return null;
  }

  return Math.min(max, Math.max(min, next));
}

export interface UseRangeSliderOptions {
  value: number;
  min: number;
  max: number;
  step?: number;
  shiftStep?: number;
  largeStep?: number;
  disabled?: boolean;
  label: string;
  valueText?: string;
  onChange: (value: number) => void;
}

export interface RangeSliderProps<E extends HTMLElement = HTMLElement> {
  role: "slider";
  tabIndex: number;
  "aria-label": string;
  "aria-valuemin": number;
  "aria-valuemax": number;
  "aria-valuenow": number;
  "aria-valuetext"?: string;
  "aria-disabled"?: boolean;
  onKeyDown: KeyboardEventHandler<E>;
}

/**
 * Shared accessible range slider hook unifying ARIA slider attributes and
 * Arrow / PageUp / PageDown / Home / End keyboard navigation.
 */
export function useRangeSlider<E extends HTMLElement = HTMLElement>({
  value,
  min,
  max,
  step = 1,
  shiftStep,
  largeStep,
  disabled = false,
  label,
  valueText,
  onChange,
}: UseRangeSliderOptions): RangeSliderProps<E> {
  const clamped = Math.min(max, Math.max(min, value));

  const onKeyDown = useCallback(
    (event: KeyboardEvent<E>) => {
      const next = stepSliderValue(clamped, event.key, {
        min,
        max,
        step,
        shiftStep,
        largeStep,
        shiftKey: event.shiftKey,
        disabled,
      });
      if (next === null) return;
      event.preventDefault();
      onChange(next);
    },
    [clamped, min, max, step, shiftStep, largeStep, disabled, onChange],
  );

  return {
    role: "slider",
    tabIndex: disabled ? -1 : 0,
    "aria-label": label,
    "aria-valuemin": min,
    "aria-valuemax": max,
    "aria-valuenow": clamped,
    ...(valueText !== undefined ? { "aria-valuetext": valueText } : {}),
    ...(disabled ? { "aria-disabled": true } : {}),
    onKeyDown,
  };
}
