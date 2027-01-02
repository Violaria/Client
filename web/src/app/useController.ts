import type { RuleScope } from '../features/permissions/client.ts';
import { bashScript, skillInput, runInput, inputDraft } from '../features/conversation/skills.ts';
import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { RefObject } from 'react';
import { ProtocolHeaders } from '@armillary/protocol';
import type {
  ApprovalMode,
  DeviceView,
  RunRequest,
  Folder,
  SessionView,
  InputPriority,
  SessionInputList,
  ModelContract,
  RecipeContract,
  DriverCatalog,
  DeviceIcon,
  ScreenPicturesCleared,
} from '@armillary/protocol';
import { model as modelContract, recipes as recipeCatalog, controlValues } from '../features/models/client.ts';
import { Api, supports } from '../api.ts';
import { devices } from '../features/folders/folders.ts';
import { route } from '../routes.ts';
import { learnProviderTools } from '../features/conversation/nativeTools.ts';
import { Failure, validate, validateSnapshot } from '../protocol.ts';
import type { Snapshot } from '../protocol.ts';
import { direction, translator, normalize, storedLanguage } from '../l10n.ts';
import type { Language } from '../l10n.ts';
import { ClientState, Submissions, browserExclusive, browserTabId } from './state.ts';
import type { Pending, InputPending } from './state.ts';
import { InputSubmissions, withdrawnHuman } from '../features/conversation/inputState.ts';
import type { AttachedFile } from '../features/conversation/Attaching.tsx';
import { activeTab, tabFromLocation } from './Navigation.tsx';
import { committed, extended, held, streamedText, type Streams } from '../features/conversation/streaming.ts';
import { coalesced } from './coalesce.ts';
import { toast } from './Toast.tsx';
import { eventEffect, modelDelta, sessionLost, loginRefused } from './events.ts';
import { confirmAction } from './Confirm.tsx';
export const terminal = new Set(['Completed', 'Cancelled', 'Failed', 'Interrupted', 'ReconcileRequired']);
// Session lifecycle command to the operation that performs it.
const lifecycleOperations = { pause: 'PauseSession', resume: 'ResumeSession', close: 'CloseSession' } as const;
/** The browser storage key of the chosen interface language. */
const LANGUAGE_KEY = 'armillary.language';
export type Tab =
  | 'hosts'
  | 'sessions'
  | 'devices'
  | 'phones'
  | 'sandboxes'
  | 'models'
  | 'access'
  | 'configuration'
  | 'triggers'
  | 'memory'
  | 'gateway'
  | 'mcp'
  | 'hooks'
  | 'permissions'
  | 'research'
  | 'knowledge'
  | 'mail'
  | 'stage';
type Report = (value: unknown) => void;
type Action = (fn: () => Promise<void>) => Promise<void>;

/** The interface language: the stored preference, else the language of the browser. A change names the document and is stored. */
function useLanguage(report: Report) {
  // An unreadable or invalid preference is reported once the page is shown; the page needs a language to show the
  // fault in, so it takes the language of the browser and stores it as the preference.
  const [initial] = useState<{ language: Language; fault: Failure | null }>(() => {
    try {
      const stored = storedLanguage(localStorage.getItem(LANGUAGE_KEY));
      return { language: stored ?? normalize(navigator.language), fault: null };
    } catch (error) {
      const fault =
        error instanceof Failure
          ? error
          : new Failure('Submission.Storage', 'Client preferences storage is unavailable');
      return { language: normalize(navigator.language), fault };
    }
  });
  const [language, setLanguage] = useState<Language>(initial.language);
  const t = useMemo(() => translator(language), [language]);
  useEffect(() => {
    if (initial.fault) {
      report(initial.fault);
    }
  }, [initial, report]);
  useEffect(() => {
    document.documentElement.lang = language;
    document.documentElement.dir = direction(language);
    try {
      localStorage.setItem(LANGUAGE_KEY, language);
    } catch {
      report(new Failure('Submission.Storage', 'Client preferences storage is unavailable'));
    }
  }, [language, report]);
  return { language, setLanguage, t };
}

/** The client state this browser stores for the Host and tab, with the submission queues built on it. It exists after sign-in. */
function useClientState(api: Api) {
  const state = useRef<ClientState | null>(null);
  const submissions = useRef<Submissions | null>(null);
  const inputSubmissions = useRef<InputSubmissions | null>(null);
  async function initialize() {
    // Idempotency keys belong to a principal: pending submissions are kept per Host and principal, so signing in
    // again with another key of the same principal retries them under their original keys.
    const principal = api.identity?.Principal.Id ?? '';
    const clientState = new ClientState(localStorage, `${api.hostId}/${principal}`, await browserTabId());
    state.current = clientState;
    submissions.current = new Submissions(clientState, browserExclusive, (session, p) => {
      if (p.request.Compaction && !supports(api, 'ContextCompaction'))
        return Promise.reject(new Failure('Compaction.Unsupported', 'Host does not support context compaction', true));
      return api.request(route('CreateRun', { SessionId: session }), p.request, {
        [ProtocolHeaders.IdempotencyKey]: p.key,
      });
    });
    inputSubmissions.current = new InputSubmissions(clientState, browserExclusive, (session, p) =>
      api.request(route('EnqueueSessionInput', { SessionId: session }), p.Request, {
        [ProtocolHeaders.IdempotencyKey]: p.Key,
      }),
    );
    // Provider tool labels in the transcript follow the drivers' manifests; without them a call shows its tool's name.
    void api.request(route('ListDrivers')).then(
      (drivers) => learnProviderTools((drivers as DriverCatalog).Items),
      () => undefined,
    );
  }
  return { state, submissions, inputSubmissions, initialize };
}
type Client = ReturnType<typeof useClientState>;

/**
 * Sessions, workspaces and recipes of the Host, with the workspace, recipe, model and control values chosen for a new
 * Session. Each list is read when the browser session holds the scope that reads it. The Recipe catalog offers the
 * recipes a new Session may use.
 */
function useHostLists(api: Api) {
  const [sessions, setSessions] = useState<SessionView[]>([]);
  const [listsReady, setListsReady] = useState(false);
  const [archivedSessions, setArchivedSessions] = useState<SessionView[]>([]);
  const [workspaces, setWorkspaces] = useState<string[]>([]);
  const [catalog, setCatalog] = useState<RecipeContract[]>([]);
  /** The folders of the principal's devices. */
  const [folders, setFolders] = useState<Folder[]>([]);
  /** The principal's devices, with or without folders. */
  const [deviceList, setDeviceList] = useState<DeviceView[]>([]);
  /** The icon chosen for each device on the device page. */
  const [deviceIcons, setDeviceIcons] = useState<ReadonlyMap<string, DeviceIcon>>(new Map());
  const [workspace, setWorkspace] = useState('');
  const [recipe, setRecipe] = useState('');
  const [sessionModel, setSessionModel] = useState('');
  /** The worktree a new Session takes: null for none, empty for a name derived from the Session. */
  const [worktree, setWorktree] = useState<string | null>(null);
  /** The approval mode a new Session starts in. */
  const [approvalMode, setApprovalMode] = useState<ApprovalMode>('Ask');
  /** Whether a new Session is anonymous: unlisted, without memory writes, deleted when closed. */
  const [anonymous, setAnonymous] = useState(false);
  const [modelContractOf, setModelContract] = useState<ModelContract | null>(null);
  const [controlFields, setControlFields] = useState<Record<string, string>>({});
  const refresh = useCallback(async () => {
    const [ss, ws, rc, archived, places] = await Promise.all([
      api.holds('Sessions:Read') ? api.request(route('ListSessions')) : [],
      api.holds('Sessions:Read') ? api.request(route('ListWorkspaces')) : { workspaces: [] },
      api.holds('Recipes:Read') ? recipeCatalog(api) : { Items: [] },
      api.holds('Sessions:Read') && supports(api, 'SessionArchive')
        ? api.request(route('ListSessions', {}, { Archived: 'true' }))
        : [],
      devices(api),
    ]);
    if (!Array.isArray(ss) || !Array.isArray(archived)) throw new Failure('Protocol.Invalid', 'Invalid session list');
    [...ss, ...archived].forEach((s) => validate('SessionView', s));
    setArchivedSessions(archived as SessionView[]);
    setSessions(ss as SessionView[]);
    setListsReady(true);
    setCatalog(rc.Items);
    const ids = (ws as { Workspaces: string[] }).Workspaces;
    if (!Array.isArray(ids) || ids.some((id) => typeof id !== 'string'))
      throw new Failure('Protocol.Invalid', 'Invalid workspace list');
    setWorkspaces(ids);
    // An unmounted folder and its Sessions are away until it is mounted again.
    const within = places.flatMap((device) => device.Folders).filter((folder) => !folder.Unmounted);
    setFolders(within);
    setDeviceList(places);
    setDeviceIcons(new Map(places.map((device) => [device.Id, device.Icon ?? 'Desktop'] as const)));
    setWorkspace((old) =>
      ids.includes(old) || within.some((folder) => folder.Id === old) ? old : (ids[0] ?? within[0]?.Id ?? ''),
    );
    setRecipe((old) => (rc.Items.some((entry) => entry.Recipe.Id === old) ? old : (rc.Items[0]?.Recipe.Id ?? '')));
  }, [api]);
  const chosenRecipe = catalog.find((entry) => entry.Recipe.Id === recipe);
  // A model the recipe does not offer is no choice; the recipe's own model applies.
  useEffect(() => {
    if (sessionModel && !chosenRecipe?.SelectableModels.includes(sessionModel)) setSessionModel('');
  }, [chosenRecipe, sessionModel]);
  useEffect(() => {
    setControlFields({});
    setModelContract(null);
    if (!sessionModel || !api.holds('Models:Read')) return;
    let current = true;
    modelContract(api, sessionModel)
      .then((contract) => current && setModelContract(contract))
      .catch(() => current && setModelContract(null));
    return () => {
      current = false;
    };
  }, [api, sessionModel]);
  const knownSessions = useMemo(
    () => (listsReady ? new Set([...sessions, ...archivedSessions].map((s) => s.Id)) : null),
    [listsReady, sessions, archivedSessions],
  );
  return {
    knownSessions,
    archivedSessions,
    sessions,
    workspaces,
    folders,
    deviceList,
    deviceIcons,
    catalog,
    chosenRecipe,
    workspace,
    setWorkspace,
    recipe,
    setRecipe,
    sessionModel,
    setSessionModel,
    worktree,
    setWorktree,
    approvalMode,
    setApprovalMode,
    anonymous,
    setAnonymous,
    sessionModelContract: modelContractOf,
    controlFields,
    setControlFields,
    refresh,
  };
}

/** The client state of a signed-in page. A Session is only shown after sign-in, so its absence is a fault. */
function signedIn(state: RefObject<ClientState | null>): ClientState {
  if (!state.current) {
    throw new Failure('Submission.Storage', 'Client state unavailable');
  }
  return state.current;
}

/** What the browser stores for the selected Session: its draft, its uncertain submissions and its withdrawals in progress. */
function useStoredSession(state: RefObject<ClientState | null>) {
  const [draft, setDraft] = useState('');
  const [pending, setPending] = useState<Pending | null>(null);
  const [inputPending, setInputPending] = useState<InputPending | null>(null);
  const [inputWithdrawals, setInputWithdrawals] = useState<string[]>([]);
  /** Reads the uncertain submissions and the withdrawals of a Session from storage. */
  function sync(session: string) {
    const store = signedIn(state);
    setPending(store.pending(session));
    setInputPending(store.inputPending(session));
    setInputWithdrawals(store.withdrawals(session));
  }
  /** Reads everything stored for a Session, its draft first. */
  function restore(session: string) {
    setDraft(signedIn(state).draft(session));
    sync(session);
  }
  return {
    draft,
    setDraft,
    pending,
    setPending,
    inputPending,
    setInputPending,
    inputWithdrawals,
    setInputWithdrawals,
    sync,
    restore,
  };
}
type Stored = ReturnType<typeof useStoredSession>;

/** The snapshot of the selected Session, kept current by its event stream. */
function useSessionStream(
  api: Api,
  authenticated: boolean,
  selected: string,
  stored: Pick<Stored, 'sync' | 'restore'>,
  refresh: () => Promise<void>,
  report: Report,
  /** The selected Session is gone: deleted, or its folder unmounted. */
  lost: () => void,
) {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const current = useRef<Snapshot | null>(null);
  const selectedRef = useRef('');
  const [streams, setStreams] = useState<Streams>({});
  const partial = useMemo(() => streamedText(streams), [streams]);
  const [recovering, setRecovering] = useState(false);
  const [jobRevision, setJobRevision] = useState(0);
  const loadSnapshot = useCallback(
    async (session: string) => {
      const next = validateSnapshot(await api.request(route('SessionSnapshot', { SessionId: session })), session);
      if (selectedRef.current !== session) return next;
      if (current.current?.Session.Id === session && BigInt(current.current.Cursor) > BigInt(next.Cursor)) return next;
      current.current = next;
      setSnapshot(next);
      setStreams((old) =>
        held(old, next.Cursor, (id) => next.Runs.some((run) => run.Id === id && terminal.has(run.State))),
      );
      return next;
    },
    [api],
  );
  useEffect(() => {
    selectedRef.current = selected;
    if (!authenticated || !selected) {
      current.current = null;
      setSnapshot(null);
      return;
    }
    const controller = new AbortController();
    current.current = null;
    setSnapshot(null);
    setStreams({});
    try {
      stored.restore(selected);
    } catch (error) {
      report(error);
      return;
    }
    const onStorage = () => {
      try {
        stored.sync(selected);
      } catch (error) {
        report(error);
      }
    };
    window.addEventListener('storage', onStorage);
    loadSnapshot(selected)
      .then((initial) => {
        if (controller.signal.aborted) return;
        const reloadSnapshot = coalesced(() => loadSnapshot(selected), report),
          reloadLists = coalesced(refresh, report);
        return api.observe(
          selected,
          initial.Cursor,
          controller.signal,
          (event) => {
            if (selectedRef.current !== selected) return;
            const cursor = current.current?.Cursor;
            if (event.Type === 'Message.Committed' && event.RunId)
              setStreams((previous) => committed(previous, event.RunId!, event.Sequence, cursor));
            const effect = eventEffect(event, cursor);
            if (effect === 'none') return;
            setRecovering(false);
            if (effect === 'delta') {
              const delta = modelDelta(event);
              setStreams((previous) => extended(previous, delta));
            } else if (effect === 'jobs') {
              setJobRevision((n) => n + 1);
            } else {
              reloadSnapshot();
              if (effect === 'state') reloadLists();
            }
          },
          (next) => {
            if (selectedRef.current !== selected) return;
            current.current = next;
            setSnapshot(next);
            setStreams({});
            setRecovering(true);
            setJobRevision((n) => n + 1);
          },
        );
      })
      .catch((e) => {
        if (controller.signal.aborted) return;
        // Closing an anonymous Session deletes it; its stream ends without a fault.
        if (e instanceof Failure && e.code === 'Session.NotFound') {
          if (!current.current?.Session.Anonymous) lost();
          return;
        }
        report(e);
      });
    return () => {
      controller.abort();
      window.removeEventListener('storage', onStorage);
    };
  }, [authenticated, selected, loadSnapshot, refresh, report, lost]);
  return { snapshot, selectedRef, partial, recovering, jobRevision, loadSnapshot };
}

/** The input queue of the selected Session, read again whenever its snapshot advances. */
function useInputQueue(
  api: Api,
  authenticated: boolean,
  selected: string,
  cursor: string | undefined,
  selectedRef: RefObject<string>,
  report: Report,
) {
  const inputLoad = useRef(0);
  const [inputQueue, setInputQueue] = useState<SessionInputList | null>(null);
  const [inputPriority, setInputPriority] = useState<InputPriority>('Next');
  const loadInputs = useCallback(
    async (session: string) => {
      if (!supports(api, 'SessionInputQueue')) return;
      const epoch = ++inputLoad.current;
      const value = await api.request(route('ListSessionInputs', { SessionId: session }));
      validate('SessionInputList', value);
      const list = value as SessionInputList;
      if ([...list.Pending, ...list.Recent].some((i) => i.SessionId !== session))
        throw new Failure('Protocol.Identity', 'Input queue belongs to another Session');
      if (selectedRef.current === session && epoch === inputLoad.current) setInputQueue(list);
    },
    [api],
  );
  useEffect(() => {
    setInputQueue(null);
  }, [selected]);
  useEffect(() => {
    if (authenticated && selected) void loadInputs(selected).catch(report);
  }, [authenticated, selected, cursor, loadInputs, report]);
  return { inputQueue, inputPriority, setInputPriority, loadInputs };
}

/** What the submission commands of a Session read and change. */
interface Submitting extends Client, Stored {
  api: Api;
  action: Action;
  selected: string;
  selectedRef: RefObject<string>;
  snapshot: Snapshot | null;
  active: Snapshot['Runs'][number] | undefined;
  inputPriority: InputPriority;
  loadSnapshot: (session: string) => Promise<Snapshot>;
  loadInputs: (session: string) => Promise<void>;
  refresh: () => Promise<void>;
  setSelected: (session: string) => void;
  setTab: (tab: Tab) => void;
  /** The artifact IDs staged for the next message of a Session. */
  attachmentsOf: (session: string) => string[];
  clearAttachments: (session: string) => void;
}

/** The files staged for the next message of each Session. */
function useAttachments(api: Api, action: Action) {
  const [attachments, setAttachments] = useState<Record<string, AttachedFile[]>>({});
  /** Imports the files into the Session for its next message. */
  async function stage(session: string, files: readonly File[]) {
    const ids: string[] = [];
    for (const file of files) {
      const { Id: id, MediaType: mediaType } = await api.importMedia(session, file);
      const preview = mediaType.startsWith('image/') ? URL.createObjectURL(file) : undefined;
      setAttachments((previous) => ({
        ...previous,
        [session]: [...(previous[session] ?? []), { id, name: file.name || id, mediaType, preview }],
      }));
      ids.push(id);
    }
    return ids;
  }
  async function attach(session: string, files: readonly File[]) {
    if (session && files.length) await action(async () => void (await stage(session, files)));
  }
  function detach(session: string, id?: string) {
    setAttachments((previous) => {
      const kept = (previous[session] ?? []).filter((item) => {
        const removed = id === undefined || item.id === id;
        if (removed && item.preview) URL.revokeObjectURL(item.preview);
        return !removed;
      });
      return { ...previous, [session]: kept };
    });
  }
  return {
    attachments,
    stage,
    attach,
    detach,
    attachmentsOf: (session: string) => (attachments[session] ?? []).map((item) => item.id),
    clearAttachments: (session: string) => detach(session),
  };
}

/** The commands that start a Run in a Session: a message, a contribution from another page, a compaction. */
function runCommands(context: Submitting) {
  const { action, selected, selectedRef, snapshot, active, draft, state, submissions } = context;
  const { setDraft, setPending, loadSnapshot, refresh, setSelected, setTab, attachmentsOf, clearAttachments } = context;
  async function submit(retry: boolean) {
    if (!selected || (!retry && !draft.trim())) return;
    const session = selected;
    const input = draft;
    await action(async () => {
      if (!submissions.current || !state.current) throw new Failure('Submission.Storage', 'Client state unavailable');
      const last = snapshot?.Runs.at(-1);
      try {
        let request: RunRequest | undefined;
        if (!retry) {
          request = runInput(input, snapshot, last);
          const attachments = attachmentsOf(session);
          if (attachments.length && !request.Workflow && !request.Compaction)
            request = { ...request, Attachments: attachments };
        }
        await submissions.current.send(session, request);
        if (request?.Attachments) clearAttachments(session);
        if (selectedRef.current === session) setDraft(state.current.draft(session));
        await loadSnapshot(session);
      } finally {
        if (selectedRef.current === session) setPending(state.current.pending(session));
      }
    });
  }
  async function sendWorkflow(session: string, request: RunRequest) {
    if (!submissions.current || !state.current) throw new Failure('Submission.Storage', 'Client state unavailable');
    try {
      const result = await submissions.current.send(session, request);
      if (selectedRef.current === session) await loadSnapshot(session);
      return result.run;
    } finally {
      if (selectedRef.current === session) setPending(state.current.pending(session));
    }
  }
  async function sendContribution(session: string, key: string, input: string) {
    if (!submissions.current || !state.current) throw new Failure('Submission.Storage', 'Client state unavailable');
    try {
      const result = await submissions.current.send(session, { Input: input }, key);
      setSelected(session);
      setTab('sessions');
      await refresh();
      await loadSnapshot(session);
      return result.run;
    } finally {
      if (selectedRef.current === session) setPending(state.current.pending(session));
    }
  }
  async function compact(instructions: string) {
    if (!selected || active) return;
    const session = selected;
    await action(async () => {
      if (!submissions.current || !state.current) throw new Failure('Submission.Storage', 'Client state unavailable');
      try {
        await submissions.current.send(session, runInput('/compact ' + instructions, snapshot, snapshot?.Runs.at(-1)));
        await loadSnapshot(session);
      } finally {
        if (selectedRef.current === session) setPending(state.current.pending(session));
      }
    });
  }
  return { submit, sendContribution, sendWorkflow, compact };
}

/** The commands of the input queue of a Session: adding the draft and withdrawing a queued input. */
function inputCommands(context: Submitting) {
  const { api, action, selected, selectedRef, snapshot, draft, state, inputSubmissions, inputPriority } = context;
  const { setDraft, setInputPending, setInputWithdrawals, loadInputs, attachmentsOf, clearAttachments } = context;
  async function queueInput(retry = false, whenOnline = false) {
    if (!selected || (!retry && !draft.trim())) return;
    const session = selected,
      input = draft;
    await action(async () => {
      if (!inputSubmissions.current || !state.current)
        throw new Failure('Submission.Storage', 'Input state unavailable');
      try {
        if (!retry && bashScript(input) !== undefined)
          throw new Failure('Session.Busy', 'Submit Bash mode when the Session is idle');
        const attachments = retry ? [] : attachmentsOf(session);
        await inputSubmissions.current.send(
          session,
          retry
            ? undefined
            : {
                ...skillInput(input, snapshot),
                Priority: whenOnline ? 'Next' : inputPriority,
                ...(whenOnline ? { WhenOnline: whenOnline } : {}),
                ...(attachments.length ? { Attachments: attachments } : {}),
              },
        );
        if (attachments.length) clearAttachments(session);
        if (selectedRef.current === session) setDraft(state.current.draft(session));
        await loadInputs(session);
      } finally {
        if (selectedRef.current === session) setInputPending(state.current.inputPending(session));
      }
    });
  }
  async function withdrawInput(id: string) {
    const session = selected;
    await action(async () => {
      if (!state.current) throw new Failure('Submission.Storage', 'Input state unavailable');
      const store = state.current;
      await browserExclusive(store.key('input-withdraw-lock', session + ':' + id), async () => {
        store.saveWithdrawal(session, id);
        if (selectedRef.current === session) setInputWithdrawals(store.withdrawals(session));
        try {
          const receipt = withdrawnHuman(
            await api.request(route('WithdrawSessionInput', { SessionId: session, InputId: id })),
            session,
            id,
          );
          if (receipt.State !== 'Withdrawn' || receipt.Source)
            throw new Failure('Protocol.Invalid', 'Withdrawal was not confirmed');
          store.restoreInput(session, id, inputDraft(receipt.Request.Input, receipt.Request.Skill));
          store.clearWithdrawal(session, id);
        } catch (error) {
          if (
            error instanceof Failure &&
            ['Input.ConsumedConflict', 'Input.NotFound', 'Input.NotEditable'].includes(error.code)
          )
            store.clearWithdrawal(session, id);
          throw error;
        } finally {
          if (selectedRef.current === session) setInputWithdrawals(store.withdrawals(session));
        }
      });
      if (selectedRef.current === session) setDraft(store.draft(session));
      await loadInputs(session);
    });
  }
  return { queueInput, withdrawInput };
}

function sessionFromLocation() {
  const session = new URLSearchParams(location.search).get('session') ?? '';
  return tabFromLocation() === 'sessions' && /^[a-zA-Z0-9_-]{1,128}$/.test(session) ? session : '';
}

export function useController(api: Api) {
  const [authenticated, setAuthenticated] = useState(false);
  // The browser may still be signed in; until the Host has said so, there is nothing to sign in to.
  const [loginNeeded, setLoginNeeded] = useState(false);
  const [key, setKey] = useState('');
  const [error, setError] = useState<Failure | null>(null);
  const [destination, setDestination] = useState(() => ({ tab: tabFromLocation(), visit: 0 }));
  const tab = authenticated ? activeTab(api, destination.tab) : destination.tab;
  const [selected, selectSession] = useState(sessionFromLocation);
  const [busy, setBusy] = useState(false);
  const setSelected = useCallback((session: string) => {
    const url = new URL(location.href);
    if (url.searchParams.has('session') && url.searchParams.get('session') !== session) {
      url.searchParams.delete('session');
      url.searchParams.delete('artifact');
      history.replaceState(history.state, '', url);
    }
    selectSession(session);
  }, []);
  function setTab(next: Tab) {
    const url = new URL(location.href);
    url.searchParams.delete('session');
    url.searchParams.delete('artifact');
    url.searchParams.set('tab', next);
    url.searchParams.delete('view');
    if (url.href !== location.href) history.pushState(null, '', url);
    setDestination((previous) => ({ tab: next, visit: previous.visit + 1 }));
  }
  useEffect(() => {
    const restore = () => {
      const next = tabFromLocation();
      setDestination((previous) => ({ tab: next, visit: previous.visit + 1 }));
      selectSession(sessionFromLocation());
    };
    window.addEventListener('popstate', restore);
    return () => window.removeEventListener('popstate', restore);
  }, []);
  const report = useCallback((value: unknown) => {
    if (sessionLost(value)) {
      setLoginNeeded(true);
      setAuthenticated(false);
    }
    setError(value instanceof Failure ? value : new Failure('Connection.Failed', String(value)));
  }, []);
  const { language, setLanguage, t } = useLanguage(report);
  const client = useClientState(api);
  const { state, initialize } = client;
  const lists = useHostLists(api);
  const { sessions, workspaces, workspace, setWorkspace, recipe, setRecipe, refresh } = lists;
  const stored = useStoredSession(state);
  const { draft, setDraft, pending, inputPending, inputWithdrawals } = stored;
  useEffect(() => {
    api
      .login()
      .then(async () => {
        await initialize();
        setAuthenticated(true);
        return refresh();
      })
      .catch((e) => {
        setLoginNeeded(true);
        if (!loginRefused(e)) report(e);
      });
  }, [refresh, report]);
  const sessionReadable = authenticated && api.holds('Sessions:Read');
  const lost = useCallback(() => {
    setSelected('');
    refresh().catch(report);
  }, [setSelected, refresh, report]);
  const stream = useSessionStream(api, sessionReadable, selected, stored, refresh, report, lost);
  const { snapshot, selectedRef, partial, recovering, jobRevision, loadSnapshot } = stream;
  // An anonymous Session is closed, and with that deleted, once the console
  // leaves it; a closed browser leaves it to the Host's one-hour lease.
  const anonymousOpen = useRef('');
  // The open anonymous Session is unlisted; panes keep showing it as a known Session.
  const [anonymousShown, setAnonymousShown] = useState('');
  useEffect(() => {
    if (snapshot?.Session.Anonymous && snapshot.Session.State === 'Active') {
      anonymousOpen.current = snapshot.Session.Id;
      setAnonymousShown(snapshot.Session.Id);
    }
  }, [snapshot]);
  useEffect(() => {
    const open = anonymousOpen.current;
    if (open && open !== selected) {
      anonymousOpen.current = '';
      setAnonymousShown('');
      api.request(route('CloseSession', { SessionId: open })).catch(report);
    }
  }, [api, selected, report]);
  const knownSessions = useMemo(
    () =>
      lists.knownSessions && anonymousShown ? new Set([...lists.knownSessions, anonymousShown]) : lists.knownSessions,
    [lists.knownSessions, anonymousShown],
  );
  const queue = useInputQueue(api, sessionReadable, selected, snapshot?.Cursor, selectedRef, report);
  const { inputQueue, inputPriority, setInputPriority, loadInputs } = queue;
  async function action(fn: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await fn();
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  }
  async function login(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    await action(async () => {
      await api.login(key);
      await initialize();
      setKey('');
      setAuthenticated(true);
      await refresh();
    });
  }
  async function passwordLogin(account: string, password: string, remember: boolean) {
    await action(async () => {
      await api.passwordLogin(account, password, remember);
      await initialize();
      setAuthenticated(true);
      await refresh();
    });
  }
  async function logout() {
    await action(async () => {
      await api.logout();
      setLoginNeeded(true);
      setAuthenticated(false);
    });
  }
  /** Creates a Session as chosen and sends it the first message, with its files. */
  async function begin(text: string, files: readonly File[]) {
    await action(async () => {
      if (!client.submissions.current) throw new Failure('Submission.Storage', 'Client state unavailable');
      const choice = lists.chosenRecipe;
      if (!choice) return;
      const contract = lists.sessionModelContract;
      const controls = contract ? controlValues(contract.Controls, lists.controlFields) : {};
      if (!controls) return;
      const value = await api.request(route('CreateSession'), {
        Recipe: supports(api, 'NamedRecipeBranches') ? { Id: choice.Recipe.Id } : choice.Recipe,
        WorkspaceId: workspace,
        ...(lists.sessionModel ? { Model: lists.sessionModel } : {}),
        ...(Object.keys(controls).length ? { Controls: controls } : {}),
        ...(lists.worktree === null || lists.folders.some((folder) => folder.Id === workspace)
          ? {}
          : { Worktree: lists.worktree ? { Name: lists.worktree } : {} }),
        ...(lists.approvalMode === 'Ask' ? {} : { ApprovalMode: lists.approvalMode }),
        ...(lists.anonymous ? { Anonymous: true } : {}),
      });
      validate('SessionView', value);
      const session = (value as SessionView).Id;
      if ((value as SessionView).Anonymous) {
        anonymousOpen.current = session;
        setAnonymousShown(session);
      }
      // A message that could not be sent is the draft of the Session made for it.
      signedIn(state).setDraft(session, text);
      setSelected(session);
      try {
        const attachments = await staged.stage(session, files);
        await client.submissions.current.send(session, {
          ...runInput(text, null, undefined),
          ...(attachments.length ? { Attachments: attachments } : {}),
        });
        staged.clearAttachments(session);
      } finally {
        await refresh();
        setDraft(signedIn(state).draft(session));
        await loadSnapshot(session);
      }
    });
  }
  const editDraft = (value: string) => {
    try {
      signedIn(state).setDraft(selected, value);
      setDraft(value);
    } catch (error) {
      report(error);
    }
  };
  const active = snapshot?.Runs.find((r) => !terminal.has(r.State));
  const staged = useAttachments(api, action);
  const submitting: Submitting = {
    attachmentsOf: staged.attachmentsOf,
    clearAttachments: staged.clearAttachments,
    ...client,
    ...stored,
    api,
    action,
    selected,
    selectedRef,
    snapshot,
    active,
    inputPriority,
    loadSnapshot,
    loadInputs,
    refresh,
    setSelected,
    setTab,
  };
  const { submit, sendContribution, sendWorkflow, compact } = runCommands(submitting);
  const { queueInput, withdrawInput } = inputCommands(submitting);
  async function send(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (active) await queueInput();
    else await submit(false);
  }
  const retrySubmission = () => submit(true);
  async function lifecycle(command: keyof typeof lifecycleOperations) {
    if (command === 'close' && !(await confirmAction(t('confirmClose'), t('close')))) return;
    await action(async () => {
      const view = (await api.request(route(lifecycleOperations[command], { SessionId: selected }))) as SessionView;
      // A closed anonymous Session is already deleted.
      if (view.Anonymous && view.State === 'Closed') {
        anonymousOpen.current = '';
        setAnonymousShown('');
        setSelected('');
      } else await loadSnapshot(selected);
      await refresh();
    });
  }
  async function fileSession(operation: 'ArchiveSession' | 'RestoreSession' | 'DeleteSession', session: SessionView) {
    const sessionId = session.Id;
    await action(async () => {
      if (operation === 'DeleteSession' && session.State !== 'Closed') {
        let view = session;
        if (view.State !== 'Closing') {
          view = (await api.request(route('CloseSession', { SessionId: sessionId }))) as SessionView;
        }
        // Closing deletes an anonymous Session.
        if (session.Anonymous) {
          anonymousOpen.current = '';
          setAnonymousShown('');
          if (selectedRef.current === sessionId) setSelected('');
          await refresh();
          return;
        }
        const deadline = Date.now() + 15000;
        while (view.State === 'Closing' && Date.now() < deadline) {
          await new Promise((resolve) => setTimeout(resolve, 300));
          view = (await loadSnapshot(sessionId)).Session;
        }
      }
      await api.request(route(operation, { SessionId: sessionId }));
      if (selectedRef.current === sessionId) {
        if (operation === 'DeleteSession') setSelected('');
        else await loadSnapshot(sessionId);
      }
      await refresh();
    });
  }
  /** Deletes the pictures of phones and computer screens the Session kept. */
  const clearPictures = (session: SessionView) =>
    action(async () => {
      const cleared = (await api.request(
        route('ClearScreenPictures', { SessionId: session.Id }),
      )) as ScreenPicturesCleared;
      toast(t('screenPicturesCleared', { Count: cleared.Count }));
    });
  const cancel = (run: string) =>
    action(async () => {
      await api.request(route('CancelRun', { RunId: run }));
    });
  const decide = (id: string, decision: string, previewDigest?: string, remember?: RuleScope, answers?: string[]) =>
    action(async () => {
      const session = selected;
      await api.request(route('DecideApproval', { ApprovalId: id }), {
        Decision: decision,
        ...(previewDigest ? { PreviewDigest: previewDigest } : {}),
        ...(remember ? { Remember: remember } : {}),
        ...(answers ? { Answers: answers } : {}),
      });
      await loadSnapshot(session);
    });
  return {
    fileSession,
    knownSessions,
    archivedSessions: lists.archivedSessions,
    sendContribution,
    sendWorkflow,
    compact,
    inputWithdrawals,
    inputQueue,
    inputPending,
    inputPriority,
    setInputPriority,
    queueInput,
    withdrawInput,
    language,
    setLanguage,
    t,
    authenticated,
    loginNeeded,
    key,
    setKey,
    logout,
    catalog: lists.catalog,
    chosenRecipe: lists.chosenRecipe,
    sessionModel: lists.sessionModel,
    setSessionModel: lists.setSessionModel,
    sessionModelContract: lists.sessionModelContract,
    controlFields: lists.controlFields,
    setControlFields: lists.setControlFields,
    worktree: lists.worktree,
    setWorktree: lists.setWorktree,
    folders: lists.folders,
    deviceList: lists.deviceList,
    deviceIcons: lists.deviceIcons,
    approvalMode: lists.approvalMode,
    setApprovalMode: lists.setApprovalMode,
    anonymous: lists.anonymous,
    setAnonymous: lists.setAnonymous,
    error,
    setError,
    sessions,
    selected,
    setSelected,
    snapshot,
    workspaces,
    workspace,
    setWorkspace,
    recipe,
    setRecipe,
    draft,
    setDraft,
    partial,
    busy,
    tab,
    visit: destination.visit,
    setTab,
    report,
    refresh,
    loadSnapshot,
    action,
    login,
    passwordLogin,
    begin,
    send,
    lifecycle,
    cancel,
    clearPictures,
    decide,
    active,
    editDraft,
    attachments: staged.attachments[selected] ?? [],
    attach: (files: readonly File[]) => staged.attach(selected, files),
    detach: (id: string) => staged.detach(selected, id),
    pending,
    retrySubmission,
    recovering,
    jobRevision,
  };
}
