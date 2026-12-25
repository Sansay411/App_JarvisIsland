import { expect, it, vi } from "vitest";
import { manageOverlayListeners } from "./listeners";

it("cleans up successful listeners even if a sibling fails or finishes after unmount", async () => {
  const early = vi.fn();
  const late = vi.fn();
  let resolveLate!: (cleanup: () => void) => void;
  const listeners = manageOverlayListeners([
    Promise.resolve(early),
    Promise.reject(new Error("registration failed")),
    new Promise((resolve) => {
      resolveLate = resolve;
    }),
  ]);
  await Promise.resolve();
  listeners.dispose();
  expect(early).toHaveBeenCalledTimes(1);
  resolveLate(late);
  await listeners.ready;
  listeners.dispose();
  expect(late).toHaveBeenCalledTimes(1);
  expect(early).toHaveBeenCalledTimes(1);
});
