import { useEffect, useRef, useState } from 'react';
import type { RefObject } from 'react';
import { ProtocolHeaders } from '@armillary/protocol';
import type {
  AgentView,
  AgentList,
  AgentExecution,
  AgentExecutionPage,
  AgentInboxPage,
  AgentActivityPage,
  AgentTranscriptPage,
  AgentBudget,
  AgentApprovalView,
  AgentActivity,
  SessionSnapshot,
  AgentAcceptance,
  ToolResult,
} from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import type { Route } from '../../routes.ts';
import { browserExclusive, browserTabId } from '../../app/state.ts';
import { Failure, validate } from '../../protocol.ts';
import { AgentState, AgentSubmissions, mutationRoute } from './state.ts';
import type { Mutation, Pending } from './state.ts';
export interface Draft {
  alias: string;
  input: string;
  mode: 'foreground' | 'background';
  contextMode: 'empty' | 'fork';
  budget: AgentBudget;
}
const blank = (): Draft => ({
  alias: '',
  input: '',
  mode: 'background',
  contextMode: 'empty',
  budget: { maxTurns: 8, maxOutputTokens: 4096, maxTokensPerTurn: 512, timeoutSeconds: 120 },
});
/** How long the Host holds a foreground submission open for its first result. */
const FOREGROUND_WAIT_MS = 1000;
const budgetFields = ['maxTurns', 'maxOutputTokens', 'maxTokensPerTurn', 'timeoutSeconds'] as const;
type Request = (target: Route, body?: unknown, headers?: Record<string, string>) => Promise<unknown>;
type Report = (error: unknown) => void;
type PageKind = 'executions' | 'inbox' | 'activities' | 'transcript';
interface AgentOwner {
  sessionId: string;
  agentId: string;
}
interface ExecutionOwner extends AgentOwner {
  executionId: string;
}

/** The draft stored for a Session. Stored state that is not a draft is a storage fault. */
function storedDraft(saved: unknown): Draft {
  const draft = saved as Draft;
  if (
    !draft ||
    typeof draft.input !== 'string' ||
    typeof draft.alias !== 'string' ||
    !['foreground', 'background'].includes(draft.mode) ||
    !['empty', 'fork'].includes(draft.contextMode)
  ) {
    throw new Failure('submission.storage', 'Invalid Agent draft');
  }
  if (!draft.budget || !budgetFields.every((field) => Number.isSafeInteger(draft.budget[field]))) {
    throw new Failure('submission.storage', 'Invalid Agent budget draft');
  }
  return draft;
}

/** The execution a response carries, when it is the one that was asked for. */
function ownExecution(value: unknown, owner: ExecutionOwner, mismatch: string): AgentExecution {
  validate('AgentExecution', value);
  const execution = value as AgentExecution;
  if (
    execution.sessionId !== owner.sessionId ||
    execution.agentId !== owner.agentId ||
    execution.id !== owner.executionId
  ) {
    throw new Failure('protocol.identity', mismatch);
  }
  return execution;
}

/** Sends one stored Agent mutation. An acceptance counts only after the execution it names has been read back. */
async function dispatch(request: Request, session: string, pending: Pending): Promise<unknown> {
  const { target, body } = mutationRoute(session, pending.request);
  const value = await request(target, body, { [ProtocolHeaders.idempotencyKey]: pending.key });
  if (target.response === 'AgentAcceptance') {
    validate(target.response, value);
    const acceptance = value as AgentAcceptance;
    const owner = { sessionId: session, agentId: acceptance.agentId, executionId: acceptance.executionId };
    const execution = await request(route('getAgentExecution', owner)).catch((error) => {
      throw new Failure(
        error instanceof Failure ? error.code : 'connection.failed',
        error instanceof Error ? error.message : 'Receipt verification failed',
      );
    });
    ownExecution(execution, owner, 'Acceptance belongs to another execution');
  }
  return value;
}

/** The route of one page of an Agent's records. Activities and the transcript belong to one execution. */
function pageRoute(kind: PageKind, owner: AgentOwner, executionId: string | undefined, after: string): Route {
  if (kind === 'executions') {
    return route('agentExecutions', owner, { after });
  }
  if (kind === 'inbox') {
    return route('agentInbox', owner, { after });
  }
  if (executionId === undefined) {
    throw new Failure('agent.invalid', 'Activities and transcript belong to an execution');
  }
  return route(kind === 'activities' ? 'agentActivities' : 'agentTranscript', { ...owner, executionId }, { after });
}

function ownAgents(list: AgentList, session: string): void {
  const foreign = list.items.some(
    (item) =>
      item.identity.sessionId !== session ||
      (item.execution && (item.execution.sessionId !== session || item.execution.agentId !== item.identity.id)),
  );
  if (foreign) {
    throw new Failure('protocol.identity', 'Agent list belongs to another Session');
  }
}

function ownInbox(page: AgentInboxPage, owner: AgentOwner): void {
  if (page.items.some((message) => message.sessionId !== owner.sessionId || message.agentId !== owner.agentId)) {
    throw new Failure('protocol.identity', 'Inbox belongs to another Agent');
  }
}

function ownActivities(page: AgentActivityPage, owner: AgentOwner, executionId: string | undefined): void {
  const foreign = page.items.some(
    (item) =>
      item.executionId !== executionId ||
      (item.approval &&
        (item.approval.sessionId !== owner.sessionId ||
          item.approval.agentId !== owner.agentId ||
          item.approval.executionId !== executionId)),
  );
  if (foreign) {
    throw new Failure('protocol.identity', 'Activity belongs to another execution');
  }
}

/** The approval a decision response carries, when it is the approval that was decided. */
function ownApproval(value: unknown, approval: AgentApprovalView, owner: AgentOwner): AgentApprovalView {
  validate('AgentApprovalView', value);
  const decided = value as AgentApprovalView;
  if (
    decided.sessionId !== owner.sessionId ||
    decided.agentId !== owner.agentId ||
    decided.executionId !== approval.executionId ||
    decided.id !== approval.id
  ) {
    throw new Failure('protocol.identity', 'Approval belongs to another execution');
  }
  return decided;
}

/** The tool result an operator wrote for an activity whose outcome is unknown. */
function investigationResult(text: string): ToolResult {
  let result: unknown;
  try {
    result = JSON.parse(text);
  } catch {
    throw new Failure('agent.invalid', 'Investigation result must be JSON');
  }
  validate('ToolResult', result);
  return result as ToolResult;
}

/** The mutation that submits a draft: to a new Agent, as a further execution of an Agent, or as a message to it. */
function draftMutation(operation: 'start' | 'continue' | 'send', draft: Draft, agent: string): Mutation {
  const common = {
    input: draft.input,
    origin: { kind: 'host' } as const,
    budget: draft.budget,
    mode: draft.mode,
    waitMs: draft.mode === 'foreground' ? FOREGROUND_WAIT_MS : 0,
  };
  if (operation === 'start') {
    return { operation, request: { ...common, agent: draft.alias, contextMode: draft.contextMode } };
  }
  if (operation === 'continue') {
    return { operation, agent, request: common };
  }
  return { operation, agent, request: { input: draft.input } };
}

/** A page of activities with one approval replaced by its decided state. */
function withDecision(page: AgentActivityPage | null, decided: AgentApprovalView): AgentActivityPage | null {
  if (!page) {
    return page;
  }
  return {
    ...page,
    items: page.items.map((item) => (item.approval?.id === decided.id ? { ...item, approval: decided } : item)),
  };
}

/** The Agent draft and the pending submission of a Session, kept in browser storage for this Host and tab. */
function useAgentStore(api: Api, session: string, snapshot: SessionSnapshot, report: Report) {
  const state = useRef<AgentState | null>(null);
  const alive = useRef(true);
  const [ready, setReady] = useState(false);
  const [pending, setPending] = useState<Pending | null>(null);
  const [draft, setDraft] = useState(blank);
  const definitions = snapshot.agentDefinitions ?? {};
  const aliases = Object.keys(snapshot.recipe.agents?.bindings ?? {});
  useEffect(() => {
    alive.current = true;
    void browserTabId()
      .then((tab) => {
        if (!alive.current) {
          return;
        }
        const store = new AgentState(localStorage, api.hostId, tab);
        state.current = store;
        const saved = store.draft(session);
        const alias = aliases[0];
        if (saved !== null) {
          setDraft(storedDraft(saved));
        } else if (alias && definitions[alias]) {
          setDraft({ ...blank(), alias, budget: structuredClone(definitions[alias].definition.budget) });
        }
        setPending(store.pending(session));
        setReady(true);
      })
      .catch(report);
    return () => {
      alive.current = false;
    };
  }, [api, session]);
  useEffect(() => {
    const update = () => {
      try {
        // The store exists once the tab identity resolves, and its pending intent is read then; before that none is shown.
        setPending(state.current?.pending(session) ?? null);
      } catch (error) {
        report(error);
      }
    };
    window.addEventListener('storage', update);
    return () => window.removeEventListener('storage', update);
  }, [session, report]);
  function edit(next: Draft) {
    try {
      if (!state.current) {
        throw new Failure('submission.storage', 'Agent state is not ready');
      }
      state.current.saveDraft(session, next);
      setDraft(next);
    } catch (error) {
      report(error);
    }
  }
  /** Reads the pending submission from storage again, while the Session is still shown. */
  function syncPending() {
    if (alive.current) {
      setPending(state.current?.pending(session) ?? null);
    }
  }
  return { state, alive, ready, pending, draft, definitions, aliases, edit, syncPending };
}

/** Runs one command at a time. A command started while another runs is dropped; a failure is reported; `settled` runs after either outcome. */
function useExclusive(alive: RefObject<boolean>, report: Report, settled: () => void) {
  const gate = useRef(false);
  const [busy, setBusy] = useState(false);
  async function guard(action: () => Promise<void>) {
    if (gate.current) {
      return;
    }
    gate.current = true;
    setBusy(true);
    try {
      await action();
    } catch (error) {
      report(error);
    } finally {
      try {
        settled();
      } catch (error) {
        report(error);
      }
      gate.current = false;
      if (alive.current) {
        setBusy(false);
      }
    }
  }
  return { gate, busy, guard };
}

export function useAgents(api: Api, session: string, revision: string, snapshot: SessionSnapshot, report: Report) {
  const epoch = useRef(0);
  const { state, alive, ready, pending, draft, definitions, aliases, edit, syncPending } = useAgentStore(
    api,
    session,
    snapshot,
    report,
  );
  const { gate, busy, guard } = useExclusive(alive, report, syncPending);
  const [items, setItems] = useState<AgentView[]>([]);
  const [agent, setAgent] = useState('');
  const [execution, setExecution] = useState<AgentExecution | null>(null);
  const [executions, setExecutions] = useState<AgentExecutionPage | null>(null);
  const [inbox, setInbox] = useState<AgentInboxPage | null>(null);
  const [activity, setActivity] = useState<AgentActivityPage | null>(null);
  const [transcript, setTranscript] = useState<AgentTranscriptPage | null>(null);
  const [investigation, setInvestigation] = useState<Record<string, { note: string; result: string }>>({});
  const owner: AgentOwner = { sessionId: session, agentId: agent };
  /** Every Agent request of this Session. A Host without Session Agents is refused before anything is sent. */
  async function request(target: Route, body?: unknown, headers?: Record<string, string>): Promise<unknown> {
    if (!supports(api, 'sessionAgents')) {
      throw new Failure('agent.unsupported', 'Host does not support Session Agents', true);
    }
    return api.request(target, body, headers);
  }
  const selected = items.find((item) => item.identity.id === agent);
  const identity = (value: AgentExecution) => {
    if (value.sessionId !== session || value.agentId !== agent) {
      throw new Failure('protocol.identity', 'Execution belongs to another Agent');
    }
  };
  async function refresh() {
    epoch.current++;
    const serial = epoch.current;
    const value = await request(route('listAgents', { sessionId: session }));
    validate('AgentList', value);
    const list = value as AgentList;
    ownAgents(list, session);
    if (alive.current && serial === epoch.current) {
      setItems(list.items);
      // The selected execution follows the list while the list still reports that same execution.
      setExecution((old) => {
        if (!old) {
          return null;
        }
        const latest = list.items.find((item) => item.identity.id === old.agentId)?.execution;
        return latest?.id === old.id ? latest : old;
      });
    }
  }
  useEffect(
    () => () => {
      epoch.current++;
    },
    [api, session],
  );
  useEffect(() => {
    void refresh().catch(report);
  }, [api, session, revision]);
  function select(view: AgentView) {
    if (gate.current) {
      return;
    }
    setAgent(view.identity.id);
    setExecution(view.execution ?? null);
    setExecutions(null);
    setInbox(null);
    setActivity(null);
    setTranscript(null);
  }
  async function send(body?: Mutation) {
    const store = state.current;
    if (!store) {
      throw new Failure('submission.storage', 'Agent state is not ready');
    }
    const submissions = new AgentSubmissions(store, browserExclusive, (target, stored) =>
      dispatch(request, target, stored),
    );
    const result = await submissions.send(session, body);
    await refresh();
    const receipt = result as AgentAcceptance;
    if (receipt.agentId) {
      setAgent(receipt.agentId);
      if (receipt.executionId) {
        const accepted = { sessionId: session, agentId: receipt.agentId, executionId: receipt.executionId };
        const value = await request(route('getAgentExecution', accepted));
        setExecution(ownExecution(value, accepted, 'Execution identity changed'));
      }
    }
  }
  const submit = (operation: 'start' | 'continue' | 'send') =>
    guard(async () => {
      const original = draft.input;
      const mutation = draftMutation(operation, draft, agent);
      await send(mutation);
      if (state.current && (state.current.draft(session) as Draft | null)?.input === original) {
        edit({ ...draft, input: '' });
      }
    });
  const mutate = (mutation: Mutation) => guard(() => send(mutation));
  const page = (kind: PageKind, after = '0') =>
    guard(async () => {
      if (!agent) {
        return;
      }
      const target = pageRoute(kind, owner, execution?.id, after);
      if (!target.response) {
        throw new Failure('protocol.type', 'Agent page has no registered response type');
      }
      const value = await request(target);
      validate(target.response, value);
      if (kind === 'executions') {
        const executionPage = value as AgentExecutionPage;
        executionPage.items.forEach(identity);
        setExecutions(executionPage);
      } else if (kind === 'inbox') {
        ownInbox(value as AgentInboxPage, owner);
        setInbox(value as AgentInboxPage);
      } else if (kind === 'activities') {
        ownActivities(value as AgentActivityPage, owner, execution?.id);
        setActivity(value as AgentActivityPage);
      } else {
        setTranscript(value as AgentTranscriptPage);
      }
    });
  const chooseExecution = (value: AgentExecution) => {
    if (gate.current) {
      return;
    }
    identity(value);
    setExecution(value);
    setActivity(null);
    setTranscript(null);
  };
  const decide = (approval: AgentApprovalView, decision: 'approve' | 'deny') =>
    guard(async () => {
      const value = await request(
        route('decideAgentApproval', { ...owner, executionId: approval.executionId, approvalId: approval.id }),
        { decision, ...(approval.preview ? { previewDigest: approval.preview.digest } : {}) },
      );
      const decided = ownApproval(value, approval, owner);
      setActivity((old) => withDecision(old, decided));
      await refresh();
    });
  const reconcile = (item: AgentActivity) =>
    guard(async () => {
      const entry = investigation[item.id];
      if (!entry || !execution) {
        return;
      }
      await send({
        operation: 'reconcile',
        agent,
        execution: execution.id,
        request: { activityId: item.id, note: entry.note, result: investigationResult(entry.result) },
      });
    });
  return {
    ready,
    busy,
    pending,
    draft,
    items,
    selected,
    execution,
    executions,
    inbox,
    activity,
    transcript,
    aliases,
    definitions,
    investigation,
    edit,
    select,
    chooseExecution,
    submit,
    mutate,
    page,
    decide,
    reconcile,
    editInvestigation: (id: string, note: string, result: string) =>
      setInvestigation((old) => ({ ...old, [id]: { note, result } })),
    retry: () => guard(() => send()),
    refresh: () => guard(refresh),
  };
}
