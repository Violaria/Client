import type { Translate } from '../../l10n.ts';
import type { ChangedFile } from './changes.ts';
import { FileDiff, LineCounts } from './FileChange.tsx';

/** One line above the composer: how much the Session changed. It opens the list of files. */
export function ChangesBar({ files, t, open }: { files: readonly ChangedFile[]; t: Translate; open: () => void }) {
  if (!files.length) return null;
  const sum = (of: 'added' | 'removed') => files.reduce((total, file) => total + file[of], 0);
  return (
    <button type="button" className="changes-bar" aria-haspopup="dialog" onClick={open}>
      <span>{t('changesCount', { count: files.length })}</span>
      <LineCounts added={sum('added')} removed={sum('removed')} />
    </button>
  );
}

/** The files the Session changed; each opens on its changes. */
export function Changes({ files, t }: { files: readonly ChangedFile[]; t: Translate }) {
  return (
    <div className="changed-files">
      {files.map((file) => (
        <details key={file.path} open={files.length === 1}>
          <summary>
            <code>{file.path}</code>
            <LineCounts added={file.added} removed={file.removed} />
          </summary>
          {file.diffs.map((diff, index) => (
            <FileDiff key={index} diff={diff} t={t} />
          ))}
        </details>
      ))}
    </div>
  );
}
