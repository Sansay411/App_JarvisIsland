// Shared WAI-ARIA Combobox primitive (combobox input, listbox, option) using
// aria-activedescendant so DOM focus stays on the text input while arrow keys
// and pointer interactions select options without nested focusable buttons.

import {
  createContext,
  forwardRef,
  type HTMLAttributes,
  type InputHTMLAttributes,
  type KeyboardEvent,
  type LiHTMLAttributes,
  type ReactNode,
  useCallback,
  useContext,
  useId,
  useMemo,
} from "react";

/** Computes the next active option index for combobox arrow-key navigation. */
export function nextComboboxIndex(currentIndex: number, count: number, key: string): number | null {
  if (count <= 0) return null;
  if (key === "ArrowDown") {
    return currentIndex < 0 ? 0 : (currentIndex + 1) % count;
  }
  if (key === "ArrowUp") {
    return currentIndex <= 0 ? count - 1 : currentIndex - 1;
  }
  return null;
}

interface ComboboxContextValue {
  open: boolean;
  setOpen: (next: boolean) => void;
  activeIndex: number;
  setActiveIndex: (next: number) => void;
  optionCount: number;
  listboxId: string;
  optionId: (index: number) => string;
  onSelectIndex: (index: number) => void;
}

const ComboboxContext = createContext<ComboboxContextValue | null>(null);

export interface ComboboxProps {
  open: boolean;
  onOpenChange: (next: boolean) => void;
  activeIndex: number;
  onActiveIndexChange: (next: number) => void;
  optionCount: number;
  onSelectIndex: (index: number) => void;
  idPrefix?: string;
  children: ReactNode;
}

export function Combobox({
  open,
  onOpenChange,
  activeIndex,
  onActiveIndexChange,
  optionCount,
  onSelectIndex,
  idPrefix,
  children,
}: ComboboxProps) {
  const autoId = useId();
  const prefix = idPrefix ?? autoId;
  const listboxId = `${prefix}-listbox`;
  const optionId = useCallback((index: number) => `${prefix}-opt-${index}`, [prefix]);

  const ctx = useMemo<ComboboxContextValue>(
    () => ({
      open,
      setOpen: onOpenChange,
      activeIndex,
      setActiveIndex: onActiveIndexChange,
      optionCount,
      listboxId,
      optionId,
      onSelectIndex,
    }),
    [open, onOpenChange, activeIndex, onActiveIndexChange, optionCount, listboxId, optionId, onSelectIndex],
  );

  return <ComboboxContext.Provider value={ctx}>{children}</ComboboxContext.Provider>;
}

export type ComboboxInputProps = Omit<
  InputHTMLAttributes<HTMLInputElement>,
  "role" | "aria-expanded" | "aria-autocomplete" | "aria-controls" | "aria-activedescendant"
>;

export const ComboboxInput = forwardRef<HTMLInputElement, ComboboxInputProps>(function ComboboxInput(
  { onKeyDown, ...rest },
  ref,
) {
  const ctx = useContext(ComboboxContext);
  if (!ctx) throw new Error("ComboboxInput must be rendered inside Combobox");

  const hasVisibleList = ctx.open && ctx.optionCount > 0;
  const activeDescendant =
    hasVisibleList && ctx.activeIndex >= 0 && ctx.activeIndex < ctx.optionCount
      ? ctx.optionId(ctx.activeIndex)
      : undefined;

  const handleKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Escape") {
      if (ctx.open) {
        e.preventDefault();
        ctx.setOpen(false);
      }
      onKeyDown?.(e);
      return;
    }

    if (ctx.optionCount > 0) {
      const next = nextComboboxIndex(ctx.activeIndex, ctx.optionCount, e.key);
      if (next !== null) {
        e.preventDefault();
        if (!ctx.open) ctx.setOpen(true);
        ctx.setActiveIndex(next);
        onKeyDown?.(e);
        return;
      }

      if (e.key === "Enter" && ctx.open && ctx.activeIndex >= 0 && ctx.activeIndex < ctx.optionCount) {
        e.preventDefault();
        ctx.onSelectIndex(ctx.activeIndex);
        onKeyDown?.(e);
        return;
      }
    }

    onKeyDown?.(e);
  };

  return (
    <input
      {...rest}
      ref={ref}
      role="combobox"
      aria-expanded={hasVisibleList}
      aria-autocomplete="list"
      aria-controls={hasVisibleList ? ctx.listboxId : undefined}
      aria-activedescendant={activeDescendant}
      onKeyDown={handleKeyDown}
    />
  );
});

export interface ComboboxListboxProps extends Omit<HTMLAttributes<HTMLUListElement>, "role" | "id"> {
  children: ReactNode;
}

export function ComboboxListbox({ children, ...rest }: ComboboxListboxProps) {
  const ctx = useContext(ComboboxContext);
  if (!ctx) throw new Error("ComboboxListbox must be rendered inside Combobox");
  if (!ctx.open || ctx.optionCount === 0) return null;

  return (
    <ul {...rest} id={ctx.listboxId} role="listbox">
      {children}
    </ul>
  );
}

export interface ComboboxOptionProps extends Omit<LiHTMLAttributes<HTMLLIElement>, "role" | "id" | "aria-selected"> {
  index: number;
  selected: boolean;
  children: ReactNode;
}

export function ComboboxOption({
  index,
  selected,
  onMouseDown,
  onMouseEnter,
  onClick,
  children,
  ...rest
}: ComboboxOptionProps) {
  const ctx = useContext(ComboboxContext);
  if (!ctx) throw new Error("ComboboxOption must be rendered inside Combobox");

  return (
    <li
      {...rest}
      id={ctx.optionId(index)}
      role="option"
      aria-selected={selected}
      onMouseDown={(e) => {
        // Prevent stealing DOM focus from the combobox input on pointer selection.
        e.preventDefault();
        onMouseDown?.(e);
      }}
      onMouseEnter={(e) => {
        ctx.setActiveIndex(index);
        onMouseEnter?.(e);
      }}
      onClick={(e) => {
        ctx.onSelectIndex(index);
        onClick?.(e);
      }}
    >
      {children}
    </li>
  );
}
