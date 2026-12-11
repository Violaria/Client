import type { ReactNode } from 'react';
import { Icon } from '../../app/Menu.tsx';
import type { Translate } from '../../l10n.ts';
import type { Snapshot } from '../../protocol.ts';
import { Fold } from './parts.tsx';
import { tokenLabel } from '../conversation/compactionWindow.ts';

/** How full the model's context was at the last request, and with what. */
export function ContextCard({ snapshot, t, end }: { snapshot: Snapshot; t: Translate; end?: ReactNode }) {
  const reading = snapshot.ContextMeasurement;
  if (!reading)
    return end ? (
      <section className="context-card">
        <div className="part-head">
          <h3>{t('inspectContext')}</h3>
          {end}
        </div>
      </section>
    ) : null;
  const limit = Math.max(1, reading.EffectiveContextTokens);
  const reserved = reading.SequenceOutputTokens ?? reading.ReservedOutputTokens;
  const input = reading.InputTokens;
  const bytes = snapshot.ContextInputComposition;
  const total = bytes
    ? bytes.SystemBytes + bytes.MessageBytes + bytes.ToolExchangeBytes + bytes.ToolDefinitionBytes
    : 0;
  // The Host measures the parts in bytes; each takes its share of the counted tokens.
  const share = (part: number) => (total ? Math.round((input * part) / total) : 0);
  const parts = [
    ...(bytes && total
      ? ([
          ['system', t('inspectPrompts'), share(bytes.SystemBytes)],
          ['messages', t('contextMessageBytes'), share(bytes.MessageBytes)],
          ['exchange', t('contextToolExchangeBytes'), share(bytes.ToolExchangeBytes)],
          ['tools', t('contextToolDefinitionBytes'), share(bytes.ToolDefinitionBytes)],
        ] as const)
      : ([['messages', t('inspectInput'), input]] as const)),
    ['reserved', t('inspectReserved'), reserved] as const,
  ].filter(([, , tokens]) => tokens > 0);
  const trigger = reading.Compaction?.TriggerTokens;
  return (
    <section className="context-card" aria-label={t('contextLast')}>
      <div className="part-head">
        <h3>{t('inspectContext')}</h3>
        {end}
      </div>
      <p className="context-figure">
        <strong>{Math.round((input / limit) * 100)}%</strong>
        <span>
          {reading.Source === 'VllmRenderLowerBound' && '≥ '}
          {tokenLabel(input)} / {tokenLabel(limit)}
        </span>
      </p>
      <div className="context-bar" role="img" aria-label={t('contextOccupancy')}>
        {parts.map(([part, label, tokens]) => (
          <span
            key={part}
            data-part={part}
            title={`${label} · ${tokenLabel(tokens)}`}
            style={{ width: `${(tokens / limit) * 100}%` }}
          />
        ))}
        {trigger !== undefined && trigger < limit && (
          <i
            style={{ left: `${(trigger / limit) * 100}%` }}
            title={t('inspectTrigger', { Tokens: tokenLabel(trigger) })}
          />
        )}
      </div>
      <Fold label={t('inspectMakeup')}>
        <ul className="context-legend">
          {parts.map(([part, label, tokens]) => (
            <li key={part} data-part={part}>
              <span>{label}</span>
              <span>{tokenLabel(tokens)}</span>
            </li>
          ))}
        </ul>
      </Fold>
      {!reading.Fits && (
        <p className="info-error" role="status">
          {t('contextBlocked')}
        </p>
      )}
    </section>
  );
}

/** The command that shortens the context, with what its summary is to keep. */
export function CompactForm({
  t,
  disabled,
  value,
  edit,
  submit,
}: {
  t: Translate;
  disabled: boolean;
  value: string;
  edit: (value: string) => void;
  submit: () => void;
}) {
  return (
    <form
      className="create-form"
      onSubmit={(event) => {
        event.preventDefault();
        event.currentTarget.closest<HTMLElement>('[popover]')?.hidePopover();
        submit();
      }}
    >
      <label>
        {t('compactInstructions')}
        <textarea rows={3} maxLength={4096} value={value} onChange={(event) => edit(event.target.value)} />
      </label>
      <button className="primary" disabled={disabled}>
        <Icon name="squeeze" />
        {t('compact')}
      </button>
    </form>
  );
}
