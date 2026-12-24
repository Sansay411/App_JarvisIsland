import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { ClampedNumberInput, ClearableTimeInput, ListTextarea, Row, Switch } from "./controls";

describe("settings controls accessibility", () => {
  it("renders a paired <label htmlFor> and hint aria-describedby for single-control Row", () => {
    const html = renderToStaticMarkup(
      <Row label="Сколько записей хранить" hint="Закреплённые не считаются.">
        {({ id, hintId }) => (
          <ClampedNumberInput id={id} ariaDescribedBy={hintId} min={10} max={1000} value={200} onChange={() => {}} />
        )}
      </Row>,
    );

    const forMatch = html.match(/<label[^>]*class="row-label"[^>]*for="([^"]+)"/);
    const inputIdMatch = html.match(/<input[^>]*id="([^"]+)"/);
    const hintIdMatch = html.match(/<div[^>]*class="row-hint"[^>]*id="([^"]+)"/);
    const describedByMatch = html.match(/<input[^>]*aria-describedby="([^"]+)"/);

    expect(forMatch?.[1]).toBeTruthy();
    expect(inputIdMatch?.[1]).toBe(forMatch?.[1]);
    expect(hintIdMatch?.[1]).toBeTruthy();
    expect(describedByMatch?.[1]).toBe(hintIdMatch?.[1]);
  });

  it("renders a labeled group container without <label> for non-labelable widgets and multi-control groups", () => {
    const switchHtml = renderToStaticMarkup(
      <Row label="Голосовой режим" hint="Включить микрофон">
        <Switch label="Голосовой режим" checked onChange={() => {}} />
      </Row>,
    );
    expect(switchHtml).not.toContain("<label");
    const switchLabelId = switchHtml.match(/<div[^>]*class="row-label"[^>]*id="([^"]+)"/)?.[1];
    const switchHintId = switchHtml.match(/<div[^>]*class="row-hint"[^>]*id="([^"]+)"/)?.[1];
    expect(switchLabelId).toBeTruthy();
    expect(switchHtml).toContain(`role="group"`);
    expect(switchHtml).toContain(`aria-labelledby="${switchLabelId}"`);
    expect(switchHtml).toContain(`aria-describedby="${switchHintId}"`);

    const groupHtml = renderToStaticMarkup(
      <Row label="Запасная модель" group>
        {({ labelId }) => <span data-label={labelId}>group</span>}
      </Row>,
    );
    expect(groupHtml).not.toContain("<label");
    expect(groupHtml).toContain(`role="group"`);
  });

  it("forwards id, ariaLabel, and ariaDescribedBy on ListTextarea, ClampedNumberInput, and ClearableTimeInput", () => {
    const listHtml = renderToStaticMarkup(
      <ListTextarea
        id="roots-id"
        ariaLabel="Папки проектов"
        ariaDescribedBy="roots-hint"
        values={["/a", "/b"]}
        separator={"\n"}
        onChange={() => {}}
      />,
    );
    expect(listHtml).toContain(`id="roots-id"`);
    expect(listHtml).toContain(`aria-label="Папки проектов"`);
    expect(listHtml).toContain(`aria-describedby="roots-hint"`);

    const numHtml = renderToStaticMarkup(
      <ClampedNumberInput
        id="days-id"
        ariaLabel="Сколько дней хранить"
        ariaDescribedBy="days-hint"
        min={0}
        max={365}
        value={30}
        onChange={() => {}}
      />,
    );
    expect(numHtml).toContain(`id="days-id"`);
    expect(numHtml).toContain(`aria-label="Сколько дней хранить"`);
    expect(numHtml).toContain(`aria-describedby="days-hint"`);

    const timeHtml = renderToStaticMarkup(
      <ClearableTimeInput
        id="morning-id"
        ariaLabel="Утренний план"
        ariaDescribedBy="morning-hint"
        value="08:30"
        onChange={() => {}}
      />,
    );
    expect(timeHtml).toContain(`id="morning-id"`);
    expect(timeHtml).toContain(`aria-label="Утренний план"`);
    expect(timeHtml).toContain(`aria-describedby="morning-hint"`);
  });
});
