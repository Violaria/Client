import type { ModelDelta } from '../../app/events.ts';

/** Text of one reply as it streams. */
export interface Streamed {
  text: string;
  reasoning: string;
}
/** The replies of each Run that are not yet in the snapshot; `until` is the sequence of the event that committed one. */
export type Streams = Record<string, (Streamed & { until?: bigint })[]>;

/** Adds a fragment to the reply of its Run that is being written. */
export function extended(streams: Streams, { run, field, text }: ModelDelta): Streams {
  const replies = [...(streams[run] ?? [])];
  const last = replies.at(-1);
  const open = last && last.until === undefined ? replies.pop()! : { text: '', reasoning: '' };
  replies.push({ ...open, [field]: open[field] + text });
  return { ...streams, [run]: replies };
}

/** The reply of `run` was committed by the event at `sequence`; it stays until a snapshot holds it. */
export function committed(streams: Streams, run: string, sequence: string, cursor: string | undefined): Streams {
  const replies = streams[run];
  if (!replies) return streams;
  const until = BigInt(sequence);
  const marked = replies.map((reply) => (reply.until === undefined ? { ...reply, until } : reply));
  return held({ ...streams, [run]: marked }, cursor, () => false);
}

/** Drops what the snapshot at `cursor` holds, and every reply of a Run that has `ended`. */
export function held(streams: Streams, cursor: string | undefined, ended: (run: string) => boolean): Streams {
  const at = cursor === undefined ? undefined : BigInt(cursor);
  const left = Object.entries(streams)
    .filter(([run]) => !ended(run))
    .map(([run, replies]) => [
      run,
      replies.filter((reply) => reply.until === undefined || at === undefined || reply.until > at),
    ]);
  return Object.fromEntries(left.filter(([, replies]) => replies!.length > 0));
}

/** The text to show for each Run. */
export function streamedText(streams: Streams): Record<string, Streamed> {
  const shown = Object.entries(streams).map(([run, replies]): [string, Streamed] => [
    run,
    {
      text: replies.map((reply) => reply.text).join('\n\n'),
      reasoning: replies.map((reply) => reply.reasoning).join('\n\n'),
    },
  ]);
  return Object.fromEntries(shown.filter(([, { text, reasoning }]) => text.trim() || reasoning.trim()));
}
