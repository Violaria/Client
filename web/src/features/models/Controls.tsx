import type { ModelControlContract } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { controlText, controlValue } from './client.ts';
import { Select } from '../../app/Select.tsx';
import { Vacant } from '../../app/Placeholder.tsx';

/**
 * One field per control a model declares. An empty field leaves the control at its default; a field the contract
 * refuses says why. `pinned` names controls the Recipe fixes, which are shown without a field.
 */
export function Controls({
  t,
  controls,
  fields,
  setFields,
  pinned = [],
}: {
  t: Translate;
  controls: Record<string, ModelControlContract>;
  fields: Record<string, string>;
  setFields: (fields: Record<string, string>) => void;
  pinned?: string[];
}) {
  const entries = Object.entries(controls).sort(([left], [right]) => left.localeCompare(right));
  if (!entries.length) return <Vacant icon="tune" label={t('controlsNone')} />;
  return (
    <fieldset className="controls">
      <legend>{t('controlsTitle')}</legend>
      {entries.map(([name, control]) => {
        const text = fields[name] ?? '';
        const set = (value: string) => setFields({ ...fields, [name]: value });
        const fallback =
          control.Default === null
            ? t('settingsControlDefault')
            : t('controlDefault', { Value: controlText(control.Default) });
        if (pinned.includes(name)) {
          return (
            <p key={name} className="muted">
              {name}: {t('controlPinned')}
            </p>
          );
        }
        const { error } = controlValue(control, text);
        return (
          <label key={name}>
            {name}
            {control.Description && <small>{control.Description}</small>}
            {control.Kind === 'Enum' || control.Kind === 'Boolean' ? (
              <Select value={text} onChange={(event) => set(event.target.value)}>
                <option value="">{fallback}</option>
                {(control.Kind === 'Enum' ? (control.Values ?? []) : ['true', 'false']).map((value) => (
                  <option key={value} value={value}>
                    {value}
                  </option>
                ))}
              </Select>
            ) : control.Kind === 'List' ? (
              <textarea rows={2} placeholder={fallback} value={text} onChange={(event) => set(event.target.value)} />
            ) : (
              <input
                type="number"
                inputMode={control.Kind === 'Integer' ? 'numeric' : 'decimal'}
                step={control.Kind === 'Integer' ? 1 : 'any'}
                min={control.Minimum}
                max={control.Maximum}
                placeholder={fallback}
                value={text}
                onChange={(event) => set(event.target.value)}
                aria-invalid={Boolean(error)}
              />
            )}
            {error === 'invalid' && <small role="alert">{t('controlInvalid')}</small>}
            {error === 'range' && (
              <small role="alert">
                {t('controlRange', {
                  Minimum: controlText(control.Minimum),
                  Maximum: controlText(control.Maximum),
                })}
              </small>
            )}
          </label>
        );
      })}
    </fieldset>
  );
}
