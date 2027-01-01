// D1 on top of node:sqlite.
import { readFileSync } from "node:fs";
import type { DatabaseSync, SQLInputValue } from "node:sqlite";

export const schema = ["0001_usage", "0002_subscriptions"]
  .map((name) => readFileSync(new URL(`../migrations/${name}.sql`, import.meta.url), "utf8"))
  .join("\n");

export function localDb(sqlite: DatabaseSync) {
  return {
    prepare(sql: string) {
      const stmt = sqlite.prepare(sql);
      return {
        bind(...params: SQLInputValue[]) {
          const run = () => ({ meta: { changes: Number(stmt.run(...params).changes) }, results: [] });
          const all = () => ({ results: stmt.all(...params) });
          return { run, all, execute: /^SELECT/i.test(sql) ? all : run };
        },
      };
    },
    async batch(stmts: { execute(): unknown }[]) {
      sqlite.exec("BEGIN");
      try {
        const results = stmts.map((stmt) => stmt.execute());
        sqlite.exec("COMMIT");
        return results;
      } catch (e) {
        sqlite.exec("ROLLBACK");
        throw e;
      }
    },
  };
}
