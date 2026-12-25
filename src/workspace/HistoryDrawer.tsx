import { Fragment, useEffect, useRef, useState } from "react";
import { useAgent } from "../store/agent";
import { WsIcon } from "./WorkspaceIcons";

const HL_START = "\x1e";
const HL_END = "\x1f";

function HighlightedSnippet({ text }: { text: string }) {
  if (!text.includes(HL_START)) {
    return <>{text}</>;
  }
  const parts: Array<{ text: string; hit: boolean }> = [];
  let rest = text;
  while (rest.length > 0) {
    const start = rest.indexOf(HL_START);
    if (start === -1) {
      parts.push({ text: rest, hit: false });
      break;
    }
    if (start > 0) {
      parts.push({ text: rest.slice(0, start), hit: false });
    }
    const afterStart = rest.slice(start + 1);
    const end = afterStart.indexOf(HL_END);
    if (end === -1) {
      parts.push({ text: afterStart, hit: true });
      break;
    }
    parts.push({ text: afterStart.slice(0, end), hit: true });
    rest = afterStart.slice(end + 1);
  }
  return (
    <>
      {parts.map((p, idx) =>
        p.hit ? (
          <mark key={idx} className="ws-history-hl">
            {p.text}
          </mark>
        ) : (
          <Fragment key={idx}>{p.text}</Fragment>
        ),
      )}
    </>
  );
}

function formatUpdatedAt(iso: string): string {
  const ts = Date.parse(iso);
  if (Number.isNaN(ts)) return "";
  const now = new Date();
  const diffMs = now.getTime() - ts;
  if (diffMs < 60_000) return "сейчас";
  if (diffMs < 3_600_000) return `${Math.max(1, Math.floor(diffMs / 60_000))} мин`;
  const d = new Date(ts);
  const sameDay =
    d.getFullYear() === now.getFullYear() &&
    d.getMonth() === now.getMonth() &&
    d.getDate() === now.getDate();
  if (sameDay) {
    return d.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
  }
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (
    d.getFullYear() === yesterday.getFullYear() &&
    d.getMonth() === yesterday.getMonth() &&
    d.getDate() === yesterday.getDate()
  ) {
    return "вчера";
  }
  return d.toLocaleDateString("ru-RU", { day: "numeric", month: "short" });
}

export function HistoryDrawer() {
  const open = useAgent((s) => s.historyOpen);
  const setOpen = useAgent((s) => s.setHistoryOpen);
  const activeId = useAgent((s) => s.activeConversationId);
  const activeTurn = useAgent((s) => s.activeTurn);
  const conversations = useAgent((s) => s.conversations);
  const loading = useAgent((s) => s.conversationsLoading);
  const searchResults = useAgent((s) => s.searchResults);
  const searchLoading = useAgent((s) => s.searchLoading);
  const searchConversations = useAgent((s) => s.searchConversations);
  const switchConversation = useAgent((s) => s.switchConversation);
  const renameConversation = useAgent((s) => s.renameConversation);
  const deleteConversation = useAgent((s) => s.deleteConversation);
  const exportConversation = useAgent((s) => s.exportConversation);

  const [query, setQuery] = useState("");
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editTitle, setEditTitle] = useState("");
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [exportedId, setExportedId] = useState<string | null>(null);

  const searchRef = useRef<HTMLInputElement>(null);
  const renameRef = useRef<HTMLInputElement>(null);
  const debounceRef = useRef<number | undefined>(undefined);

  useEffect(() => {
    if (!open) {
      setQuery("");
      setEditingId(null);
      setConfirmDeleteId(null);
      window.clearTimeout(debounceRef.current);
      return;
    }
    const id = window.requestAnimationFrame(() => searchRef.current?.focus());
    return () => window.cancelAnimationFrame(id);
  }, [open]);

  useEffect(() => {
    if (editingId) {
      const id = window.requestAnimationFrame(() => {
        renameRef.current?.focus();
        renameRef.current?.select();
      });
      return () => window.cancelAnimationFrame(id);
    }
  }, [editingId]);

  // Debounced FTS5 search
  useEffect(() => {
    if (!open) return;
    window.clearTimeout(debounceRef.current);
    const trimmed = query.trim();
    if (!trimmed) {
      void searchConversations("");
      return;
    }
    debounceRef.current = window.setTimeout(() => {
      void searchConversations(query);
    }, 180);
    return () => window.clearTimeout(debounceRef.current);
  }, [open, query, searchConversations]);

  // Capture-phase Escape closes inline edit/confirm first, then the drawer,
  // without ever collapsing the parent WorkspaceView window.
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (editingId) {
        setEditingId(null);
      } else if (confirmDeleteId) {
        setConfirmDeleteId(null);
      } else {
        setOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [open, editingId, confirmDeleteId, setOpen]);

  if (!open) return null;

  const isSearching = query.trim().length > 0;
  const busy = !!activeTurn;

  const startRename = (id: string, currentTitle: string) => {
    setConfirmDeleteId(null);
    setEditingId(id);
    setEditTitle(currentTitle || "Новый разговор");
  };

  const commitRename = async () => {
    if (!editingId) return;
    const id = editingId;
    const next = editTitle.trim();
    setEditingId(null);
    if (next) {
      try {
        await renameConversation(id, next);
      } catch {
        /* ignored */
      }
    }
  };

  const handleExport = async (id: string) => {
    try {
      const md = await exportConversation(id);
      await navigator.clipboard.writeText(md);
      setExportedId(id);
      window.setTimeout(() => {
        setExportedId((cur) => (cur === id ? null : cur));
      }, 1600);
    } catch {
      /* ignore clipboard restrictions */
    }
  };

  const handleDelete = async (id: string) => {
    setConfirmDeleteId(null);
    try {
      await deleteConversation(id);
    } catch {
      /* ignored */
    }
  };

  return (
    <div
      className="ws-history-backdrop"
      role="presentation"
      onClick={(e) => {
        if (e.target === e.currentTarget) setOpen(false);
      }}
    >
      <aside
        className="ws-history-drawer"
        role="dialog"
        aria-label="История разговоров"
        aria-modal="false"
      >
        <div className="ws-history-head">
          <div className="ws-history-head-title">
            <span>История</span>
            {conversations.length > 0 && (
              <span className="ws-history-count">{conversations.length}</span>
            )}
          </div>
          <button
            type="button"
            className="icon-btn ws-history-close"
            onClick={() => setOpen(false)}
            aria-label="Закрыть историю"
            title="Закрыть (Esc)"
          >
            <WsIcon name="close" size={14} />
          </button>
        </div>

        <div className="ws-history-search-wrap">
          <WsIcon name="search" size={13} className="ws-history-search-icon" />
          <input
            ref={searchRef}
            type="text"
            className="ws-history-search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Поиск по сообщениям…"
            aria-label="Поиск по истории разговоров"
            spellCheck={false}
          />
          {query.length > 0 && (
            <button
              type="button"
              className="ws-history-search-clear"
              onClick={() => {
                setQuery("");
                searchRef.current?.focus();
              }}
              aria-label="Очистить поиск"
            >
              <WsIcon name="close" size={12} />
            </button>
          )}
        </div>

        {busy && (
          <div className="ws-history-busy-note">
            Дождитесь окончания текущей задачи, чтобы переключить разговор
          </div>
        )}

        <div className="ws-history-list scroll">
          {isSearching ? (
            searchLoading ? (
              <div className="ws-history-empty">Ищу…</div>
            ) : searchResults.length === 0 ? (
              <div className="ws-history-empty">Ничего не найдено</div>
            ) : (
              searchResults.map((hit) => {
                const isActive = hit.conversationId === activeId;
                return (
                  <button
                    key={hit.conversationId}
                    type="button"
                    className={`ws-history-item is-hit${isActive ? " is-active" : ""}`}
                    disabled={busy}
                    onClick={() => void switchConversation(hit.conversationId)}
                  >
                    <div className="ws-history-item-top">
                      <span className="ws-history-item-title">
                        {isActive && <span className="ws-history-active-dot" aria-hidden="true" />}
                        <span className="ws-history-item-title-text">{hit.title || "Новый разговор"}</span>
                      </span>
                      <span className="ws-history-item-meta">
                        {hit.matchCount > 1 && (
                          <span className="ws-history-hit-count">{hit.matchCount}</span>
                        )}
                        <span className="ws-history-item-time">{formatUpdatedAt(hit.updatedAt)}</span>
                      </span>
                    </div>
                    <div className="ws-history-item-snippet">
                      <HighlightedSnippet text={hit.snippet} />
                    </div>
                  </button>
                );
              })
            )
          ) : loading && conversations.length === 0 ? (
            <div className="ws-history-empty">Загружаю историю…</div>
          ) : conversations.length === 0 ? (
            <div className="ws-history-empty">История разговоров пуста</div>
          ) : (
            conversations.map((conv) => {
              const isActive = conv.id === activeId;
              const isEditing = editingId === conv.id;
              const isConfirming = confirmDeleteId === conv.id;
              const isExported = exportedId === conv.id;
              const titleText = conv.title || "Новый разговор";

              if (isEditing) {
                return (
                  <div key={conv.id} className={`ws-history-item is-editing${isActive ? " is-active" : ""}`}>
                    <input
                      ref={renameRef}
                      type="text"
                      className="ws-history-rename-input"
                      value={editTitle}
                      onChange={(e) => setEditTitle(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.preventDefault();
                          void commitRename();
                        }
                      }}
                      aria-label="Новое название разговора"
                      maxLength={120}
                    />
                    <div className="ws-history-edit-actions">
                      <button
                        type="button"
                        className="ws-history-mini-btn is-primary"
                        onClick={() => void commitRename()}
                        aria-label="Сохранить название"
                      >
                        <WsIcon name="check" size={12} />
                      </button>
                      <button
                        type="button"
                        className="ws-history-mini-btn"
                        onClick={() => setEditingId(null)}
                        aria-label="Отменить переименование"
                      >
                        <WsIcon name="close" size={12} />
                      </button>
                    </div>
                  </div>
                );
              }

              if (isConfirming) {
                return (
                  <div key={conv.id} className={`ws-history-item is-confirming${isActive ? " is-active" : ""}`}>
                    <div className="ws-history-confirm-text">
                      Удалить «{titleText}»?
                    </div>
                    <div className="ws-history-confirm-actions">
                      <button
                        type="button"
                        className="ws-history-confirm-btn is-danger"
                        disabled={isActive && busy}
                        onClick={() => void handleDelete(conv.id)}
                      >
                        Удалить
                      </button>
                      <button
                        type="button"
                        className="ws-history-confirm-btn"
                        onClick={() => setConfirmDeleteId(null)}
                      >
                        Отмена
                      </button>
                    </div>
                  </div>
                );
              }

              return (
                <div
                  key={conv.id}
                  className={`ws-history-item${isActive ? " is-active" : ""}${busy ? " is-disabled" : ""}`}
                >
                  <button
                    type="button"
                    className="ws-history-item-main"
                    disabled={busy}
                    onClick={() => {
                      if (isActive) {
                        setOpen(false);
                      } else {
                        void switchConversation(conv.id);
                      }
                    }}
                  >
                    <div className="ws-history-item-top">
                      <span className="ws-history-item-title">
                        {isActive && <span className="ws-history-active-dot" aria-hidden="true" />}
                        <span className="ws-history-item-title-text">{titleText}</span>
                      </span>
                      <span className="ws-history-item-time">{formatUpdatedAt(conv.updatedAt)}</span>
                    </div>
                    {conv.preview && (
                      <div className="ws-history-item-preview">{conv.preview}</div>
                    )}
                  </button>

                  <div className="ws-history-item-actions">
                    <button
                      type="button"
                      className={`ws-history-act-btn${isExported ? " is-copied" : ""}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        void handleExport(conv.id);
                      }}
                      title={isExported ? "Скопировано в буфер" : "Копировать Markdown"}
                      aria-label="Экспортировать разговор в Markdown"
                    >
                      <WsIcon name={isExported ? "check" : "export"} size={12} />
                    </button>
                    <button
                      type="button"
                      className="ws-history-act-btn"
                      onClick={(e) => {
                        e.stopPropagation();
                        startRename(conv.id, conv.title);
                      }}
                      title="Переименовать"
                      aria-label="Переименовать разговор"
                    >
                      <WsIcon name="edit" size={12} />
                    </button>
                    <button
                      type="button"
                      className="ws-history-act-btn is-danger"
                      disabled={isActive && busy}
                      onClick={(e) => {
                        e.stopPropagation();
                        setEditingId(null);
                        setConfirmDeleteId(conv.id);
                      }}
                      title={isActive && busy ? "Дождитесь окончания текущей задачи" : "Удалить разговор"}
                      aria-label="Удалить разговор"
                    >
                      <WsIcon name="trash" size={12} />
                    </button>
                  </div>
                </div>
              );
            })
          )}
        </div>
      </aside>
    </div>
  );
}
