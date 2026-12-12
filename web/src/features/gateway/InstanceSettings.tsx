import { useEffect, useState, type ReactNode } from 'react';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { configDefinitions } from '../../configSchemas.ts';
import { Icon, type IconName } from '../../app/Menu.tsx';
import { Select } from '../../app/Select.tsx';
import { toast } from '../../app/Toast.tsx';
import { FormDialog } from '../inspector/parts.tsx';
import { equal, object, type Data } from '../configuration/editor.ts';
import { initial, type Catalog } from '../configuration/schema.ts';
import { naturalOrder } from '../configuration/roster.ts';
import { initialConfiguration, operationId, publication, send } from './client.ts';
import { GatewayForm } from './GatewayForm.tsx';
import { listAll, monthlyBudgets } from './routing.ts';

type Reference = { Id: string; Revision: number };
type Props = { api: Api; t: Translate; report: (error: unknown) => void; instance: Reference };
const belongs = (item: Data, instance: Reference) => object(item.Instance) && item.Instance.Id === instance.Id;

/** One thing a policy switches on, with the settings it has then. */
function Setting({
  icon,
  label,
  on,
  toggle,
  children,
}: {
  icon: IconName;
  label: string;
  on?: boolean;
  toggle?: (on: boolean) => void;
  children?: ReactNode;
}) {
  return (
    <div className="setting-row">
      <Icon name={icon} />
      <span className="setting-name">{label}</span>
      <div className="setting-values">{children}</div>
      {toggle && (
        <input type="checkbox" aria-label={label} checked={on} onChange={(event) => toggle(event.target.checked)} />
      )}
    </div>
  );
}

type Range = { minimum?: number; maximum?: number };
/** The whole numbers of a policy part, each with its name. */
function Numbers({
  t,
  type,
  value,
  fields,
  set,
}: {
  t: Translate;
  type: string;
  value: Data;
  fields: readonly (readonly [string, Parameters<Translate>[0]])[];
  set: (value: Data) => void;
}) {
  const ranges = (configDefinitions as Record<string, { properties?: Record<string, Range> }>)[type]?.properties;
  return fields.map(([field, label]) => (
    <label key={field} className="setting-number">
      {t(label)}
      <input
        type="number"
        min={ranges?.[field]?.minimum}
        max={ranges?.[field]?.maximum}
        value={String(value[field] ?? '')}
        onChange={(event) =>
          set({ ...value, [field]: event.target.value === '' ? undefined : Number(event.target.value) })
        }
      />
    </label>
  ));
}
const part = (type: string, values: Data): Data => ({
  ...(initial({ $ref: `#/$defs/${type}` }, { $defs: configDefinitions }) as Data),
  ...values,
});

/** When a backend instance takes calls, how its health is watched, and the quota its calls count against. */
export function InstancePolicy({ api, t, report, instance }: Props) {
  const [saved, setSaved] = useState<Data | null>(null);
  const [draft, setDraft] = useState<Data | null>(null);
  const [budgets, setBudgets] = useState<ReturnType<typeof monthlyBudgets>>([]);
  const [quotas, setQuotas] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  async function load() {
    try {
      const balances: import('@armillary/protocol').GatewayBudgetBalance[] = [];
      const [policies, groups] = await Promise.all([
        listAll(api, 'InstancePolicies'),
        listAll(api, 'Quotas', balances),
      ]);
      const value = policies.find((item) => belongs(item, instance)) ?? {
        Id: instance.Id,
        Revision: 0,
        Instance: { Id: instance.Id },
        Enabled: true,
      };
      setSaved(value);
      setDraft(value);
      setBudgets(monthlyBudgets(groups, balances));
      setQuotas([...new Set(groups.map((item) => String(item.Id)))].sort(naturalOrder));
    } catch (error) {
      report(error);
    }
  }
  useEffect(() => {
    setSaved(null);
    setDraft(null);
    void load();
  }, [api, instance.Id]);
  if (!saved || !draft) return null;
  const set = (field: string, value: unknown) => {
    const next = { ...draft };
    if (value === undefined) delete next[field];
    else next[field] = value;
    setDraft(next);
  };
  const probe = object(draft.Probe) ? draft.Probe : undefined;
  const circuit = object(draft.Circuit) ? draft.Circuit : undefined;
  const quota = object(draft.QuotaGroup) ? String(draft.QuotaGroup.Id) : '';
  async function save() {
    if (!draft || !saved) return;
    const revision = Number(saved.Revision);
    setBusy(true);
    try {
      await send(api, publication('InstancePolicies', { ...draft, Revision: revision + 1 }, revision, operationId()));
      toast(t('configPublished'));
      await load();
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  return (
    <form
      className="setting-rows"
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <Setting
        icon="plug"
        label={t('instanceTakesCalls')}
        on={draft.Enabled === true}
        toggle={(on) => set('Enabled', on)}
      />
      <Setting
        icon="gauge"
        label={t('gatewayFieldProbe')}
        on={probe?.Enabled === true}
        toggle={(on) =>
          set('Probe', on ? part('GatewayProbePolicy', { IntervalSeconds: 3600, Enabled: true }) : undefined)
        }
      >
        {probe?.Enabled === true && (
          <Numbers
            t={t}
            type="GatewayProbePolicy"
            value={probe}
            fields={[['IntervalSeconds', 'gatewayFieldIntervalSeconds']]}
            set={(value) => set('Probe', value)}
          />
        )}
      </Setting>
      <Setting
        icon="bolt"
        label={t('gatewayFieldCircuit')}
        on={circuit?.Enabled === true}
        toggle={(on) =>
          set(
            'Circuit',
            on
              ? part('GatewayCircuitPolicy', {
                  Enabled: true,
                  WindowSeconds: 60,
                  CooldownMs: 30_000,
                  MinimumSamples: 10,
                  ErrorPercent: 50,
                })
              : undefined,
          )
        }
      >
        {circuit?.Enabled === true && (
          <Numbers
            t={t}
            type="GatewayCircuitPolicy"
            value={circuit}
            fields={[
              ['ErrorPercent', 'gatewayFieldErrorPercent'],
              ['MinimumSamples', 'gatewayFieldMinimumSamples'],
              ['WindowSeconds', 'gatewayFieldWindowSeconds'],
              ['CooldownMs', 'gatewayFieldCooldownMs'],
            ]}
            set={(value) => set('Circuit', value)}
          />
        )}
      </Setting>
      <Setting icon="coin" label={t('gatewayFieldQuotaGroup')}>
        <Select
          aria-label={t('gatewayFieldQuotaGroup')}
          value={quota}
          onChange={(event) => set('QuotaGroup', event.target.value ? { Id: event.target.value } : undefined)}
        >
          <option value="">—</option>
          {quotas.map((id) => (
            <option key={id} value={id}>
              {id}
            </option>
          ))}
        </Select>
      </Setting>
      {budgets
        .filter((item) => item.group === quota)
        .map(({ id, zone, currency, balance }) => (
          <Setting key={id} icon="coin" label={t('gatewayThisMonth', { Name: id, Zone: zone })}>
            {balance ? (
              <>
                {(
                  [
                    ['gatewayUsed', balance.Used],
                    ['gatewayHeld', balance.Held],
                    ['gatewayRemaining', balance.Remaining],
                  ] as const
                ).map(([key, amount]) => (
                  <span key={key}>
                    {t(key)}{' '}
                    <strong>
                      {amount} {currency}
                    </strong>
                  </span>
                ))}
              </>
            ) : (
              <span>{t('gatewayBalanceUnknown')}</span>
            )}
          </Setting>
        ))}
      {!equal(draft, saved) && (
        <div className="actions">
          <button type="button" className="quiet" disabled={busy} onClick={() => setDraft(saved)}>
            {t('configDiscard')}
          </button>
          <button className="primary" disabled={busy}>
            {t('save')}
          </button>
        </div>
      )}
    </form>
  );
}

/** A price as people quote it: tokens by the million. */
function quoted(item: Data): { amount: string; unit: string } {
  const amount = String(item.PricePerUnit ?? '');
  return item.Unit === 'Token'
    ? { amount: String(Number((Number(amount) * 1e6).toPrecision(12))), unit: '1M Token' }
    : { amount, unit: String(item.Unit ?? '') };
}

/** What a backend instance's calls cost, by model. */
export function InstancePrices({ api, t, report, instance, catalog }: Props & { catalog: Catalog }) {
  const [prices, setPrices] = useState<Data[] | null>(null);
  const [open, setOpen] = useState<{ value: Data; expected: number } | null>(null);
  async function load() {
    try {
      const all = await listAll(api, 'Prices');
      setPrices(all.filter((item) => belongs(item, instance)));
    } catch (error) {
      report(error);
    }
  }
  useEffect(() => {
    setPrices(null);
    setOpen(null);
    void load();
  }, [api, instance.Id]);
  if (!prices) return null;
  const models = [...new Set(prices.map((item) => String(item.Model ?? '')))].sort(naturalOrder);
  const add = (model?: string) =>
    setOpen({
      value: {
        ...(initialConfiguration('Prices') as Data),
        Instance: { Id: instance.Id },
        ...(model ? { Model: model } : {}),
      },
      expected: 0,
    });
  return (
    <div className="prices">
      {models.map((model) => (
        <section key={model}>
          <h3>{model || t('gatewayUsageAll')}</h3>
          <div className="price-tiles">
            {prices
              .filter((item) => String(item.Model ?? '') === model)
              .sort((a, b) => naturalOrder(String(a.Metric), String(b.Metric)))
              .map((item) => {
                const { amount, unit } = quoted(item);
                return (
                  <button
                    key={String(item.Id)}
                    type="button"
                    title={String(item.Id)}
                    onClick={() => setOpen({ value: item, expected: Number(item.Revision) })}
                  >
                    <span>{String(item.Metric ?? '')}</span>
                    <strong>{amount}</strong>
                    <small>
                      {String(item.Currency ?? '')} / {unit}
                    </small>
                  </button>
                );
              })}
            <button
              type="button"
              className="add"
              aria-label={t('gatewayPriceAdd')}
              title={t('gatewayPriceAdd')}
              onClick={() => add(model)}
            >
              <Icon name="plus" />
            </button>
          </div>
        </section>
      ))}
      {!models.length && (
        <button type="button" className="model-card off new" onClick={() => add()}>
          <Icon name="plus" />
          {t('gatewayPriceAdd')}
        </button>
      )}
      {open && (
        <FormDialog
          wide
          label={open.expected ? String(open.value.Id) : t('gatewayPriceAdd')}
          close={() => setOpen(null)}
        >
          <GatewayForm
            api={api}
            t={t}
            report={report}
            kind="Prices"
            value={open.value}
            expected={open.expected}
            fresh={!open.expected}
            catalog={catalog}
            omit={['Instance']}
            cancel={() => setOpen(null)}
            saved={() => {
              setOpen(null);
              void load();
            }}
          />
        </FormDialog>
      )}
    </div>
  );
}
