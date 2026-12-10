import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ProtocolHeaders } from '@armillary/protocol';
import type { ModelSelectionPage, ModelSelectionDetail } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { browserExclusive } from '../../app/state.ts';
import { CandidateSubmissions, candidatePage, candidateDetail, candidateRoute } from './candidates.ts';
import type { CandidateMutation, CandidatePending } from './candidates.ts';
export interface CandidateControllerProps {
  api: Api;
  session: string;
  revision: string;
  report: (error: unknown) => void;
  changed: () => Promise<unknown>;
}
export function useCandidates({ api, session, revision, report, changed }: CandidateControllerProps) {
  const [page, setPage] = useState<ModelSelectionPage | null>(null),
    [after, setAfter] = useState(0),
    [attempt, setAttempt] = useState(''),
    [detail, setDetail] = useState<ModelSelectionDetail | null>(null);
  const [pending, setPending] = useState<CandidatePending | null>(null),
    [busy, setBusy] = useState(false),
    [opened, setOpened] = useState(false);
  const alive = useRef(true),
    loadId = useRef(0),
    detailId = useRef(0);
  const submissions = useMemo(
    () =>
      new CandidateSubmissions(localStorage, api.hostId, browserExclusive, (p) => {
        const request = candidateRoute(p.session, p.mutation);
        return api.request(
          request.target,
          request.body,
          p.mutation.kind === 'recover' ? { [ProtocolHeaders.idempotencyKey]: p.key } : {},
        );
      }),
    [api],
  );
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      loadId.current++;
      detailId.current++;
    };
  }, []);
  const load = useCallback(async () => {
    const epoch = ++loadId.current;
    const value = candidatePage(
      await api.request(route('modelSelections', { sessionId: session }, { after: String(after) })),
      session,
      after,
    );
    if (alive.current && epoch === loadId.current) setPage(value);
  }, [api, session, after]);
  const inspect = useCallback(async () => {
    if (!attempt) return;
    const epoch = ++detailId.current;
    const value = candidateDetail(
      await api.request(route('modelSelection', { sessionId: session, attemptId: attempt })),
      session,
      attempt,
    );
    if (alive.current && epoch === detailId.current) setDetail(value);
  }, [api, session, attempt]);
  useEffect(() => {
    void load().catch((e) => {
      if (alive.current) report(e);
    });
    return () => {
      loadId.current++;
    };
  }, [load, revision, report]);
  useEffect(() => {
    setDetail(null);
    void inspect().catch((e) => {
      if (alive.current) report(e);
    });
    return () => {
      detailId.current++;
    };
  }, [inspect, revision, report]);
  useEffect(() => {
    const sync = () => {
      try {
        const value = submissions.pending(session);
        setPending(value);
        if (value) setOpened(true);
      } catch (e) {
        report(e);
      }
    };
    sync();
    window.addEventListener('storage', sync);
    return () => window.removeEventListener('storage', sync);
  }, [submissions, session, report]);
  const mutate = async (value?: CandidateMutation) => {
    setBusy(true);
    try {
      await submissions.send(session, value);
      await Promise.all([load(), inspect(), changed()]);
    } catch (e) {
      if (alive.current) report(e);
    } finally {
      if (alive.current) {
        setBusy(false);
        try {
          setPending(submissions.pending(session));
        } catch (e) {
          report(e);
        }
      }
    }
  };
  return {
    page,
    setPage,
    after,
    setAfter,
    attempt,
    setAttempt,
    detail,
    setDetail,
    pending,
    busy,
    opened,
    setOpened,
    load,
    inspect,
    mutate,
  };
}
