import type { PermissionRule, PermissionRuleList, RunResolution } from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import type { Translate } from '../../l10n.ts';
import { validate } from '../../protocol.ts';

/** Where an approval's suggested rules are kept. */
export type RuleScope = 'session' | 'workspace';

/** Whether the caller may add permission rules to this Host. */
export function grants(api: Api): boolean {
  return supports(api, 'permissionRules') && api.holds('approvals:auto');
}
export async function permissionRules(api: Api): Promise<PermissionRuleList> {
  const value = await api.request(route('listPermissionRules'));
  validate('PermissionRuleList', value);
  return value as PermissionRuleList;
}
export async function removePermissionRule(api: Api, rule: string): Promise<void> {
  await api.request(route('deletePermissionRule', { ruleId: rule }));
}
/** Says what became of the Run's calls of unknown outcome. */
export async function resolveRun(api: Api, run: string, outcome: RunResolution['outcome']): Promise<void> {
  await api.request(route('resolveRun', { runId: run }), { outcome });
}

export function quoted(word: string): string {
  return /^[\p{L}\p{N}\-_./:=@%+,]+$/u.test(word) ? word : `'${word.replaceAll("'", "'\\''")}'`;
}
/** What a rule covers, in words. */
export function ruleLabel(rule: PermissionRule, t: Translate): string {
  if (rule.readOnly) return t('permissionRuleReadOnly');
  if (rule.program)
    return [rule.program, ...(rule.arguments ?? []).map(quoted), ...(rule.more || !rule.arguments ? ['…'] : [])].join(
      ' ',
    );
  return rule.path ? `${rule.tool} ${rule.path}` : t('permissionRuleTool', { tool: rule.tool });
}
