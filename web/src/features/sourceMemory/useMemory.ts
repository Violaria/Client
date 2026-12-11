import { randomId } from '../../id.ts';
import { useCallback, useEffect, useMemo, useState } from 'react';
import type {
  MemoryArchiveDefinition,
  MemoryArchiveAccess,
  MemorySourceList,
  MemorySourceVersion,
  MemorySourceReadResult,
  MemoryCaptureList,
  MemoryGenerationList,
  MemoryQueryView,
  MemoryQueryPage,
  MemoryCitationResult,
} from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import type { Kind } from '../configuration/editor.ts';
import type { Translate } from '../../l10n.ts';
import { Failure, validate } from '../../protocol.ts';
import { MemoryClient, MemoryMutation, defaultPlan, hybridPlan, defaultRebuild, decodeOriginal } from './client.ts';
import type { Operation } from './client.ts';
export type MemoryProps = {
  api: Api;
  t: Translate;
  report: (e: unknown) => void;
  workspaces: string[];
  submit: (session: string, key: string, input: string) => Promise<unknown>;
};
export type ArchiveProps = {
  client: MemoryClient;
  access: MemoryArchiveAccess;
  archive: MemoryArchiveDefinition;
  t: Translate;
  report: (e: unknown) => void;
  submit: MemoryProps['submit'];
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
          setArchives(own);
          const [first] = own;
          const newest = own
            .filter((entry) => entry.Id === first?.Id)
            .reduce((best, entry) => (entry.Revision > best.Revision ? entry : best), first!);
          setChoice(newest ? `${newest.Id}@${newest.Revision}` : '');
        }
      })
      .catch(report);
    return () => {
      live = false;
    };
  }, [api, report]);
  const archive = archives.find((a) => `${a.Id}@${a.Revision}` === choice);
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
const SOURCE_PAGE_LIMIT = 25;
/** Cited results requested per page of a query. */
const RESULT_PAGE_LIMIT = 20;
/** Interval between two reads of capture and index progress while an archive is shown. */
const STATUS_POLL_MS = 3000;
/** Interval between two reads of a query that is still pending or running. */
const QUERY_POLL_MS = 300;
/** Most bytes of evidence read for one citation. */
const CITATION_BYTES = 131072;

type Mutate = (operation: Operation, extra: Record<string, unknown>) => Promise<unknown>;
type Report = ArchiveProps['report'];

/** The source versions, captures and index generations of an archive; captures and indexes are read again at the status interval. */
function useInventory(client: MemoryClient, access: MemoryArchiveAccess, report: Report) {
  const [sources, setSources] = useState<MemorySourceList | null>(null);
  const [captures, setCaptures] = useState<MemoryCaptureList | null>(null);
  const [indexes, setIndexes] = useState<MemoryGenerationList | null>(null);
  const inventory = useCallback(
    async (afterId?: string) => {
      setSources(
        await client.call<MemorySourceList>('Sources/List', {
          ...access,
          Page: { Limit: SOURCE_PAGE_LIMIT, ...(afterId ? { AfterId: afterId } : {}) },
        }),
      );
    },
    [client, access],
  );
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
    void client
      .call<MemorySourceList>('Sources/List', { ...access, Page: { Limit: SOURCE_PAGE_LIMIT } })
      .then((list) => {
        if (live) {
          setSources(list);
        }
      })
      .catch(report);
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
  }, [client, access, progress, report]);
  return { sources, captures, indexes, inventory, status };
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
  async function nextQuery() {
    if (!page || page.NextOffset === undefined) {
      return;
    }
    try {
      setPage(
        await client.call<MemoryQueryPage>('Queries/Page', {
          ...access,
          Page: { QueryId: page.Receipt.Id, Offset: page.NextOffset, Limit: RESULT_PAGE_LIMIT },
        }),
      );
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
  return { query, setQuery, plan, setPlan, queryState, page, adopt, search, nextQuery, queryAction };
}

export function useArchive({ client, access, archive, report }: ArchiveProps) {
  const mutation = useMemo(() => new MemoryMutation(client), [client]);
  const [busy, setBusy] = useState(false);
  const [pending, setPending] = useState(false);
  const [receipt, setReceipt] = useState<unknown>(null);
  const [original, setOriginal] = useState<string | null>(null);
  const [deleteSource, setDeleteSource] = useState<MemorySourceVersion | null>(null);
  const [sourceId, setSourceId] = useState('');
  const [text, setText] = useState('');
  const [expected, setExpected] = useState(0);
  const [rebuild, setRebuild] = useState(JSON.stringify(defaultRebuild, null, 2));
  const [operation, setOperation] = useState<Operation>('Backfill');
  const [advanced, setAdvanced] = useState('{}');
  const disabled = busy || pending;
  const { sources, captures, indexes, inventory, status } = useInventory(client, access, report);
  const mutate = useCallback(
    async (operation: Operation, extra: Record<string, unknown>) => {
      setBusy(true);
      try {
        const value = await mutation.send(operation, { ...extra, ...access });
        setReceipt(value);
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
      if (operation === 'Sources/Delete') {
        setDeleteSource(null);
        setOriginal(null);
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
  async function read(source: MemorySourceVersion) {
    try {
      const result = await client.call<MemorySourceReadResult>('Sources/Read', { ...access, Source: source.Source });
      setOriginal(result.Document?.Content ?? null);
      if (!result.Document) {
        report(new Failure('Memory.SourceMissing', 'Original was withdrawn'));
      }
    } catch (error) {
      report(error);
    }
  }
  async function importText() {
    try {
      await mutate('Sources/Import', {
        Source: {
          OperationId: randomId(),
          SourceId: sourceId,
          ExpectedRevision: expected,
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
  async function remove() {
    if (!deleteSource) {
      return;
    }
    try {
      await mutate('Sources/Delete', {
        Source: {
          OperationId: randomId(),
          SourceId: deleteSource.Source.SourceId,
          ExpectedRevision: deleteSource.Source.Revision,
        },
      });
      setDeleteSource(null);
      setOriginal(null);
      await inventory();
    } catch (error) {
      report(error);
    }
  }
  async function citation(index: number) {
    if (!page) {
      return;
    }
    try {
      const result = await client.call<MemoryCitationResult>('Citations/Read', {
        ...access,
        Read: { Citation: page.Items[index]!.Citation, MaxBytes: CITATION_BYTES },
      });
      setOriginal(result.Evidence?.Content ?? null);
      if (!result.Evidence) {
        report(new Failure('Memory.SourceMissing', 'Evidence was withdrawn'));
      }
    } catch (error) {
      report(error);
    }
  }
  async function build() {
    try {
      await mutate('Indexes/Rebuild', { Rebuild: { ...JSON.parse(rebuild), OperationId: randomId() } });
      return true;
    } catch (error) {
      report(error);
      return false;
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
    original,
    setOriginal,
    deleteSource,
    setDeleteSource,
    sourceId,
    setSourceId,
    text,
    setText,
    expected,
    setExpected,
    rebuild,
    setRebuild,
    operation,
    setOperation,
    advanced,
    setAdvanced,
    disabled,
    inventory,
    mutate,
    retry,
    read,
    importText,
    remove,
    citation,
    build,
    advancedCall,
    file,
  };
}
