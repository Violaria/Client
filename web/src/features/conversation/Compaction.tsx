import { useState } from 'react';
import type { ContextCompaction, AutomaticCompactionState } from '@armillary/protocol';
import type { Snapshot } from '../../protocol.ts';
import type { Translate } from '../../l10n.ts';
export function CompactionView({ value, t }: { value: ContextCompaction; t: Translate }) {
  return (
    <aside className="compaction" aria-label={t(compactionOrigin(value.Trigger))}>
      <strong>{t(compactionOrigin(value.Trigger))}</strong>
      <p>
        {t('compactDetail', {
          Before: String(value.Before.InputTokens),
          After: String(value.After.InputTokens),
          Retained: String(value.RetainedMessages),
        })}
      </p>
      {value.Chunking && (
        <p className="chunked-detail">
          {t('chunkedDetail', {
            Count: value.Chunking.Steps.length,
            Bytes: String(value.Chunking.SourceBytes),
            Tokens: String(value.SummaryOutputTokens),
          })}
        </p>
      )}
      {value.SummaryBinding && <p>{t('compactSummaryModel', { Model: value.SummaryBinding.Id })}</p>}
      <p>{t('compactHistory')}</p>
      <details>
        <summary>{t('details')}</summary>
        <pre>{value.Summary}</pre>
        <code>
          {value.Id} · {value.Prompt.Id}@{value.Prompt.Revision}
        </code>
      </details>
    </aside>
  );
}
export function CompactionControls({
  snapshot,
  disabled,
  t,
  submit,
}: {
  snapshot: Snapshot;
  disabled: boolean;
  t: Translate;
  submit: (instructions: string) => Promise<void>;
}) {
  const [instructions, setInstructions] = useState('');
  if (!snapshot.ConfigSnapshot.Recipe.Compaction) return null;
  return (
    <details className="compaction-controls">
      <summary>{t('compact')}</summary>
      <p>{t('compactHelp')}</p>
      <label>
        {t('compactInstructions')}
        <textarea value={instructions} onChange={(e) => setInstructions(e.target.value)} maxLength={4096} />
      </label>
      {snapshot.Runs.at(-1)?.State === 'Interrupted' && snapshot.Runs.at(-1)?.Compaction && <p>{t('compactRetry')}</p>}
      <button type="button" disabled={disabled} onClick={() => void submit(instructions)}>
        {t('compact')}
      </button>
    </details>
  );
}

export function AutomaticCompactionView({ value, t }: { value: AutomaticCompactionState; t: Translate }) {
  const a = value.LastAttempt;
  const states = {
    Started: 'automaticCompactStarted',
    Committed: 'automaticCompactCommitted',
    Failed: 'automaticCompactFailed',
    Interrupted: 'automaticCompactInterrupted',
  } as const;
  return (
    <aside className="automatic-compaction" aria-label={t('automaticCompact')}>
      <strong>{t('automaticCompact')}</strong>
      <p>{t(states[a.State])}</p>
      <p>
        {t('automaticCompactDetail', {
          Input: String(a.InputTokens),
          Threshold: String(a.ThresholdTokens),
          Reserved: String(a.ReservedOutputTokens),
          Charged: String(a.ChargedOutputTokens),
          Failures: String(value.ConsecutiveFailures),
        })}
      </p>
      <p>{t('automaticCompactReset')}</p>
    </aside>
  );
}

function compactionOrigin(trigger: string | undefined) {
  if (trigger === 'Automatic') return 'automaticCompactOrigin';
  if (trigger === 'Idle') return 'idleCompactOrigin';
  return 'compactDone';
}
