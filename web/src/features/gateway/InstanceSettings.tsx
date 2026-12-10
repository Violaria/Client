import { useEffect, useState } from 'react';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { object, type Data } from '../configuration/editor.ts';
import type { Catalog } from '../configuration/schema.ts';
import { naturalOrder } from '../configuration/roster.ts';
import { initialConfiguration } from './client.ts';
import { GatewayForm } from './GatewayForm.tsx';
import { listAll } from './routing.ts';

type Reference = { id: string; revision: number };
const belongs = (item: Data, instance: Reference) => object(item.instance) && item.instance.id === instance.id;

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
      const [policies, all] = await Promise.all([listAll(api, 'instancePolicies'), listAll(api, 'prices')]);
      setPolicy(policies.find((item) => belongs(item, instance)) ?? null);
      setPrices(all.filter((item) => belongs(item, instance)).sort((a, b) => naturalOrder(String(a.id), String(b.id))));
    } catch (error) {
      report(error);
    }
  }
  useEffect(() => {
    setPrice(null);
    setCreating(false);
    void load();
  }, [instance.id, instance.revision]);
  const fresh = (kind: 'instancePolicies' | 'prices', fields: Data) => ({
    ...(initialConfiguration(kind) as Data),
    ...fields,
    instance,
  });
  const opened = price === null ? undefined : price === '' ? undefined : prices.find((item) => item.id === price);
  return (
    <>
      <section className="gateway-instance instance-settings">
        {!policy && !creating && <h3>{t('gatewayInstancePolicies')}</h3>}
        {policy ? (
          <GatewayForm
            api={api}
            t={t}
            report={report}
            kind="instancePolicies"
            heading={<h3>{t('gatewayInstancePolicies')}</h3>}
            value={policy}
            expected={Number(policy.revision)}
            catalog={catalog}
            omit={['instance']}
            saved={() => void load()}
          />
        ) : policy === null && creating ? (
          <GatewayForm
            api={api}
            t={t}
            report={report}
            kind="instancePolicies"
            heading={<h3>{t('gatewayInstancePolicies')}</h3>}
            value={fresh('instancePolicies', { id: instance.id })}
            expected={0}
            fresh
            catalog={catalog}
            omit={['instance']}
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
          {t('gatewayPricesOf', { count: prices.length })}
          <button type="button" className="quiet model-choose" onClick={() => setPrice('')}>
            {t('gatewayPriceAdd')}
          </button>
        </h3>
        {prices.length > 0 && (
          <ul className="price-list">
            {prices.map((item) => (
              <li key={String(item.id)}>
                <button
                  type="button"
                  aria-expanded={price === item.id}
                  onClick={() => setPrice(price === item.id ? null : String(item.id))}
                >
                  <span className="price-name">{String(item.id)}</span>
                  <code>{String(item.model ?? '')}</code>
                  <span className="muted">
                    {String(item.metric ?? '')} · {String(item.pricePerUnit ?? '')} {String(item.currency ?? '')} /{' '}
                    {String(item.unit ?? '')}
                  </span>
                </button>
                {price === item.id && opened && (
                  <GatewayForm
                    api={api}
                    t={t}
                    report={report}
                    kind="prices"
                    value={opened}
                    expected={Number(opened.revision)}
                    catalog={catalog}
                    omit={['instance']}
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
            kind="prices"
            value={fresh('prices', {})}
            expected={0}
            fresh
            catalog={catalog}
            omit={['instance']}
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
