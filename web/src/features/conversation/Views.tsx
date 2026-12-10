import { Fragment, useMemo, useState, type ReactNode } from 'react';
import { Menu } from '../../app/Menu.tsx';
import type { Api } from '../../api.ts';
import { Artifacts, Attachments } from '../capabilities/Artifacts.tsx';
import { ruleLabel, type RuleScope } from '../permissions/client.ts';
import type { Message, RunView, ApprovalView, ContentBlock, ToolDefinition, ToolResult } from '@armillary/protocol';
import { toolLabel, toolSubject } from './tools.ts';
import { Dialogue, personal } from './Dialogue.tsx';
import { Markdown } from './Markdown.tsx';
import { errorText, stateText } from '../../l10n.ts';
import type { Translate } from '../../l10n.ts';
import { automaticCalls } from './approvalMode.ts';
import { Passages, passagesOf } from './Passages.tsx';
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
    for (const block of message.blocks) {
      if (block.toolCall) calls.add(block.toolCall.id);
      if (block.toolResult) results.set(block.toolResult.callId, block.toolResult);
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
  const name = call?.toolCall?.name ?? result?.name ?? '';
  const subject = toolSubject(call?.toolCall?.arguments);
  const state = result ? (result.isError ? 'failed' : 'completed') : 'running';
  const row = (
    <>
      <span className="tool-mark" aria-hidden="true" />
      <span className="event-label">{toolLabel(tools, name, t)}</span>
      {subject && <code className="tool-subject">{subject}</code>}
      {automatic && <span className="tool-automatic">{t('approvalAutomatic')}</span>}
      <span className="tool-state">{stateText(t, state)}</span>
    </>
  );
  return inspect ? (
    <button className="tool-event" data-state={state} data-receipt={result?.receipt?.kind} onClick={inspect}>
      {row}
    </button>
  ) : (
    <details className="tool-fold">
      <summary className="tool-event" data-state={state} data-receipt={result?.receipt?.kind}>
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
  calls,
  continued = false,
  bare = false,
  tools,
  t,
  api,
  session,
  report,
  automatic,
}: {
  message: Message;
  inspect?: (blocks: ContentBlock[]) => void;
  expanded?: boolean;
  /** Who wrote an assistant message: the recipe of the session. */
  speaker?: string;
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
}) {
  const artifacts = bare ? [] : madeBy(message);
  // A result already shown on the row of its call.
  const shown = (b: ContentBlock) => !!(calls && b.toolResult && calls.calls.has(b.toolResult.callId));
  const visible = message.blocks.filter((b) => !shown(b) && !b.artifact);
  if (!visible.length && !artifacts.length) return null;
  const outcome = (b: ContentBlock) => b.toolResult ?? (b.toolCall && calls?.results.get(b.toolCall.id));
  const ordered = joined([
    ...visible.filter((b) => b.kind === 'reasoning'),
    ...visible.filter((b) => b.kind !== 'reasoning'),
  ]);
  const heading =
    message.role === 'user' ? t('roleUser') : message.role === 'tool' ? t('roleTool') : (speaker ?? t('roleAssistant'));
  return (
    <article className={`message ${message.role}${continued ? ' continued' : ''}`}>
      {visible.length > 0 && !continued && <h3>{heading}</h3>}
      {message.source && <p className="muted">{sourceLabel(message.source, t)}</p>}
      {message.skill && (
        <details>
          <summary>
            {t('skillExpanded')} · /{message.skill.alias} · {message.skill.reference.id}@
            {message.skill.reference.revision}
          </summary>
          <pre>{message.skill.content}</pre>
        </details>
      )}
      {ordered.map((b, i) =>
        (inspect || calls) && (b.toolCall || b.toolResult) ? (
          <ToolEvent
            key={i}
            call={b.toolCall ? b : undefined}
            result={outcome(b)}
            tools={tools}
            t={t}
            automatic={!!b.toolCall && !!automatic?.has(b.toolCall.id)}
            inspect={
              inspect &&
              (() => {
                const result = b.toolCall && outcome(b);
                inspect(result ? [b, { kind: 'toolResult', toolResult: result } as ContentBlock] : [b]);
              })
            }
          >
            {outcome(b)?.receipt ? (
              <ToolReceiptView
                receipt={outcome(b)!.receipt!}
                content={outcome(b)!.content}
                t={t}
                api={api}
                session={session}
                report={report}
              />
            ) : passagesOf(outcome(b)?.content) ? (
              <Passages found={passagesOf(outcome(b)!.content)!} t={t} />
            ) : (
              <pre>{JSON.stringify(outcome(b)?.content ?? b.toolCall?.arguments, null, 2)}</pre>
            )}
          </ToolEvent>
        ) : b.nativeTool ? (
          <NativeToolView key={i} activity={b.nativeTool} t={t} />
        ) : b.kind === 'reasoning' ? (
          <Reasoning key={i} text={b.text ?? ''} t={t} />
        ) : b.kind === 'text' ? (
          message.role === 'user' ? (
            <pre key={i}>{b.text}</pre>
          ) : (
            <Markdown key={i} text={b.text ?? ''} />
          )
        ) : b.toolResult?.receipt ? (
          <ToolReceiptView
            key={i}
            receipt={b.toolResult.receipt}
            content={b.toolResult.content}
            t={t}
            api={api}
            session={session}
            report={report}
          />
        ) : passagesOf(b.toolResult?.content) ? (
          <Passages key={i} found={passagesOf(b.toolResult!.content)!} t={t} />
        ) : (
          <details key={i} open={expanded || undefined}>
            <summary>{blockLabel(b, tools, t)}</summary>
            <pre>{JSON.stringify(b.toolCall ?? b.toolResult ?? b.artifact, null, 2)}</pre>
          </details>
        ),
      )}
      {message.role === 'user' ? (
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
    if (before?.kind === 'text' && block.kind === 'text')
      result[result.length - 1] = { ...before, text: (before.text ?? '') + (block.text ?? '') };
    else result.push(block);
  }
  return result;
}
/** The pictures and files a message holds. */
function madeBy(message: Message) {
  return message.blocks.flatMap((b) => b.toolResult?.artifacts ?? (b.artifact ? [b.artifact] : []));
}
/** The messages in turns: what a person or an event gives, and the answer to it. */
function turns(messages: readonly Message[]) {
  const result: Message[][] = [];
  for (const message of messages) {
    const before = result.at(-1)?.at(-1);
    const given = message.role === 'user' || !!message.source;
    if (!before || given || before.role === 'user' || before.source) result.push([message]);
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
  ...shared
}: Omit<Parameters<typeof MessageView>[0], 'message' | 'inspect' | 'calls' | 'continued' | 'bare' | 'automatic'> & {
  messages: readonly Message[];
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
        const answer = group[0]!.role !== 'user';
        const { api, session, t, report } = shared;
        return (
          <Fragment key={group[0]!.id}>
            {group.map((message, index) => (
              <MessageView
                key={message.id}
                {...shared}
                message={message}
                calls={calls}
                automatic={automatic}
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
export function RunStatus({ run, t }: { run: RunView; t: Translate }) {
  return (
    <p className="run-status">
      {t('runEnded', { run: run.id.slice(0, 8), state: stateText(t, run.state) })}
      {run.error && <> · {errorText(t, run.error, location.origin)}</>}
    </p>
  );
}
/** A pane's live transcript and its pending decisions, in the same reading order at every width. */
export function TranscriptPanel({ children, decisions }: { children: ReactNode; decisions: ReactNode }) {
  return (
    <div className="transcript-panel">
      <div className="messages" aria-live="polite">
        {children}
      </div>
      {decisions}
    </div>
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
  const pending = approvals.filter((item) => item.status === 'pending' && (run === undefined || item.runId === run));
  if (!pending.length && !resolution) return null;
  return (
    <div className="decision-bank">
      {resolution}
      {(single ? pending.slice(0, 1) : pending).map((item) => (
        <Approval
          key={item.id}
          approval={item}
          following={single ? pending.length - 1 : 0}
          tools={tools}
          t={t}
          remember={remember}
          decide={(decision, scope, answers) => decide(item.id, decision, item.preview?.digest, scope, answers)}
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
  const rules = remember ? approval.suggestedRules : undefined;
  const settle = (decision: string, scope?: RuleScope) => {
    setDeciding(true);
    void decide(decision, scope).finally(() => setDeciding(false));
  };
  if (personal(approval))
    return (
      <section className="approval tool-decision" aria-label={toolLabel(tools, approval.call.name, t)}>
        <h3>
          <span>{toolLabel(tools, approval.call.name, t)}</span>
          {following > 0 && <small>{t('approvalFollowing', { count: following })}</small>}
        </h3>
        <Dialogue approval={approval} t={t} decide={(decision, answers) => decide(decision, undefined, answers)} />
      </section>
    );
  const call = JSON.stringify(approval.call.arguments, null, 2);
  // What the evidence below already names.
  const named = approval.preview?.kind === 'fileChange' || approval.preview?.kind === 'command';
  const subject = named ? undefined : toolSubject(approval.call.arguments);
  return (
    <section className="approval tool-decision" aria-label={t('approve')}>
      <h3>
        <span>{toolLabel(tools, approval.call.name, t)}</span>
        {subject && <code>{subject}</code>}
        {following > 0 && <small>{t('approvalFollowing', { count: following })}</small>}
      </h3>
      {approval.workflow && (
        <p>
          {t('workflowApprovalScope', {
            job: approval.workflow.jobId,
            path: approval.workflow.stepPath,
            attempt: String(approval.workflow.attempt),
          })}
        </p>
      )}
      <HookRequest notice={approval.hook} t={t} />
      {approval.judgment && <p>{t('approvalJudgment', { reason: approval.judgment })}</p>}
      <div className="decision-evidence">
        {approval.preview ? (
          <ToolPreviewView preview={approval.preview} t={t} />
        ) : (
          <pre aria-label={t('toolArguments')}>{call}</pre>
        )}
        {approval.preview && !named && (
          <details className="disclosure">
            <summary>{t('toolArguments')}</summary>
            <pre>{call}</pre>
          </details>
        )}
      </div>
      <div className="actions">
        <button className="primary" disabled={deciding} onClick={() => settle('approve')}>
          {t('allow')}
        </button>
        <button disabled={deciding} onClick={() => settle('deny')}>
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
                <button onClick={() => settle('approve', 'session')}>{t('approvalRememberSession')}</button>
                <button onClick={() => settle('approve', 'workspace')}>{t('approvalRememberWorkspace')}</button>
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
type NativeActivity = NonNullable<ContentBlock['nativeTool']>;
/** A call the provider ran for the model: the tool and its input, its sources, its output and search suggestions. */
function NativeToolView({ activity, t }: { activity: NativeActivity; t: Translate }) {
  const key = nativeToolKey(activity.tool);
  const label = key ? t(key) : activity.tool;
  const sources = activity.sources ?? [];
  const detailed = sources.length > 0 || !!activity.output || !!activity.suggestions;
  const heading = (
    <>
      <strong>{label}</strong>
      {activity.input && <span className="native-input">{activity.input.split('\n')[0]}</span>}
      {activity.status === 'failed' && <span className="native-failed">{t('nativeToolFailed')}</span>}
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
              <a href={source.url} target="_blank" rel="noreferrer noopener">
                {source.title || source.url}
              </a>
            </li>
          ))}
        </ol>
      )}
      {activity.output && <pre>{activity.output}</pre>}
      {activity.suggestions && (
        <iframe
          className="native-suggestions"
          title={label}
          sandbox="allow-popups allow-popups-to-escape-sandbox"
          srcDoc={activity.suggestions}
        />
      )}
    </details>
  );
}
function blockLabel(block: ContentBlock, tools: readonly ToolDefinition[], t: Translate): string {
  const name = block.toolCall?.name ?? block.toolResult?.name;
  return name === undefined ? t('details') : toolLabel(tools, name, t);
}
