import type { SessionInputList } from '@armillary/protocol';
import type { InputPending } from '../../app/state.ts';
import type { Translate } from '../../l10n.ts';
import { stateText } from '../../l10n.ts';
import { sourceLabel } from './source.ts';

export function Inputs({
  withdrawals,
  list,
  pending,
  busy,
  t,
  retry,
  withdraw,
}: {
  withdrawals: string[];
  list: SessionInputList | null;
  pending: InputPending | null;
  busy: boolean;
  t: Translate;
  retry: () => void;
  withdraw: (id: string) => void;
}) {
  return (
    <section className="input-queue" aria-label={t('inputs')}>
      <details open={!!pending || !!list?.Pending.length || !!list?.BlockedReason}>
        <summary>
          {t('inputs')}
          {list ? ` · ${list.Pending.length}` : ''}
        </summary>
        {pending && (
          <aside role="status">
            <p>{t('inputPending')}</p>
            <pre>{pending.Request.Input}</pre>
            <button disabled={busy} onClick={retry}>
              {t('inputRetry')}
            </button>
          </aside>
        )}
        {withdrawals.map((id) => (
          <p key={id} role="status">
            <code>{id}</code>{' '}
            <button disabled={busy} onClick={() => withdraw(id)}>
              {t('inputRestore')}
            </button>
          </p>
        ))}
        {list?.BlockedReason && <p role="status">{t('inputHold', { Code: list.BlockedReason })}</p>}
        {list?.Pending.length === 0 && <p>{t('inputEmpty')}</p>}
        {list?.Pending.map((item) => (
          <article key={item.Id} data-input-id={item.Id}>
            <code>{item.Id}</code>
            <span>
              {' '}
              ·{' '}
              {t(
                item.Request.Priority === 'Now'
                  ? 'inputNow'
                  : item.Request.Priority === 'Next'
                    ? 'inputNext'
                    : 'inputLater',
              )}
              {item.Request.WhenOnline && ` · ${t('inputWhenOnline')}`}
            </span>
            {item.Source && <p>{sourceLabel(item.Source, t)}</p>}
            <pre>{item.Request.Input}</pre>
            {!item.Source && (
              <button disabled={busy} onClick={() => withdraw(item.Id)}>
                {t('inputRestore')}
              </button>
            )}
          </article>
        ))}
        {!!list?.Recent.length && (
          <details>
            <summary>{t('details')}</summary>
            {list.Recent.map((item) => (
              <p key={item.Id}>
                <code>{item.Id}</code> · {stateText(t, item.State)}
                {item.RunId && (
                  <>
                    {' '}
                    · {t('runId')}: <code>{item.RunId}</code>
                  </>
                )}
              </p>
            ))}
          </details>
        )}
      </details>
    </section>
  );
}
