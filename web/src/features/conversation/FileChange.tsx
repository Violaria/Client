import type { EffectReceipt, ToolPreview } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { counted } from './changes.ts';

function lineKind(line: string) {
  if (!line || /^(\+\+\+|---) /.test(line)) return 'diff-file';
  if (line.startsWith('@@')) return 'diff-hunk';
  if (line.startsWith('+')) return 'diff-add';
  if (line.startsWith('-')) return 'diff-remove';
  return undefined;
}

/** How many lines were added and removed. */
export function LineCounts({ added, removed }: { added: number; removed: number }) {
  return (
    <span className="line-counts">
      <span className="diff-add">+{added}</span> <span className="diff-remove">−{removed}</span>
    </span>
  );
}

/** What a change adds and removes, line by line. */
export function FileDiff({ diff, t }: { diff: string; t: Translate }) {
  const lines = diff.split('\n');
  return (
    <pre className="file-diff" aria-label={t('fileDiff')}>
      {lines.map((line, i) => (
        <span className={lineKind(line)} key={i}>
          {line}
          {i < lines.length - 1 ? '\n' : ''}
        </span>
      ))}
    </pre>
  );
}
export function FileChange({ preview, t }: { preview: ToolPreview; t: Translate }) {
  if (preview.kind !== 'fileChange') return null;
  const change = preview.fileChange;
  return (
    <section className="file-change" aria-label={t('fileChange')}>
      <h4>
        <code>{change.path}</code>
        <LineCounts {...counted(change.diff)} />
      </h4>
      <FileDiff diff={change.diff} t={t} />
      <details className="disclosure">
        <summary>SHA-256</summary>
        <p>
          {t('fileBefore')}: <code>{change.beforeVersion}</code>
        </p>
        <p>
          <code>{change.beforeSha256 || '∅'}</code> → <code>{change.afterSha256}</code>
        </p>
        <p>
          {t('previewDigest')}: <code>{preview.digest}</code>
        </p>
      </details>
    </section>
  );
}
export function FileReceipt({ receipt, t }: { receipt: EffectReceipt; t: Translate }) {
  if (receipt.kind !== 'fileChange') return null;
  const change = receipt.fileChange;
  return (
    <section className="file-receipt" aria-label={t('fileReceipt')}>
      <p>
        {t('fileReceipt')} · {t(change.outcome === 'unchanged' ? 'fileUnchanged' : 'fileApplied')}
      </p>
      <p>
        {t('fileAfter')}: <code>{change.afterVersion}</code>
      </p>
      <FileChange preview={change.preview} t={t} />
    </section>
  );
}
