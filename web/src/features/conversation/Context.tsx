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
    value.EffectiveContextTokens,
    value.InputTokens + (value.SequenceOutputTokens ?? value.ReservedOutputTokens),
  );
  return (
    <aside className="context-measurement" aria-label={t('contextLast')}>
      <strong>{t('contextLast')}</strong> ·{' '}
      {t(
        value.Source === 'VllmTokenize'
          ? 'contextSourceVllm'
          : value.Source === 'VllmRender'
            ? 'contextSourceVllmRender'
            : value.Source === 'VllmRenderLowerBound'
              ? 'contextSourceVllmLowerBound'
              : value.Source === 'ProviderCount'
                ? 'contextSourceProvider'
                : 'contextSourceEstimate',
      )}
      <p>
        {t('contextDetail', {
          Input: (value.Source === 'VllmRenderLowerBound' ? '≥ ' : '') + String(value.InputTokens),
          Output: String(value.SequenceOutputTokens ?? value.ReservedOutputTokens),
          Limit: String(value.EffectiveContextTokens),
          Remaining: String(value.RemainingInputTokens),
        })}
      </p>
      <meter
        className="context-occupancy"
        aria-label={t('contextOccupancy')}
        min={0}
        max={value.EffectiveContextTokens}
        value={used}
      />
      {composition && (
        <details className="context-composition">
          <summary>{t('contextComposition')}</summary>
          <dl>
            <div>
              <dt>{t('prompt')}</dt>
              <dd>{composition.SystemBytes}</dd>
            </div>
            <div>
              <dt>{t('contextMessageBytes')}</dt>
              <dd>{composition.MessageBytes}</dd>
            </div>
            <div>
              <dt>{t('contextToolExchangeBytes')}</dt>
              <dd>{composition.ToolExchangeBytes}</dd>
            </div>
            <div>
              <dt>{t('contextToolDefinitionBytes')}</dt>
              <dd>{composition.ToolDefinitionBytes}</dd>
            </div>
            {composition.ToolBytes && Object.keys(composition.ToolBytes).length > 0 && (
              <div className="context-tool-sizes">
                <dt>{t('contextToolSizes')}</dt>
                <dd>
                  <ol>
                    {Object.entries(composition.ToolBytes)
                      .sort(([a, x], [b, y]) => y - x || a.localeCompare(b))
                      .map(([name, bytes]) => (
                        <li key={name}>
                          <code>{name}</code> <span>{bytes}</span>
                        </li>
                      ))}
                  </ol>
                </dd>
              </div>
            )}
          </dl>
        </details>
      )}
      {value.Compaction && (
        <p>
          {t('contextCompaction', {
            Window: tokenLabel(value.Compaction.WindowTokens),
            Source: t(compactionSources[value.Compaction.Source]),
            Trigger: tokenLabel(value.Compaction.TriggerTokens),
          })}
        </p>
      )}
      {value.SequenceOutputTokens !== undefined && (
        <p>{t('contextAggregate', { Tokens: String(value.ReservedOutputTokens) })}</p>
      )}
      {!value.Fits && <p role="status">{t('contextBlocked')}</p>}
    </aside>
  );
}
