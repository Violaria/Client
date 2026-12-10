import type { InputSource } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';

const labels = { sessionCron: 'cronSource', jobNotice: 'jobNoticeSource', hook: 'hookSource' } as const;

/** What wrote a message or input that no person typed. */
export function sourceLabel(source: InputSource, t: Translate): string {
  return t(labels[source.kind], { id: source.taskId });
}
