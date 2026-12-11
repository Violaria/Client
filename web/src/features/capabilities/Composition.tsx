import { instanceText } from '../configuration/instanceName.ts';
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
          ) : Object.keys(c.data.Bindings).length === 0 ? (
            <p>{t('compositionEmpty')}</p>
          ) : (
            Object.entries(c.data.Bindings).map(([alias, resolved]) => (
              <article className="capability-card" key={alias}>
                <h3>{alias}</h3>
                <dl>
                  <dt>{t('capabilityBinding')}</dt>
                  <dd>
                    {resolved.Binding.Id}@{resolved.Binding.Revision}
                  </dd>
                  <dt>{t('composition')}</dt>
                  <dd>
                    {resolved.Capability.Id}@{resolved.Capability.Revision}
                  </dd>
                  <dt>{t('capabilityModel')}</dt>
                  <dd>{resolved.Binding.Model ?? '—'}</dd>
                  <dt>{t('capabilityDriver')}</dt>
                  <dd>
                    <span title={`${resolved.Instance.Id}@${resolved.Instance.Revision}`}>
                      {instanceText(resolved.Instance.Id, [resolved.Instance])}
                    </span>
                  </dd>
                </dl>
                <details>
                  <summary>{t('capabilityParameters')}</summary>
                  <pre>{JSON.stringify(resolved.Binding.Parameters, null, 2)}</pre>
                </details>
              </article>
            ))
          )}
        </div>
      )}
    </section>
  );
}
