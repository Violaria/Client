import type { PermissionRule, PermissionRuleCreate, PermissionRuleList, RunResolution } from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import type { Translate } from '../../l10n.ts';
import { validate } from '../../protocol.ts';

/** Where an approval's suggested rules are kept. */
export type RuleScope = 'Session' | 'Workspace';

/** Whether the caller may add permission rules to this Host. */
export function grants(api: Api): boolean {
  return supports(api, 'PermissionRules') && api.holds('Approvals:Auto');
}
export async function permissionRules(api: Api): Promise<PermissionRuleList> {
  const value = await api.request(route('ListPermissionRules'));
  validate('PermissionRuleList', value);
  return value as PermissionRuleList;
}
export async function addPermissionRule(api: Api, rule: PermissionRule, workspace: string): Promise<void> {
  const create: PermissionRuleCreate = { Rule: rule, WorkspaceId: workspace };
  await api.request(route('CreatePermissionRule'), create);
}
export async function removePermissionRule(api: Api, rule: string): Promise<void> {
  await api.request(route('DeletePermissionRule', { RuleId: rule }));
}
/** Says what became of the Run's calls of unknown outcome. */
export async function resolveRun(api: Api, run: string, outcome: RunResolution['Outcome']): Promise<void> {
  await api.request(route('ResolveRun', { RunId: run }), { Outcome: outcome });
}

export function quoted(word: string): string {
  return /^[\p{L}\p{N}\-_./:=@%+,]+$/u.test(word) ? word : `'${word.replaceAll("'", "'\\''")}'`;
}
/** What a rule covers, in words. */
export function ruleLabel(rule: PermissionRule, t: Translate): string {
  const covered = covers(rule, t);
  return rule.Device ? t('permissionRuleOnDevice', { Rule: covered, Device: rule.Device }) : covered;
}
function covers(rule: PermissionRule, t: Translate): string {
  if (rule.ReadOnly) return t('permissionRuleReadOnly');
  if (rule.Program)
    return [rule.Program, ...(rule.Arguments ?? []).map(quoted), ...(rule.More || !rule.Arguments ? ['…'] : [])].join(
      ' ',
    );
  if (rule.Recipients)
    return t('permissionRuleRecipients', { Tool: rule.Tool, Recipients: rule.Recipients.join(', ') });
  return rule.Path ? `${rule.Tool} ${rule.Path}` : t('permissionRuleTool', { Tool: rule.Tool });
}
