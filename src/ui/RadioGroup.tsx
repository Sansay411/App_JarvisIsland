// Shared WAI-ARIA RadioGroup primitive with roving tabIndex and arrow-key
// navigation. Supports nullable values (assigning tabIndex=0 to the first
// radio when nothing is selected) and arbitrary child content such as
// framer-motion layoutId thumbs.

import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  type ButtonHTMLAttributes,
  type HTMLAttributes,
  type ReactNode,
} from "react";
import { useRovingTabIndex, type RovingItemProps, type RovingOrientation } from "./useRovingTabIndex";

interface RadioGroupContextValue {
  value: string | null;
  selectValue: (value: string) => void;
  getPropsForValue: (value: string) => RovingItemProps | null;
}

const RadioGroupContext = createContext<RadioGroupContextValue | null>(null);

export interface RadioGroupProps<T extends string> extends Omit<HTMLAttributes<HTMLDivElement>, "role" | "onChange"> {
  value: T | null;
  options: readonly T[];
  onChange: (next: T) => void;
  label?: string;
  orientation?: RovingOrientation;
  loop?: boolean;
  children: ReactNode;
}

export function RadioGroup<T extends string>({
  value,
  options,
  onChange,
  label,
  orientation = "both",
  loop = true,
  children,
  ...rest
}: RadioGroupProps<T>) {
  const activeIndex = value !== null ? options.indexOf(value) : -1;

  const handleSelectIndex = useCallback(
    (idx: number) => {
      const next = options[idx];
      if (next !== undefined) onChange(next);
    },
    [onChange, options],
  );

  const selectValue = useCallback(
    (v: string) => {
      const found = options.find((opt) => opt === v);
      if (found !== undefined) onChange(found);
    },
    [onChange, options],
  );

  const { getItemProps } = useRovingTabIndex({
    count: options.length,
    activeIndex,
    orientation,
    loop,
    onSelect: handleSelectIndex,
  });

  const ctx = useMemo<RadioGroupContextValue>(
    () => ({
      value,
      selectValue,
      getPropsForValue: (v: string) => {
        const idx = options.indexOf(v as T);
        return idx >= 0 ? getItemProps(idx) : null;
      },
    }),
    [getItemProps, options, selectValue, value],
  );

  return (
    <RadioGroupContext.Provider value={ctx}>
      <div role="radiogroup" aria-label={label} {...rest}>
        {children}
      </div>
    </RadioGroupContext.Provider>
  );
}

export interface RadioItemProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "role" | "value"> {
  value: string;
  children: ReactNode;
}

export function RadioItem({ value, onClick, onKeyDown, children, ...rest }: RadioItemProps) {
  const group = useContext(RadioGroupContext);
  if (!group) throw new Error("RadioItem must be rendered inside RadioGroup");

  const checked = group.value === value;
  const roving = group.getPropsForValue(value);

  return (
    <button
      {...rest}
      ref={roving?.ref}
      type="button"
      role="radio"
      aria-checked={checked}
      tabIndex={roving ? roving.tabIndex : checked ? 0 : -1}
      onKeyDown={(e) => {
        roving?.onKeyDown(e);
        onKeyDown?.(e);
      }}
      onClick={(e) => {
        if (onClick) onClick(e);
        else group.selectValue(value);
      }}
    >
      {children}
    </button>
  );
}
