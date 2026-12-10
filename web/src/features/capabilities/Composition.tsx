import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { useCapabilities } from './useCapabilities.ts';
export function Composition({
  api,
  session,
  t,
  report,
}: {
  api: Api;
  session: string;
  t: Translate;
  report: (error: unknown) => void;
}) {
  const c = useCapabilities(api, session, report);
  return (
    <section className="composition-panel" aria-label={t('composition')}>
      <button aria-expanded={c.open} onClick={() => c.setOpen(!c.open)}>
        {t('composition')}
      </button>
      {c.open && (
        <div className="composition-content">
          {!c.data ? (
            <p>{t('loading')}</p>
          ) : Object.keys(c.data.bindings).length === 0 ? (
            <p>{t('compositionEmpty')}</p>
          ) : (
            Object.entries(c.data.bindings).map(([alias, resolved]) => (
              <article className="capability-card" key={alias}>
                <h3>{alias}</h3>
                <dl>
                  <dt>{t('capabilityBinding')}</dt>
                  <dd>
                    {resolved.binding.id}@{resolved.binding.revision}
                  </dd>
                  <dt>{t('composition')}</dt>
                  <dd>
                    {resolved.capability.id}@{resolved.capability.revision}
                  </dd>
                  <dt>{t('capabilityModel')}</dt>
                  <dd>{resolved.binding.model ?? '—'}</dd>
                  <dt>{t('capabilityDriver')}</dt>
                  <dd>
                    {resolved.instance.driver} · {resolved.instance.id}@{resolved.instance.revision}
                  </dd>
                </dl>
                <details>
                  <summary>{t('capabilityParameters')}</summary>
                  <pre>{JSON.stringify(resolved.binding.parameters, null, 2)}</pre>
                </details>
              </article>
            ))
          )}
        </div>
      )}
    </section>
  );
}
