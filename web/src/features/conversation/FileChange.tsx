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
  if (preview.Kind !== 'FileChange') return null;
  const change = preview.FileChange;
  return (
    <section className="file-change" aria-label={t('fileChange')}>
      <h4>
        <code>{change.Path}</code>
        <LineCounts {...counted(change.Diff)} />
      </h4>
      <FileDiff diff={change.Diff} t={t} />
      <details className="disclosure">
        <summary>SHA-256</summary>
        <p>
          {t('fileBefore')}: <code>{change.BeforeVersion}</code>
        </p>
        <p>
          <code>{change.BeforeSha256 || '∅'}</code> → <code>{change.AfterSha256}</code>
        </p>
        <p>
          {t('previewDigest')}: <code>{preview.Digest}</code>
        </p>
      </details>
    </section>
  );
}
export function FileReceipt({ receipt, t }: { receipt: EffectReceipt; t: Translate }) {
  if (receipt.Kind !== 'FileChange') return null;
  const change = receipt.FileChange;
  return (
    <section className="file-receipt" aria-label={t('fileReceipt')}>
      <p>
        {t('fileReceipt')} · {t(change.Outcome === 'Unchanged' ? 'fileUnchanged' : 'fileApplied')}
      </p>
      <p>
        {t('fileAfter')}: <code>{change.AfterVersion}</code>
      </p>
      <FileChange preview={change.Preview} t={t} />
    </section>
  );
}

/** The files one patch changes, each with its own lines, approved together. */
export function PatchChange({ preview, t }: { preview: ToolPreview; t: Translate }) {
  if (preview.Kind !== 'Patch') return null;
  const sections = splitDiff(preview.Patch.Diff);
  return (
    <section className="file-change patch-change" aria-label={t('fileChange')}>
      {preview.Patch.Changes.map((change, index) => {
        const diff = sections.get(change.Path) ?? '';
        return (
          <div key={`${change.Path}:${index}`} className="patch-file">
            <h4>
              <code>{change.MoveTo ? `${change.Path} → ${change.MoveTo}` : change.Path}</code>
              {change.Operation === 'Delete' ? (
                <span className="diff-remove">{t('patchDeleted')}</span>
              ) : (
                <LineCounts {...counted(diff)} />
              )}
            </h4>
            {diff && <FileDiff diff={diff} t={t} />}
          </div>
        );
      })}
    </section>
  );
}

/** The sections of a combined diff by the path each starts with. */
function splitDiff(diff: string) {
  const sections = new Map<string, string>();
  let path = '';
  let lines: string[] = [];
  const flush = () => {
    if (path) sections.set(path, lines.join('\n'));
  };
  for (const line of diff.split('\n')) {
    const start = /^--- (?:a\/)?(.+)$/.exec(line);
    if (start && start[1] !== '/dev/null') {
      flush();
      path = start[1]!;
      lines = [];
    }
    lines.push(line);
  }
  flush();
  return sections;
}
