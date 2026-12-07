import { Tooltip } from "../../components/Tooltip";
import { useEffect, useId, useRef, useState } from "react";
import { Icon } from "../../components/Icon";
import { MAX_PAGES } from "./model";
import { S } from "./strings";
import type { DeckEditor } from "./useDeckEditor";
import styles from "./PageTabs.module.css";

function PageMenu({ ed, pageId, onRename, onClose }: { ed: DeckEditor; pageId: string; onRename: () => void; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;
  const i = ed.draft.findIndex((p) => p.id === pageId);
  const items = [
    { label: S.rename, run: onRename, disabled: false },
    { label: S.moveLeft, run: () => ed.shiftPage(pageId, -1), disabled: i <= 0 },
    { label: S.moveRight, run: () => ed.shiftPage(pageId, 1), disabled: i === ed.draft.length - 1 },
    { label: S.deletePage, run: () => ed.deletePage(pageId), disabled: ed.draft.length <= 1, danger: true },
  ];
  useEffect(() => {
    ref.current?.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
    const away = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) closeRef.current();
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, []);
  return (
    <div
      ref={ref}
      role="menu"
      aria-label={S.pageMenu}
      className={styles.menu}
      onKeyDown={(e) => {
        const els = [...(ref.current?.querySelectorAll<HTMLElement>("button:not(:disabled)") ?? [])];
        const at = els.indexOf(document.activeElement as HTMLElement);
        if (e.key === "Escape" || e.key === "Tab") {
          e.preventDefault();
          onClose();
        }
        else if (e.key === "ArrowDown") {
          e.preventDefault();
          els[(at + 1) % els.length]?.focus();
        }
        else if (e.key === "ArrowUp") {
          e.preventDefault();
          els[(at - 1 + els.length) % els.length]?.focus();
        }
      }}
    >
      {items.map((it) => (
        <button
          key={it.label}
          type="button"
          role="menuitem"
          disabled={it.disabled}
          className={`${styles.item} ${it.danger ? styles.danger : ""}`}
          onClick={() => {
            onClose();
            it.run();
          }}
        >
          {it.label}
        </button>
      ))}
    </div>
  );
}

/** The page tabs (design/components/desktop/tabs.md): select, rename, reorder, delete, add; nothing is sent until Save. */
export function PageTabs({ ed }: { ed: DeckEditor }) {
  const [menu, setMenu] = useState<string | null>(null);
  const [text, setText] = useState("");
  const tabs = useRef<(HTMLButtonElement | null)[]>([]);
  const menuBtn = useRef<HTMLButtonElement>(null);
  const idBase = useId();
  const current = ed.page?.id;
  const full = ed.draft.length >= MAX_PAGES;

  useEffect(() => {
    if (ed.renamePageId) setText(ed.draft.find((p) => p.id === ed.renamePageId)?.name ?? "");
    // eslint-disable-next-line react-hooks/exhaustive-deps -- start the field from the name when renaming begins
  }, [ed.renamePageId]);

  const commit = () => {
    const id = ed.renamePageId;
    if (id && text.trim()) ed.renamePage(id, text.trim());
    ed.setRenamePageId(null);
  };
  const go = (to: number) => {
    const i = (to + ed.draft.length) % ed.draft.length;
    ed.setPageId(ed.draft[i]!.id);
    ed.select(null);
    tabs.current[i]?.focus();
  };

  return (
    <div className={styles.row}>
      <div role="tablist" aria-label={S.title} className={styles.tabs}>
        {ed.draft.map((p, i) =>
          ed.renamePageId === p.id ? (
            <input
              key={p.id}
              autoFocus
              className={`input ${styles.rename}`}
              aria-label={S.rename}
              value={text}
              onChange={(e) => setText(e.target.value)}
              onBlur={commit}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  commit();
                }
                else if (e.key === "Escape") {
                  e.preventDefault();
                  ed.setRenamePageId(null);
                }
              }}
            />
          ) : (
            <button
              key={p.id}
              ref={(el) => {
                tabs.current[i] = el;
              }}
              id={`${idBase}-${p.id}`}
              type="button"
              role="tab"
              aria-selected={p.id === current}
              tabIndex={p.id === current ? 0 : -1}
              className={`${styles.tab} ${p.id === current ? styles.tabOn : ""}`}
              onClick={() => {
                ed.setPageId(p.id);
                ed.select(null);
              }}
              onDoubleClick={() => ed.setRenamePageId(p.id)}
              onContextMenu={(e) => {
                e.preventDefault();
                setMenu(p.id);
              }}
              onKeyDown={(e) => {
                if (e.key === "ArrowRight") {
                  e.preventDefault();
                  go(i + 1);
                }
                else if (e.key === "ArrowLeft") {
                  e.preventDefault();
                  go(i - 1);
                }
                else if (e.key === "Home") {
                  e.preventDefault();
                  go(0);
                }
                else if (e.key === "End") {
                  e.preventDefault();
                  go(ed.draft.length - 1);
                }
                else if (e.key === "F2") {
                  e.preventDefault();
                  ed.setRenamePageId(p.id);
                }
              }}
            >
              {p.name}
            </button>
          ),
        )}
      </div>
      <Tooltip text={full ? S.pageLimit : S.addPage}>
        <button
          type="button"
          className={styles.iconBtn}
          aria-label={S.addPage}
          aria-disabled={full ? true : undefined}
          onClick={() => !full && ed.addPage()}
        >
          <Icon name="plus" size={16} />
        </button>
      </Tooltip>
      <div className={styles.menuWrap}>
        <Tooltip text={menu === null ? S.pageMenu : undefined}>
          <button
            ref={menuBtn}
            type="button"
            className={`${styles.iconBtn} ${styles.options}`}
            aria-label={S.pageMenu}
            aria-haspopup="menu"
            aria-expanded={menu !== null}
            onClick={() => current && setMenu(menu ? null : current)}
          >
            <Icon name="cog" size={16} />
          </button>
        </Tooltip>
        {menu ? (
          <PageMenu
            ed={ed}
            pageId={menu}
            onRename={() => ed.setRenamePageId(menu)}
            onClose={() => {
              setMenu(null);
              menuBtn.current?.focus();
            }}
          />
        ) : null}
      </div>
    </div>
  );
}
