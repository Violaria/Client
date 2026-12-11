import { useEffect, useRef, useState } from 'react';
import type { ModelCall, ModelCallPreview, ModelContract } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { Icon, Menu } from '../../app/Menu.tsx';
import { randomId } from '../../id.ts';
import { formatDate, stateText, type Translate } from '../../l10n.ts';
import { Markdown } from '../conversation/Markdown.tsx';
import { FormDialog, StateDot } from '../inspector/parts.tsx';
import { callRequest, calls, cancelCall, controlValues, createCall, previewCall } from './client.ts';
import { Controls } from './Controls.tsx';

/** How many of the model's latest calls are listed. */
const RECENT_CALLS = 5;
const ENDED: readonly string[] = ['Completed', 'Failed', 'Cancelled', 'Unknown'];

/** The first eight characters of a call ID after its `call_` prefix. */
const shortCall = (id: string) => id.replace(/^call_/, '').slice(0, 8);

/** The text blocks of a call's output. */
function outputText(call: ModelCall): string {
  return (call.Output?.Blocks ?? [])
    .map((block) => block.Text ?? '')
    .filter(Boolean)
    .join('\n');
}

/**
 * Calls a model and streams its output. A call keeps its idempotency key until it is accepted, so sending it again
 * after a lost response returns the call the Host accepted.
 */
export function Trial({
  api,
  t,
  report,
  model,
}: {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
  model: ModelContract;
}) {
  const [fields, setFields] = useState<Record<string, string>>({});
  const [system, setSystem] = useState('');
  const [message, setMessage] = useState('');
  const [asked, setAsked] = useState('');
  const [continueLast, setContinueLast] = useState(false);
  const [output, setOutput] = useState('');
  const [shown, setShown] = useState<ModelCall | null>(null);
  const [history, setHistory] = useState<ModelCall[]>([]);
  const [preview, setPreview] = useState<ModelCallPreview | null>(null);
  const [busy, setBusy] = useState(false);
  // The key of the call being sent: kept until the Host answers, so a retry repeats the same call.
  const pendingKey = useRef<string | null>(null);
  const following = useRef<AbortController | null>(null);
  const mounted = useRef(true);
  const canCall = api.holds('Calls:Write');
  const canRead = api.holds('Calls:Read');

  async function load() {
    if (!canRead) return;
    const page = await calls(api);
    if (mounted.current) setHistory(page.Items.filter((call) => call.Model.Route.Id === model.Model));
  }
  useEffect(() => {
    mounted.current = true;
    load().catch(report);
    return () => {
      mounted.current = false;
      following.current?.abort();
    };
  }, [api, model.Model]);

  const controls = controlValues(model.Controls, fields);
  const last = history.find((call) => call.Status === 'Completed');
  const request = () => callRequest(message, system, controls ?? {}, continueLast && last ? last.Id : undefined);
  const running = shown && !ENDED.includes(shown.Status) ? shown : null;

  async function follow(call: ModelCall) {
    following.current?.abort();
    const controller = new AbortController();
    following.current = controller;
    setShown(call);
    setOutput('');
    try {
      await api.followCall(call.Id, controller.signal, (event) => {
        if (!mounted.current) return;
        if (event.Delta?.Kind === 'Text' && event.Delta.Text) {
          setOutput((text) => text + event.Delta!.Text);
        } else if (event.Call) {
          setShown(event.Call);
          if (event.Kind !== 'Call.Accepted' && event.Kind !== 'Output.Delta') setOutput(outputText(event.Call));
        }
      });
    } finally {
      if (following.current === controller) following.current = null;
    }
    await load();
  }
  async function send() {
    if (!controls || !message.trim() || busy) return;
    setBusy(true);
    try {
      pendingKey.current ??= randomId();
      const call = await createCall(api, model.Model, pendingKey.current, request());
      pendingKey.current = null;
      setAsked(message);
      setMessage('');
      await follow(call);
    } catch (error) {
      report(error);
    } finally {
      if (mounted.current) setBusy(false);
    }
  }
  async function act(change: () => Promise<unknown>) {
    try {
      await change();
    } catch (error) {
      report(error);
    }
  }
  const recent = history.slice(0, RECENT_CALLS);
  return (
    <div className="trial">
      {shown && (
        <article className="trial-answer" aria-live="polite">
          {asked && <p className="trial-asked">{asked}</p>}
          <Markdown text={output} />
          {shown.Error && <p role="alert">{shown.Error.Code}</p>}
          {running && <span className="muted">{stateText(t, running.Status)}…</span>}
        </article>
      )}
      {canCall ? (
        <form
          className="trial-box"
          onSubmit={(event) => {
            event.preventDefault();
            void send();
          }}
        >
          <textarea
            rows={2}
            value={message}
            aria-label={t('message')}
            placeholder={t('message')}
            onChange={(event) => setMessage(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
                event.preventDefault();
                void send();
              }
            }}
          />
          <div className="trial-tools">
            <Menu
              icon="tune"
              panel
              className="trial-controls"
              label={t('controlsTitle')}
              content={
                <div className="trial-panel">
                  <label>
                    {t('callSystem')}
                    <textarea rows={3} value={system} onChange={(event) => setSystem(event.target.value)} />
                  </label>
                  <Controls t={t} controls={model.Controls} fields={fields} setFields={setFields} />
                </div>
              }
            />
            <button
              type="button"
              className="icon-button"
              title={t('callPreview')}
              aria-label={t('callPreview')}
              disabled={!controls || !message.trim()}
              onClick={() => void act(async () => setPreview(await previewCall(api, model.Model, request())))}
            >
              <Icon name="details" />
            </button>
            {last && (
              <button
                type="button"
                className="chip"
                aria-pressed={continueLast}
                title={t('callContinue', { Call: shortCall(last.Id) })}
                onClick={() => setContinueLast(!continueLast)}
              >
                {t('trialContinue')}
              </button>
            )}
            {running ? (
              <button
                type="button"
                className="icon-button trial-send"
                title={t('callCancel')}
                aria-label={t('callCancel')}
                onClick={() => void act(() => cancelCall(api, running.Id))}
              >
                <Icon name="stop" />
              </button>
            ) : (
              <button
                className="icon-button trial-send"
                title={t('callSend')}
                aria-label={t('callSend')}
                disabled={busy || !controls || !message.trim()}
              >
                <Icon name="send" />
              </button>
            )}
          </div>
        </form>
      ) : (
        <p className="muted">{t('callsNotAllowed')}</p>
      )}
      {recent.length > 0 && (
        <section className="info-group" aria-label={t('callRecent')}>
          <div className="part-head">
            <h3>{t('callRecent')}</h3>
          </div>
          <div className="info-rows">
            {recent.map((call) => (
              <button
                key={call.Id}
                type="button"
                className="info-row"
                title={call.Id}
                aria-pressed={shown?.Id === call.Id}
                disabled={!!running}
                onClick={() => {
                  setShown(call);
                  setAsked('');
                  setOutput(outputText(call));
                }}
              >
                <StateDot state={call.Status} t={t} />
                <span className="info-text">
                  <span className="info-title">{outputText(call) || call.Error?.Code || shortCall(call.Id)}</span>
                </span>
                <time>{formatDate(call.CreatedAt)}</time>
              </button>
            ))}
          </div>
        </section>
      )}
      {preview && (
        <FormDialog label={t('callPreview')} close={() => setPreview(null)}>
          {preview.Candidates.map((candidate, index) => (
            <pre key={index}>{JSON.stringify(candidate, null, 2)}</pre>
          ))}
        </FormDialog>
      )}
    </div>
  );
}
