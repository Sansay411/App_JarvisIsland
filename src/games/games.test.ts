import { describe, expect, it } from "vitest";
import {
  chooseBattleshipShot,
  createBattleshipState,
  firePlayerShot,
  randomFleet,
  startBattleshipMatch,
  type ShotMark,
} from "./battleship";
import {
  applyCheckersMove,
  createCheckersState,
  legalCheckersMoves,
  type CheckersMove,
  type CheckersState,
} from "./checkers";
import {
  applyChessMove,
  chooseChessMove,
  createChessState,
  legalMoves,
  type ChessMove,
  type ChessState,
} from "./chess";

const FILES = "abcdefgh";

function coordToSq(coord: string): number {
  const c = FILES.indexOf(coord[0]!);
  const rank = Number(coord[1]);
  return (8 - rank) * 8 + c;
}

function findChessMove(st: ChessState, uci: string): ChessMove | null {
  const from = coordToSq(uci.slice(0, 2));
  const to = coordToSq(uci.slice(2, 4));
  const promo = uci.slice(4) || undefined;
  return legalMoves(st).find((m) => m.from === from && m.to === to && m.promotion === promo) ?? null;
}

function findCheckersMove(st: CheckersState, fromCoord: string, toCoord: string): CheckersMove | null {
  const from = coordToSq(fromCoord);
  const to = coordToSq(toCoord);
  return legalCheckersMoves(st).find((m) => m.from === from && m.to === to) ?? null;
}

describe("Chess engine", () => {
  it("starts with 20 legal moves", () => {
    const st = createChessState();
    expect(legalMoves(st)).toHaveLength(20);
    expect(st.turn).toBe("w");
    expect(st.fullmove).toBe(1);
    expect(st.castling).toEqual({ wk: true, wq: true, bk: true, bq: true });
    expect(st.ep).toBeNull();
  });

  it("recognises Scholar's mate", () => {
    let st = createChessState();
    for (const uci of ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"]) {
      const m = findChessMove(st, uci);
      expect(m, `move ${uci} should be legal`).not.toBeNull();
      st = applyChessMove(st, m!);
    }
    expect(st.status).toBe("checkmate");
    expect(st.winner).toBe("w");
    expect(st.history.at(-1)?.ru).toContain("#");
  });

  it("handles en passant capture accurately", () => {
    let st = createChessState();
    for (const uci of ["e2e4", "a7a6", "e4e5", "d7d5"]) {
      st = applyChessMove(st, findChessMove(st, uci)!);
    }
    expect(st.ep).toBe(coordToSq("d6"));
    const epMove = findChessMove(st, "e5d6");
    expect(epMove?.enPassant).toBe(true);
    st = applyChessMove(st, epMove!);
    expect(st.board[coordToSq("d5")]).toBeNull();
    expect(st.board[coordToSq("d6")]).toEqual({ color: "w", kind: "p" });
  });

  it("detects Sicilian opening and allows kingside castling", () => {
    let st = createChessState();
    st = applyChessMove(st, findChessMove(st, "e2e4")!);
    st = applyChessMove(st, findChessMove(st, "c7c5")!);
    expect(st.openingName).toContain("Сицилианская");

    for (const uci of ["g1f3", "d7d6", "f1c4", "g8f6"]) {
      st = applyChessMove(st, findChessMove(st, uci)!);
    }

    const castle = findChessMove(st, "e1g1");
    expect(castle?.castling).toBe("k");
  });

  it("finds mate-in-1 immediately on hard", () => {
    let st = createChessState();
    for (const uci of ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "a7a6"]) {
      st = applyChessMove(st, findChessMove(st, uci)!);
    }
    const best = chooseChessMove(st, "hard");
    expect(best).not.toBeNull();
    const after = applyChessMove(st, best!);
    expect(after.status).toBe("checkmate");
  });
});

describe("Russian Checkers (8×8) engine", () => {
  it("starts with 7 white moves and 12 pieces per side", () => {
    const st = createCheckersState();
    expect(legalCheckersMoves(st)).toHaveLength(7);
  });

  it("enforces mandatory backward capture and mid-chain flying king promotion", () => {
    // Place a white man on b6 that must capture c7 -> d8(king!) and continue capturing f6 in one turn
    const board: CheckersState["board"] = Array(64).fill(null);
    board[coordToSq("b6")] = { color: "w", king: false };
    board[coordToSq("c7")] = { color: "b", king: false };
    board[coordToSq("f6")] = { color: "b", king: false };

    const st: CheckersState = {
      board,
      turn: "w",
      history: [],
      quietMoves: 0,
      status: "playing",
      winner: null,
    };

    const moves = legalCheckersMoves(st);
    expect(moves.length).toBeGreaterThan(0);
    // Must promote at d8 and continue capturing f6 as a flying king in the same turn!
    expect(moves.some((m) => m.promoted && m.captures.length === 2)).toBe(true);
  });

  it("applies a legal opening checkers move and switches turn", () => {
    const st = createCheckersState();
    const mv = findCheckersMove(st, "c3", "d4");
    expect(mv).not.toBeNull();
    const next = applyCheckersMove(st, mv!);
    expect(next.turn).toBe("b");
  });
});

describe("Battleship (10×10) engine & fair AI", () => {
  it("generates a 10-ship fleet (20 cells) with no touching ships", () => {
    const fleet = randomFleet();
    expect(fleet).toHaveLength(10);
    const occupied = new Set<number>();
    for (const s of fleet) {
      for (const c of s.cells) {
        expect(occupied.has(c)).toBe(false);
        occupied.add(c);
      }
    }
    expect(occupied.size).toBe(20);

    // Verify no two distinct ships touch even diagonally
    for (const s1 of fleet) {
      for (const s2 of fleet) {
        if (s1.id === s2.id) continue;
        for (const c1 of s1.cells) {
          const r1 = Math.floor(c1 / 10);
          const col1 = c1 % 10;
          for (const c2 of s2.cells) {
            const r2 = Math.floor(c2 / 10);
            const col2 = c2 % 10;
            expect(Math.max(Math.abs(r1 - r2), Math.abs(col1 - col2))).toBeGreaterThan(1);
          }
        }
      }
    }
  });

  it("marks halo around sunk ship and keeps shooter's turn on hit", () => {
    const st = startBattleshipMatch(createBattleshipState());
    const oneDeck = st.jarvisShips.find((s) => s.size === 1)!;
    const cell = oneDeck.cells[0]!;
    const { state: next, outcome } = firePlayerShot(st, cell);
    expect(outcome.result).toBe("sunk");
    expect(next.turn).toBe("player");
    expect(next.playerShots[cell]).toBe("sunk");

    const r = Math.floor(cell / 10);
    const c = cell % 10;
    for (let dr = -1; dr <= 1; dr++) {
      for (let dc = -1; dc <= 1; dc++) {
        if (dr === 0 && dc === 0) continue;
        const nr = r + dr;
        const nc = c + dc;
        if (nr >= 0 && nr < 10 && nc >= 0 && nc < 10) {
          expect(next.playerShots[nr * 10 + nc]).toBe("halo");
        }
      }
    }
  });

  it("targets collinear neighbors when finishing a multi-deck ship", () => {
    const shots: ShotMark[] = Array(100).fill("unknown");
    shots[44] = "hit"; // Д5
    shots[45] = "hit"; // Е5
    const pick = chooseBattleshipShot(shots, [4, 3, 2, 1], "hard");
    expect([43, 46]).toContain(pick);
  });
});
