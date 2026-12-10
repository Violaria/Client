import { stateText } from '../../l10n.ts';
import { sourceKey } from './client.ts';
import { useSourceContext } from './useSourceContext.ts';
import type { SourceContextProps } from './useSourceContext.ts';
export function SourceContext(props: SourceContextProps) {
  const { t, context, workspace } = props;
  const { original, setOriginal, read } = useSourceContext(props);
  return (
    <details className="context-measurement">
      <summary>{t('sourceMemoryTitle')}</summary>
      <p>{t('sourceMemoryFrozen', { run: context.runId })}</p>
      {context.recalls.map((r) => (
        <section key={r.memory}>
          <strong>
            {r.memory} · {stateText(t, r.state)}
          </strong>
          {r.reason && <code>{r.reason}</code>}
          <p>
            {t('sourceMemoryWatermarks', {
              source: String(r.sourceWatermark ?? 0),
              index: String(r.indexWatermark ?? 0),
            })}
          </p>
          {r.stages.map((s) => (
            <p key={s.name}>
              {t('sourceMemoryStage', { stage: s.name, state: stateText(t, s.state), reason: s.reason ?? '' })} ·{' '}
              {s.candidateCount}
            </p>
          ))}
          <p>{t('sourceMemoryWithheld', { withheld: String(r.withheld ?? 0), truncated: String(r.truncated) })}</p>
          {r.selections.map((s) => (
            <div key={`${sourceKey(s.citation.source)}:${s.citation.range.start}`}>
              <code>
                {sourceKey(s.citation.source)} · {s.citation.range.start}–{s.citation.range.end}
              </code>
              <button onClick={() => void read({ archive: r.archive, workspaceId: workspace }, s.citation)}>
                {t('sourceMemoryRead')}
              </button>
            </div>
          ))}
        </section>
      ))}
      {context.contributions?.map((c) => (
        <p key={c.grantId}>
          {t('sourceMemoryContribution', { grant: c.grantId, sources: String(c.sources.length), policy: c.disconnect })}
          <code>{c.evidenceDigest}</code>
        </p>
      ))}
      {!!context.contributions?.length && <p>{t('sourceMemoryTransient')}</p>}
      {original && (
        <aside>
          <strong>{t('sourceMemoryOriginal')}</strong>
          {original.evidence ? <pre>{original.evidence.content}</pre> : <p>{t('stateUnavailable')}</p>}
          <button onClick={() => setOriginal(null)}>{t('dismiss')}</button>
        </aside>
      )}
    </details>
  );
}
