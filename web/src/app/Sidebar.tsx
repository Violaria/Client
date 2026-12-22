import { useId, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import type { Translate } from '../l10n.ts';
import { Select } from './Select.tsx';

/** Something a sidebar opens. */
export interface SidebarItem {
  key: string;
  label: string;
  /** A short mark after the label, such as an instance's driver. */
  badge?: string;
  /** A picture before the label, such as a Recipe's avatar. */
  lead?: ReactNode;
  current: boolean;
  select: () => void;
}
/** Starts something new. */
export interface SidebarAdd {
  label: string;
  disabled?: boolean;
  select: () => void;
}
/** Items under a name of their own. The name folds and unfolds them; what is added joins them. */
export interface SidebarGroup {
  key: string;
  label: string;
  badge?: string;
  lead?: ReactNode;
  items: SidebarItem[];
  add?: SidebarAdd;
}
export type SidebarRow = SidebarItem | SidebarGroup;

/** Whether the list is put away beside the page. */
const FOLDED = 'armillary.sidebarFolded';

const isGroup = (row: SidebarRow): row is SidebarGroup => 'items' in row;

function Icon({ path }: { path: string }) {
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d={path} />
    </svg>
  );
}
const PLUS = 'M8 3v10M3 8h10';
const PANEL = 'M2.5 3.5h11v9h-11z M6.5 3.5v9';
const REFRESH = 'M13.2 6.6A5.4 5.4 0 1 0 13 10M13.4 2.8v3.9H9.5';

function IconButton({ path, label, disabled, select }: SidebarAdd & { path: string }) {
  return (
    <button
      type="button"
      className="side-index-icon"
      title={label}
      aria-label={label}
      disabled={disabled}
      onClick={select}
    >
      <Icon path={path} />
    </button>
  );
}
function Label({ label, badge, lead }: { label: string; badge?: string; lead?: ReactNode }) {
  return (
    <>
      {lead}
      <span className="side-index-label">{label}</span>
      {badge && <span className="side-index-badge">{badge}</span>}
    </>
  );
}

/**
 * The index beside a page's detail: what can be opened, by name, in groups where things belong together. Groups start
 * folded, but for that of the item the page shows. Phones use a picker instead of the list.
 */
export function Sidebar({
  t,
  title,
  picker,
  add,
  refresh,
  rows,
  disabled = false,
  children,
}: {
  t: Translate;
  /** Left out where the page is named above it. */
  title?: string | undefined;
  /** Chooses which kind of thing the sidebar lists. */
  picker?: ReactNode;
  add?: SidebarAdd;
  refresh?: () => void;
  rows: SidebarRow[];
  disabled?: boolean;
  /** Follows the list. */
  children?: ReactNode;
}) {
  const id = useId();
  const list = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [folded, setFolded] = useState(() => localStorage.getItem(FOLDED) === 'true');
  const fold = (value: boolean) => {
    localStorage.setItem(FOLDED, String(value));
    setFolded(value);
  };
  const items = rows.flatMap((row) => (isGroup(row) ? row.items : [row]));
  const current = items.find((item) => item.current);
  const home = rows.find((row) => isGroup(row) && row.items.some((item) => item.current));
  const unfold = (key: string) => setOpen((was) => new Set(was).add(key));
  const toggle = (key: string) =>
    setOpen((was) => {
      const next = new Set(was);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  // What the page shows is always in sight in the list.
  useLayoutEffect(() => {
    if (home) unfold(home.key);
  }, [home?.key, current?.key]);
  useLayoutEffect(() => {
    const index = list.current;
    const row = index?.querySelector<HTMLButtonElement>('button[aria-current]');
    if (!index || !row) return;
    function reveal() {
      if (!index || !row || !index.clientHeight) return;
      const bounds = index.getBoundingClientRect();
      const item = row.getBoundingClientRect();
      if (item.top < bounds.top) index.scrollTop += item.top - bounds.top;
      else if (item.bottom > bounds.bottom) index.scrollTop += item.bottom - bounds.bottom;
    }
    reveal();
    const observer = new ResizeObserver(reveal);
    observer.observe(index);
    return () => observer.disconnect();
  }, [current?.key]);
  const entry = (item: SidebarItem, member = false) => (
    <button
      type="button"
      key={item.key}
      className={member ? 'side-index-item side-index-member' : 'side-index-item'}
      disabled={disabled}
      aria-current={item.current || undefined}
      onClick={item.select}
    >
      <Label {...item} />
    </button>
  );
  // The closed picker shows only the chosen option, so a member names its group too.
  const option = (item: SidebarItem, group?: string) => (
    <option key={item.key} value={item.key}>
      {[group, item.label, item.badge].filter(Boolean).join(' · ')}
    </option>
  );
  return (
    <aside className={folded && (title || picker) ? 'side-index folded' : 'side-index'}>
      {!title && !picker && add && (
        <button type="button" className="side-index-add" disabled={disabled || add.disabled} onClick={add.select}>
          <Icon path={PLUS} />
          {add.label}
        </button>
      )}
      {(title || picker) && (
        <div className="side-index-head">
          {title ? <h1>{title}</h1> : picker}
          {refresh && <IconButton path={REFRESH} label={t('refresh')} select={refresh} />}
          {add && <IconButton path={PLUS} {...add} disabled={disabled || add.disabled} />}
          <span className="side-index-hide">
            <IconButton path={PANEL} label={t(folded ? 'sidebarUnfold' : 'sidebarFold')} select={() => fold(!folded)} />
          </span>
        </div>
      )}
      {title && picker}
      {rows.length > 0 && (
        <>
          <div className="side-index-list" ref={list}>
            {rows.map((row, index) =>
              isGroup(row) ? (
                <div key={row.key} className="side-index-group">
                  <div className="side-index-group-head" data-current={row === home || undefined}>
                    <button
                      type="button"
                      className="side-index-fold"
                      aria-expanded={open.has(row.key)}
                      aria-controls={`${id}-${index}`}
                      onClick={() => toggle(row.key)}
                    >
                      <Label {...row} />
                      <Icon path="M4.5 6.5 8 10l3.5-3.5" />
                    </button>
                    {row.add && (
                      <IconButton
                        path={PLUS}
                        {...row.add}
                        disabled={disabled || row.add.disabled}
                        select={() => {
                          unfold(row.key);
                          row.add!.select();
                        }}
                      />
                    )}
                  </div>
                  <div className="side-index-members" id={`${id}-${index}`} hidden={!open.has(row.key)}>
                    {row.items.map((item) => entry(item, true))}
                  </div>
                </div>
              ) : (
                entry(row)
              ),
            )}
          </div>
          <Select
            className="side-index-picker"
            aria-label={t('configSelect')}
            value={current?.key ?? ''}
            disabled={disabled}
            onChange={(event) => {
              const value = event.target.value;
              const adds = rows.find((row) => isGroup(row) && `${row.key}\u0000add` === value);
              if (adds && isGroup(adds)) adds.add?.select();
              else items.find((item) => item.key === value)?.select();
            }}
          >
            {!current && (
              <option value="" disabled>
                {t('valueNone')}
              </option>
            )}
            {rows.map((row) =>
              isGroup(row) ? (
                <optgroup key={row.key} label={row.badge ? `${row.label} · ${row.badge}` : row.label}>
                  {row.items.map((item) => option(item, row.label))}
                  {row.add && <option value={`${row.key}\u0000add`}>{`+ ${row.add.label}`}</option>}
                </optgroup>
              ) : (
                option(row)
              ),
            )}
          </Select>
        </>
      )}
      {children}
    </aside>
  );
}
