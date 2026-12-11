import { useEffect, useState } from 'react';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { object, type Data } from '../configuration/editor.ts';
import type { Catalog } from '../configuration/schema.ts';
import { naturalOrder } from '../configuration/roster.ts';
import { initialConfiguration } from './client.ts';
import { GatewayForm } from './GatewayForm.tsx';
import { listAll } from './routing.ts';

type Reference = { Id: string; Revision: number };
const belongs = (item: Data, instance: Reference) => object(item.Instance) && item.Instance.Id === instance.Id;

/** The gateway settings of one backend instance: its instance policy and its prices. */
export function InstanceSettings({
  api,
  t,
  report,
  instance,
  catalog,
}: {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
  instance: Reference;
  catalog: Catalog;
}) {
  const [policy, setPolicy] = useState<Data | null | undefined>(undefined);
  const [prices, setPrices] = useState<Data[]>([]);
  // The price open for editing, by ID; an empty ID is a new price.
  const [price, setPrice] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  async function load() {
    try {
      const [policies, all] = await Promise.all([listAll(api, 'InstancePolicies'), listAll(api, 'Prices')]);
      setPolicy(policies.find((item) => belongs(item, instance)) ?? null);
      setPrices(all.filter((item) => belongs(item, instance)).sort((a, b) => naturalOrder(String(a.Id), String(b.Id))));
    } catch (error) {
      report(error);
    }
  }
  useEffect(() => {
    setPrice(null);
    setCreating(false);
    void load();
  }, [instance.Id, instance.Revision]);
  const fresh = (kind: 'InstancePolicies' | 'Prices', fields: Data) => ({
    ...(initialConfiguration(kind) as Data),
    ...fields,
    Instance: instance,
  });
  const opened = price === null ? undefined : price === '' ? undefined : prices.find((item) => item.Id === price);
  return (
    <>
      <section className="gateway-instance instance-settings">
        {!policy && !creating && <h3>{t('gatewayInstancePolicies')}</h3>}
        {policy ? (
          <GatewayForm
            api={api}
            t={t}
            report={report}
            kind="InstancePolicies"
            heading={<h3>{t('gatewayInstancePolicies')}</h3>}
            value={policy}
            expected={Number(policy.Revision)}
            catalog={catalog}
            omit={['Instance']}
            saved={() => void load()}
          />
        ) : policy === null && creating ? (
          <GatewayForm
            api={api}
            t={t}
            report={report}
            kind="InstancePolicies"
            heading={<h3>{t('gatewayInstancePolicies')}</h3>}
            value={fresh('InstancePolicies', { Id: instance.Id })}
            expected={0}
            fresh
            catalog={catalog}
            omit={['Instance']}
            saved={() => {
              setCreating(false);
              void load();
            }}
            actions={
              <button type="button" className="quiet" onClick={() => setCreating(false)}>
                {t('apiKeyCancel')}
              </button>
            }
          />
        ) : policy === null ? (
          <div className="instance-settings-empty">
            <p className="muted">{t('gatewayInstancePolicyNone')}</p>
            <button type="button" onClick={() => setCreating(true)}>
              {t('gatewayInstancePolicyCreate')}
            </button>
          </div>
        ) : null}
      </section>
      <section className="gateway-instance instance-settings">
        <h3>
          {t('gatewayPricesOf', { Count: prices.length })}
          <button type="button" className="quiet model-choose" onClick={() => setPrice('')}>
            {t('gatewayPriceAdd')}
          </button>
        </h3>
        {prices.length > 0 && (
          <ul className="price-list">
            {prices.map((item) => (
              <li key={String(item.Id)}>
                <button
                  type="button"
                  aria-expanded={price === item.Id}
                  onClick={() => setPrice(price === item.Id ? null : String(item.Id))}
                >
                  <span className="price-name">{String(item.Id)}</span>
                  <code>{String(item.Model ?? '')}</code>
                  <span className="muted">
                    {String(item.Metric ?? '')} · {String(item.PricePerUnit ?? '')} {String(item.Currency ?? '')} /{' '}
                    {String(item.Unit ?? '')}
                  </span>
                </button>
                {price === item.Id && opened && (
                  <GatewayForm
                    api={api}
                    t={t}
                    report={report}
                    kind="Prices"
                    value={opened}
                    expected={Number(opened.Revision)}
                    catalog={catalog}
                    omit={['Instance']}
                    saved={() => void load()}
                  />
                )}
              </li>
            ))}
          </ul>
        )}
        {price === '' && (
          <GatewayForm
            api={api}
            t={t}
            report={report}
            kind="Prices"
            value={fresh('Prices', {})}
            expected={0}
            fresh
            catalog={catalog}
            omit={['Instance']}
            saved={() => {
              setPrice(null);
              void load();
            }}
            actions={
              <button type="button" className="quiet" onClick={() => setPrice(null)}>
                {t('apiKeyCancel')}
              </button>
            }
          />
        )}
      </section>
    </>
  );
}
