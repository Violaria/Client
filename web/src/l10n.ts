import { FluentBundle, FluentResource } from '@fluent/bundle';
import type { FluentVariable } from '@fluent/bundle';
import { DefaultLocale, Locales } from '@armillary/protocol';
import type { FaultClass, JobSummary, WorktreeState } from '@armillary/protocol';
import { catalogs } from './catalogs.ts';
import { Failure } from './protocol.ts';
import type { MessageArgs } from './messages.ts';

/** The tag of a language the Protocol registers. */
export type Language = (typeof Locales)[number][0];
/** Every registered language with its own name, in registry order. */
export const languages: ReadonlyArray<{ tag: Language; name: string }> = Locales.map(([tag, name]) => ({ tag, name }));
const primarySubtag = (tag: string) => tag.split('-')[0];

/** The registered language a BCP 47 tag selects: the same tag, else the first registered language with the same primary subtag, else the registered default. */
export function normalize(value: string): Language {
  const requested = value.toLowerCase().replaceAll('_', '-');
  const exact = Locales.find(([tag]) => tag.toLowerCase() === requested);
  const related = Locales.find(([tag]) => primarySubtag(tag.toLowerCase()) === primarySubtag(requested));
  return (exact ?? related)?.[0] ?? DefaultLocale;
}

/** Decodes the stored language preference: a registered tag, or null when none is stored. Any other value is a fault of client storage. */
export function storedLanguage(stored: string | null): Language | null {
  if (stored === null) {
    return null;
  }
  const registered = Locales.find(([tag]) => tag === stored);
  if (!registered) {
    throw new Failure('submission.storage', 'Stored language is not a registered language');
  }
  return registered[0];
}

export function translator(language: Language) {
  const bundle = new FluentBundle(language, { useIsolating: false });
  const issues = bundle.addResource(new FluentResource(catalogs[language]));
  if (issues.length) throw Error(issues.join(';'));
  return function t<K extends keyof MessageArgs>(
    key: K,
    ...values: keyof MessageArgs[K] extends never ? [] : [MessageArgs[K]]
  ): string {
    const message = bundle.getMessage(key);
    if (!message?.value) throw Error(`Missing translation: ${key}`);
    const errors: Error[] = [];
    const text = bundle.formatPattern(message.value, values[0] as Record<string, FluentVariable> | undefined, errors);
    if (errors.length) throw Error(`Invalid translation parameters: ${key}`);
    return text;
  };
}
export type Translate = ReturnType<typeof translator>;

/** The label of a worktree state; a failed worktree uses the shared failed state. */
export function worktreeStateText(t: Translate, state: WorktreeState): string {
  switch (state) {
    case 'creating':
      return t('worktreeStateCreating');
    case 'ready':
      return t('worktreeStateReady');
    case 'removing':
      return t('worktreeStateRemoving');
    case 'removed':
      return t('worktreeStateRemoved');
    case 'failed':
      return t('stateFailed');
  }
}
export function stateText(t: Translate, state: string): string {
  return Object.hasOwn(stateKeys, state) ? t(stateKeys[state as keyof typeof stateKeys]) : state;
}
export type Tone = 'good' | 'run' | 'wait' | 'bad';
const tones: Record<string, Tone> = {
  completed: 'good',
  approved: 'good',
  ready: 'good',
  enabled: 'good',
  consumed: 'good',
  captured: 'good',
  exited: 'good',
  active: 'run',
  running: 'run',
  queued: 'run',
  submitted: 'run',
  scheduled: 'run',
  pausing: 'run',
  closing: 'run',
  waiting: 'wait',
  waitingApproval: 'wait',
  awaitingPermission: 'wait',
  pending: 'wait',
  paused: 'wait',
  blocked: 'wait',
  reconcileRequired: 'wait',
  failed: 'bad',
  cancelled: 'bad',
  interrupted: 'bad',
  denied: 'bad',
  expired: 'bad',
  timedOut: 'bad',
  exhausted: 'bad',
  revoked: 'bad',
  unavailable: 'bad',
  missed: 'bad',
};
/** The colour family a state is shown in; neutral states have none. */
export function stateTone(state: string): Tone | undefined {
  return Object.hasOwn(tones, state) ? tones[state] : undefined;
}
// Wire state value to message key.
const stateKeys = {
  exited: 'stateExited',
  timedOut: 'stateTimedOut',
  exhausted: 'stateExhausted',
  revoked: 'stateRevoked',
  unavailable: 'stateUnavailable',
  captured: 'stateCaptured',
  omitted: 'stateOmitted',
  waitingApproval: 'stateAwaitingPermission',
  scheduled: 'stateScheduled',
  stopped: 'stateStopped',
  blocked: 'stateBlocked',
  consumed: 'stateConsumed',
  withdrawn: 'stateWithdrawn',
  enabled: 'stateEnabled',
  deleted: 'stateDeleted',
  missed: 'stateMissed',
  submitted: 'stateSubmitted',
  waiting: 'stateWaiting',
  ready: 'stateReady',
  skipped: 'stateSkipped',
  active: 'stateActive',
  pausing: 'statePausing',
  paused: 'statePaused',
  closing: 'stateClosing',
  closed: 'stateClosed',
  queued: 'stateQueued',
  running: 'stateRunning',
  awaitingPermission: 'stateAwaitingPermission',
  completed: 'stateCompleted',
  cancelled: 'stateCancelled',
  failed: 'stateFailed',
  interrupted: 'stateInterrupted',
  reconcileRequired: 'stateReconcileRequired',
  pending: 'statePending',
  approved: 'stateApproved',
  denied: 'stateDenied',
  expired: 'stateExpired',
  disabled: 'stateDisabled',
  unknown: 'stateUnknown',
} as const;

/** What the text of a fault may name: the address of the Host and the code of the fault. */
interface FaultContext {
  server: string;
  code: string;
}
/** A message whose arguments, if it takes any, are all fields of the fault context. */
type FaultMessage = {
  [Key in keyof MessageArgs]: keyof MessageArgs[Key] extends keyof FaultContext ? Key : never;
}[keyof MessageArgs];

// Exact fault code to its own text, for the codes whose text says more than the text of their domain. The first group
// are codes this page raises itself; the second are Host codes.
const codeMessages: Record<string, FaultMessage> = {
  'submission.storage': 'submissionStorage',
  'submission.pending': 'submissionPending',
  'submission.busy': 'submissionBusy',
  'submission.empty': 'submissionEmpty',
  'submission.lock': 'submissionLock',
  'config.input': 'configInput',
  'config.storage': 'configStorage',
  'config.uncertain': 'configUncertain',
  'agent.unsupported': 'agentUnsupported',
  'gateway.probeDisabled': 'gatewayProbeNoPolicy',
  'gateway.probeInterval': 'gatewayProbeBusy',
  'gateway.unsupported': 'gatewayUnsupported',
  'binding.nativeToolUnsupported': 'bindingToolUnsupported',
  'binding.mediaUnsupported': 'bindingMediaUnsupported',
  'mcp.unsupported': 'mcpUnsupported',
  'hook.unsupported': 'hookUnsupported',
  'notes.unreadable': 'notesUnreadable',
  'memory.encoding': 'sourceMemoryEncodingError',
  'memory.pending': 'sourceMemoryPending',
  'memory.unsupported': 'sourceMemoryUnsupported',
  'research.unsupported': 'researchUnsupported',
  'trigger.uncertain': 'triggerPending',
  'workbench.layout': 'workbenchLayoutError',

  'approval.previewMismatch': 'approvalPreviewError',
  'auth.scopeMissing': 'authScopeMissing',
  'auth.keyInvalid': 'authKeyEnded',
  'auth.keyExpired': 'authKeyEnded',
  'auth.keyRevoked': 'authKeyEnded',
  'auth.principalDisabled': 'authPrincipalDisabled',
  'auth.passwordInvalid': 'authPasswordInvalid',
  'auth.loginThrottled': 'authLoginThrottled',
  'auth.delegationExceeded': 'authDelegationExceeded',
  'budget.legacyAttempt': 'budgetLegacyAttempt',
  'config.nameConflict': 'recipeNameTaken',
  'config.revisionConflict': 'configConflict',
  'exec.changed': 'commandChanged',
  'exec.previewChanged': 'commandChanged',
  'exec.timeout': 'commandTimeoutError',
  'file.conflict': 'fileVersionConflict',
  'file.match': 'fileEditMatch',
  'model.generationTimeout': 'modelGenerationTimeoutError',
  'model.outputLimit': 'modelOutputLimitError',
  'permission.execApproval': 'commandApprovalRequired',
  'search.pattern': 'searchPatternError',
  'workflow.signalConflict': 'workflowSignalError',
  'workflow.signalKey': 'workflowSignalError',
  'workflow.signalName': 'workflowSignalError',
  'workflow.signalState': 'workflowSignalError',
  'workflow.waitNotFound': 'workflowSignalError',
};

// Fault domain, the first segment of a code, to the text of every code in it that has no text of its own.
const domainMessages: Record<string, FaultMessage> = {
  agent: 'agentError',
  approval: 'approvalError',
  argument: 'argumentError',
  artifact: 'storageError',
  auth: 'authError',
  call: 'callError',
  controls: 'controlsError',
  principal: 'principalError',
  capability: 'capabilityError',
  compaction: 'errorCompaction',
  config: 'configError',
  connection: 'connectionError',
  cron: 'cronError',
  events: 'protocolError',
  file: 'fileError',
  gateway: 'gatewayError',
  input: 'inputError',
  mcp: 'mcpError',
  hook: 'hookError',
  memory: 'sourceMemoryError',
  model: 'modelError',
  permission: 'permissionError',
  platform: 'platformError',
  protocol: 'protocolError',
  research: 'researchError',
  run: 'sessionError',
  session: 'sessionError',
  skill: 'skillCommandError',
  storage: 'storageError',
  task: 'taskError',
  trigger: 'triggerError',
  worker: 'workerError',
  workflow: 'workflowError',
};

// Fault class to the text of every code whose domain has no text. Every class the Protocol registers has one.
const classMessages: Record<FaultClass, FaultMessage> = {
  invalid: 'invalidError',
  unauthorized: 'authError',
  forbidden: 'permissionError',
  notFound: 'notFoundError',
  conflict: 'conflictError',
  limit: 'limitError',
  internal: 'storageError',
  unsupported: 'unsupportedError',
  upstream: 'modelError',
  unavailable: 'unavailableError',
  timeout: 'timeoutError',
};

function own<Value>(table: Record<string, Value>, key: string): Value | undefined {
  return Object.hasOwn(table, key) ? table[key] : undefined;
}

/** The text shown for a fault: the text of its exact code, else the text of its domain, else the text of its class. */
export function errorText(t: Translate, fault: { code: string; class: FaultClass }, server: string): string {
  const [domain = ''] = fault.code.split('.');
  const key = own(codeMessages, fault.code) ?? own(domainMessages, domain) ?? classMessages[fault.class];
  // Every fault message draws its arguments from the same context, so one call formats any of them.
  const format = t as (key: FaultMessage, context: FaultContext) => string;
  return format(key, { server, code: fault.code });
}

/** Why a queued Job waits, or null when its Host reports no reason. */
export function admissionText(t: Translate, summary: JobSummary): string | null {
  const admission = summary.admission;
  if (!admission) return null;
  const since = formatDate(admission.since);
  if (admission.waitingFor === 'workspace') {
    switch (admission.holder) {
      case 'job':
        return t('jobWaitingWorkspaceJob', { job: admission.holderJobId ?? '', since });
      case 'otherSession':
        return t('jobWaitingWorkspaceOtherSession', { since });
      case 'run':
        return t('jobWaitingWorkspaceRun', { since });
      case 'external':
        return t('jobWaitingWorkspaceExternal', { since });
      default:
        return t('jobWaitingWorkspace', { since });
    }
  }
  if (admission.waitingFor === 'sessionQuota') return t('jobWaitingSessionQuota', { since });
  if (admission.waitingFor === 'principalQuota') return t('jobWaitingPrincipalQuota', { since });
  return t('jobWaitingHostCapacity', { since });
}

/** A time as `YYYY-MM-DD HH:MM UTC`, with seconds when asked, from ISO text or Unix milliseconds. */
export function formatDate(value: string | number, seconds = false): string {
  const date = new Date(value);
  if (Number.isNaN(date.valueOf())) throw Error('Invalid timestamp');
  const pad = (part: number, width = 2) => String(part).padStart(width, '0');
  const time = `${pad(date.getUTCHours())}:${pad(date.getUTCMinutes())}${seconds ? `:${pad(date.getUTCSeconds())}` : ''}`;
  return `${pad(date.getUTCFullYear(), 4)}-${pad(date.getUTCMonth() + 1)}-${pad(date.getUTCDate())} ${time} UTC`;
}
