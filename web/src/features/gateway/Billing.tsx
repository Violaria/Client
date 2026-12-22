import type { ServiceDirectory } from '@armillary/protocol';
import { services, inferenceServices } from '../configuration/services.ts';
import { serviceOptions } from './serviceOptions.tsx';
import { Exchange } from './Exchange.tsx';
import { useEffect, useState } from 'react';
import type {
  GatewayBillingRule as Rule,
  GatewayBillingSettings as Settings,
  GatewayPricingGroup as Group,
  GatewayPricingRange as Range,
  GatewayPrice,
  GatewayPriceBook,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { confirmAction } from '../../app/Confirm.tsx';
import { toast } from '../../app/Toast.tsx';
import { Select } from '../../app/Select.tsx';
import { CurrencySelect } from './CurrencySelect.tsx';
import { send } from './client.ts';
import { billingSettings, localDate, review, covered, supported } from './billing.ts';
import { listAll } from './routing.ts';
import { driverName } from '../configuration/instanceName.ts';
import './priceBook.css';
export type Props = { api: Api; t: Translate; report: (e: unknown) => void };

/** Whether a model of the instance has input and output prices; read again when `round` changes, as after a model change. */
export function useCoverage(api: Api, id: string, driver: string | undefined, round?: unknown) {
  const [status, set] = useState<((model: string) => boolean) | undefined>();
  useEffect(() => {
    let live = true;
    set(undefined);
    if (!driver) return;
    Promise.all([
      billingSettings(api),
      listAll(api, 'Prices'),
      supported.includes(driver)
        ? send<GatewayPriceBook>(api, { operation: 'PriceBooks/Read', input: { Provider: driver } })
        : undefined,
    ])
      .then(([settings, prices, book]) => {
        const code = settings.Instances.find((x) => x.InstanceId === id)?.BillingCurrency ?? 'USD';
        if (live)
          set(
            () => (model: string) =>
              covered(book, prices as unknown as GatewayPrice[], id, driver, model, code, Date.now()),
          );
      })
      .catch(() => {
        if (live) set(undefined);
      });
    return () => {
      live = false;
    };
  }, [api, id, driver, round]);
  return status;
}

export function Currencies({ api, t, report, instance }: { instance?: string } & Props) {
  const [settings, set] = useState<Settings>(),
    [directory, setDirectory] = useState<ServiceDirectory>(),
    [busy, wait] = useState(false),
    [round, reload] = useState(0);
  const [choice, choose] = useState(instance ?? '');
  useEffect(() => {
    let live = true;
    Promise.all([billingSettings(api), instance ? Promise.resolve(undefined) : services(api)])
      .then(([s, i]) => {
        if (live) {
          set(s);
          setDirectory(i);
          choose((id) => (inferenceServices(i).some((item) => item.Id === id) ? id : ''));
        }
      })
      .catch((e) => {
        if (live) report(e);
      });
    return () => {
      live = false;
    };
  }, [api, instance, round]);
  if (!settings) return null;
  const id = instance ?? (choice || inferenceServices(directory)[0]?.Id);
  const prior = settings.Instances.find((r) => r.InstanceId === id);
  async function save(rule: Rule) {
    wait(true);
    try {
      await send(api, { operation: 'Billing/Publish', input: { ...rule } });
      toast(t('configPublished'));
      reload((n) => n + 1);
    } catch (e) {
      report(e);
    } finally {
      wait(false);
    }
  }
  const shared = { t, save, busy };
  return (
    <div className="billing-stack">
      {!instance && (
        <CurrencyRow
          key={'report' + settings.ReportingRevision}
          {...shared}
          value={settings.ReportingCurrency}
          label={t('billingReport')}
          rule={{ Kind: 'Reporting', Revision: settings.ReportingRevision + 1 }}
        />
      )}
      {id && (
        <section className="billing-box">
          {!instance && (
            <label>
              {t('instance')}
              <Select value={id} onChange={(e) => choose(e.target.value)}>
                {serviceOptions(directory, t)}
              </Select>
            </label>
          )}
          <CurrencyRow
            key={id + '-' + prior?.Revision}
            {...shared}
            label={t('billingCurrency')}
            value={prior?.BillingCurrency ?? 'USD'}
            rule={{ Kind: 'Instance', InstanceId: id, Revision: (prior?.Revision ?? 0) + 1 }}
          />
          <small>{t('billingUnsupported')}</small>
        </section>
      )}
      {!instance && (
        <Exchange api={api} t={t} settings={settings} reload={() => reload((n) => n + 1)} report={report} />
      )}
    </div>
  );
}
type Write = { t: Translate; busy: boolean; save: (rule: Rule) => Promise<void> };
function CurrencyRow({ t, busy, save, label, rule, value }: Write & { value: string; label: string; rule: Rule }) {
  const [code, set] = useState(value);
  return (
    <div className="billing-row">
      <label>
        {label}
        <CurrencySelect value={code} t={t} change={set} disabled={busy} />
      </label>
      <button
        type="button"
        className="primary"
        disabled={busy || value === code}
        onClick={() =>
          void save({
            ...rule,
            ...(rule.Kind === 'Reporting' ? { ReportingCurrency: code } : { BillingCurrency: code }),
          })
        }
      >
        {t('save')}
      </button>
    </div>
  );
}
export function Missing({ api, t, report }: Props) {
  const [from, start] = useState(() => localDate(Date.now() - 30 * 86400000)),
    [until, end] = useState(() => localDate(Date.now() + 60000)),
    [rows, set] = useState<Group[]>(),
    [busy, wait] = useState(false);
  const range: Range = { FromUnixMs: new Date(from).getTime(), UntilUnixMs: new Date(until).getTime() };
  async function load(item?: Group) {
    if (item && !(await confirmAction(t('billingConfirm', { Count: item.Eligible }), t('billingReestimate')))) return;
    wait(true);
    try {
      if (item) {
        const done = await review(api, { ...range, Provider: item.Provider, Model: item.Model }, true);
        toast(t('billingDone', { Count: done.reduce((s, x) => s + x.Recorded, 0) }));
      }
      set(await review(api, range));
    } catch (e) {
      report(e);
    } finally {
      wait(false);
    }
  }
  return (
    <section className="billing-box">
      <div className="billing-row">
        <label>
          {t('billingFrom')}
          <input
            type="datetime-local"
            value={from}
            disabled={busy}
            onChange={(e) => {
              start(e.target.value);
              set(undefined);
            }}
          />
        </label>
        <label>
          {t('billingTo')}
          <input
            type="datetime-local"
            value={until}
            disabled={busy}
            onChange={(e) => {
              end(e.target.value);
              set(undefined);
            }}
          />
        </label>
        <button
          type="button"
          className="primary"
          disabled={busy || !(range.FromUnixMs >= 0 && range.FromUnixMs < range.UntilUnixMs)}
          onClick={() => void load()}
        >
          {t('billingReview')}
        </button>
      </div>
      <small>{t('billingTime')}</small>
      {rows?.map((r) => (
        <div className="billing-line" key={JSON.stringify([r.Provider, r.Model])}>
          <div>
            <strong>
              {driverName(r.Provider)} / {r.Model}
            </strong>
            <small>
              {t('billingMissing')} {r.Missing} · {t('billingEligible')} {r.Eligible}
            </small>
          </div>
          <button type="button" disabled={!r.Eligible || busy} onClick={() => void load(r)}>
            {t('billingReestimate')}
          </button>
        </div>
      ))}
      {rows?.length === 0 && <p>{t('gatewayUsageNone')}</p>}
    </section>
  );
}
