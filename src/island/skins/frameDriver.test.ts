import { describe, expect, it, vi } from "vitest";
import { createFrameDriver } from "./frameDriver";

function setup(continuous: boolean) {
  const queue = new Map<number, FrameRequestCallback>();
  let id = 0;
  const draw = vi.fn();
  const driver = createFrameDriver(
    draw,
    {
      request: (cb) => {
        queue.set(++id, cb);
        return id;
      },
      cancel: (key) => void queue.delete(key),
    },
    continuous,
  );
  function frame() {
    for (const [key, cb] of [...queue]) {
      queue.delete(key);
      cb(100);
    }
  }
  return { driver, draw, queue, frame };
}

describe("canvas face scheduling", () => {
  it("coalesces invalidations and leaves no idle loop", () => {
    const { driver, draw, queue, frame } = setup(false);
    driver.setVisible(true);
    driver.invalidate();
    driver.invalidate();
    expect(queue.size).toBe(1);
    frame();
    expect(draw).toHaveBeenCalledOnce();
    expect(queue.size).toBe(0);
  });

  it("cancels active frames offscreen and restarts once on reveal", () => {
    const { driver, draw, queue, frame } = setup(true);
    driver.setVisible(true);
    frame();
    expect(queue.size).toBe(1);
    driver.setVisible(false);
    driver.invalidate();
    expect(queue.size).toBe(0);
    driver.setVisible(true);
    frame();
    expect(draw).toHaveBeenCalledTimes(2);
    expect(queue.size).toBe(1);
  });
});
