import type { SessionInputList } from '@armillary/protocol';
import { Icon } from '../../app/Menu.tsx';
import type { InputPending } from '../../app/state.ts';
import type { Translate } from '../../l10n.ts';
import { sourceLabel } from './source.ts';

const priorities = { Now: 'inputNow', Next: 'inputNext', Later: 'inputLater' } as const;

/** The messages that wait their turn, above the composer. */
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
  const waiting = list?.Pending ?? [];
  return (
    <section className="input-queue" aria-label={t('inputs')}>
      {/* Until the request ends, whether it was accepted is still to come. */}
      {pending && !busy && (
        <div className="info-notice" role="status">
          <span>{t('submissionUncertain')}</span>
          <q>{pending.Request.Input}</q>
          <button onClick={retry}>{t('inputRetry')}</button>
        </div>
      )}
      {!busy &&
        withdrawals.map((id) => (
          <div key={id} className="info-notice" role="status">
            <span>{t('inputRestore')}</span>
            <button onClick={() => withdraw(id)}>{t('retry')}</button>
          </div>
        ))}
      {waiting.length > 0 && (
        <ul>
          {waiting.map((item) => (
            <li key={item.Id} data-input-id={item.Id}>
              <p>{item.Request.Input}</p>
              <small>
                {item.Source
                  ? sourceLabel(item.Source, t)
                  : t(item.Request.WhenOnline ? 'inputWhenOnline' : priorities[item.Request.Priority])}
              </small>
              {!item.Source && (
                <button
                  type="button"
                  className="icon-button"
                  disabled={busy}
                  aria-label={t('inputRestore')}
                  title={t('inputRestore')}
                  onClick={() => withdraw(item.Id)}
                >
                  <Icon name="close" />
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      {waiting.length > 0 && list?.BlockedReason && <p role="status">{t('inputHold', { Code: list.BlockedReason })}</p>}
    </section>
  );
}
