// The notice queue is adapted from herdr `src/client/shell/notification_policy.rs` at commit ee5bfb5
// (https://github.com/herdrdev/herdr), Copyright the herdr authors, licensed under the Apache License, Version 2.0,
// as the terminal's cli/src/workbench/notification.rs is. The register in docs/migration/Herdr代码复用.md lists the
// changes and their tests.
/** What the person is told about attention events, and how long. */
import type { AttentionEvent, AttentionItem } from '@armillary/protocol';
import { needsPerson } from './priority.ts';

/** What a client does with one attention event: whether to notify, and the seen cursor to move the viewed Session to. */
export interface Decision {
  notify: boolean;
  markSeen: string | null;
}
/** The Protocol notification rule. `viewing` is the Session the person views. */
export function decide(event: AttentionEvent, viewing: string | null): Decision {
  const quiet = { notify: false, markSeen: null };
  const item = event.Kind === 'Attention.Upserted' ? event.Item : undefined;
  if (!item) return quiet;
  if (needsPerson(item.Kind)) return { notify: true, markSeen: null };
  // A sub-agent's outcome rolls up into its parent execution.
  if (item.Subject.Kind === 'AgentExecution') return quiet;
  if (viewing === null || item.Subject.SessionId !== viewing) return { notify: true, markSeen: null };
  return {
    notify: false,
    markSeen: item.Kind === 'Completed' || item.Kind === 'Failed' ? (item.SessionSequence ?? null) : null,
  };
}

const MAX_QUEUED = 8;
/** How long a notice of a kind stays, in milliseconds: what needs the person longer than an outcome. */
function duration(item: AttentionItem): number {
  return needsPerson(item.Kind) ? 8000 : 5000;
}
/** The notice shown and those waiting their turn. Times are milliseconds on one clock. */
export class Notices {
  private shown: { item: AttentionItem; until: number } | null = null;
  private queued: AttentionItem[] = [];
  /** Shows `item` now, or queues it behind the shown one; the oldest waiting notice gives way when the queue is full. */
  push(item: AttentionItem, now: number): void {
    if (!this.shown) {
      this.shown = { item, until: now + duration(item) };
      return;
    }
    if (this.queued.length === MAX_QUEUED) this.queued.shift();
    this.queued.push(item);
  }
  /** Drops a notice whose item went away, shown or waiting. */
  retire(itemId: string, now: number): void {
    this.queued = this.queued.filter((item) => item.Id !== itemId);
    if (this.shown?.item.Id === itemId) {
      this.shown = null;
      this.promote(now);
    }
  }
  /** Ends the shown notice once its time is up and shows the next one. */
  tick(now: number): void {
    if (this.shown && this.shown.until <= now) {
      this.shown = null;
      this.promote(now);
    }
  }
  /** Ends the shown notice at once, as when the person dismisses it. */
  dismiss(now: number): void {
    this.shown = null;
    this.promote(now);
  }
  private promote(now: number): void {
    const item = this.queued.shift();
    if (item) this.shown = { item, until: now + duration(item) };
  }
  visible(): AttentionItem | null {
    return this.shown?.item ?? null;
  }
  waiting(): number {
    return this.queued.length;
  }
}
