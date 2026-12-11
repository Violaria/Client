import type { ToolDefinition } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';

// Display key a tool definition declares to the message that names it.
const displayMessages = {
  'File.Read': 'toolRead',
  'File.Glob': 'toolGlob',
  'File.Grep': 'toolGrep',
  'File.Inspect': 'toolInspectFile',
  'File.Write': 'toolWrite',
  'File.Edit': 'toolEdit',
  'Dialogue.Ask': 'toolAskUser',
  'Dialogue.EnterPlan': 'toolEnterPlan',
  'Dialogue.ExitPlan': 'toolExitPlan',
  WebBrowser: 'toolBrowser',
  EditorDiagnostics: 'toolEditor',
  PushNotification: 'toolNotification',
  NotebookEdit: 'toolEdit',
  Command: 'toolExec',
  'Capability.Call': 'callCapability',
} as const;

/**
 * The label of a tool call. The definition pinned under the call's name declares a display key, and the label is that
 * key's message. A display key without a message, and a call that names no pinned definition, are labelled by the
 * tool name: the Runtime records such a call under its own name.
 */
export function toolLabel(definitions: readonly ToolDefinition[], name: string, t: Translate): string {
  const attributes = definitions.find((definition) => definition.Name === name)?.Attributes;
  const displayKey = attributes?.DisplayKey ?? name;
  const label = Object.hasOwn(displayMessages, displayKey)
    ? t(displayMessages[displayKey as keyof typeof displayMessages])
    : name;
  // A worker tool that runs as a plain process says so after its name.
  return attributes?.Isolation === 'Process' ? t('toolProcessIsolated', { Tool: label }) : label;
}

// Arguments that say what a call works on, in the order a summary prefers them.
const SUBJECTS = [
  'Path',
  'file_path',
  'FilePath',
  'Command',
  'Pattern',
  'Query',
  'Url',
  'Prompt',
  'Question',
  'Name',
  'Id',
];
// Arguments that name the capability, Agent or Job a call hands its input to.
const NAMED = ['Binding', 'Agent', 'Kind'];

/** One line naming what a tool call works on, such as the file it reads or the command it runs. */
export function toolSubject(args: unknown): string | undefined {
  if (typeof args !== 'object' || args === null || Array.isArray(args)) return undefined;
  const record = args as Record<string, unknown>;
  const filled = (name: string) => {
    const value = record[name];
    return typeof value === 'string' && value.trim() ? value : undefined;
  };
  const first = (names: readonly string[]) => names.map(filled).find((value) => value !== undefined);
  const program = filled('Program');
  if (program !== undefined && Array.isArray(record.Arguments)) {
    const words = record.Arguments.map(String);
    // A shell given a script: the script is what runs.
    return line((words[0] === '-c' || words[0] === '-lc') && words[1] ? words[1] : [program, ...words].join(' '));
  }
  const subject = first(SUBJECTS);
  if (subject !== undefined) return line(subject);
  const named = [first(NAMED), toolSubject(record.Input)].filter((value) => value !== undefined);
  if (named.length) return line(named.join(' · '));
  const any = first(Object.keys(record));
  return any === undefined ? undefined : line(any);
}
function line(text: string) {
  const value = text.replace(/\s+/g, ' ').trim();
  return value.length > 120 ? value.slice(0, 119) + '…' : value;
}
