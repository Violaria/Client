import type { ToolDefinition } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';

// Display key a tool definition declares to the message that names it.
const displayMessages = {
  'file.read': 'toolRead',
  'file.glob': 'toolGlob',
  'file.grep': 'toolGrep',
  'file.inspect': 'toolInspectFile',
  'file.write': 'toolWrite',
  'file.edit': 'toolEdit',
  'dialogue.ask': 'toolAskUser',
  'dialogue.enterPlan': 'toolEnterPlan',
  'dialogue.exitPlan': 'toolExitPlan',
  WebBrowser: 'toolBrowser',
  EditorDiagnostics: 'toolEditor',
  PushNotification: 'toolNotification',
  NotebookEdit: 'toolEdit',
  command: 'toolExec',
  'capability.call': 'callCapability',
} as const;

/**
 * The label of a tool call. The definition pinned under the call's name declares a display key, and the label is that
 * key's message. A display key without a message, and a call that names no pinned definition, are labelled by the
 * tool name: the Runtime records such a call under its own name.
 */
export function toolLabel(definitions: readonly ToolDefinition[], name: string, t: Translate): string {
  const attributes = definitions.find((definition) => definition.name === name)?.attributes;
  const displayKey = attributes?.displayKey ?? name;
  const label = Object.hasOwn(displayMessages, displayKey)
    ? t(displayMessages[displayKey as keyof typeof displayMessages])
    : name;
  // A worker tool that runs as a plain process says so after its name.
  return attributes?.isolation === 'process' ? t('toolProcessIsolated', { tool: label }) : label;
}

// Arguments that say what a call works on, in the order a summary prefers them.
const SUBJECTS = [
  'path',
  'file_path',
  'filePath',
  'command',
  'pattern',
  'query',
  'url',
  'prompt',
  'question',
  'name',
  'id',
];
// Arguments that name the capability, Agent or Job a call hands its input to.
const NAMED = ['binding', 'agent', 'kind'];

/** One line naming what a tool call works on, such as the file it reads or the command it runs. */
export function toolSubject(args: unknown): string | undefined {
  if (typeof args !== 'object' || args === null || Array.isArray(args)) return undefined;
  const record = args as Record<string, unknown>;
  const filled = (name: string) => {
    const value = record[name];
    return typeof value === 'string' && value.trim() ? value : undefined;
  };
  const first = (names: readonly string[]) => names.map(filled).find((value) => value !== undefined);
  const program = filled('program');
  if (program !== undefined && Array.isArray(record.arguments)) {
    const words = record.arguments.map(String);
    // A shell given a script: the script is what runs.
    return line((words[0] === '-c' || words[0] === '-lc') && words[1] ? words[1] : [program, ...words].join(' '));
  }
  const subject = first(SUBJECTS);
  if (subject !== undefined) return line(subject);
  const named = [first(NAMED), toolSubject(record.input)].filter((value) => value !== undefined);
  if (named.length) return line(named.join(' · '));
  const any = first(Object.keys(record));
  return any === undefined ? undefined : line(any);
}
function line(text: string) {
  const value = text.replace(/\s+/g, ' ').trim();
  return value.length > 120 ? value.slice(0, 119) + '…' : value;
}
