import { driverName } from './instanceName.ts';
import { useEffect, useRef, useState } from 'react';
import type { Context } from './Fields.tsx';
import type { ReactNode } from 'react';
import type { Translate } from '../../l10n.ts';
import { layerPath, modelDriver, profileName } from './model.ts';

const text = (value: unknown) => (typeof value === 'string' ? value : JSON.stringify(value));
/** A catalog rule as its type, the values it allows and its initial value. */
function ruleCells(rule: unknown, t: Translate): ReactNode {
  const r = (rule && typeof rule === 'object' ? rule : {}) as Record<string, unknown>;
  const kind = r.kind;
  const type =
    kind === 'number'
      ? t(r.integer ? 'catalogInteger' : 'catalogNumber')
      : kind === 'enum'
        ? t('catalogEnum')
        : kind === 'boolean'
          ? t('catalogBoolean')
          : kind === 'string' || kind === 'text'
            ? t('catalogString')
            : kind === 'list'
              ? t('catalogList')
              : kind === 'ints'
                ? t('catalogInts')
                : kind === 'bias'
                  ? t('catalogBias')
                  : text(kind ?? '—');
  const values =
    kind === 'number'
      ? [
          r.min !== undefined || r.max !== undefined ? `${text(r.min ?? '−∞')} – ${text(r.max ?? '∞')}` : '',
          r.step !== undefined ? t('catalogStep', { Step: text(r.step) }) : '',
        ]
          .filter(Boolean)
          .join(' · ')
      : kind === 'enum' && Array.isArray(r.values)
        ? r.values.map(text).join(' · ')
        : kind === 'boolean'
          ? ''
          : (kind === 'string' || kind === 'text') && typeof r.max === 'number'
            ? t('catalogMaxLength', { Count: r.max })
            : (kind === 'list' || kind === 'ints') && typeof r.max === 'number'
              ? t('catalogMaxItems', { Count: r.max })
              : Object.entries(r)
                  .filter(([key]) => key !== 'kind' && key !== 'initial')
                  .map(([key, value]) => `${key} ${text(value)}`)
                  .join(' · ');
  return (
    <>
      <td>{type}</td>
      <td>{values || '—'}</td>
      <td>{r.initial === undefined ? '—' : <code>{text(r.initial)}</code>}</td>
    </>
  );
}

/**
 * The driver of a model configuration and its call profiles, as indicator tiles; the driver's parameter catalog opens
 * in a dialog. With `tiles` the tiles join a row the page holds, otherwise they form their own row.
 */
export function ModelRecipeGuide({ context, tiles = false }: { context: Context; tiles?: boolean }) {
  const { kind, body, catalog, t } = context;
  const [open, setOpen] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (open) dialog.current?.showModal();
    else dialog.current?.close();
  }, [open]);
  if (!layerPath(kind)) return null;
  const driver = modelDriver(kind, body, catalog),
    support = driver?.ModelRecipes,
    parameters = support?.Catalog;
  const row = (
    <>
      <div>
        <dt>{t('fieldDriver')}</dt>
        <dd>
          {driver ? driverName(driver.Id) : '—'}
          {parameters && (
            <button type="button" className="quiet" onClick={() => setOpen(true)}>
              {t('modelCatalog')}
            </button>
          )}
          {parameters && (
            <dialog ref={dialog} className="branch-dialog catalog-dialog" onClose={() => setOpen(false)}>
              {open && (
                <>
                  <header className="catalog-head">
                    <h3>
                      {t('modelCatalog')} · {driverName(driver!.Id)}
                    </h3>
                    <button type="button" onClick={() => setOpen(false)}>
                      {t('dismiss')}
                    </button>
                  </header>
                  <dl className="catalog-facts">
                    <dt>{t('columnProtocol')}</dt>
                    <dd>{driver!.Protocol}</dd>
                    <dt>{t('columnVersion')}</dt>
                    <dd>{driver!.Version}</dd>
                    <dt>ID</dt>
                    <dd>
                      <code>
                        {parameters.Id}@{parameters.Revision}
                      </code>
                    </dd>
                  </dl>
                  <table>
                    <thead>
                      <tr>
                        <th>{t('configKey')}</th>
                        <th>{t('catalogType')}</th>
                        <th>{t('catalogValues')}</th>
                        <th>{t('catalogInitial')}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {Object.entries(parameters.Parameters).map(([key, rule]) => (
                        <tr key={key}>
                          <td>
                            <code>{key}</code>
                          </td>
                          {ruleCells(rule, t)}
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </>
              )}
            </dialog>
          )}
        </dd>
      </div>
      {support && (
        <div>
          <dt>{t('modelProfile')}</dt>
          <dd>
            {support.Profiles.map((p) => (
              <span key={p} className="driver-profile" title={p}>
                {profileName(t, p)}
              </span>
            ))}
          </dd>
        </div>
      )}
    </>
  );
  return tiles ? row : <dl className="health-indicators instance-facts">{row}</dl>;
}
