import {
  type AriaRole,
  forwardRef,
  type HTMLAttributes,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from "react";
import { isNestedInteractiveTarget, useKeyboardActivate } from "./useKeyboardActivate";

export interface InteractiveCardProps extends Omit<HTMLAttributes<HTMLElement>, "onClick" | "onKeyDown"> {
  children?: ReactNode;
  /** Called on Enter, Space, and (unless disabled via `activateOnClick`) click. */
  onActivate?: (el: HTMLElement) => void;
  /** Optional secondary activation on Shift+Enter (e.g. open full edit form). */
  onShiftEnter?: (el: HTMLElement) => void;
  /**
   * Set true when the card contains nested buttons/inputs so we render a
   * focusable container (`tabIndex={0}`) instead of invalid nested `<button>`s,
   * and ignore bubbled click/key events from nested controls.
   */
  hasNestedInteractive?: boolean;
  /**
   * Controls whether mouse clicks invoke `onActivate`:
   * - `true` (default): click activates (ignoring nested interactive children).
   * - `"keyboard-only"`: only synthetic/keyboard clicks (`detail === 0`) invoke `onActivate`,
   *   preserving pointer-drag pipelines that handle mouse click on `pointerup`.
   * - `false`: click does not invoke `onActivate`.
   */
  activateOnClick?: boolean | "keyboard-only";
  disabled?: boolean;
  role?: AriaRole;
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  onKeyDown?: (event: KeyboardEvent<HTMLElement>) => void;
}

/**
 * Shared accessible interactive card/item primitive (WCAG 2.2 G202 / G90 / SCR29).
 *
 * - Without nested interactive children: renders a native `<button type="button">`.
 * - With nested interactive children: renders a focusable `<div tabIndex={0}>`
 *   with safe Enter/Space activation that ignores bubbled events from nested controls.
 */
export const InteractiveCard = forwardRef<HTMLElement, InteractiveCardProps>(function InteractiveCard(
  {
    children,
    onActivate,
    onShiftEnter,
    hasNestedInteractive = false,
    activateOnClick = true,
    disabled = false,
    role,
    onClick,
    onKeyDown,
    tabIndex,
    ...rest
  },
  ref,
) {
  const handleActivateKey = useKeyboardActivate<HTMLElement>(
    onActivate ? (e) => onActivate(e.currentTarget) : undefined,
    {
      disabled,
      ignoreNestedInteractive: hasNestedInteractive,
      onShiftEnter: onShiftEnter ? (e) => onShiftEnter(e.currentTarget) : undefined,
    },
  );

  const combinedKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    handleActivateKey(event);
    onKeyDown?.(event);
  };

  const combinedClick = (event: MouseEvent<HTMLElement>) => {
    onClick?.(event);
    if (disabled || !onActivate || event.defaultPrevented) return;
    if (hasNestedInteractive && isNestedInteractiveTarget(event.target, event.currentTarget)) return;
    if (activateOnClick === false) return;
    if (activateOnClick === "keyboard-only" && event.detail !== 0) return;
    onActivate(event.currentTarget);
  };

  if (!hasNestedInteractive) {
    return (
      <button
        ref={ref as React.Ref<HTMLButtonElement>}
        type="button"
        disabled={disabled}
        tabIndex={tabIndex}
        onKeyDown={combinedKeyDown}
        onClick={combinedClick}
        {...(rest as HTMLAttributes<HTMLButtonElement>)}
      >
        {children}
      </button>
    );
  }

  return (
    <div
      ref={ref as React.Ref<HTMLDivElement>}
      role={role ?? "group"}
      tabIndex={disabled ? -1 : (tabIndex ?? 0)}
      aria-disabled={disabled || undefined}
      onKeyDown={combinedKeyDown}
      onClick={combinedClick}
      {...(rest as HTMLAttributes<HTMLDivElement>)}
    >
      {children}
    </div>
  );
});
