import { useState } from 'react';
import type { GatewayPrice, GatewayModelChangeResult } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { CurrencySelect } from './CurrencySelect.tsx';
import { operationId } from './client.ts';
import { draft, lines, metricLabel, quote } from './rates.ts';

type Props = {
  result: GatewayModelChangeResult;
  original: GatewayPrice[];
  staged: GatewayPrice[];
  driver: string;
  sameInstance: boolean;
  t: Translate;
  busy: boolean;
  editing: boolean;
  edit: () => void;
  back: () => void;
  apply: (prices: GatewayPrice[]) => void;
};
export function ModelRates({
  result,
  original,
  staged,
  driver,
  sameInstance,
  t,
  busy,
  editing,
  edit,
  apply,
  back,
}: Props) {
  const source = result.SourcePrices ?? [];
  const currencies = [...new Set(result.Prices.map((p) => p.Currency))];
  const [currency, setCurrency] = useState(staged.at(-1)?.Currency ?? currencies[0] ?? source[0]?.Currency ?? 'USD');
  const [inputs, setInputs] = useState<Record<number, string>>({});
  const rows = lines(currency, driver, source, result.Prices, original, sameInstance);
  const amounts = rows.map((l, i) => inputs[i] ?? (l.current ? quote(l.current) : ''));
  const units = [...new Set(rows.map((l) => l.unit))];
  const missing = amounts.slice(0, 2).some((v) => !v.trim());
  const valid = draft(rows, amounts, result.Target, currency, () => 'preview');
  const copy = sameInstance && rows.some((l) => l.source && !l.current);
  function review() {
    const changes = draft(rows, amounts, result.Target, currency, operationId);
    if (changes) {
      const retained = original.length ? staged.filter((p) => p.Currency !== currency) : [];
      apply([...retained, ...changes]);
    }
  }
  return (
    <div className="ModelRates">
      <div className="RateHeader">
        <strong>{t('gatewayChangePrices')}</strong>
        {editing && copy && (
          <button
            className="quiet"
            type="button"
            disabled={busy}
            onClick={() => {
              const next = { ...inputs };
              rows.forEach((row, i) => {
                if (row.source && !row.current && !amounts[i]) next[i] = quote(row.source);
              });
              setInputs(next);
            }}
          >
            {t('rateCopy')}
          </button>
        )}
        {editing || currencies.length > 1 ? (
          <CurrencySelect
            t={t}
            value={currency}
            options={original.length ? currencies : undefined}
            disabled={busy || (original.length > 0 && currencies.length === 1)}
            change={(c) => {
              setCurrency(c);
              setInputs({});
            }}
          />
        ) : (
          <span>{currency}</span>
        )}
        {!editing && (
          <button className="quiet" type="button" disabled={busy} onClick={edit}>
            {t('rateEdit')}
          </button>
        )}
      </div>
      {!editing && !result.Prices.length ? (
        <p className="muted">{t('gatewayChangeNoPrices')}</p>
      ) : (
        units.map((unit) => {
          const group = rows
            .map((row, i) => ({ ...row, i }))
            .filter((r) => r.unit === unit && (editing || r.current || r.source));
          if (!group.length) return null;
          const unitName = unit === 'Token' ? t('rateTokens') : unit === 'Request' ? t('rateRequests') : unit;
          return (
            <section className="RateGroup" key={unit}>
              <div className="RateRow RateLegend">
                <span>{unitName}</span>
                <span>{t('rateOriginal')}</span>
                <span>{t('rateNext')}</span>
              </div>
              {group.map(({ metric, i, source: prior, current, original: before }) => (
                <div className="RateRow" key={metric}>
                  <span title={metric}>{metricLabel(metric, t)}</span>
                  <span>{prior ? quote(prior) : '—'}</span>
                  {editing ? (
                    <input
                      aria-label={metricLabel(metric, t) + ' · ' + unitName + ' · ' + currency}
                      inputMode="decimal"
                      disabled={busy}
                      maxLength={42}
                      value={amounts[i]}
                      placeholder={i < 2 ? '…' : '—'}
                      title={i < 2 ? unitName : t('rateMissingOptional')}
                      onChange={(e) => setInputs({ ...inputs, [i]: e.target.value })}
                    />
                  ) : (
                    <strong>
                      {before && current && quote(before) !== quote(current) && <del>{quote(before)}</del>}
                      {current ? quote(current) : '—'}
                    </strong>
                  )}
                </div>
              ))}
            </section>
          );
        })
      )}
      {editing && (
        <div className="RateEnd">
          <small className={missing ? 'muted' : !valid ? 'RateWarning' : 'muted'}>
            {missing ? t('rateMissing') : !valid ? t('rateInvalid') : t('rateShared')}
          </small>
          <button type="button" className="quiet" disabled={busy} onClick={back}>
            {t('inspectBack')}
          </button>
          <button type="button" className="primary" disabled={busy || !valid} onClick={review}>
            {t('rateReview')}
          </button>
        </div>
      )}
    </div>
  );
}
