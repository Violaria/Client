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
      <details open={!!pending || !!list?.pending.length || !!list?.blockedReason}>
        <summary>
          {t('inputs')}
          {list ? ` · ${list.pending.length}` : ''}
        </summary>
        {pending && (
          <aside role="status">
            <p>{t('inputPending')}</p>
            <pre>{pending.request.input}</pre>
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
        {list?.blockedReason && <p role="status">{t('inputHold', { code: list.blockedReason })}</p>}
        {list?.pending.length === 0 && <p>{t('inputEmpty')}</p>}
        {list?.pending.map((item) => (
          <article key={item.id} data-input-id={item.id}>
            <code>{item.id}</code>
            <span>
              {' '}
              ·{' '}
              {t(
                item.request.priority === 'now'
                  ? 'inputNow'
                  : item.request.priority === 'next'
                    ? 'inputNext'
                    : 'inputLater',
              )}
              {item.request.whenOnline && ` · ${t('inputWhenOnline')}`}
            </span>
            {item.source && <p>{sourceLabel(item.source, t)}</p>}
            <pre>{item.request.input}</pre>
            {!item.source && (
              <button disabled={busy} onClick={() => withdraw(item.id)}>
                {t('inputRestore')}
              </button>
            )}
          </article>
        ))}
        {!!list?.recent.length && (
          <details>
            <summary>{t('details')}</summary>
            {list.recent.map((item) => (
              <p key={item.id}>
                <code>{item.id}</code> · {stateText(t, item.state)}
                {item.runId && (
                  <>
                    {' '}
                    · {t('runId')}: <code>{item.runId}</code>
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
