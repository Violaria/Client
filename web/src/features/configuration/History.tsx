import { useState } from 'react';
import type { Translate } from '../../l10n.ts';
import type { ReactNode } from 'react';
import type { Data } from './editor.ts';

/** The saved versions of one configuration, newest first, under the unsaved edits if there are any. */
export function History({
  versions,
  restore,
  inspect,
  edited = false,
  discard,
  close,
  t,
}: {
  versions: readonly Data[];
  inspect?: (value: Data) => ReactNode;
  /** Loads an earlier version into the editor; it takes effect when saved. */
  restore: (version: Data) => void;
  /** The editor holds changes that are not saved. */
  edited?: boolean;
  /** Drops the unsaved changes, returning to the newest saved version. */
  discard?: () => void;
  close: () => void;
  t: Translate;
}) {
  const ordered = versions.toSorted((a, b) => Number(b.revision) - Number(a.revision));
  const [open, setOpen] = useState<number | null>(null);
  return (
    <aside className="config-history" aria-label={t('configVersions')}>
      <header>
        <h3>{t('configVersions')}</h3>
        <button type="button" className="quiet" onClick={close} aria-label={t('historyClose')}>
          ×
        </button>
      </header>
      <ol>
        {edited && (
          <li className="history-unsaved">
            <div className="history-row">
              <span>{t('historyUnsaved')}</span>
            </div>
          </li>
        )}
        {ordered.map((version, i) => {
          const revision = Number(version.revision);
          return (
            <li key={revision} data-revision={revision}>
              <div className="history-row">
                <span>{t('historyVersion', { revision: String(revision) })}</span>
                {i === 0 && <span className="tag good">{t('historyCurrent')}</span>}
                <span className="history-actions">
                  <button type="button" className="quiet" onClick={() => setOpen(open === revision ? null : revision)}>
                    {t(open === revision ? 'historyHide' : 'historyView')}
                  </button>
                  {(i > 0 || (edited && discard)) && (
                    <button
                      type="button"
                      className="history-restore"
                      onClick={() => (i === 0 ? discard?.() : restore(version))}
                    >
                      {t('historyRestore')}
                    </button>
                  )}
                </span>
              </div>
              {open === revision &&
                (inspect ? (
                  inspect(version)
                ) : (
                  <pre className="history-body">
                    {JSON.stringify(
                      Object.fromEntries(Object.entries(version).filter(([key]) => key !== 'revision')),
                      null,
                      2,
                    )}
                  </pre>
                ))}
            </li>
          );
        })}
      </ol>
    </aside>
  );
}
