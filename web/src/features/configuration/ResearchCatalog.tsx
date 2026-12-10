import { useState } from 'react';
import type { ResearchCapabilities } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';

export function ResearchCatalog({
  catalog,
  refresh,
  report,
  t,
}: {
  catalog?: ResearchCapabilities | null;
  refresh: () => Promise<void>;
  report: (error: unknown) => void;
  t: Translate;
}) {
  const [busy, setBusy] = useState(false);
  async function reload() {
    setBusy(true);
    try {
      await refresh();
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="config-editor research-overview" aria-busy={busy} aria-label={t('researchOverview')}>
      <header className="editor-head">
        <div className="editor-title">
          <h2>{t('researchOverview')}</h2>
        </div>
        <div className="editor-actions">
          <button type="button" disabled={busy} onClick={() => void reload()}>
            {t('refresh')}
          </button>
        </div>
      </header>
      {catalog && (
        <>
          <div className="overview-tiles">
            <div className="overview-tile">
              <span>{t('researchSessionTools')}</span>
              <strong>
                <span className={catalog.sessionToolsAvailable ? 'tag good' : 'tag wait'}>
                  {t(catalog.sessionToolsAvailable ? 'researchToolsOn' : 'researchToolsOff')}
                </span>
              </strong>
              <small>{t(catalog.sessionToolsAvailable ? 'researchToolsAvailable' : 'researchToolsUnavailable')}</small>
            </div>
            <div className="overview-tile">
              <span>{t('researchProviderList')}</span>
              <strong>{catalog.providers.length}</strong>
            </div>
            <div className="overview-tile">
              <span>{t('researchEgress')}</span>
              <strong>{catalog.egressRefs.length}</strong>
            </div>
          </div>
          <section className="overview-block">
            <h3>{t('researchProviderList')}</h3>
            <div className="card-grid">
              {catalog.providers.map((provider) => (
                <article key={provider.id} className="card">
                  <h4>{provider.id}</h4>
                  <details>
                    <summary>{t('researchParameters')}</summary>
                    <pre>{JSON.stringify(provider.parametersSchema, null, 2)}</pre>
                  </details>
                </article>
              ))}
            </div>
          </section>
          <section className="overview-block">
            <h3>{t('researchEgress')}</h3>
            {catalog.egressRefs.length ? (
              <ul className="chips">
                {catalog.egressRefs.map((ref) => (
                  <li key={ref} className="chip">
                    <code>{ref}</code>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="muted">{t('researchEmptyEgress')}</p>
            )}
          </section>
          <section className="overview-block">
            <h3>{t('researchMedia')}</h3>
            <ul className="chips">
              {catalog.mediaTypes.map((type) => (
                <li key={type} className="chip">
                  <code>{type}</code>
                </li>
              ))}
            </ul>
          </section>
        </>
      )}
    </section>
  );
}
