import { useState } from 'react';
import '@xterm/xterm/css/xterm.css';
import { ProtocolLimits } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { errorText, stateText } from '../../l10n.ts';
import { useTerminal } from './useTerminal.ts';
import { inputBytes } from './model.ts';
import { Failure } from '../../protocol.ts';

function Panel({ api, session, job, t }: { api: Api; session: string; job: string; t: Translate }) {
  const panel = useTerminal(api, session, job, t('terminalScreen'));
  const [rows, setRows] = useState(24),
    [columns, setColumns] = useState(80);
  const allowed = api.holds('Jobs:Interact'),
    disabled = !allowed || panel.busy || panel.pending || !panel.running || !panel.attached;
  const reported = panel.view?.ExternalStatus;
  const reportedState =
    reported?.State === 'Done' ? 'Completed' : reported?.State === 'Error' ? 'Failed' : reported?.State;
  return (
    <section className="terminal-job" aria-label={t('terminalPanel')}>
      {!allowed && <p>{t('terminalReadOnly')}</p>}
      <p role="status">
        {panel.view && stateText(t, panel.view.State)} {panel.incomplete && t('terminalIncomplete')}{' '}
        {panel.pending && t('terminalPending')}
      </p>
      {reportedState && (
        <p>
          {t('terminalReported')} · {stateText(t, reportedState)}
        </p>
      )}
      {panel.fault !== null && (
        <p role="alert">
          {t('terminalFailed')}{' '}
          <code>
            {panel.fault instanceof Failure
              ? errorText(t, panel.fault, location.origin) + ' [' + panel.fault.code + ']'
              : t('terminalFailed')}
          </code>
        </p>
      )}
      <div className="terminal-screen" ref={panel.element} aria-label={t('terminalScreen')} />
      <div className="actions">
        <button onClick={() => panel.setAttached(!panel.attached)}>
          {t(panel.attached ? 'terminalDetach' : 'terminalAttach')}
        </button>
        <button disabled={!panel.attached} onClick={panel.reconnect}>
          {t('terminalRefresh')}
        </button>
        <button disabled={!allowed || panel.busy || !panel.pending} onClick={() => void panel.send()}>
          {t('terminalRetry')}
        </button>
      </div>
      <label>
        {t('terminalDraft')}
        <textarea
          aria-label={t('terminalDraft')}
          value={panel.draft}
          maxLength={ProtocolLimits.PtyInputBytes}
          onChange={(event) => panel.setDraft(event.target.value)}
        />
      </label>
      <p>
        {new TextEncoder().encode(panel.draft).length} / {ProtocolLimits.PtyInputBytes} {t('terminalBytes')}
      </p>
      <div className="actions">
        <button disabled={disabled || !panel.draft} onClick={() => panel.sendText(false)}>
          {t('terminalSend')}
        </button>
        <button disabled={disabled} onClick={() => panel.sendText(true)}>
          {t('terminalSendLine')}
        </button>
        {(
          [
            ['terminalInterrupt', 3],
            ['terminalEof', 4],
            ['terminalEscape', 27],
            ['terminalTab', 9],
            ['terminalEnter', 13],
          ] as const
        ).map(([label, code]) => (
          <button key={label} disabled={disabled} onClick={() => void panel.send(inputBytes(new Uint8Array([code])))}>
            {t(label)}
          </button>
        ))}
      </div>
      <form
        className="actions"
        onSubmit={(event) => {
          event.preventDefault();
          void panel.send({ Kind: 'Resize', Size: { Rows: rows, Columns: columns } });
        }}
      >
        <label>
          {t('terminalRows')}
          <input
            type="number"
            min={1}
            max={ProtocolLimits.PtyDimension}
            value={rows}
            onChange={(event) => setRows(event.target.valueAsNumber)}
            required
          />
        </label>
        <label>
          {t('terminalColumns')}
          <input
            type="number"
            min={1}
            max={ProtocolLimits.PtyDimension}
            value={columns}
            onChange={(event) => setColumns(event.target.valueAsNumber)}
            required
          />
        </label>
        <button disabled={disabled}>{t('terminalResize')}</button>
      </form>
    </section>
  );
}
export function TerminalPanel(props: { api: Api; session: string; job: string; t: Translate }) {
  const [open, setOpen] = useState(false);
  return (
    <section>
      <button aria-expanded={open} onClick={() => setOpen(!open)}>
        {props.t('terminalPanel')}
      </button>
      {open && <Panel {...props} />}
    </section>
  );
}
