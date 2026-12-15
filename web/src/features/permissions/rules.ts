import type { PermissionRule } from '@armillary/protocol';
import type { IconName } from '../../app/Menu.tsx';

/** What a rule's calls have in common. */
export type RuleKind = 'command' | 'path' | 'recipients' | 'readOnly' | 'tool';
export const ruleKind = (rule: PermissionRule): RuleKind =>
  rule.ReadOnly ? 'readOnly' : rule.Program ? 'command' : rule.Path ? 'path' : rule.Recipients ? 'recipients' : 'tool';
export const ruleIcons: Record<RuleKind, IconName> = {
  command: 'task',
  path: 'file',
  recipients: 'mail',
  readOnly: 'eye',
  tool: 'parts',
};

/** The tools that change files, which a path rule covers together. */
const FILE_TOOLS = ['Edit', 'Write'];

/** The rules a form's text asks for: none while it is empty. `more` allows anything after a command's words. */
export function rulesOf(kind: RuleKind, text: string, more: boolean): PermissionRule[] {
  const value = text.trim();
  if (kind === 'readOnly') return [{ Tool: 'Exec', ReadOnly: true }];
  if (!value) return [];
  if (kind === 'tool') return [{ Tool: value }];
  if (kind === 'path') return FILE_TOOLS.map((Tool) => ({ Tool, Path: value }));
  if (kind === 'recipients') return [{ Tool: 'MailSend', Recipients: value.split(/[\s,]+/).filter(Boolean) }];
  const [program, ...words] = value.split(/\s+/);
  if (!more) return [{ Tool: 'Exec', Program: program!, Arguments: words }];
  return [{ Tool: 'Exec', Program: program!, ...(words.length ? { Arguments: words, More: true } : {}) }];
}

/** Whether two rules cover the same. */
export const sameRule = (left: PermissionRule, right: PermissionRule) => key(left) === key(right);
const key = (rule: PermissionRule) =>
  JSON.stringify([
    rule.Tool,
    rule.ReadOnly ?? false,
    rule.Program ?? null,
    rule.Arguments ?? null,
    rule.More ?? false,
    rule.Path ?? null,
    rule.Recipients ?? null,
    rule.Device ?? null,
  ]);

/** Rules many workspaces want, each added by one press. */
export const common: readonly { kind: RuleKind; text: string }[] = [
  { kind: 'readOnly', text: '' },
  { kind: 'path', text: '**' },
  { kind: 'command', text: 'git commit' },
  { kind: 'command', text: 'cargo' },
  { kind: 'command', text: 'npm' },
  { kind: 'command', text: 'python3' },
];
