import { useState } from 'react';
import type { ContextCompaction, AutomaticCompactionState } from '@armillary/protocol';
import type { Snapshot } from '../../protocol.ts';
import type { Translate } from '../../l10n.ts';
export function CompactionView({ value, t }: { value: ContextCompaction; t: Translate }) {
  return (
    <aside className="compaction" aria-label={t(compactionOrigin(value.trigger))}>
      <strong>{t(compactionOrigin(value.trigger))}</strong>
      <p>
        {t('compactDetail', {
          before: String(value.before.inputTokens),
          after: String(value.after.inputTokens),
          retained: String(value.retainedMessages),
        })}
      </p>
      {value.chunking && (
        <p className="chunked-detail">
          {t('chunkedDetail', {
            count: value.chunking.steps.length,
            bytes: String(value.chunking.sourceBytes),
            tokens: String(value.summaryOutputTokens),
          })}
        </p>
      )}
      {value.summaryBinding && <p>{t('compactSummaryModel', { model: value.summaryBinding.id })}</p>}
      <p>{t('compactHistory')}</p>
      <details>
        <summary>{t('details')}</summary>
        <pre>{value.summary}</pre>
        <code>
          {value.id} · {value.prompt.id}@{value.prompt.revision}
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
  if (!snapshot.configSnapshot.recipe.compaction) return null;
  return (
    <details className="compaction-controls">
      <summary>{t('compact')}</summary>
      <p>{t('compactHelp')}</p>
      <label>
        {t('compactInstructions')}
        <textarea value={instructions} onChange={(e) => setInstructions(e.target.value)} maxLength={4096} />
      </label>
      {snapshot.runs.at(-1)?.state === 'interrupted' && snapshot.runs.at(-1)?.compaction && <p>{t('compactRetry')}</p>}
      <button type="button" disabled={disabled} onClick={() => void submit(instructions)}>
        {t('compact')}
      </button>
    </details>
  );
}

export function AutomaticCompactionView({ value, t }: { value: AutomaticCompactionState; t: Translate }) {
  const a = value.lastAttempt;
  const states = {
    started: 'automaticCompactStarted',
    committed: 'automaticCompactCommitted',
    failed: 'automaticCompactFailed',
    interrupted: 'automaticCompactInterrupted',
  } as const;
  return (
    <aside className="automatic-compaction" aria-label={t('automaticCompact')}>
      <strong>{t('automaticCompact')}</strong>
      <p>{t(states[a.state])}</p>
      <p>
        {t('automaticCompactDetail', {
          input: String(a.inputTokens),
          threshold: String(a.thresholdTokens),
          reserved: String(a.reservedOutputTokens),
          charged: String(a.chargedOutputTokens),
          failures: String(value.consecutiveFailures),
        })}
      </p>
      <p>{t('automaticCompactReset')}</p>
    </aside>
  );
}

function compactionOrigin(trigger: string | undefined) {
  if (trigger === 'automatic') return 'automaticCompactOrigin';
  if (trigger === 'idle') return 'idleCompactOrigin';
  return 'compactDone';
}
