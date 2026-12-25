import { describe, expect, it } from "vitest";
import { clampResetMinutes, GAME_TITLE, GAME_TRACK, PUZZLES } from "./Games";
import { makeSudoku, SUDOKU_MODES } from "./Puzzles";

function validSolution(g: number[], n: number, box: [number, number]): boolean {
  const ok = (cells: number[]) => new Set(cells).size === n && cells.every((v) => v >= 1 && v <= n);
  for (let r = 0; r < n; r++) if (!ok(g.slice(r * n, r * n + n))) return false;
  for (let c = 0; c < n; c++) if (!ok(Array.from({ length: n }, (_, r) => g[r * n + c]!))) return false;
  for (let br = 0; br < n; br += box[0])
    for (let bc = 0; bc < n; bc += box[1]) {
      const cells: number[] = [];
      for (let y = br; y < br + box[0]; y++) for (let x = bc; x < bc + box[1]; x++) cells.push(g[y * n + x]!);
      if (!ok(cells)) return false;
    }
  return true;
}

describe("sudoku", () => {
  it("exposes only 4x4 and 6x6 micro-reset modes", () => {
    expect(SUDOKU_MODES.map((m) => [m.id, m.n])).toEqual([
      ["mini", 4],
      ["six", 6],
    ]);
  });

  for (const mode of SUDOKU_MODES) {
    it(`${mode.label}: a valid grid, the clues agree with it`, () => {
      const { puzzle, solution } = makeSudoku(mode);
      expect(validSolution(solution, mode.n, mode.box)).toBe(true);
      const clues = puzzle.filter(Boolean).length;
      expect(clues).toBeGreaterThanOrEqual(mode.clues);
      expect(clues).toBeLessThan(mode.n * mode.n);
      puzzle.forEach((v, i) => {
        if (v) expect(v).toBe(solution[i]);
      });
    });
  }
});

describe("reset games", () => {
  it("keeps only the five short brain drills", () => {
    const expected = ["memory", "schulte", "sprint", "sudoku", "words"];
    expect(Object.keys(GAME_TITLE).sort()).toEqual(expected);
    expect(Object.keys(GAME_TRACK).sort()).toEqual(expected);
    expect([...PUZZLES].sort()).toEqual(["memory", "schulte", "sudoku"]);
  });

  it("clamps elapsed minutes to at least 0.5 minutes", () => {
    expect(clampResetMinutes(0)).toBe(0.5);
    expect(clampResetMinutes(15)).toBe(0.5);
    expect(clampResetMinutes(30)).toBe(0.5);
    expect(clampResetMinutes(90)).toBe(1.5);
    expect(clampResetMinutes(180)).toBe(3);
  });
});
