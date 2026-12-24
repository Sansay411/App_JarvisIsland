// Shared WAI-ARIA Tabs primitive (tablist, tab, tabpanel) with roving tabIndex
// and arrow/Home/End keyboard navigation.

import {
  createContext,
  forwardRef,
  useCallback,
  useContext,
  useEffect,
  useId,
  useMemo,
  useState,
  type ButtonHTMLAttributes,
  type HTMLAttributes,
  type ReactNode,
} from "react";
import { useRovingTabIndex, type RovingItemProps } from "./useRovingTabIndex";

interface TabsContextValue {
  value: string;
  onValueChange: (next: string) => void;
  tabId: (value: string) => string;
  panelId: (value: string) => string;
  registeredValues: readonly string[];
  setRegisteredValues: (values: readonly string[]) => void;
}

const TabsContext = createContext<TabsContextValue | null>(null);

interface TabListContextValue {
  getPropsForValue: (value: string) => RovingItemProps | null;
}

const TabListContext = createContext<TabListContextValue | null>(null);

function sanitizeIdPart(raw: string): string {
  return raw.replace(/[^a-zA-Z0-9_-]/g, "_");
}

export interface TabsProps {
  value: string;
  onValueChange: (next: string) => void;
  idPrefix?: string;
  children: ReactNode;
}

export function Tabs({ value, onValueChange, idPrefix, children }: TabsProps) {
  const autoId = useId();
  const prefix = idPrefix ?? autoId;
  const [registeredValues, setRegisteredValues] = useState<readonly string[]>([]);

  const tabId = useCallback((v: string) => `${prefix}-tab-${sanitizeIdPart(v)}`, [prefix]);
  const panelId = useCallback((v: string) => `${prefix}-panel-${sanitizeIdPart(v)}`, [prefix]);

  const ctx = useMemo<TabsContextValue>(
    () => ({ value, onValueChange, tabId, panelId, registeredValues, setRegisteredValues }),
    [value, onValueChange, tabId, panelId, registeredValues],
  );

  return <TabsContext.Provider value={ctx}>{children}</TabsContext.Provider>;
}

export interface TabListProps extends Omit<HTMLAttributes<HTMLDivElement>, "role"> {
  values: readonly string[];
  orientation?: "horizontal" | "vertical";
  loop?: boolean;
  children: ReactNode;
}

export function TabList({
  values,
  orientation = "horizontal",
  loop = true,
  children,
  ...rest
}: TabListProps) {
  const tabs = useContext(TabsContext);
  if (!tabs) throw new Error("TabList must be rendered inside Tabs");

  const valuesKey = values.join("\0");
  const { setRegisteredValues } = tabs;
  useEffect(() => {
    setRegisteredValues(values);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [setRegisteredValues, valuesKey]);

  const activeIndex = values.indexOf(tabs.value);
  const handleSelect = useCallback(
    (idx: number) => {
      const next = values[idx];
      if (next !== undefined) tabs.onValueChange(next);
    },
    [tabs, values],
  );

  const { getItemProps } = useRovingTabIndex({
    count: values.length,
    activeIndex,
    orientation,
    loop,
    onSelect: handleSelect,
  });

  const listCtx = useMemo<TabListContextValue>(
    () => ({
      getPropsForValue: (v: string) => {
        const idx = values.indexOf(v);
        return idx >= 0 ? getItemProps(idx) : null;
      },
    }),
    [getItemProps, values],
  );

  return (
    <TabListContext.Provider value={listCtx}>
      <div
        role="tablist"
        aria-orientation={orientation === "vertical" ? "vertical" : undefined}
        {...rest}
      >
        {children}
      </div>
    </TabListContext.Provider>
  );
}

export interface TabProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "role" | "value"> {
  value: string;
  children: ReactNode;
}

export function Tab({ value, onClick, onKeyDown, children, ...rest }: TabProps) {
  const tabs = useContext(TabsContext);
  const list = useContext(TabListContext);
  if (!tabs || !list) throw new Error("Tab must be rendered inside Tabs and TabList");

  const selected = tabs.value === value;
  const roving = list.getPropsForValue(value);

  return (
    <button
      {...rest}
      ref={roving?.ref}
      id={tabs.tabId(value)}
      type="button"
      role="tab"
      aria-selected={selected}
      aria-controls={tabs.panelId(value)}
      tabIndex={roving ? roving.tabIndex : selected ? 0 : -1}
      onKeyDown={(e) => {
        roving?.onKeyDown(e);
        onKeyDown?.(e);
      }}
      onClick={(e) => {
        tabs.onValueChange(value);
        onClick?.(e);
      }}
    >
      {children}
    </button>
  );
}

export interface TabPanelProps extends Omit<HTMLAttributes<HTMLDivElement>, "role"> {
  /** Optional explicit tab value; defaults to the currently active tab. */
  value?: string;
  children: ReactNode;
}

export const TabPanel = forwardRef<HTMLDivElement, TabPanelProps>(function TabPanel(
  { value, children, ...rest },
  ref,
) {
  const tabs = useContext(TabsContext);
  if (!tabs) throw new Error("TabPanel must be rendered inside Tabs");

  const target = value ?? tabs.value;
  const hasVisibleTab = tabs.registeredValues.length === 0 || tabs.registeredValues.includes(target);

  return (
    <div
      ref={ref}
      role="tabpanel"
      id={tabs.panelId(target)}
      aria-labelledby={hasVisibleTab ? tabs.tabId(target) : undefined}
      {...rest}
    >
      {children}
    </div>
  );
});
