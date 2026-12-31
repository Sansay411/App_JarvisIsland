import { describe, expect, it } from "vitest";
import { IDEAS, ideasLeft, PICTURES, pictureOf } from "./scenes";

describe("scenarios in settings", () => {
  it("finds a picture for the icons stored by older versions", () => {
    expect(pictureOf("layout").id).toBe("window");
    expect(pictureOf("activity").id).toBe("cpu");
    expect(pictureOf("zap").id).toBe("bolt");
  });

  it("offers only the ideas that are not taken", () => {
    expect(ideasLeft([])).toHaveLength(IDEAS.length);
    expect(ideasLeft([{ title: " итог дня " }]).map((i) => i.title)).not.toContain("Итог дня");
  });

  it("gives every idea a picture of its own", () => {
    for (const i of IDEAS) expect(PICTURES.some((p) => p.id === i.icon)).toBe(true);
  });
});
