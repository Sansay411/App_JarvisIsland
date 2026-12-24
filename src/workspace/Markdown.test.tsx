import { expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { Markdown, safeHttpUrl } from "./Markdown";
import { stripMarkdownForSpeech } from "../lib/workspace-ipc";

test("safeHttpUrl permits http and https only and rejects unsafe schemes", () => {
  expect(safeHttpUrl("https://example.com/logs?id=42")).toBe("https://example.com/logs?id=42");
  expect(safeHttpUrl("http://localhost:1420/test")).toBe("http://localhost:1420/test");
  expect(safeHttpUrl("javascript:alert(1)")).toBeNull();
  expect(safeHttpUrl("JAVASCRIPT:alert(1)")).toBeNull();
  expect(safeHttpUrl("data:text/html,<script>alert(1)</script>")).toBeNull();
  expect(safeHttpUrl("file:///etc/passwd")).toBeNull();
  expect(safeHttpUrl("not a url")).toBeNull();
});

test("renders # to ### prefixes as semantic heading elements", () => {
  const html = renderToStaticMarkup(
    <Markdown text={"# Главный заголовок\n## Итоги проверки\n### Детали **шага**\nОбычный абзац"} />,
  );
  expect(html).toContain('<h1 class="md-h1">Главный заголовок</h1>');
  expect(html).toContain('<h2 class="md-h2">Итоги проверки</h2>');
  expect(html).toContain('<h3 class="md-h3">Детали <strong>шага</strong></h3>');
  expect(html).toContain("<p>Обычный абзац</p>");
});

test("renders safe http/https links as external anchors and leaves unsafe schemes as plain text", () => {
  const html = renderToStaticMarkup(
    <Markdown
      text={
        "Открой [Журнал сборки](https://example.com/build) и [локальный](http://127.0.0.1:8080/log), но не [xss](javascript:alert(1)) или [data](data:text/html,hi)."
      }
    />,
  );
  expect(html).toContain(
    '<a class="md-link" href="https://example.com/build" target="_blank" rel="noopener noreferrer">Журнал сборки</a>',
  );
  expect(html).toContain(
    '<a class="md-link" href="http://127.0.0.1:8080/log" target="_blank" rel="noopener noreferrer">локальный</a>',
  );
  expect(html).not.toContain("href=\"javascript:");
  expect(html).not.toContain("href=\"data:");
  expect(html).toContain("[xss](javascript:alert(1))");
  expect(html).toContain("[data](data:text/html,hi)");
});

test("keeps markdown links inside inline code as literal code", () => {
  const html = renderToStaticMarkup(<Markdown text={"Пример: `[link](https://example.com)`"} />);
  expect(html).toContain("<code>[link](https://example.com)</code>");
  expect(html).not.toContain("<a ");
});

test("stripMarkdownForSpeech reads link labels without raw URLs", () => {
  expect(stripMarkdownForSpeech("## Итоги\nСмотри [Журнал сборки](https://example.com/build).")).toBe(
    "Итоги Смотри Журнал сборки.",
  );
});
