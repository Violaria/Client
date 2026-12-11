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
      <p>{t('sourceMemoryFrozen', { Run: context.RunId })}</p>
      {context.Recalls.map((r) => (
        <section key={r.Memory}>
          <strong>
            {r.Memory} · {stateText(t, r.State)}
          </strong>
          {r.Reason && <code>{r.Reason}</code>}
          <p>
            {t('sourceMemoryWatermarks', {
              Source: String(r.SourceWatermark ?? 0),
              Index: String(r.IndexWatermark ?? 0),
            })}
          </p>
          {r.Stages.map((s) => (
            <p key={s.Name}>
              {t('sourceMemoryStage', { Stage: s.Name, State: stateText(t, s.State), Reason: s.Reason ?? '' })} ·{' '}
              {s.CandidateCount}
            </p>
          ))}
          <p>{t('sourceMemoryWithheld', { Withheld: String(r.Withheld ?? 0), Truncated: String(r.Truncated) })}</p>
          {r.Selections.map((s) => (
            <div key={`${sourceKey(s.Citation.Source)}:${s.Citation.Range.Start}`}>
              <code>
                {sourceKey(s.Citation.Source)} · {s.Citation.Range.Start}–{s.Citation.Range.End}
              </code>
              <button onClick={() => void read({ Archive: r.Archive, WorkspaceId: workspace }, s.Citation)}>
                {t('sourceMemoryRead')}
              </button>
            </div>
          ))}
        </section>
      ))}
      {context.Contributions?.map((c) => (
        <p key={c.GrantId}>
          {t('sourceMemoryContribution', { Grant: c.GrantId, Sources: String(c.Sources.length), Policy: c.Disconnect })}
          <code>{c.EvidenceDigest}</code>
        </p>
      ))}
      {!!context.Contributions?.length && <p>{t('sourceMemoryTransient')}</p>}
      {original && (
        <aside>
          <strong>{t('sourceMemoryOriginal')}</strong>
          {original.Evidence ? <pre>{original.Evidence.Content}</pre> : <p>{t('stateUnavailable')}</p>}
          <button onClick={() => setOriginal(null)}>{t('dismiss')}</button>
        </aside>
      )}
    </details>
  );
}
