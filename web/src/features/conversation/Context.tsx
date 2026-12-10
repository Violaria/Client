import type { ContextInputComposition, ContextMeasurement } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { compactionSources, tokenLabel } from './compactionWindow.ts';
export function ContextMeasurementView({
  value,
  composition,
  t,
}: {
  value: ContextMeasurement;
  composition?: ContextInputComposition;
  t: Translate;
}) {
  const used = Math.min(
    value.effectiveContextTokens,
    value.inputTokens + (value.sequenceOutputTokens ?? value.reservedOutputTokens),
  );
  return (
    <aside className="context-measurement" aria-label={t('contextLast')}>
      <strong>{t('contextLast')}</strong> ·{' '}
      {t(
        value.source === 'vllmTokenize'
          ? 'contextSourceVllm'
          : value.source === 'vllmRender'
            ? 'contextSourceVllmRender'
            : value.source === 'vllmRenderLowerBound'
              ? 'contextSourceVllmLowerBound'
              : value.source === 'providerCount'
                ? 'contextSourceProvider'
                : 'contextSourceEstimate',
      )}
      <p>
        {t('contextDetail', {
          input: (value.source === 'vllmRenderLowerBound' ? '≥ ' : '') + String(value.inputTokens),
          output: String(value.sequenceOutputTokens ?? value.reservedOutputTokens),
          limit: String(value.effectiveContextTokens),
          remaining: String(value.remainingInputTokens),
        })}
      </p>
      <meter
        className="context-occupancy"
        aria-label={t('contextOccupancy')}
        min={0}
        max={value.effectiveContextTokens}
        value={used}
      />
      {composition && (
        <details className="context-composition">
          <summary>{t('contextComposition')}</summary>
          <dl>
            <div>
              <dt>{t('prompt')}</dt>
              <dd>{composition.systemBytes}</dd>
            </div>
            <div>
              <dt>{t('contextMessageBytes')}</dt>
              <dd>{composition.messageBytes}</dd>
            </div>
            <div>
              <dt>{t('contextToolExchangeBytes')}</dt>
              <dd>{composition.toolExchangeBytes}</dd>
            </div>
            <div>
              <dt>{t('contextToolDefinitionBytes')}</dt>
              <dd>{composition.toolDefinitionBytes}</dd>
            </div>
          </dl>
        </details>
      )}
      {value.compaction && (
        <p>
          {t('contextCompaction', {
            window: tokenLabel(value.compaction.windowTokens),
            source: t(compactionSources[value.compaction.source]),
            trigger: tokenLabel(value.compaction.triggerTokens),
          })}
        </p>
      )}
      {value.sequenceOutputTokens !== undefined && (
        <p>{t('contextAggregate', { tokens: String(value.reservedOutputTokens) })}</p>
      )}
      {!value.fits && <p role="status">{t('contextBlocked')}</p>}
    </aside>
  );
}
