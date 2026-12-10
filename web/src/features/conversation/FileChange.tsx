import type { EffectReceipt, ToolPreview } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';

export function FileChange({ preview, t }: { preview: ToolPreview; t: Translate }) {
  if (preview.kind !== 'fileChange') return null;
  const change = preview.fileChange;
  const lines = change.diff.split('\n');
  return (
    <section className="file-change" aria-label={t('fileChange')}>
      <h4>
        {t('fileChange')}: <code>{change.path}</code>
      </h4>
      <pre className="file-diff" aria-label={t('fileDiff')}>
        {lines.map((line, i) => (
          <span
            className={
              line.startsWith('+') && !line.startsWith('+++')
                ? 'diff-add'
                : line.startsWith('-') && !line.startsWith('---')
                  ? 'diff-remove'
                  : undefined
            }
            key={i}
          >
            {line}
            {i < lines.length - 1 ? '\n' : ''}
          </span>
        ))}
      </pre>
      <details>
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
