import { useLayoutEffect, useRef } from 'react';
import type { Translate } from '../../l10n.ts';
import { groupEntries, type Entry } from './versions.ts';
import { Select } from '../../app/Select.tsx';

/** One row of the index: a configuration, a member of a recipe family, or an action such as adding a branch. */
export interface IndexRow {
  key: string;
  label: string;
  current: boolean;
  select: () => void;
  /** Members of a family are indented under it. */
  depth?: 0 | 1;
  action?: boolean;
  /** A family's name above its members; not a configuration of its own. */
  heading?: boolean;
  /** A short mark after the label, such as the root of a recipe family. */
  badge?: string;
  /** An action beside a heading, such as adding a branch to a family. */
  add?: { label: string; title: string; select: () => void };
}

/** The latest revision of each configuration, listed once by name. Older revisions are reached from the history. */
export function latestRows(entries: Entry[]): IndexRow[] {
  return groupEntries(entries).map((group) => {
    const chosen = group.entries.find((entry) => entry.current);
    const latest = group.entries.at(-1)!;
    return {
      key: group.id,
      label: latest.label ?? group.id,
      ...(latest.badge ? { badge: latest.badge } : {}),
      current: !!chosen,
      select: latest.select,
    };
  });
}

/** A plus icon that starts something new; `label` names it for the tooltip and screen readers. */
export function AddButton({ label, disabled, onClick }: { label: string; disabled?: boolean; onClick: () => void }) {
  return (
    <button type="button" className="add-button" title={label} aria-label={label} disabled={disabled} onClick={onClick}>
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path d="M8 3v10M3 8h10" />
      </svg>
    </button>
  );
}

/** Configurations listed by name. Phones use a picker instead of the list. */
export function VersionIndex({
  entries,
  rows: given,
  create,
  disabled = false,
  t,
}: {
  entries?: Entry[];
  rows?: IndexRow[];
  /** A last row that starts a new configuration, for pages without a title row. */
  create?: { label: string; select: () => void };
  disabled?: boolean;
  t: Translate;
}) {
  const rows = given ?? latestRows(entries ?? []);
  const list = useRef<HTMLDivElement>(null);
  const current = rows.find((row) => row.current && !row.action && !row.heading);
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
  if (!rows.length && !create) return null;
  return (
    <>
      <div className="config-list" ref={list}>
        {rows.map((row) =>
          row.heading ? (
            <div key={row.key} className="config-family">
              <span>{row.label}</span>
              {row.add && (
                <button
                  type="button"
                  className="config-family-add"
                  disabled={disabled}
                  title={row.add.title}
                  aria-label={row.add.title}
                  onClick={row.add.select}
                >
                  <svg viewBox="0 0 16 16" aria-hidden="true">
                    <path d="M8 3v10M3 8h10" />
                  </svg>
                </button>
              )}
            </div>
          ) : (
            <button
              type="button"
              key={row.key}
              className={
                [row.depth ? 'config-member' : '', row.action ? 'config-add' : ''].join(' ').trim() || undefined
              }
              disabled={disabled}
              aria-current={row.current && !row.action ? true : undefined}
              onClick={row.select}
            >
              <span>{row.label}</span>
              {row.badge && <span className="config-badge">{row.badge}</span>}
            </button>
          ),
        )}
        {create && (
          <button type="button" className="config-add config-create" disabled={disabled} onClick={create.select}>
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <path d="M8 3v10M3 8h10" />
            </svg>
            <span>{create.label}</span>
          </button>
        )}
      </div>
      <Select
        className="version-picker"
        aria-label={t('configSelect')}
        value={current?.key ?? ''}
        disabled={disabled}
        onChange={(event) => {
          const value = event.target.value;
          if (value === '\u0000new') return create?.select();
          const added = rows.find((row) => row.add && `${row.key}\u0000add` === value);
          if (added) added.add?.select();
          else rows.find((row) => row.key === value)?.select();
        }}
      >
        <option value="" disabled>
          {t('configSelect')}
        </option>
        {create && <option value={'\u0000new'}>{`+ ${create.label}`}</option>}
        {rows.flatMap((row) => [
          <option key={row.key} value={row.key} disabled={row.heading}>
            {(row.depth ? `  ${row.label}` : row.label) + (row.badge ? ` · ${row.badge}` : '')}
          </option>,
          ...(row.add
            ? [
                <option key={`${row.key}\u0000add`} value={`${row.key}\u0000add`}>
                  {`  ${row.add.label}`}
                </option>,
              ]
            : []),
        ])}
      </Select>
    </>
  );
}
