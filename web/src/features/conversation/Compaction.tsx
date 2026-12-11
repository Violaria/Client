import type { ContextCompaction, AutomaticCompactionState } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { Fact, Group } from '../inspector/parts.tsx';
import { tokenLabel } from './compactionWindow.ts';
import { Markdown } from './Markdown.tsx';

const origins = { Automatic: 'automaticCompactOrigin', Idle: 'idleCompactOrigin' } as const;

/** The last time the context was shortened, and the summary that stands for it. */
export function CompactionView({ value, t }: { value: ContextCompaction; t: Translate }) {
  const origin = value.Trigger as string | undefined;
  return (
    <section className="compaction">
      <p className="context-figure">
        <strong>
          {tokenLabel(value.Before.InputTokens)} → {tokenLabel(value.After.InputTokens)}
        </strong>
        <span
          title={t(origin && Object.hasOwn(origins, origin) ? origins[origin as keyof typeof origins] : 'compactDone')}
        >
          {value.SummaryBinding?.Id}
        </span>
      </p>
      <Markdown text={value.Summary} />
    </section>
  );
}

/** How the last automatic attempt ended. */
export function AutomaticCompactionView({ value, t }: { value: AutomaticCompactionState; t: Translate }) {
  const { LastAttempt: attempt } = value;
  const states = {
    Started: 'automaticCompactStarted',
    Committed: 'automaticCompactCommitted',
    Failed: 'automaticCompactFailed',
    Interrupted: 'automaticCompactInterrupted',
  } as const;
  return (
    <Group>
      <Fact label={t('automaticCompact')}>{t(states[attempt.State])}</Fact>
      <Fact label={t('inspectInput')}>
        {tokenLabel(attempt.InputTokens)} / {tokenLabel(attempt.ThresholdTokens)}
      </Fact>
      {value.ConsecutiveFailures > 0 && <Fact label={t('automaticCompactFailures')}>{value.ConsecutiveFailures}</Fact>}
    </Group>
  );
}
