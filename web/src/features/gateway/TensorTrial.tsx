import { useState, useEffect } from 'react';
import type { TensorSpec, TensorContract, SessionView } from '@armillary/protocol';
import { trialSessions, infer, type Draft } from './tensorClient.ts';
import type { Translate } from '../../l10n.ts';
import { place } from '../folders/folders.ts';
import { errorText, formatDate } from '../../l10n.ts';
import { Failure, validate } from '../../protocol.ts';
import type { Api } from '../../api.ts';
import { FormDialog } from '../inspector/parts.tsx';
import type { Bound } from '../configuration/roster.ts';
import { imageSize, type Scale } from './tensor.ts';
import './tensor.css';

export function contractOf(item: Bound) {
  if (item.kind !== 'CapabilityBindings' || !item.tags.includes('Tensor.Infer')) return;
  const tensor = (item.body.Parameters as { Contract?: TensorContract } | undefined)?.Contract;
  try {
    validate('TensorContract', tensor);
    return tensor;
  } catch {
    return;
  }
}

function describe(spec: TensorSpec) {
  return spec.Name + ' · ' + spec.Datatype + ' [' + spec.Shape.map((n) => (n === -1 ? '?' : n)).join(' × ') + ']';
}

export function TensorFields({ contract, t }: { contract: TensorContract; t: Translate }) {
  return (
    <div className="tensor-fields">
      <div>
        {t('tensorInputs')}　{contract.Inputs.map(describe).join(' · ')}
      </div>
      <div>
        {t('tensorOutputs')}　{contract.Outputs.map(describe).join(' · ')}
      </div>
    </div>
  );
}

function initial(spec: TensorSpec): Draft {
  const concrete = { ...spec, Shape: spec.Shape.map((n) => (n < 0 ? 1 : n)) };
  return {
    spec: concrete,
    mode: spec.Datatype === 'BYTES' ? 'text' : imageSize(concrete) ? 'image' : 'raw',
    text: '',
    scale: 'imageNet',
    bgr: false,
    crop: true,
  };
}

function Input({
  draft,
  original,
  t,
  change,
}: {
  draft: Draft;
  original: TensorSpec;
  t: Translate;
  change: (v: Partial<Draft>) => void;
}) {
  const { spec, mode } = draft;
  const size = imageSize(spec);
  return (
    <fieldset>
      <legend>{describe(original)}</legend>
      {original.Shape.map(
        (n, i) =>
          n === -1 && (
            <label key={i}>
              {t('tensorAxis', { Axis: String(i + 1) })}
              <input
                type="number"
                required
                min={0}
                max={2147483647}
                value={Number.isNaN(spec.Shape[i]) ? '' : spec.Shape[i]}
                onChange={(e) => {
                  const Shape = spec.Shape.slice();
                  Shape[i] = e.target.valueAsNumber;
                  const next = { ...spec, Shape };
                  change({
                    spec: next,
                    ...(mode === 'image' && !imageSize(next) ? { mode: 'raw', file: undefined } : {}),
                  });
                }}
              />
            </label>
          ),
      )}
      <label>
        {t('tensorSource')}
        <select value={mode} onChange={(e) => change({ mode: e.target.value, file: undefined })}>
          <option value="raw">{t('tensorRaw')}</option>
          {size && <option value="image">{t('tensorImage')}</option>}
          {spec.Datatype === 'BYTES' && <option value="text">{t('tensorText')}</option>}
        </select>
      </label>
      {mode === 'text' ? (
        <label>
          {t('tensorLines')}
          <textarea maxLength={65536} value={draft.text} onChange={(e) => change({ text: e.target.value })} />
        </label>
      ) : (
        <label>
          {t(mode === 'image' ? 'tensorImage' : 'tensorRaw')}
          <input
            key={mode}
            type="file"
            required
            accept={mode === 'image' ? 'image/*' : undefined}
            onChange={(e) => change({ file: e.target.files?.[0] })}
          />
        </label>
      )}
      {mode === 'image' && size && (
        <div className="tensor-options">
          <label>
            {t('tensorResize')} · {size.width} × {size.height} {size.planar ? 'CHW' : 'HWC'}
            <select
              value={draft.crop ? 'crop' : 'stretch'}
              onChange={(e) => change({ crop: e.target.value === 'crop' })}
            >
              <option value="crop">{t('tensorCrop')}</option>
              <option value="stretch">{t('tensorStretch')}</option>
            </select>
          </label>
          <label>
            {t('tensorChannels')}
            <select value={draft.bgr ? 'BGR' : 'RGB'} onChange={(e) => change({ bgr: e.target.value === 'BGR' })}>
              <option>RGB</option>
              <option>BGR</option>
            </select>
          </label>
          {spec.Datatype !== 'UINT8' && (
            <label>
              {t('tensorScale')}
              <select value={draft.scale} onChange={(e) => change({ scale: e.target.value as Scale })}>
                <option value="raw">0–255</option>
                <option value="scale">/255</option>
                <option value="imageNet">ImageNet</option>
                <option value="clip">CLIP</option>
              </select>
            </label>
          )}
        </div>
      )}
    </fieldset>
  );
}

export function TensorTrial({
  api,
  t,
  item,
  contract,
  close,
}: {
  api: Api;
  t: Translate;
  item: Bound;
  contract: TensorContract;
  close: () => void;
}) {
  const [sessions, setSessions] = useState<SessionView[]>([]);
  const [session, setSession] = useState('');
  const [drafts, setDrafts] = useState(() => contract.Inputs.map(initial));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [results, setResults] = useState<Awaited<ReturnType<typeof infer>>>([]);
  function failed(e: unknown) {
    setError(
      e instanceof Failure
        ? e.code === 'Tensor.Input' && e.rejected
          ? e.message
          : errorText(t, e, e.message)
        : t('tensorFailed'),
    );
  }
  useEffect(() => {
    trialSessions(api)
      .then((active) => {
        setSessions(active);
        if (!active.length) setError(t('tensorNoSession'));
      })
      .catch(failed);
  }, [api]);
  async function run() {
    setBusy(true);
    setError('');
    setResults([]);
    try {
      setResults(await infer(api, session, item, contract, drafts, t));
    } catch (e) {
      failed(e);
    } finally {
      setBusy(false);
    }
  }
  return (
    <FormDialog wide label={t('tensorTrial') + ' · ' + item.Id} close={close}>
      <form
        className="tensor-trial"
        onSubmit={(e) => {
          e.preventDefault();
          e.stopPropagation();
          void run();
        }}
      >
        <fieldset disabled={busy}>
          <label>
            {t('tensorSession')}
            <select
              required
              value={session}
              onChange={(e) => {
                setSession(e.target.value);
                setResults([]);
              }}
            >
              <option value="" disabled>
                {t('tensorSelect')}
              </option>
              {sessions.map((s) => (
                <option key={s.Id} value={s.Id}>
                  {s.Name || s.Recipe.Id} · {place(s)} · {formatDate(s.CreatedAt, true)}
                </option>
              ))}
            </select>
          </label>
          {drafts.map((draft, i) => (
            <Input
              key={draft.spec.Name}
              t={t}
              draft={draft}
              original={contract.Inputs[i]!}
              change={(v) => {
                setDrafts(drafts.with(i, { ...draft, ...v }));
                setResults([]);
              }}
            />
          ))}
        </fieldset>
        {error && <div role="alert">{error}</div>}
        <div aria-live="polite">
          {results.map(({ spec, values }) => (
            <div key={spec.Name}>
              <strong>{describe(spec)}</strong>
              <p>{t(spec.Datatype === 'BYTES' ? 'tensorFirst' : 'tensorTop')}</p>
              {values.map(({ index, value }) => (
                <div key={index}>
                  <code>[{index}]</code>　
                  <span title={value}>
                    {spec.Datatype.includes('F') ? String(Number(Number(value).toPrecision(7))) : value}
                  </span>
                </div>
              ))}
            </div>
          ))}
        </div>
        <div className="actions">
          <button type="button" className="quiet" onClick={close}>
            {t('dismiss')}
          </button>
          <button className="primary" disabled={busy || !session}>
            {t(busy ? 'tensorRunning' : 'tensorRun')}
          </button>
        </div>
      </form>
    </FormDialog>
  );
}
