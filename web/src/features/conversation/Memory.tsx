import type { MemoryContext } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
export function MemoryView({ value, t }: { value: MemoryContext; t: Translate }) {
  return (
    <aside className="context-measurement" aria-label={t('memoryTitle')}>
      <strong>{t('memoryTitle')}</strong>
      <p>{t('memoryFrozen', { time: value.loadedAt, run: value.runId })}</p>
      {value.indexes.map((i) => (
        <details key={i.memory}>
          <summary>
            {t('memoryIndex', {
              alias: i.memory,
              space: `${i.space.id}@${i.space.revision}`,
              revision: String(i.revision),
              bytes: String(i.sourceBytes),
            })}
          </summary>
          {!i.exists && <p>{t('memoryMissing')}</p>}
          {i.truncated && <p>{t('memoryTruncated')}</p>}
          <p>
            {t('memoryProvenance')}: <code>{i.sourceSha256}</code>
          </p>
          <pre>{i.content}</pre>
        </details>
      ))}
    </aside>
  );
}
