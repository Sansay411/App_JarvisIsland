// Startup or post-save global shortcut conflict card on the island.
// Follows the UpdateCard pattern: dismissible with «Позже», or jump straight
// to Settings → Основное → Сочетания клавиш in one click.

import { Icon } from "../../ui/Icon";
import { useShortcuts } from "../../store/shortcuts";

export function ShortcutConflictCard() {
  const problems = useShortcuts((s) => s.problems);
  const dismiss = useShortcuts((s) => s.dismiss);
  const openSettings = useShortcuts((s) => s.openSettings);

  if (problems.length === 0) return null;

  const first = problems[0]!;
  const title =
    problems.length === 1
      ? first.shortcut
        ? `${first.shortcut} занято`
        : `Конфликт · ${first.label}`
      : `Конфликт клавиш (${problems.length})`;
  const subtitle =
    problems.length === 1
      ? first.label
      : problems.map((p) => p.shortcut || p.label).join(", ");
  const fullDetail = problems.map((p) => `${p.label}: ${p.reason}`).join(" · ");

  return (
    <div className="view view-hello view-shortcut-conflict" role="status">
      <div className="hello-main">
        <div className="shortcut-conflict-badge" aria-hidden="true">
          <Icon name="alert" size={20} />
        </div>
        <div className="hello-text">
          <span className="hello-title" title={fullDetail}>
            {title}
          </span>
          <span className="hello-sub" title={fullDetail}>
            {subtitle}
          </span>
        </div>
        <div className="hello-parts">
          <button type="button" className="hello-btn" onClick={dismiss}>
            Позже
          </button>
          <button type="button" className="hello-btn is-primary" onClick={() => void openSettings()}>
            <Icon name="settings" size={13} />
            Настройки
          </button>
        </div>
      </div>
    </div>
  );
}
