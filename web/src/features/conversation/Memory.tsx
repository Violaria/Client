import type { MemoryContext } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
export function MemoryView({ value, t }: { value: MemoryContext; t: Translate }) {
  return (
    <aside className="context-measurement" aria-label={t('memoryTitle')}>
      <strong>{t('memoryTitle')}</strong>
      <p>{t('memoryFrozen', { Time: value.LoadedAt, Run: value.RunId })}</p>
      {value.Indexes.map((i) => (
        <details key={i.Memory}>
          <summary>
            {t('memoryIndex', {
              Alias: i.Memory,
              Space: `${i.Space.Id}@${i.Space.Revision}`,
              Revision: String(i.Revision),
              Bytes: String(i.SourceBytes),
            })}
          </summary>
          {!i.Exists && <p>{t('memoryMissing')}</p>}
          {i.Truncated && <p>{t('memoryTruncated')}</p>}
          <p>
            {t('memoryProvenance')}: <code>{i.SourceSha256}</code>
          </p>
          <pre>{i.Content}</pre>
        </details>
      ))}
    </aside>
  );
}
