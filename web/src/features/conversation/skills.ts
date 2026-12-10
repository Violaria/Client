import { parseSkillCommand } from '@armillary/protocol';
import type { SkillDefinition, SkillInvocation, RunRequest, RunView } from '@armillary/protocol';
import { Failure } from '../../protocol.ts';
import type { Snapshot } from '../../protocol.ts';
/** The part of a Session snapshot that pins its skills; null while the snapshot of a Session is still loading. */
type SkillSource = Pick<Snapshot, 'configSnapshot'> | null;
/** The skills a Session pins. A Session whose snapshot is still loading offers none. */
export function skillCatalog(snapshot: SkillSource): Record<string, SkillDefinition> {
  if (!snapshot) {
    return {};
  }
  return snapshot.configSnapshot.skillDefinitions ?? {};
}
export function skillInput(input: string, snapshot: SkillSource): { input: string; skill?: SkillInvocation } {
  const start = input.length - input.trimStart().length,
    tail = input.slice(start);
  if (tail.startsWith('//')) return { input: input.slice(0, start) + tail.slice(1) };
  if (!tail.startsWith('/')) return { input };
  const skill = parseSkillCommand(input),
    catalog = skillCatalog(snapshot),
    definition = skill && Object.hasOwn(catalog, skill.skill) ? catalog[skill.skill] : undefined;
  if (!skill || !definition || definition.userInvocable === false)
    throw new Failure('skill.command', 'Unavailable skill command; use // for literal text');
  return { input, skill };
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
  if (prior?.state === 'interrupted' && prior.compaction)
    return { input: '/compact', compaction: structuredClone(prior.compaction), attemptOf: prior.id };
  const command = /^\/compact(?:\s|$)/u.exec(input.trim());
  if (command) {
    const instructions = input.trim().slice(8).trim();
    return {
      input: '/compact',
      compaction: instructions ? { instructions } : {},
      ...(prior?.state === 'interrupted' ? { attemptOf: prior.id } : {}),
    };
  }
  const script = bashScript(input);
  if (script !== undefined) {
    if (!script.trim()) throw new Failure('request.invalid', 'Bash mode requires a script');
    if (!snapshot?.configSnapshot.workflowDefinitions?.bash)
      throw new Failure('workflow.input', 'This Session has no pinned bash workflow');
    return {
      input,
      workflow: { workflow: 'bash', input: { script } },
      ...(prior?.state === 'interrupted' ? { attemptOf: prior.id } : {}),
    };
  }
  const request = skillInput(input, snapshot);
  return {
    ...request,
    ...(prior?.state === 'interrupted'
      ? {
          attemptOf: prior.id,
          ...(prior.workflow ? { workflow: prior.workflow } : {}),
          ...(prior.controls ? { controls: structuredClone(prior.controls) } : {}),
        }
      : {}),
  };
}
export function sameSkill(a?: SkillInvocation, b?: SkillInvocation): boolean {
  return a?.skill === b?.skill && a?.args === b?.args;
}
