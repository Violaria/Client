import type { AttentionKind } from '@armillary/protocol';

/** What needs the person comes before interruptions and failures, and those before completions. */
export function priority(kind: AttentionKind): number {
  switch (kind) {
    case 'Approval':
    case 'Decision':
    case 'Reconcile':
      return 3;
    case 'Interrupted':
    case 'Failed':
      return 2;
    case 'Completed':
      return 1;
  }
}
export function needsPerson(kind: AttentionKind): boolean {
  return priority(kind) === 3;
}
