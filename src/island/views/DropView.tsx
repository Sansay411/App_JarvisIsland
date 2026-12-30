import { useIsland } from "../../store/island";
import { Icon } from "../../ui/Icon";
import "./shelf.css";

/** A file is dragged over the island: drop on the left to work with it
 *  (or onto the shelf), on the right to send it to Telegram «Избранное». */
export function DropView() {
  const toTray = useIsland((s) => s.peekDeck === "tray" && s.hovered);
  const onSend = useIsland((s) => s.dropOnSend);
  return (
    <div className="view view-drop">
      <div className={`drop-zone${onSend ? " is-dim" : ""}`}>
        <Icon name={toTray ? "tray" : "drop"} size={22} />
        <div className="drop-copy">
          <strong>{toTray ? "Отложить на Полку" : "Отпустите здесь"}</strong>
          <span>{toTray ? "Останется на острове" : "Джарвис спросит, что с этим сделать"}</span>
        </div>
      </div>
      <div data-drop-target="telegram" className={`drop-send${onSend ? " is-armed" : ""}`}>
        <Icon name="plane" size={20} />
        <div className="drop-copy">
          <strong>Telegram</strong>
          <span>Избранное</span>
        </div>
      </div>
    </div>
  );
}
