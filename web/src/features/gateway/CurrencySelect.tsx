import { Select } from '../../app/Select.tsx';
import type { Translate } from '../../l10n.ts';

const currencies = [...new Set(['USD', 'CNY', 'EUR', 'GBP', 'JPY', ...Intl.supportedValuesOf('currency')])];
export function CurrencySelect({
  value,
  change,
  t,
  disabled,
  options = currencies,
}: {
  value: string;
  change: (code: string) => void;
  t: Translate;
  disabled?: boolean;
  options?: string[];
}) {
  const names = new Intl.DisplayNames(document.documentElement.lang || 'en', { type: 'currency' });
  return (
    <Select
      value={value}
      aria-label={t('gatewayFieldCurrency')}
      disabled={disabled}
      onChange={(e) => change(e.target.value)}
    >
      {!value && (
        <option disabled value="">
          {t('rateCurrency')}
        </option>
      )}
      {[...new Set([...options, ...(value ? [value] : [])])].map((c) => {
        const label = /^[A-Z]{3}$/.test(c) ? names.of(c) : undefined;
        return (
          <option key={c} value={c}>
            {label && label !== c ? c + ' · ' + label : c}
          </option>
        );
      })}
    </Select>
  );
}
