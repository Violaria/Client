import { randomId } from '../../id.ts';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type {
  MemoryArchiveAccess,
  MemoryArchiveDefinition,
  MemoryCaptureList,
  MemoryEntryKind,
  MemoryEntryResult,
  MemoryGenerationList,
  MemoryQueryPage,
  MemoryQueryView,
  MemorySourceDocument,
  MemorySourceList,
  MemorySourceReadResult,
  MemorySourceRef,
  MemorySourceVersion,
  SessionView,
} from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import type { Kind } from '../configuration/editor.ts';
import type { Translate } from '../../l10n.ts';
import { Failure, validate } from '../../protocol.ts';
import {
  MemoryClient,
  MemoryMutation,
  defaultPlan,
  hybridPlan,
  defaultRebuild,
  decodeOriginal,
  sourceKey,
} from './client.ts';
import type { Operation } from './client.ts';
export type MemoryProps = {
  api: Api;
  t: Translate;
  report: (e: unknown) => void;
  workspaces: string[];
  submit: (session: string, key: string, input: string) => Promise<unknown>;
  sessions: readonly SessionView[];
  openSession: (session: string) => void;
};
export type ArchiveProps = {
  client: MemoryClient;
  access: MemoryArchiveAccess;
  archive: MemoryArchiveDefinition;
  t: Translate;
  report: (e: unknown) => void;
  submit: MemoryProps['submit'];
  sessions: MemoryProps['sessions'];
  openSession: MemoryProps['openSession'];
};
export function useMemory({ api, report, workspaces }: MemoryProps) {
  const [archives, setArchives] = useState<MemoryArchiveDefinition[]>([]),
    [choice, setChoice] = useState(''),
    [workspace, setWorkspace] = useState('');
  const client = useMemo(() => new MemoryClient(api), [api]);
  useEffect(() => {
    let live = true;
    if (!supports(api, 'SourceBackedMemory')) return;
    void api
      .request(route('ListConfig', { Kind: 'MemoryArchives' satisfies Kind }))
      .then((value) => {
        if (!Array.isArray(value)) throw new Failure('Protocol.Invalid', 'Invalid archive list');
        value.forEach((v) => validate('MemoryArchiveDefinition', v));
        const own = (value as MemoryArchiveDefinition[]).filter((a) => a.Identity.Authority === api.hostId);
        if (live) {
          const newest = new Map<string, MemoryArchiveDefinition>();
          for (const entry of own)
            if (entry.Revision > (newest.get(entry.Id)?.Revision ?? 0)) newest.set(entry.Id, entry);
          setArchives([...newest.values()]);
          setChoice([...newest.keys()][0] ?? '');
        }
      })
      .catch(report);
    return () => {
      live = false;
    };
  }, [api, report]);
  const archive = archives.find((a) => a.Id === choice);
  const allowed = workspaces.filter((w) => archive?.WorkspaceIds.includes(w));
  const selectedWorkspace = allowed.includes(workspace) ? workspace : (allowed[0] ?? '');
  const access = useMemo<MemoryArchiveAccess | null>(
    () =>
      archive && selectedWorkspace
        ? { Archive: { Id: archive.Id, Revision: archive.Revision }, WorkspaceId: selectedWorkspace }
        : null,
    [archive, selectedWorkspace],
  );
  return {
    archives,
    choice,
    setChoice,
    selectedWorkspace,
    setWorkspace,
    allowed,
    archive,
    access,
    client,
    supported: supports(api, 'SourceBackedMemory'),
  };
}
/** Source versions requested per page of the inventory. */
const SOURCE_PAGE_LIMIT = 100;
/** Cited results requested per page of a query. */
const RESULT_PAGE_LIMIT = 20;
/** Interval between two reads of capture and index progress while an archive is shown. */
const STATUS_POLL_MS = 3000;
/** Interval between two reads of a query that is still pending or running. */
const QUERY_POLL_MS = 300;

type Mutate = (operation: Operation, extra: Record<string, unknown>) => Promise<unknown>;
type Report = ArchiveProps['report'];

/** The source versions read so far, and where the rest begins. */
interface Inventory {
  items: MemorySourceVersion[];
  next?: string;
}
/** The source versions, captures and index generations of an archive; captures and indexes are read again at the status interval. */
function useInventory(client: MemoryClient, access: MemoryArchiveAccess, report: Report) {
  const [sources, setSources] = useState<Inventory | null>(null);
  const [captures, setCaptures] = useState<MemoryCaptureList | null>(null);
  const [indexes, setIndexes] = useState<MemoryGenerationList | null>(null);
  const list = useCallback(
    (afterId?: string) =>
      client.call<MemorySourceList>('Sources/List', {
        ...access,
        Page: { Limit: SOURCE_PAGE_LIMIT, ...(afterId ? { AfterId: afterId } : {}) },
      }),
    [client, access],
  );
  /** Reads the sources from the first page on. */
  const inventory = useCallback(async () => {
    const page = await list();
    setSources({ items: page.Items, next: page.NextAfterId });
  }, [list]);
  const reading = useRef(false);
  /** Adds the next page. */
  async function more() {
    if (!sources?.next || reading.current) return;
    reading.current = true;
    try {
      const page = await list(sources.next);
      setSources({ items: [...sources.items, ...page.Items], next: page.NextAfterId });
    } catch (error) {
      report(error);
    } finally {
      reading.current = false;
    }
  }
  const progress = useCallback(
    () =>
      Promise.all([
        client.call<MemoryCaptureList>('Captures/List', { ...access }),
        client.call<MemoryGenerationList>('Indexes/List', { ...access }),
      ]),
    [client, access],
  );
  const status = useCallback(async () => {
    const [captureList, indexList] = await progress();
    setCaptures(captureList);
    setIndexes(indexList);
  }, [progress]);
  useEffect(() => {
    let live = true;
    const refresh = async () => {
      try {
        const [captureList, indexList] = await progress();
        if (live) {
          setCaptures(captureList);
          setIndexes(indexList);
        }
      } catch (error) {
        if (live) {
          report(error);
        }
      }
    };
    void refresh();
    const timer = setInterval(() => void refresh(), STATUS_POLL_MS);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [progress, report]);
  // What a Session adds while the page is open is listed as well.
  const watermark = indexes?.SourceWatermark;
  useEffect(() => {
    if (watermark === undefined) return;
    let live = true;
    list()
      .then((page) => {
        if (!live) return;
        const known = new Set(page.Items.map((item) => item.Source.SourceId));
        setSources((old) =>
          old
            ? { ...old, items: [...page.Items, ...old.items.filter((item) => !known.has(item.Source.SourceId))] }
            : { items: page.Items, next: page.NextAfterId },
        );
      })
      .catch(report);
    return () => {
      live = false;
    };
  }, [watermark, list, report]);
  return { sources, captures, indexes, inventory, more, status };
}

/** One recall query: its request, its state while the Host runs it, and the page of results read from it. */
function useRecall(
  client: MemoryClient,
  access: MemoryArchiveAccess,
  report: Report,
  mutate: Mutate,
  vectors: boolean,
) {
  const [query, setQuery] = useState('');
  const [edited, setPlan] = useState<string | null>(null);
  const plan = edited ?? JSON.stringify(vectors ? hybridPlan : defaultPlan, null, 2);
  const [queryState, setQueryState] = useState<MemoryQueryView | null>(null);
  const [page, setPage] = useState<MemoryQueryPage | null>(null);
  const [queryPollEpoch, setQueryPollEpoch] = useState(0);
  const queryId = queryState?.Id;
  useEffect(() => {
    if (!queryId) {
      return;
    }
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const load = async () => {
      try {
        const view = await client.call<MemoryQueryView>('Queries/Status', { ...access, QueryId: queryId });
        if (!live) {
          return;
        }
        setQueryState(view);
        if (view.State === 'Ready') {
          setPage(
            await client.call<MemoryQueryPage>('Queries/Page', {
              ...access,
              Page: { QueryId: queryId, Offset: 0, Limit: RESULT_PAGE_LIMIT },
            }),
          );
        } else if (view.State === 'Pending' || view.State === 'Running') {
          timer = setTimeout(() => void load(), QUERY_POLL_MS);
        }
      } catch (error) {
        if (live) {
          report(error);
        }
      }
    };
    void load();
    return () => {
      live = false;
      if (timer) {
        clearTimeout(timer);
      }
    };
  }, [client, access, queryId, queryPollEpoch, report]);
  /** Follows a query the Host returned for a retried or cancelled lease. */
  function adopt(view: MemoryQueryView) {
    setQueryState(view);
    setQueryPollEpoch((epoch) => epoch + 1);
  }
  async function search() {
    try {
      setPage(null);
      const view = (await mutate('Queries/Recall', {
        Recall: { OperationId: randomId(), Query: query, Plan: JSON.parse(plan) },
      })) as MemoryQueryView;
      setQueryState(view);
    } catch (error) {
      report(error);
    }
  }
  function leave() {
    setQuery('');
    setQueryState(null);
    setPage(null);
  }
  async function nextQuery() {
    if (!page || page.NextOffset === undefined) {
      return;
    }
    try {
      const further = await client.call<MemoryQueryPage>('Queries/Page', {
        ...access,
        Page: { QueryId: page.Receipt.Id, Offset: page.NextOffset, Limit: RESULT_PAGE_LIMIT },
      });
      setPage({ ...further, Items: [...page.Items, ...further.Items] });
    } catch (error) {
      report(error);
    }
  }
  async function queryAction(operation: 'Queries/Retry' | 'Queries/Cancel') {
    if (!queryState) {
      return;
    }
    try {
      const view = (await mutate(operation, {
        Lease: { Id: queryState.Id, LeaseEpoch: queryState.LeaseEpoch },
      })) as MemoryQueryView;
      adopt(view);
    } catch (error) {
      report(error);
    }
  }
  return { query, setQuery, plan, setPlan, queryState, page, adopt, search, leave, nextQuery, queryAction };
}

export function useArchive({ client, access, archive, report }: ArchiveProps) {
  const mutation = useMemo(() => new MemoryMutation(client), [client]);
  const [busy, setBusy] = useState(false);
  const [pending, setPending] = useState(false);
  const [receipt, setReceipt] = useState<unknown>(null);
  const [sourceId, setSourceId] = useState('');
  const [text, setText] = useState('');
  const [operation, setOperation] = useState<Operation>('Backfill');
  const [advanced, setAdvanced] = useState('{}');
  const disabled = busy || pending;
  const { sources, captures, indexes, inventory, more, status } = useInventory(client, access, report);
  const mutate = useCallback(
    async (operation: Operation, extra: Record<string, unknown>) => {
      setBusy(true);
      try {
        const value = await mutation.send(operation, { ...extra, ...access });
        // A search shows what it found.
        if (!operation.startsWith('Queries/')) setReceipt(value);
        await status().catch(report);
        return value;
      } finally {
        setBusy(false);
        setPending(!!mutation.pending);
      }
    },
    [mutation, access, status, report],
  );
  const { adopt, page, ...recall } = useRecall(
    client,
    access,
    report,
    mutate,
    !!indexes?.Items.find((generation) => generation.Id === indexes.PublishedId)?.Embedding,
  );
  async function retry() {
    setBusy(true);
    const operation = mutation.pending?.operation;
    try {
      const value = await mutation.retry();
      setReceipt(value);
      if (operation === 'Queries/Recall' || operation === 'Queries/Retry' || operation === 'Queries/Cancel') {
        adopt(value as MemoryQueryView);
      }
      if (operation === 'Sources/Import') {
        setText('');
      }
      await inventory();
      await status();
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
      setPending(!!mutation.pending);
    }
  }
  const originals = useMemo(() => new Map<string, Promise<MemorySourceDocument | null>>(), []);
  /** The original of a version, read once; null when it was withdrawn. */
  const read = useCallback(
    (source: MemorySourceRef) => {
      const key = sourceKey(source);
      const kept = originals.get(key);
      if (kept) return kept;
      const original = client
        .call<MemorySourceReadResult>('Sources/Read', { ...access, Source: source })
        .then((result) => result.Document ?? null);
      originals.set(key, original);
      // A read that failed is tried again when the source is looked at again.
      original.catch(() => originals.delete(key));
      return original;
    },
    [client, access, originals],
  );
  async function importText() {
    try {
      await mutate('Sources/Import', {
        Source: {
          OperationId: randomId(),
          SourceId: sourceId,
          ExpectedRevision: sources?.items.find((item) => item.Source.SourceId === sourceId)?.Source.Revision ?? 0,
          Actor: 'User',
          Provenance: { Kind: 'Document', RecordId: sourceId },
          MediaType: 'text/plain',
          Content: text,
        },
      });
      setText('');
      await inventory();
      return true;
    } catch (error) {
      report(error);
      return false;
    }
  }
  /** Writes a memory entry, replacing `replaces` when given; the written entry, or null when it failed. */
  async function writeEntry(
    content: string,
    replaces?: MemorySourceRef,
    state?: { Kind: MemoryEntryKind; Tools?: string[] },
  ) {
    try {
      const result = (await mutate('Entries/Write', {
        OperationId: randomId(),
        Entry: {
          Content: content,
          ...state,
          ...(replaces && { Replaces: { Entry: replaces.SourceId, ExpectedRevision: replaces.Revision } }),
        },
      })) as MemoryEntryResult;
      await inventory();
      return result.Entry;
    } catch (error) {
      report(error);
      return null;
    }
  }
  async function remove(deleteSource: MemorySourceVersion) {
    try {
      await mutate('Sources/Delete', {
        Source: {
          OperationId: randomId(),
          SourceId: deleteSource.Source.SourceId,
          ExpectedRevision: deleteSource.Source.Revision,
        },
      });
      await inventory();
    } catch (error) {
      report(error);
    }
  }
  async function build() {
    try {
      await mutate('Indexes/Rebuild', { Rebuild: { ...defaultRebuild, OperationId: randomId() } });
    } catch (error) {
      report(error);
    }
  }
  async function advancedCall() {
    try {
      const input = JSON.parse(advanced);
      const value = await mutate(operation, input);
      setReceipt(value);
      await inventory();
    } catch (error) {
      report(error);
    }
  }
  async function file(file: File | undefined) {
    if (!file) {
      return;
    }
    try {
      if (file.size > archive.MaxSourceBytes) {
        throw new Failure('File.Limit', 'Original exceeds archive source limit');
      }
      setText(decodeOriginal(new Uint8Array(await file.arrayBuffer()), archive.MaxSourceBytes));
      if (!sourceId) {
        setSourceId(file.name);
      }
    } catch (error) {
      report(error);
    }
  }
  return {
    ...recall,
    page,
    busy,
    pending,
    receipt,
    pendingOperation: mutation.pending?.operation,
    sources,
    captures,
    indexes,
    sourceId,
    setSourceId,
    text,
    setText,
    operation,
    setOperation,
    advanced,
    setAdvanced,
    disabled,
    more,
    mutate,
    retry,
    read,
    importText,
    writeEntry,
    remove,
    build,
    advancedCall,
    file,
  };
}
