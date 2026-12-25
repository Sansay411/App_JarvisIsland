import { describe, expect, it, vi } from "vitest";
import { createAsyncRunner, type AsyncState } from "./useAsyncData";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe("createAsyncRunner / AsyncState", () => {
  it("transitions from loading to ready on success", async () => {
    const states: Array<AsyncState<string>> = [];
    const d = deferred<string>();
    const runner = createAsyncRunner(() => d.promise, (s) => states.push(s));

    const pending = runner.run();
    expect(states).toEqual([{ status: "loading" }]);

    d.resolve("ok");
    await pending;
    expect(states).toEqual([{ status: "loading" }, { status: "ready", data: "ok" }]);
  });

  it("transitions from loading to error using errorMessage and recovers on retry", async () => {
    const states: Array<AsyncState<number>> = [];
    const loader = vi
      .fn<() => Promise<number>>()
      .mockRejectedValueOnce({ code: "ipc_failed", message: "Сервер недоступен" })
      .mockResolvedValueOnce(42);

    const runner = createAsyncRunner(loader, (s) => states.push(s));
    await runner.run();
    expect(states).toEqual([
      { status: "loading" },
      { status: "error", error: "Сервер недоступен" },
    ]);

    await runner.run();
    expect(states).toEqual([
      { status: "loading" },
      { status: "error", error: "Сервер недоступен" },
      { status: "loading" },
      { status: "ready", data: 42 },
    ]);
  });

  it("ignores stale responses from superseded retries", async () => {
    const states: Array<AsyncState<string>> = [];
    const first = deferred<string>();
    const second = deferred<string>();
    const loader = vi
      .fn<() => Promise<string>>()
      .mockReturnValueOnce(first.promise)
      .mockReturnValueOnce(second.promise);

    const runner = createAsyncRunner(loader, (s) => states.push(s));
    const p1 = runner.run();
    const p2 = runner.run();

    second.resolve("fresh");
    await p2;

    first.resolve("stale");
    await p1;

    expect(states).toEqual([
      { status: "loading" },
      { status: "loading" },
      { status: "ready", data: "fresh" },
    ]);
  });

  it("ignores responses after disposal (unmount)", async () => {
    const states: Array<AsyncState<string>> = [];
    const req = deferred<string>();
    const runner = createAsyncRunner(() => req.promise, (s) => states.push(s));

    const pending = runner.run();
    runner.dispose();
    expect(runner.isDisposed()).toBe(true);

    req.reject(new Error("late failure"));
    await pending;

    expect(states).toEqual([{ status: "loading" }]);
  });
});
