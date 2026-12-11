/** What a remembered source is, told from its version and its text. */
import type { MemorySourceActor, MemorySourceKind, MemorySourceVersion } from '@armillary/protocol';
import type { IconName } from '../../app/Menu.tsx';

/** The sources shown: all, what was said, what tools returned, or texts. */
export const shelves = ['All', 'Messages', 'Tools', 'Documents'] as const;
export type Shelf = (typeof shelves)[number];

export function onShelf(shelf: Shelf, kind: MemorySourceKind): boolean {
  switch (shelf) {
    case 'All':
      return true;
    case 'Messages':
      return kind === 'Message';
    case 'Tools':
      return kind === 'ToolResult';
    case 'Documents':
      return kind === 'Document' || kind === 'CuratedNote';
  }
}
export function sourceIcon({
  Kind: kind,
  Actor: actor,
}: {
  Kind: MemorySourceKind;
  Actor: MemorySourceActor;
}): IconName {
  switch (kind) {
    case 'Message':
      return actor === 'User' ? 'person' : 'spark';
    case 'ToolResult':
      return 'task';
    case 'Document':
      return 'file';
    case 'CuratedNote':
      return 'memory';
  }
}
/** What a source is called where its text does not say: a text by its own name, else the record it was taken from. */
export function sourceName({ Source: source, Provenance: provenance }: MemorySourceVersion): string {
  return provenance.Kind === 'Document' || provenance.Kind === 'CuratedNote' ? source.SourceId : '';
}

export interface ToolCall {
  name: string;
  /** What it was asked, and what it returned. */
  asked: string;
  /** The plain arguments, on one line. */
  hint: string;
  returned: string;
  failed: boolean;
}
type Data = Record<string, unknown>;
const data = (value: unknown): Data =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Data) : {};
/** A field by its name. Records of an earlier Protocol begin it in lower case. */
const field = (value: Data, name: string): unknown => value[name] ?? value[name[0]!.toLowerCase() + name.slice(1)];
const written = (value: unknown): string =>
  value === undefined || value === null ? '' : typeof value === 'string' ? value : JSON.stringify(value, null, 2);

/** What a program printed, where a record holds it. */
function printed(value: unknown): string {
  return ['Text', 'Stdout', 'Stderr']
    .map((name) => field(data(value), name))
    .filter((text): text is string => typeof text === 'string' && text.trim() !== '')
    .join('\n');
}

/** The call a tool result records; nothing when the text is no such record. */
export function toolCall(content: string): ToolCall | undefined {
  let record: Data;
  try {
    record = data(JSON.parse(content));
  } catch {
    return undefined;
  }
  const call = data(field(record, 'Call'));
  const result = data(field(record, 'Result'));
  const name = field(call, 'Name');
  if (typeof name !== 'string') return undefined;
  const given = Object.entries(data(field(call, 'Arguments')));
  // One argument alone says it all: a command, a path, a question.
  const asked = given
    .map(([key, value]) => (given.length > 1 ? `${key}: ${written(value)}` : written(value)))
    .join('\n');
  const output = field(result, 'Content');
  return {
    name,
    asked,
    hint: given
      .map(([, value]) => value)
      .filter((value) => typeof value === 'string' || typeof value === 'number')
      .join(' · '),
    returned: printed(output) || written(output),
    failed: field(result, 'IsError') === true,
  };
}
export interface Notice {
  of: 'Job' | 'AgentExecution';
  state: string;
  /** What it printed, and all it reports. */
  text: string;
  record: string;
}
/** The notice a Job or a Subagent sent into the conversation as it ended; nothing when the text is no such notice. */
export function notice(content: string): Notice | undefined {
  if (!content.startsWith('{')) return undefined;
  let record: Data;
  try {
    record = data(JSON.parse(content));
  } catch {
    return undefined;
  }
  const of = field(record, 'JobId') ? 'Job' : field(record, 'AgentId') ? 'AgentExecution' : undefined;
  const state = field(record, 'State');
  if (!of || typeof state !== 'string') return undefined;
  let told = field(record, 'Summary');
  try {
    if (typeof told === 'string') told = JSON.parse(told);
  } catch {
    // A summary in plain words is told as it stands.
  }
  return {
    of,
    state: state[0]!.toUpperCase() + state.slice(1),
    text: typeof told === 'string' ? told : printed(told),
    record: written(told ?? record),
  };
}
/** The first words of a text, on one line. */
export function brief(text: string): string {
  return text.slice(0, 400).replace(/\s+/gu, ' ').trim();
}
