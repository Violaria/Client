import { ParseSkillCommand } from '@armillary/protocol';
import type { SkillDefinition, SkillInvocation, RunRequest, RunView } from '@armillary/protocol';
import { Failure } from '../../protocol.ts';
import type { Snapshot } from '../../protocol.ts';
/** The part of a Session snapshot that pins its skills; null while the snapshot of a Session is still loading. */
type SkillSource = Pick<Snapshot, 'ConfigSnapshot'> | null;
/** The skills a Session pins. A Session whose snapshot is still loading offers none. */
export function skillCatalog(snapshot: SkillSource): Record<string, SkillDefinition> {
  if (!snapshot) {
    return {};
  }
  return snapshot.ConfigSnapshot.SkillDefinitions ?? {};
}
export function skillInput(input: string, snapshot: SkillSource): { Input: string; Skill?: SkillInvocation } {
  const start = input.length - input.trimStart().length,
    tail = input.slice(start);
  if (tail.startsWith('//')) return { Input: input.slice(0, start) + tail.slice(1) };
  if (!tail.startsWith('/')) return { Input: input };
  const skill = ParseSkillCommand(input),
    catalog = skillCatalog(snapshot),
    definition = skill && Object.hasOwn(catalog, skill.Skill) ? catalog[skill.Skill] : undefined;
  if (!skill || !definition || definition.UserInvocable === false)
    throw new Failure('Skill.Command', 'Unavailable skill command; use // for literal text');
  return { Input: input, Skill: skill };
}
/** The IANA zone this browser's system is set to, reported with every input. */
export function clientTimeZone(): { TimeZone?: string } {
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  return zone && zone.length <= 64 ? { TimeZone: zone } : {};
}
export function inputDraft(input: string, skill?: SkillInvocation): string {
  const start = input.length - input.trimStart().length;
  return !skill && input.slice(start).startsWith('/') ? input.slice(0, start) + '/' + input.slice(start) : input;
}
export function bashScript(input: string): string | undefined {
  const tail = input.trimStart();
  return /^!\s/u.test(tail) ? tail.slice(1).trimStart() : undefined;
}
export function runInput(input: string, snapshot: SkillSource, prior?: RunView): RunRequest {
  if (prior?.State === 'Interrupted' && prior.Compaction)
    return { Input: '/compact', Compaction: structuredClone(prior.Compaction), AttemptOf: prior.Id };
  const command = /^\/compact(?:\s|$)/u.exec(input.trim());
  if (command) {
    const instructions = input.trim().slice(8).trim();
    return {
      Input: '/compact',
      Compaction: instructions ? { Instructions: instructions } : {},
      ...(prior?.State === 'Interrupted' ? { AttemptOf: prior.Id } : {}),
    };
  }
  const script = bashScript(input);
  if (script !== undefined) {
    if (!script.trim()) throw new Failure('Request.Invalid', 'Bash mode requires a script');
    if (!snapshot?.ConfigSnapshot.WorkflowDefinitions?.bash)
      throw new Failure('Workflow.Input', 'This Session has no pinned bash workflow');
    return {
      Input: input,
      Workflow: { Workflow: 'bash', Input: { script } },
      ...(prior?.State === 'Interrupted' ? { AttemptOf: prior.Id } : {}),
    };
  }
  const request = skillInput(input, snapshot);
  return {
    ...request,
    ...(prior?.State === 'Interrupted'
      ? {
          AttemptOf: prior.Id,
          ...(prior.Workflow ? { Workflow: prior.Workflow } : {}),
          ...(prior.Controls ? { Controls: structuredClone(prior.Controls) } : {}),
        }
      : {}),
  };
}
export function sameSkill(a?: SkillInvocation, b?: SkillInvocation): boolean {
  return a?.Skill === b?.Skill && a?.Args === b?.Args;
}
