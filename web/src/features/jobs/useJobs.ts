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
  { job: initialJob = '', listed = false, live = true }: { job?: string; listed?: boolean; live?: boolean } = {},
) {
  const [list, setList] = useState<JobList>({ Items: [] }),
    [selected, setSelected] = useState(initialJob),
    [job, setJob] = useState<JobView | null>(null),
    [chunks, setChunks] = useState<JobOutputChunk[]>([]),
    [page, setPage] = useState<JobOutputPage | null>(null),
    [busy, setBusy] = useState(false),
    [paged, setPaged] = useState(false);
  const [note, setNote] = useState(''),
    [outcome, setOutcome] = useState(''),
    [notice, setNotice] = useState<SessionInput | null>(null);
  const selectionEpoch = useRef(0);
  const idRef = useRef(initialJob),
    cursor = useRef('0'),
    before = useRef<string | undefined>(undefined),
    reload = useRef(() => {});
  useEffect(() => {
    if (!live) return;
    let alive = true,
      loading = false;
    async function refresh() {
      if (loading || !alive) return;
      loading = true;
      const listCursor = before.current;
      try {
        if (listed) {
          const value = await api.request(
            route('ListJobs', { SessionId: session }, listCursor ? { Before: listCursor } : undefined),
          );
          validate('JobList', value);
          const next = value as JobList;
          if (next.Items.some((j) => j.SessionId !== session))
            throw new Failure('Protocol.Identity', 'Job list belongs to another Session');
          if (!alive) return;
          if (before.current === listCursor) setList(next);
        }
        const id = idRef.current,
          epoch = selectionEpoch.current;
        if (!id) return;
        const current = await api.request(route('GetJob', { SessionId: session, JobId: id }));
        validate('JobView', current);
        const view = current as JobView;
        if (view.Summary.Id !== id || view.Summary.SessionId !== session)
          throw new Failure('Protocol.Identity', 'Job detail identity differs');
        if (!alive || idRef.current !== id || selectionEpoch.current !== epoch) return;
        setJob(view);
        // A bounded sequence of pages catches up without holding the UI lock indefinitely.
        for (let pages = 0; pages < 32; pages++) {
          const after = cursor.current;
          const value = await api.request(route('JobOutput', { SessionId: session, JobId: id }, { After: after }));
          validate('JobOutputPage', value);
          const output = value as JobOutputPage;
          if (output.JobId !== id) throw new Failure('Protocol.Identity', 'Job output identity differs');
          if (!alive || idRef.current !== id || selectionEpoch.current !== epoch) return;
          let expected = BigInt(after);
          for (const c of output.Entries) {
            if (BigInt(c.Sequence) !== expected + 1n) throw new Failure('Events.Gap', 'Job output gap');
            expected++;
          }
          if (expected !== BigInt(output.NextCursor) || expected > 256n)
            throw new Failure('Protocol.Invalid', 'Job output cursor exceeds retention or disagrees');
          cursor.current = output.NextCursor;
          setChunks((old) => [...old, ...output.Entries]);
          setPage(output);
          if (!output.HasMore) break;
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
  }, [api, session, live, report, listed]);
  useEffect(() => {
    reload.current();
  }, [revision]);
  function select(id: string) {
    if (id === idRef.current) return;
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
    before.current = list.NextCursor;
    setPaged(true);
    reload.current();
  }
  function latest() {
    before.current = undefined;
    setPaged(false);
    reload.current();
  }
  async function resume() {
    const id = idRef.current;
    if (!id || busy) return;
    setBusy(true);
    try {
      const value = await api.request(route('ResumeWorkflow', { SessionId: session, JobId: id }));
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
      const value = await api.request(route('CancelJob', { SessionId: session, JobId: id }));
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
      const value = await api.request(route('EnqueueJobNotice', { SessionId: session, JobId: id }));
      validate('SessionInput', value);
      const receipt = value as SessionInput;
      if (receipt.SessionId !== session || receipt.Source?.Kind !== 'JobNotice' || receipt.Source.TaskId !== id)
        throw new Failure('Protocol.Identity', 'Unexpected Job notification');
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
        throw new Failure('Request.InvalidJson', 'Outcome must be JSON');
      }
      const request = { Outcome: parsed, Note: note };
      validate('JobReconcileRequest', request);
      await api.request(route('ReconcileJob', { SessionId: session, JobId: id }), request as JobReconcileRequest);
      reload.current();
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  return {
    refresh: () => reload.current(),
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
    paged,
    cancel,
    resume,
    reconcile,
    note,
    setNote,
    outcome,
    setOutcome,
  };
}
