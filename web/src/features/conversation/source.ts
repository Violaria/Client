import type { InputSource } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';

const labels = { SessionCron: 'cronSource', JobNotice: 'jobNoticeSource', Hook: 'hookSource' } as const;

/** What wrote a message or input that no person typed. */
export function sourceLabel(source: InputSource, t: Translate): string {
  return t(labels[source.Kind], { Id: source.TaskId });
}
