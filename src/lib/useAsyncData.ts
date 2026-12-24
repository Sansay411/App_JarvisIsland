import { useCallback, useEffect, useRef, useState, type DependencyList } from "react";
import { errorMessage } from "./ipc";

export type AsyncState<T> =
  | { status: "loading" }
  | { status: "ready"; data: T }
  | { status: "error"; error: string };

export interface UseAsyncDataOptions<T> {
  /** When false, the loader is not called. Defaults to true. */
  enabled?: boolean;
  /** Used as the ready value when `enabled` is false (e.g. standalone QA mode). */
  initialData?: T;
}

export type UseAsyncDataResult<T> = AsyncState<T> & {
  retry: () => void;
  setData: (next: T | ((prev: T) => T)) => void;
};

export interface AsyncRunner {
  run: () => Promise<void>;
  dispose: () => void;
  isDisposed: () => boolean;
}

/**
 * Pure request-cancellation controller behind `useAsyncData`.
 * Ignores stale responses from superseded retries or disposed callers,
 * and formats rejections through `errorMessage`.
 */
export function createAsyncRunner<T>(
  loader: () => Promise<T>,
  onState: (state: AsyncState<T>) => void,
): AsyncRunner {
  let seq = 0;
  let disposed = false;

  const run = async (): Promise<void> => {
    if (disposed) return;
    const id = ++seq;
    onState({ status: "loading" });
    try {
      const data = await loader();
      if (disposed || id !== seq) return;
      onState({ status: "ready", data });
    } catch (err) {
      if (disposed || id !== seq) return;
      onState({ status: "error", error: errorMessage(err) });
    }
  };

  const dispose = () => {
    disposed = true;
    seq += 1;
  };

  return {
    run,
    dispose,
    isDisposed: () => disposed,
  };
}

function initialAsyncState<T>(options?: UseAsyncDataOptions<T>): AsyncState<T> {
  if (options?.enabled === false && options.initialData !== undefined) {
    return { status: "ready", data: options.initialData };
  }
  return { status: "loading" };
}

export function useAsyncData<T>(
  loader: () => Promise<T>,
  deps: DependencyList,
  options?: UseAsyncDataOptions<T>,
): UseAsyncDataResult<T> {
  const enabled = options?.enabled ?? true;
  const initialData = options?.initialData;
  const [state, setState] = useState<AsyncState<T>>(() => initialAsyncState({ enabled, initialData }));
  const loaderRef = useRef(loader);
  loaderRef.current = loader;
  const runnerRef = useRef<AsyncRunner | null>(null);

  useEffect(() => {
    if (!enabled) {
      runnerRef.current?.dispose();
      runnerRef.current = null;
      if (initialData !== undefined) {
        setState({ status: "ready", data: initialData });
      }
      return;
    }

    const runner = createAsyncRunner<T>(() => loaderRef.current(), setState);
    runnerRef.current = runner;
    void runner.run();

    return () => {
      runner.dispose();
      if (runnerRef.current === runner) {
        runnerRef.current = null;
      }
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, ...deps]);

  const retry = useCallback(() => {
    if (!enabled) return;
    if (!runnerRef.current || runnerRef.current.isDisposed()) {
      runnerRef.current = createAsyncRunner<T>(() => loaderRef.current(), setState);
    }
    void runnerRef.current.run();
  }, [enabled]);

  const setData = useCallback((next: T | ((prev: T) => T)) => {
    setState((prev) => {
      if (typeof next === "function") {
        if (prev.status !== "ready") return prev;
        return { status: "ready", data: (next as (p: T) => T)(prev.data) };
      }
      return { status: "ready", data: next };
    });
  }, []);

  return { ...state, retry, setData };
}
