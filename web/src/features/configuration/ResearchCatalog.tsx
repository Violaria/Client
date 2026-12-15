import { Icon } from '../../app/Menu.tsx';
import { useState } from 'react';
import type { ResearchCapabilities } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { Vacant } from '../../app/Placeholder.tsx';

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
          <button
            type="button"
            className="icon-button"
            aria-label={t('refresh')}
            title={t('refresh')}
            aria-busy={busy}
            disabled={busy}
            onClick={() => void reload()}
          >
            <Icon name="refresh" />
          </button>
        </div>
      </header>
      {catalog && (
        <>
          <div className="overview-tiles">
            <div className="overview-tile">
              <span>{t('researchSessionTools')}</span>
              <strong>
                <span className={catalog.SessionToolsAvailable ? 'tag good' : 'tag wait'}>
                  {t(catalog.SessionToolsAvailable ? 'researchToolsOn' : 'researchToolsOff')}
                </span>
              </strong>
              <small>{t(catalog.SessionToolsAvailable ? 'researchToolsAvailable' : 'researchToolsUnavailable')}</small>
            </div>
            <div className="overview-tile">
              <span>{t('researchProviderList')}</span>
              <strong>{catalog.Providers.length}</strong>
            </div>
            <div className="overview-tile">
              <span>{t('researchEgress')}</span>
              <strong>{catalog.EgressRefs.length}</strong>
            </div>
          </div>
          <section className="overview-block">
            <h3>{t('researchProviderList')}</h3>
            <div className="card-grid">
              {catalog.Providers.map((provider) => (
                <article key={provider.Id} className="card">
                  <h4>{provider.Id}</h4>
                  <details>
                    <summary>{t('researchParameters')}</summary>
                    <pre>{JSON.stringify(provider.ParametersSchema, null, 2)}</pre>
                  </details>
                </article>
              ))}
            </div>
          </section>
          <section className="overview-block">
            <h3>{t('researchEgress')}</h3>
            {catalog.EgressRefs.length ? (
              <ul className="chips">
                {catalog.EgressRefs.map((ref) => (
                  <li key={ref} className="chip">
                    <code>{ref}</code>
                  </li>
                ))}
              </ul>
            ) : (
              <Vacant icon="globe" label={t('researchEmptyEgress')} />
            )}
          </section>
          <section className="overview-block">
            <h3>{t('researchMedia')}</h3>
            <ul className="chips">
              {catalog.MediaTypes.map((type) => (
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
