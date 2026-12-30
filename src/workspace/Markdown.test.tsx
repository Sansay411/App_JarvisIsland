import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { stripMarkdownForSpeech } from "../lib/workspace-ipc";
import { Markdown, safeHttpUrl } from "./Markdown";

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
  expect(html).not.toContain('href="javascript:');
  expect(html).not.toContain('href="data:');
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

const html = (text: string) => renderToStaticMarkup(<Markdown text={text} />);

test("draws a table with its columns, and none of its bars are left", () => {
  const out = html("Итог:\n| Параметр | Значение |\n|---|---:|\n| **ЦП** | 54 °C |\n| `a|b` | 3 \\| 4 |\nПосле");
  expect(out).toContain('<th>Параметр</th><th class="is-right">Значение</th>');
  expect(out).toContain('<td><strong>ЦП</strong></td><td class="is-right">54 °C</td>');
  expect(out).toContain('<td><code>a|b</code></td><td class="is-right">3 | 4</td>');
  expect(out).toContain("<p>После</p>");
  expect(out).not.toContain("---");
});

test("a table still being written is a table from its first row", () => {
  for (const text of ["| Диск | Свободно |", "| Диск | Свободно |\n|--", "| Диск | Свободно |\n|---|---|"]) {
    expect(html(text)).toContain("<th>Диск</th><th>Свободно</th>");
    expect(html(text)).not.toContain("|");
  }
});

test("words with a bar in them stay words", () => {
  expect(html("Выбери: да | нет\nи жми")).toBe('<div class="md"><p>Выбери: да | нет<br/>и жми</p></div>');
});

test("keeps lists inside lists, whatever the indent", () => {
  for (const pad of ["  ", "   ", "    ", "\t"]) {
    expect(html(`1. Диск\n${pad}- C: 40 ГБ\n${pad}- D: 1 ТБ\n2. Память`)).toBe(
      '<div class="md"><ol><li>Диск<ul><li>C: 40 ГБ</li><li>D: 1 ТБ</li></ul></li><li>Память</li></ol></div>',
    );
  }
});

test("a numbered list goes on after words and bullets between its items", () => {
  const out = html("1. Первое\n\nПояснение\n\n2. Второе\n- деталь\n3. Третье");
  expect(out).toContain('<ol start="2"><li>Второе</li></ol>');
  expect(out).toContain('<ol start="3"><li>Третье</li></ol>');
  expect(html("- а\n\n- б")).toBe('<div class="md"><ul><li>а</li><li>б</li></ul></div>');
});

test("tasks, quotes, rules, deep headings and a bold line as a heading", () => {
  expect(html("- [x] готово\n- [ ] нет")).toContain('class="md-task is-done"');
  expect(html("> раз\n> два")).toBe('<div class="md"><blockquote><p>раз<br/>два</p></blockquote></div>');
  expect(html("а\n\n---\n\nб")).toContain("<hr/>");
  expect(html("##### Глубоко")).toContain('<h4 class="md-h4">Глубоко</h4>');
  expect(html("**Диагностика ПК**\n\nвсё хорошо")).toContain('<h3 class="md-h3">Диагностика ПК</h3>');
  expect(html("- **Диск**\n- **Память**: много")).toContain(
    "<li><strong>Диск</strong></li><li><strong>Память</strong>: много</li>",
  );
});

test("code keeps its text, also inside a list and before its end has come", () => {
  expect(html("- так:\n  ```sh\n  npm run app\n  ```\n- иначе")).toContain("<code>npm run app</code></pre>");
  expect(html("```py\nx = 1\n# | a |")).toContain("<code>x = 1\n# | a |</code>");
});

test("bare links, struck out words, italics in bold", () => {
  expect(html("Смотри https://example.com/a.")).toContain('href="https://example.com/a" target="_blank"');
  expect(html("~~было~~ **очень *важно***")).toContain("<del>было</del> <strong>очень <em>важно</em></strong>");
  expect(html("2 * 3 * 4 и snake__case__x")).toContain("2 * 3 * 4 и snake__case__x");
});

test("never makes elements of the tags in a reply", () => {
  expect(html("<img src=x onerror=alert(1)>\n| <script>a</script> |\n|---|")).not.toMatch(/<(img|script)/);
});

test("a table is read aloud by rows", () => {
  expect(stripMarkdownForSpeech("| Что | Как |\n|---|---|\n| Диск | **норма** |\n| Сеть | есть |")).toBe(
    "Диск: норма. Сеть: есть.",
  );
});
