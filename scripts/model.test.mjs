import { describe, expect, it } from "vitest";
import { modelLayer } from "./model.mjs";

const digest = `sha256:${"a".repeat(64)}`;

describe("modelLayer", () => {
  it("finds the GGUF among the layers", () => {
    const title = (t) => ({ "org.opencontainers.image.title": t });
    const layers = [
      { digest: "sha256:x", size: 1, annotations: title("notes.txt") },
      { digest, size: 7, annotations: title("model.gguf") },
    ];
    expect(modelLayer({ layers })).toEqual({ digest, size: 7 });
  });

  it("refuses a package without one", () => {
    expect(() => modelLayer({ layers: [] })).toThrow();
    expect(() => modelLayer(undefined)).toThrow();
  });
});
