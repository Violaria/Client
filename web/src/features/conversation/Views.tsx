import { Fragment, useMemo, useState, type ReactNode } from 'react';
import { Menu } from '../../app/Menu.tsx';
import type { Api } from '../../api.ts';
import type { VoiceCut } from '../../protocol.ts';
import { Artifacts, Attachments } from '../capabilities/Artifacts.tsx';
import { ruleLabel, type RuleScope } from '../permissions/client.ts';
import type { Message, ApprovalView, ContentBlock, ToolDefinition, ToolResult } from '@armillary/protocol';
import { ReviewButton } from './ReviewButton.tsx';
import { ScreenGuide, ScreenShown } from './ScreenGuide.tsx';
import { screenTiming, screenUse } from './screenTiming.ts';
import { toolLabel, toolSubject } from './tools.ts';
import { Dialogue, personal } from './Dialogue.tsx';
import { Markdown } from './Markdown.tsx';
import { stateText } from '../../l10n.ts';
import type { Translate } from '../../l10n.ts';
import { automaticCalls } from './approvalMode.ts';
import { Passages, passagesOf, ReadLines, readOf } from './Passages.tsx';
import { MailView, mailOf } from './MailView.tsx';
import { ToolPreviewView, ToolReceiptView } from './ToolEffect.tsx';
import { nativeToolKey } from './nativeTools.ts';
import { sourceLabel } from './source.ts';
import { HookRequest } from '../hooks/Hooks.tsx';
/** The small glyph in front of a tool call, a tool result or a Run in the transcript. */
export function EventIcon({ kind }: { kind: 'call' | 'result' | 'run' }) {
  return (
    <span className={`event-icon ${kind}`} aria-hidden="true">
      <svg viewBox="0 0 16 16">
        {kind === 'call' ? (
          <path d="M3 8h9M8.5 4.5L12 8l-3.5 3.5" />
        ) : kind === 'result' ? (
          <path d="M3.5 8.5l3 3 6-7" />
        ) : (
          <>
            <circle cx="8" cy="8" r="5.2" />
            <path d="M8 5.2V8l2 1.6" />
          </>
        )}
      </svg>
    </span>
  );
}
/** The results of the tool calls in `messages`, by call, so each call shows its outcome on its own row. */
export function toolResults(messages: readonly Message[]): ToolResults {
  const results = new Map<string, ToolResult>();
  const calls = new Set<string>();
  for (const message of messages)
    for (const block of message.Blocks) {
      if (block.ToolCall) calls.add(block.ToolCall.Id);
      if (block.ToolResult) results.set(block.ToolResult.CallId, block.ToolResult);
    }
  return { results, calls };
}
export interface ToolResults {
  results: ReadonlyMap<string, ToolResult>;
  calls: ReadonlySet<string>;
}

/** Reasoning folded above the reply it led to. */
export function Reasoning({ text, t }: { text: string; t: Translate }) {
  if (!text.trim()) return null;
  return (
    <details className="reasoning">
      <summary>{t('reasoning')}</summary>
      <div className="reasoning-text">{text.trim()}</div>
    </details>
  );
}

/** One tool call and, once it arrives, its result. */
function ToolEvent({
  call,
  result,
  tools,
  t,
  inspect,
  automatic,
  children,
}: {
  call?: ContentBlock;
  result?: ToolResult;
  tools: readonly ToolDefinition[];
  t: Translate;
  /** Shows the call elsewhere; without it the row opens on `children`. */
  inspect?: () => void;
  children: ReactNode;
  /** The Session's approval mode approved this call. */
  automatic?: boolean;
}) {
  const name = call?.ToolCall?.Name ?? result?.Name ?? '';
  const subject = toolSubject(call?.ToolCall?.Arguments);
  const timing = screenUse(call?.ToolCall, result, t) ?? screenTiming(result, t);
  const state = result ? (result.IsError ? 'Failed' : 'Completed') : 'Running';
  const row = (
    <>
      <span className="tool-mark" aria-hidden="true" />
      <span className="event-label">{toolLabel(tools, name, t)}</span>
      {timing ? (
        <code className="tool-subject" title={timing.hint} aria-label={timing.hint + ' ' + timing.label}>
          {timing.label}
        </code>
      ) : (
        subject && <code className="tool-subject">{subject}</code>
      )}
      {automatic && <span className="tool-automatic">{t('approvalAutomatic')}</span>}
      <span className="tool-state">{stateText(t, state)}</span>
    </>
  );
  return inspect ? (
    <button className="tool-event" data-state={state} data-receipt={result?.Receipt?.Kind} onClick={inspect}>
      {row}
    </button>
  ) : (
    <details className="tool-fold">
      <summary className="tool-event" data-state={state} data-receipt={result?.Receipt?.Kind}>
        {row}
      </summary>
      {children}
    </details>
  );
}

export function MessageView({
  message,
  inspect,
  expanded = false,
  speaker,
  face,
  calls,
  continued = false,
  bare = false,
  tools,
  t,
  api,
  session,
  report,
  automatic,
  cut,
}: {
  message: Message;
  inspect?: (blocks: ContentBlock[]) => void;
  expanded?: boolean;
  /** Who wrote an assistant message: the recipe of the session. */
  speaker?: string;
  /** The speaker's avatar. */
  face?: ReactNode;
  /** Pairs each call with its result; without it calls and results show on separate rows. */
  calls?: ToolResults;
  /** The message goes on with the turn above it. */
  continued?: boolean;
  /** What its tools made is shown elsewhere. */
  bare?: boolean;
  tools: readonly ToolDefinition[];
  t: Translate;
  api: Api;
  session: string;
  report: (error: unknown) => void;
  /** Calls the Session's approval mode approved. */
  automatic?: ReadonlySet<string>;
  /** Where the user cut this spoken reply short. */
  cut?: VoiceCut;
}) {
  const artifacts = bare ? [] : madeBy(message);
  // A result already shown on the row of its call.
  const shown = (b: ContentBlock) => !!(calls && b.ToolResult && calls.calls.has(b.ToolResult.CallId));
  const visible = message.Blocks.filter((b) => !shown(b) && !b.Artifact);
  if (!visible.length && !artifacts.length) return null;
  const outcome = (b: ContentBlock) => b.ToolResult ?? (b.ToolCall && calls?.results.get(b.ToolCall.Id));
  const ordered = joined([
    ...visible.filter((b) => b.Kind === 'Reasoning'),
    ...visible.filter((b) => b.Kind !== 'Reasoning'),
  ]);
  const heading =
    message.Role === 'User' ? t('roleUser') : message.Role === 'Tool' ? t('roleTool') : (speaker ?? t('roleAssistant'));
  return (
    <article className={`message ${message.Role.toLowerCase()}${continued ? ' continued' : ''}`}>
      {visible.length > 0 && !continued && (
        <h3>
          {message.Role === 'Assistant' && face}
          {heading}
        </h3>
      )}
      {message.Source && <p className="muted">{sourceLabel(message.Source, t)}</p>}
      {message.Skill && (
        <details>
          <summary>
            {t('skillExpanded')} · /{message.Skill.Alias} · {message.Skill.Reference.Id}@
            {message.Skill.Reference.Revision}
          </summary>
          <pre>{message.Skill.Content}</pre>
        </details>
      )}
      {ordered.map((b, i) =>
        (inspect || calls) && (b.ToolCall || b.ToolResult) ? (
          <Fragment key={i}>
            <ToolEvent
              call={b.ToolCall ? b : undefined}
              result={outcome(b)}
              tools={tools}
              t={t}
              automatic={!!b.ToolCall && !!automatic?.has(b.ToolCall.Id)}
              inspect={
                inspect &&
                (() => {
                  const result = b.ToolCall && outcome(b);
                  inspect(result ? [b, { Kind: 'ToolResult', ToolResult: result } as ContentBlock] : [b]);
                })
              }
            >
              {outcome(b)?.Receipt ? (
                <ToolReceiptView
                  receipt={outcome(b)!.Receipt!}
                  content={outcome(b)!.Content}
                  t={t}
                  api={api}
                  session={session}
                  report={report}
                />
              ) : passagesOf(outcome(b)?.Content) ? (
                <Passages found={passagesOf(outcome(b)!.Content)!} t={t} />
              ) : readOf(outcome(b)?.Content) ? (
                <ReadLines read={readOf(outcome(b)!.Content)!} t={t} />
              ) : mailOf(outcome(b)?.Content) ? (
                <MailView result={mailOf(outcome(b)!.Content)!} t={t} />
              ) : (
                <pre>{JSON.stringify(outcome(b)?.Content ?? b.ToolCall?.Arguments, null, 2)}</pre>
              )}
            </ToolEvent>
            <ScreenGuide call={b.ToolCall} result={outcome(b)} api={api} session={session} report={report} t={t} />
            <ScreenShown result={outcome(b)} api={api} session={session} report={report} t={t} />
          </Fragment>
        ) : b.NativeTool ? (
          <NativeToolView key={i} activity={b.NativeTool} t={t} />
        ) : b.Kind === 'Reasoning' ? (
          <Reasoning key={i} text={b.Text ?? ''} t={t} />
        ) : b.Kind === 'Text' ? (
          message.Role === 'User' ? (
            <pre key={i}>{b.Text}</pre>
          ) : (
            <Markdown key={i} text={b.Text ?? ''} />
          )
        ) : b.ToolResult?.Receipt ? (
          <ToolReceiptView
            key={i}
            receipt={b.ToolResult.Receipt}
            content={b.ToolResult.Content}
            t={t}
            api={api}
            session={session}
            report={report}
          />
        ) : passagesOf(b.ToolResult?.Content) ? (
          <Passages key={i} found={passagesOf(b.ToolResult!.Content)!} t={t} />
        ) : readOf(b.ToolResult?.Content) ? (
          <ReadLines key={i} read={readOf(b.ToolResult!.Content)!} t={t} />
        ) : mailOf(b.ToolResult?.Content) ? (
          <MailView key={i} result={mailOf(b.ToolResult!.Content)!} t={t} />
        ) : (
          <details key={i} open={expanded || undefined}>
            <summary>{blockLabel(b, tools, t)}</summary>
            <pre>{JSON.stringify(b.ToolCall ?? b.ToolResult ?? b.Artifact, null, 2)}</pre>
          </details>
        ),
      )}
      {cut && (
        <p className="message-voice-cut" title={cut.HeardText}>
          {t('voiceCut', { Seconds: (cut.HeardMilliseconds / 1000).toFixed(1) })}
        </p>
      )}
      {message.Role === 'User' ? (
        <Attachments api={api} session={session} items={artifacts} t={t} report={report} />
      ) : (
        <Artifacts api={api} session={session} items={artifacts} t={t} report={report} />
      )}
    </article>
  );
}
/** The blocks with neighbouring text as one: a provider may cut a sentence into several. */
function joined(blocks: readonly ContentBlock[]) {
  const result: ContentBlock[] = [];
  for (const block of blocks) {
    const before = result.at(-1);
    if (before?.Kind === 'Text' && block.Kind === 'Text')
      result[result.length - 1] = { ...before, Text: (before.Text ?? '') + (block.Text ?? '') };
    else result.push(block);
  }
  return result;
}
/** The pictures and files a message holds. */
function madeBy(message: Message) {
  return message.Blocks.flatMap((b) => b.ToolResult?.Artifacts ?? (b.Artifact ? [b.Artifact] : []));
}
/** The messages in turns: what a person or an event gives, and the answer to it. */
function turns(messages: readonly Message[]) {
  const result: Message[][] = [];
  for (const message of messages) {
    const before = result.at(-1)?.at(-1);
    const given = message.Role === 'User' || !!message.Source;
    if (!before || given || before.Role === 'User' || before.Source) result.push([message]);
    else result.at(-1)!.push(message);
  }
  return result;
}
/**
 * A conversation: each call shows with its result, what follows in one turn stands under one heading, and what
 * the turn made stands under its last words. */
export function MessageList({
  messages,
  approvals,
  inspect,
  children,
  cuts,
  ...shared
}: Omit<
  Parameters<typeof MessageView>[0],
  'message' | 'inspect' | 'calls' | 'continued' | 'bare' | 'automatic' | 'cut'
> & {
  messages: readonly Message[];
  /** Spoken replies cut short, by assistant message. */
  cuts?: ReadonlyMap<string, VoiceCut>;
  /** Text of the last turn that is still streaming. */
  children?: ReactNode;
  approvals: readonly ApprovalView[];
  inspect?: (message: Message, blocks: ContentBlock[]) => void;
}) {
  const calls = useMemo(() => toolResults(messages), [messages]);
  const automatic = useMemo(() => automaticCalls(approvals), [approvals]);
  const groups = turns(messages);
  return (
    <>
      {groups.map((group, at) => {
        const answer = group[0]!.Role !== 'User';
        const { api, session, t, report } = shared;
        return (
          <Fragment key={group[0]!.Id}>
            {group.map((message, index) => (
              <MessageView
                key={message.Id}
                {...shared}
                message={message}
                calls={calls}
                automatic={automatic}
                cut={cuts?.get(message.Id)}
                continued={index > 0}
                bare={answer}
                inspect={inspect && ((blocks) => inspect(message, blocks))}
              />
            ))}
            {at === groups.length - 1 && children}
            {answer && <Artifacts api={api} session={session} items={group.flatMap(madeBy)} t={t} report={report} />}
          </Fragment>
        );
      })}
      {groups.length === 0 && children}
    </>
  );
}

/** The approvals awaiting a decision, and what a Run of unknown outcome asks. */
export function DecisionBank({
  approvals,
  tools,
  t,
  decide,
  remember,
  resolution,
  run,
  single = false,
}: {
  approvals: readonly ApprovalView[];
  tools: readonly ToolDefinition[];
  t: Translate;
  decide: (id: string, decision: string, digest?: string, remember?: RuleScope, answers?: string[]) => Promise<void>;
  /** Whether the caller may have a request's suggested rules kept. */
  remember: boolean;
  resolution?: ReactNode;
  run?: string;
  /** Shows the first approval and how many follow it. */
  single?: boolean;
}) {
  const pending = approvals.filter((item) => item.Status === 'Pending' && (run === undefined || item.RunId === run));
  if (!pending.length && !resolution) return null;
  return (
    <div className="decision-bank">
      {resolution}
      {(single ? pending.slice(0, 1) : pending).map((item) => (
        <Approval
          key={item.Id}
          approval={item}
          following={single ? pending.length - 1 : 0}
          tools={tools}
          t={t}
          remember={remember}
          decide={(decision, scope, answers) => decide(item.Id, decision, item.Preview?.Digest, scope, answers)}
        />
      ))}
    </div>
  );
}

export function Approval({
  approval,
  following = 0,
  tools,
  t,
  decide,
  remember,
}: {
  approval: ApprovalView;
  /** How many approvals wait behind this one. */
  following?: number;
  tools: readonly ToolDefinition[];
  t: Translate;
  decide: (decision: string, remember?: RuleScope, answers?: string[]) => Promise<void>;
  remember: boolean;
}) {
  const [deciding, setDeciding] = useState(false);
  const deletes = /^(Phone|Screen)Delete$/.test(approval.Call.Name);
  const review = deletes || (approval.Preview?.Kind === 'Phone' && approval.Preview.Phone.Action === 'SendMessage');
  const rules = remember && !review ? approval.SuggestedRules : undefined;
  const settle = (decision: string, scope?: RuleScope) => {
    setDeciding(true);
    void decide(decision, scope).finally(() => setDeciding(false));
  };
  if (personal(approval))
    return (
      <section className="approval tool-decision" aria-label={toolLabel(tools, approval.Call.Name, t)}>
        <h3>
          <span>{toolLabel(tools, approval.Call.Name, t)}</span>
          {following > 0 && <small>{t('approvalFollowing', { Count: following })}</small>}
        </h3>
        <Dialogue approval={approval} t={t} decide={(decision, answers) => decide(decision, undefined, answers)} />
      </section>
    );
  const call = JSON.stringify(approval.Call.Arguments, null, 2);
  // What the evidence below already names.
  const named = approval.Preview?.Kind === 'FileChange' || approval.Preview?.Kind === 'Command';
  const item = (approval.Call.Arguments as { Item?: unknown } | null)?.Item;
  const subject = named
    ? undefined
    : deletes && typeof item === 'string'
      ? t('approvalDeletes', { Item: item })
      : toolSubject(approval.Call.Arguments);
  return (
    <section className="approval tool-decision" aria-label={t('approve')}>
      <h3>
        <span>{toolLabel(tools, approval.Call.Name, t)}</span>
        {subject && <code>{subject}</code>}
        {following > 0 && <small>{t('approvalFollowing', { Count: following })}</small>}
      </h3>
      {approval.Workflow && (
        <p>
          {t('workflowApprovalScope', {
            Job: approval.Workflow.JobId,
            Path: approval.Workflow.StepPath,
            Attempt: String(approval.Workflow.Attempt),
          })}
        </p>
      )}
      <HookRequest notice={approval.Hook} t={t} />
      {approval.Judgment && <p>{t('approvalJudgment', { Reason: approval.Judgment })}</p>}
      <div className="decision-evidence">
        {approval.Preview ? (
          <ToolPreviewView preview={approval.Preview} t={t} />
        ) : (
          <pre aria-label={t('toolArguments')}>{call}</pre>
        )}
        {approval.Preview && !named && (
          <details className="disclosure">
            <summary>{t('toolArguments')}</summary>
            <pre>{call}</pre>
          </details>
        )}
      </div>
      <div className="actions">
        {review ? (
          <ReviewButton
            key={approval.Id + '/' + approval.Preview?.Digest}
            disabled={deciding}
            t={t}
            approve={() => settle('Approve')}
          />
        ) : (
          <button className="primary" disabled={deciding} onClick={() => settle('Approve')}>
            {t('allow')}
          </button>
        )}
        <button disabled={deciding} onClick={() => settle('Deny')}>
          {t('deny')}
        </button>
        {rules && (
          <Menu
            label={t('approvalAlways')}
            disabled={deciding}
            content={
              <>
                <p className="approval-rules">
                  {rules.map((rule, index) => (
                    <code key={index}>{ruleLabel(rule, t)}</code>
                  ))}
                </p>
                <button onClick={() => settle('Approve', 'Session')}>{t('approvalRememberSession')}</button>
                <button onClick={() => settle('Approve', 'Workspace')}>{t('approvalRememberWorkspace')}</button>
              </>
            }
          >
            <span>{t('approvalAlways')}</span>
          </Menu>
        )}
      </div>
    </section>
  );
}
/** The summary of a block shown as raw JSON: the label of the tool it calls or answers, and the generic heading for a bare artifact. */
type NativeActivity = NonNullable<ContentBlock['NativeTool']>;
/** A call the provider ran for the model: the tool and its input, its sources, its output and search suggestions. */
function NativeToolView({ activity, t }: { activity: NativeActivity; t: Translate }) {
  const key = nativeToolKey(activity.Tool);
  const label = key ? t(key) : activity.Tool;
  const sources = activity.Sources ?? [];
  const detailed = sources.length > 0 || !!activity.Output || !!activity.Suggestions;
  const heading = (
    <>
      <strong>{label}</strong>
      {activity.Input && <span className="native-input">{activity.Input.split('\n')[0]}</span>}
      {activity.Status === 'Failed' && <span className="native-failed">{t('nativeToolFailed')}</span>}
      {sources.length > 0 && (
        <span className="muted">
          {t('nativeToolSources')} {sources.length}
        </span>
      )}
    </>
  );
  if (!detailed) return <p className="native-tool">{heading}</p>;
  return (
    <details className="native-tool">
      <summary>{heading}</summary>
      {sources.length > 0 && (
        <ol>
          {sources.map((source, i) => (
            <li key={i}>
              <a href={source.Url} target="_blank" rel="noreferrer noopener">
                {source.Title || source.Url}
              </a>
            </li>
          ))}
        </ol>
      )}
      {activity.Output && <pre>{activity.Output}</pre>}
      {activity.Suggestions && (
        <iframe
          className="native-suggestions"
          title={label}
          sandbox="allow-popups allow-popups-to-escape-sandbox"
          srcDoc={activity.Suggestions}
        />
      )}
    </details>
  );
}
function blockLabel(block: ContentBlock, tools: readonly ToolDefinition[], t: Translate): string {
  const name = block.ToolCall?.Name ?? block.ToolResult?.Name;
  return name === undefined ? t('details') : toolLabel(tools, name, t);
}
