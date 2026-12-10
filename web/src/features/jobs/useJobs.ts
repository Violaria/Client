import { useEffect, useRef, useState } from 'react';
import type {
  JobList,
  JobView,
  JobOutputPage,
  JobOutputChunk,
  JobReconcileRequest,
  SessionInput,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, validate } from '../../protocol.ts';
export function useJobs(
  api: Api,
  session: string,
  revision: number,
  report: (error: unknown) => void,
  initialJob = '',
  standalone = false,
  fixedJob = false,
) {
  const [open, setOpen] = useState(standalone || Boolean(initialJob)),
    [list, setList] = useState<JobList>({ items: [] }),
    [selected, setSelected] = useState(initialJob),
    [job, setJob] = useState<JobView | null>(null),
    [chunks, setChunks] = useState<JobOutputChunk[]>([]),
    [page, setPage] = useState<JobOutputPage | null>(null),
    [busy, setBusy] = useState(false);
  const [note, setNote] = useState(''),
    [outcome, setOutcome] = useState(''),
    [notice, setNotice] = useState<SessionInput | null>(null);
  const selectionEpoch = useRef(0);
  const idRef = useRef(initialJob),
    cursor = useRef('0'),
    before = useRef<string | undefined>(undefined),
    reload = useRef(() => {});
  useEffect(() => {
    if (!open) return;
    let alive = true,
      loading = false;
    async function refresh() {
      if (loading || !alive) return;
      loading = true;
      const listCursor = before.current;
      try {
        if (!fixedJob) {
          const value = await api.request(
            route('listJobs', { sessionId: session }, listCursor ? { before: listCursor } : undefined),
          );
          validate('JobList', value);
          const next = value as JobList;
          if (next.items.some((j) => j.sessionId !== session))
            throw new Failure('protocol.identity', 'Job list belongs to another Session');
          if (!alive) return;
          if (before.current === listCursor) setList(next);
        }
        const id = idRef.current,
          epoch = selectionEpoch.current;
        if (!id) return;
        const current = await api.request(route('getJob', { sessionId: session, jobId: id }));
        validate('JobView', current);
        const view = current as JobView;
        if (view.summary.id !== id || view.summary.sessionId !== session)
          throw new Failure('protocol.identity', 'Job detail identity differs');
        if (!alive || idRef.current !== id || selectionEpoch.current !== epoch) return;
        setJob(view);
        // A bounded sequence of pages catches up without holding the UI lock indefinitely.
        for (let pages = 0; pages < 32; pages++) {
          const after = cursor.current;
          const value = await api.request(route('jobOutput', { sessionId: session, jobId: id }, { after }));
          validate('JobOutputPage', value);
          const output = value as JobOutputPage;
          if (output.jobId !== id) throw new Failure('protocol.identity', 'Job output identity differs');
          if (!alive || idRef.current !== id || selectionEpoch.current !== epoch) return;
          let expected = BigInt(after);
          for (const c of output.entries) {
            if (BigInt(c.sequence) !== expected + 1n) throw new Failure('events.gap', 'Job output gap');
            expected++;
          }
          if (expected !== BigInt(output.nextCursor) || expected > 256n)
            throw new Failure('protocol.invalid', 'Job output cursor exceeds retention or disagrees');
          cursor.current = output.nextCursor;
          setChunks((old) => [...old, ...output.entries]);
          setPage(output);
          if (!output.hasMore) break;
        }
      } catch (error) {
        if (alive) report(error);
      } finally {
        loading = false;
      }
    }
    reload.current = () => {
      void refresh();
    };
    void refresh();
    const timer = setInterval(() => void refresh(), 1000);
    return () => {
      alive = false;
      clearInterval(timer);
      reload.current = () => {};
    };
  }, [api, session, open, report, fixedJob]);
  useEffect(() => {
    reload.current();
  }, [revision]);
  function select(id: string) {
    selectionEpoch.current++;
    idRef.current = id;
    cursor.current = '0';
    setSelected(id);
    setJob(null);
    setChunks([]);
    setPage(null);
    setNote('');
    setOutcome('');
    setNotice(null);
    reload.current();
  }
  function older() {
    before.current = list.nextCursor;
    reload.current();
  }
  function latest() {
    before.current = undefined;
    reload.current();
  }
  async function resume() {
    const id = idRef.current;
    if (!id || busy) return;
    setBusy(true);
    try {
      const value = await api.request(route('resumeWorkflow', { sessionId: session, jobId: id }));
      validate('JobView', value);
      reload.current();
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  async function cancel() {
    const id = idRef.current;
    if (!id) return;
    setBusy(true);
    try {
      const value = await api.request(route('cancelJob', { sessionId: session, jobId: id }));
      validate('JobView', value);
      reload.current();
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  async function enqueueNotice() {
    const id = idRef.current;
    const epoch = selectionEpoch.current;
    if (!id || busy) return;
    setBusy(true);
    try {
      const value = await api.request(route('enqueueJobNotice', { sessionId: session, jobId: id }));
      validate('SessionInput', value);
      const receipt = value as SessionInput;
      if (receipt.sessionId !== session || receipt.source?.kind !== 'jobNotice' || receipt.source.taskId !== id)
        throw new Failure('protocol.identity', 'Unexpected Job notification');
      if (selectionEpoch.current === epoch) setNotice(receipt);
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  async function reconcile() {
    const id = idRef.current;
    if (!id) return;
    setBusy(true);
    try {
      let parsed: unknown;
      try {
        parsed = JSON.parse(outcome);
      } catch {
        throw new Failure('request.invalidJson', 'Outcome must be JSON');
      }
      const request = { outcome: parsed, note };
      validate('JobReconcileRequest', request);
      await api.request(route('reconcileJob', { sessionId: session, jobId: id }), request as JobReconcileRequest);
      reload.current();
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  return {
    refresh: () => reload.current(),
    open,
    setOpen,
    list,
    selected,
    select,
    notice,
    enqueueNotice,
    job,
    chunks,
    page,
    busy,
    older,
    latest,
    cancel,
    resume,
    reconcile,
    note,
    setNote,
    outcome,
    setOutcome,
  };
}
