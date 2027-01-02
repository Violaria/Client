import { FluentBundle, FluentResource } from '@fluent/bundle';
import type { FluentVariable } from '@fluent/bundle';
import type { FaultClass, JobSummary, WorktreeState } from '@armillary/protocol';
import { catalogs, defaultLanguage, languages as catalogLanguages } from './catalogs.ts';
import { Failure } from './protocol.ts';
import type { MessageArgs } from './messages.ts';

/** The tag of an interface language: one for each folder under `locales/`. */
export type Language = (typeof catalogLanguages)[number]['tag'];
/** Every interface language with its own name and reading direction, in the order of its tag. */
export const languages: ReadonlyArray<{ tag: Language; name: string; dir: 'ltr' | 'rtl' }> = catalogLanguages;

/**
 * A tag in lower case, split into its primary language and its script, written or implied. Chinese of Taiwan, Hong
 * Kong and Macao is written in Traditional characters, other Chinese in Simplified ones.
 */
function subtags(value: string) {
  const tag = value.split(/[.@]/)[0]!.replaceAll('_', '-').toLowerCase();
  const [primary = '', ...rest] = tag.split('-');
  const script =
    rest.find((part) => part.length === 4) ??
    (primary === 'zh' ? (rest.some((part) => ['tw', 'hk', 'mo'].includes(part)) ? 'hant' : 'hans') : undefined);
  return { tag, primary, script };
}

/** The language a BCP 47 tag selects: the same tag, else one of the same language and script, else one of the same language, else the default. */
export function normalize(value: string): Language {
  const requested = subtags(value);
  const candidates = languages.map(({ tag }) => ({ language: tag, ...subtags(tag) }));
  return (
    (
      candidates.find((candidate) => candidate.tag === requested.tag) ??
      candidates.find(
        (candidate) =>
          requested.script && candidate.primary === requested.primary && candidate.script === requested.script,
      ) ??
      candidates.find((candidate) => candidate.primary === requested.primary)
    )?.language ?? (defaultLanguage as Language)
  );
}

/** Decodes the stored language preference: an interface language, or null when none is stored. Any other value is a fault of client storage. */
export function storedLanguage(stored: string | null): Language | null {
  if (stored === null) {
    return null;
  }
  const known = languages.find(({ tag }) => tag === stored);
  if (!known) {
    throw new Failure('Submission.Storage', 'Stored language is not an interface language');
  }
  return known.tag;
}

/** The reading direction of `language`. */
export const direction = (language: Language) => languages.find(({ tag }) => tag === language)?.dir ?? 'ltr';

function bundle(language: Language) {
  const bundle = new FluentBundle(language, { useIsolating: false });
  const issues = bundle.addResource(new FluentResource(catalogs[language]));
  if (issues.length) throw Error(issues.join(';'));
  return bundle;
}

export function translator(language: Language) {
  const own = bundle(language);
  // A message this language lacks is shown in the default language.
  const fallback = language === defaultLanguage ? own : bundle(defaultLanguage as Language);
  return function t<K extends keyof MessageArgs>(
    key: K,
    ...values: keyof MessageArgs[K] extends never ? [] : [MessageArgs[K]]
  ): string {
    const source = own.hasMessage(key) ? own : fallback;
    const message = source.getMessage(key);
    if (!message?.value) throw Error(`Missing translation: ${key}`);
    const errors: Error[] = [];
    const text = source.formatPattern(message.value, values[0] as Record<string, FluentVariable> | undefined, errors);
    if (errors.length) throw Error(`Invalid translation parameters: ${key}`);
    return text;
  };
}
export type Translate = ReturnType<typeof translator>;

/** The label of a worktree state; a failed worktree uses the shared failed state. */
export function worktreeStateText(t: Translate, state: WorktreeState): string {
  switch (state) {
    case 'Creating':
      return t('worktreeStateCreating');
    case 'Ready':
      return t('worktreeStateReady');
    case 'Removing':
      return t('worktreeStateRemoving');
    case 'Removed':
      return t('worktreeStateRemoved');
    case 'Failed':
      return t('stateFailed');
  }
}
export function stateText(t: Translate, state: string): string {
  return Object.hasOwn(stateKeys, state) ? t(stateKeys[state as keyof typeof stateKeys]) : state;
}
export type Tone = 'good' | 'run' | 'wait' | 'bad';
const tones: Record<string, Tone> = {
  Completed: 'good',
  Approved: 'good',
  Ready: 'good',
  Enabled: 'good',
  Consumed: 'good',
  Captured: 'good',
  Exited: 'good',
  Active: 'run',
  Running: 'run',
  Queued: 'run',
  Submitted: 'run',
  Scheduled: 'run',
  Pausing: 'run',
  Closing: 'run',
  Waiting: 'wait',
  WaitingApproval: 'wait',
  AwaitingPermission: 'wait',
  Pending: 'wait',
  Paused: 'wait',
  Blocked: 'wait',
  ReconcileRequired: 'wait',
  Failed: 'bad',
  Cancelled: 'bad',
  Interrupted: 'bad',
  Denied: 'bad',
  Expired: 'bad',
  TimedOut: 'bad',
  Exhausted: 'bad',
  Revoked: 'bad',
  Unavailable: 'bad',
  Missed: 'bad',
};
/** The colour family a state is shown in; neutral states have none. */
export function stateTone(state: string): Tone | undefined {
  return Object.hasOwn(tones, state) ? tones[state] : undefined;
}
// Wire state value to message key.
const stateKeys = {
  Exited: 'stateExited',
  TimedOut: 'stateTimedOut',
  Exhausted: 'stateExhausted',
  Revoked: 'stateRevoked',
  Unavailable: 'stateUnavailable',
  Captured: 'stateCaptured',
  Omitted: 'stateOmitted',
  WaitingApproval: 'stateAwaitingPermission',
  Scheduled: 'stateScheduled',
  Stopped: 'stateStopped',
  Blocked: 'stateBlocked',
  Consumed: 'stateConsumed',
  Withdrawn: 'stateWithdrawn',
  Enabled: 'stateEnabled',
  Deleted: 'stateDeleted',
  Missed: 'stateMissed',
  Submitted: 'stateSubmitted',
  Waiting: 'stateWaiting',
  Ready: 'stateReady',
  Skipped: 'stateSkipped',
  Active: 'stateActive',
  Pausing: 'statePausing',
  Paused: 'statePaused',
  Closing: 'stateClosing',
  Closed: 'stateClosed',
  Queued: 'stateQueued',
  Running: 'stateRunning',
  AwaitingPermission: 'stateAwaitingPermission',
  Completed: 'stateCompleted',
  Cancelled: 'stateCancelled',
  Failed: 'stateFailed',
  Interrupted: 'stateInterrupted',
  ReconcileRequired: 'stateReconcileRequired',
  Pending: 'statePending',
  Approved: 'stateApproved',
  Denied: 'stateDenied',
  Expired: 'stateExpired',
  Disabled: 'stateDisabled',
  Unknown: 'stateUnknown',
} as const;

/** What the text of a fault may name: the address of the Host and the code of the fault. */
interface FaultContext {
  Server: string;
  Code: string;
}
/** A message whose arguments, if it takes any, are all fields of the fault context. */
type FaultMessage = {
  [Key in keyof MessageArgs]: keyof MessageArgs[Key] extends keyof FaultContext ? Key : never;
}[keyof MessageArgs];

// Exact fault code to its own text, for the codes whose text says more than the text of their domain. The first group
// are codes this page raises itself; the second are Host codes.
const codeMessages: Record<string, FaultMessage> = {
  'Submission.Storage': 'submissionStorage',
  'Submission.Pending': 'submissionPending',
  'Submission.Busy': 'submissionBusy',
  'Submission.Empty': 'submissionEmpty',
  'Submission.Lock': 'submissionLock',
  'Config.Input': 'configInput',
  'Config.Storage': 'configStorage',
  'Config.Uncertain': 'configUncertain',
  'Agent.Unsupported': 'agentUnsupported',
  'Gateway.RateLimited': 'gatewayRateLimited',
  'Gateway.ProbeDisabled': 'gatewayProbeNoPolicy',
  'Gateway.ProbeInterval': 'gatewayProbeBusy',
  'Gateway.Unsupported': 'gatewayUnsupported',
  'Binding.NativeToolUnsupported': 'bindingToolUnsupported',
  'Binding.MediaUnsupported': 'bindingMediaUnsupported',
  'Compaction.SummaryWindow': 'compactionSummaryWindow',
  'Mcp.Unsupported': 'mcpUnsupported',
  'Hook.Unsupported': 'hookUnsupported',
  'Notes.Unreadable': 'notesUnreadable',
  'Memory.Encoding': 'sourceMemoryEncodingError',
  'Memory.Pending': 'sourceMemoryPending',
  'Memory.Unsupported': 'sourceMemoryUnsupported',
  'Research.Unsupported': 'researchUnsupported',
  'Trigger.Uncertain': 'triggerPending',
  'Workbench.Layout': 'workbenchLayoutError',

  'Approval.ReviewPending': 'approvalReviewPending',
  'Approval.PreviewMismatch': 'approvalPreviewError',
  'Auth.ScopeMissing': 'authScopeMissing',
  'Auth.KeyInvalid': 'authKeyEnded',
  'Auth.KeyExpired': 'authKeyEnded',
  'Auth.KeyRevoked': 'authKeyEnded',
  'Auth.PrincipalDisabled': 'authPrincipalDisabled',
  'Auth.PasswordInvalid': 'authPasswordInvalid',
  'Auth.LoginThrottled': 'authLoginThrottled',
  'Auth.DelegationExceeded': 'authDelegationExceeded',
  'Budget.LegacyAttempt': 'budgetLegacyAttempt',
  'Config.NameConflict': 'recipeNameTaken',
  'Config.RevisionConflict': 'configConflict',
  'ScreenTime.RevisionConflict': 'configConflict',
  'ScreenTime.Exhausted': 'screenTimeExhausted',
  'Device.NameTaken': 'deviceNameTakenError',
  'Folder.InUse': 'folderInUseError',
  'Exec.Changed': 'commandChanged',
  'Exec.PreviewChanged': 'commandChanged',
  'Exec.Timeout': 'commandTimeoutError',
  'File.Conflict': 'fileVersionConflict',
  'File.Match': 'fileEditMatch',
  'Model.GenerationTimeout': 'modelGenerationTimeoutError',
  'Model.OutputLimit': 'modelOutputLimitError',
  'Permission.ExecApproval': 'commandApprovalRequired',
  'Search.Pattern': 'searchPatternError',
  'Workflow.SignalConflict': 'workflowSignalError',
  'Workflow.SignalKey': 'workflowSignalError',
  'Workflow.SignalName': 'workflowSignalError',
  'Workflow.SignalState': 'workflowSignalError',
  'Workflow.WaitNotFound': 'workflowSignalError',
};

// Fault domain, the first segment of a code, to the text of every code in it that has no text of its own.
const domainMessages: Record<string, FaultMessage> = {
  Agent: 'agentError',
  Approval: 'approvalError',
  Argument: 'argumentError',
  Artifact: 'storageError',
  Auth: 'authError',
  Call: 'callError',
  Controls: 'controlsError',
  Principal: 'principalError',
  Capability: 'capabilityError',
  Compaction: 'errorCompaction',
  Config: 'configError',
  Connection: 'connectionError',
  Cron: 'cronError',
  Events: 'protocolError',
  File: 'fileError',
  Gateway: 'gatewayError',
  Input: 'inputError',
  Mcp: 'mcpError',
  Hook: 'hookError',
  Memory: 'sourceMemoryError',
  Model: 'modelError',
  Permission: 'permissionError',
  Platform: 'platformError',
  Protocol: 'protocolError',
  Research: 'researchError',
  Run: 'sessionError',
  Session: 'sessionError',
  Skill: 'skillCommandError',
  Storage: 'storageError',
  Task: 'taskError',
  Trigger: 'triggerError',
  Worker: 'workerError',
  Workflow: 'workflowError',
};

// Fault class to the text of every code whose domain has no text. Every class the Protocol registers has one.
const classMessages: Record<FaultClass, FaultMessage> = {
  Invalid: 'invalidError',
  Unauthorized: 'authError',
  Forbidden: 'permissionError',
  NotFound: 'notFoundError',
  Conflict: 'conflictError',
  Limit: 'limitError',
  RateLimited: 'gatewayRateLimited',
  Internal: 'storageError',
  Unsupported: 'unsupportedError',
  Upstream: 'modelError',
  Unavailable: 'unavailableError',
  Timeout: 'timeoutError',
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
  return format(key, { Server: server, Code: fault.code });
}

/** Why a queued Job waits, or null when its Host reports no reason. */
export function admissionText(t: Translate, summary: JobSummary): string | null {
  const admission = summary.Admission;
  if (!admission) return null;
  const since = formatDate(admission.Since);
  if (admission.WaitingFor === 'Workspace') {
    switch (admission.Holder) {
      case 'Job':
        return t('jobWaitingWorkspaceJob', { Job: admission.HolderJobId ?? '', Since: since });
      case 'OtherSession':
        return t('jobWaitingWorkspaceOtherSession', { Since: since });
      case 'Run':
        return t('jobWaitingWorkspaceRun', { Since: since });
      case 'External':
        return t('jobWaitingWorkspaceExternal', { Since: since });
      default:
        return t('jobWaitingWorkspace', { Since: since });
    }
  }
  if (admission.WaitingFor === 'SessionQuota') return t('jobWaitingSessionQuota', { Since: since });
  if (admission.WaitingFor === 'PrincipalQuota') return t('jobWaitingPrincipalQuota', { Since: since });
  return t('jobWaitingHostCapacity', { Since: since });
}

/** A time as `YYYY-MM-DD HH:MM UTC`, with seconds when asked, from ISO text or Unix milliseconds. */
export function formatDate(value: string | number, seconds = false): string {
  const date = new Date(value);
  if (Number.isNaN(date.valueOf())) throw Error('Invalid timestamp');
  const pad = (part: number, width = 2) => String(part).padStart(width, '0');
  const time = `${pad(date.getUTCHours())}:${pad(date.getUTCMinutes())}${seconds ? `:${pad(date.getUTCSeconds())}` : ''}`;
  return `${pad(date.getUTCFullYear(), 4)}-${pad(date.getUTCMonth() + 1)}-${pad(date.getUTCDate())} ${time} UTC`;
}
