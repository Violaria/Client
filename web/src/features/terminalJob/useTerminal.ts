import { useEffect, useMemo, useRef, useState } from 'react';
import { Terminal } from '@xterm/xterm';
import { ProtocolLimits } from '@armillary/protocol';
import type { TerminalInteraction } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { browserExclusive } from '../../app/state.ts';
import { Failure } from '../../protocol.ts';
import { TerminalSubmissions } from './intent.ts';
import { Screen, input, request } from './model.ts';

export function useTerminal(api: Api, session: string, job: string, screenLabel: string) {
  const element = useRef<HTMLDivElement>(null),
    screen = useRef(new Screen()),
    emulator = useRef<Terminal | null>(null);
  const generation = useRef(0);
  const acknowledged = useRef(0n);
  const alive = useRef(false),
    revision = useRef(0),
    sending = useRef(false),
    refresh = useRef(() => {});
  const [draft, setText] = useState(''),
    [busy, setBusy] = useState(false),
    [pending, setPending] = useState(false);
  const [fault, setFault] = useState<unknown>(null),
    [attached, setAttached] = useState(true),
    [version, setVersion] = useState(0);
  const [running, setRunning] = useState(false);
  const scope = JSON.stringify([api.hostId, api.identity?.principal.id]);
  const journal = useMemo(
    () =>
      new TerminalSubmissions(localStorage, scope, browserExclusive, job, (p) =>
        api.request(
          route('interactJob', { sessionId: session, jobId: job }),
          p.mutation.request,
          {},
          { bytes: ProtocolLimits.jobObservationBytes + ProtocolLimits.jobInteractionBytes },
        ),
      ),
    [api, scope, session, job],
  );
  function loadPending() {
    try {
      setPending(journal.pending(session) !== null);
    } catch (error) {
      setPending(true);
      setFault(error);
    }
  }
  useEffect(() => {
    alive.current = true;
    generation.current++;
    screen.current = new Screen();
    acknowledged.current = 0n;
    loadPending();
    const terminal = new Terminal({
      disableStdin: true,
      scrollback: ProtocolLimits.terminalScrollbackLines,
      cols: 80,
      rows: 24,
      convertEol: false,
      allowProposedApi: false,
      linkHandler: { activate: () => {} },
      theme: { background: '#11151b' },
    });
    // Never subscribe to onData: parser replies also use that channel.
    terminal.open(element.current!);
    emulator.current = terminal;
    return () => {
      alive.current = false;
      generation.current++;
      emulator.current = null;
      terminal.dispose();
    };
  }, [journal]);
  useEffect(() => {
    Terminal.strings.promptLabel = screenLabel;
    emulator.current?.textarea?.setAttribute('aria-label', screenLabel);
  }, [journal, screenLabel]);
  useEffect(() => {
    if (!attached) return;
    const connection = new AbortController();
    let timer: ReturnType<typeof setTimeout>,
      loading = false,
      stopped = false;
    async function poll() {
      if (loading || stopped || connection.signal.aborted) return;
      loading = true;
      clearTimeout(timer);
      try {
        const value = await api.request(
          route('observeJob', { sessionId: session, jobId: job }, { after: screen.current.cursor }),
          undefined,
          {},
          { bytes: ProtocolLimits.jobObservationBytes, signal: connection.signal },
        );
        if (connection.signal.aborted) return;
        const frame = screen.current.accept(value, session, job),
          terminal = emulator.current!;
        if (frame.reset) terminal.reset();
        terminal.resize(frame.view.size.columns, frame.view.size.rows);
        await new Promise<void>((resolve) => {
          if (frame.text) terminal.write(frame.text, resolve);
          else resolve();
        });
        if (connection.signal.aborted) return;
        setVersion((value) => value + 1);
        setRunning(
          frame.view.state === 'running' &&
            !frame.view.cancelRequested &&
            BigInt(frame.view.appliedSequence) >= acknowledged.current,
        );
        if (frame.view.state === 'running')
          timer = setTimeout(() => void poll(), ProtocolLimits.terminalPollMilliseconds);
      } catch (error) {
        if (!connection.signal.aborted) {
          stopped = true;
          setFault(error);
          setRunning(false);
        }
      } finally {
        loading = false;
      }
    }
    refresh.current = () => {
      stopped = false;
      setFault(null);
      void poll();
    };
    void poll();
    return () => {
      connection.abort();
      clearTimeout(timer);
      refresh.current = () => {};
    };
  }, [api, session, job, attached, journal]);
  function setDraft(text: string) {
    revision.current++;
    setText(text);
  }
  async function send(operation?: TerminalInteraction, clearDraft = false) {
    if (sending.current) return;
    sending.current = true;
    setBusy(true);
    setFault(null);
    const edited = revision.current,
      epoch = generation.current;
    try {
      const view = screen.current.view;
      if (operation && !view) throw new Failure('submission.empty', 'Observe the terminal first');
      const next = operation ? { identity: view!.identity, request: request(view!, operation) } : undefined;
      const sequence = next?.request.sequence ?? journal.pending(session)?.mutation.request.sequence;
      await journal.send(session, next);
      acknowledged.current = BigInt(sequence!);
      if (alive.current && generation.current === epoch) {
        setRunning(false);
        if (clearDraft && revision.current === edited) setDraft('');
        refresh.current();
      }
    } catch (error) {
      if (alive.current && generation.current === epoch) setFault(error);
    } finally {
      sending.current = false;
      if (alive.current && generation.current === epoch) {
        setBusy(false);
        loadPending();
      }
    }
  }
  function sendText(newline: boolean) {
    try {
      void send(input(draft, newline), true);
    } catch (error) {
      setFault(error);
    }
  }
  return {
    element,
    draft,
    setDraft,
    busy,
    pending,
    fault,
    attached,
    setAttached,
    version,
    running,
    view: screen.current.view,
    incomplete: screen.current.incomplete,
    send,
    sendText,
    reconnect: () => refresh.current(),
  };
}
