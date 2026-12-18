import { useEffect, useState } from 'react';
import type {
  AudioGenerationInput,
  AudioGenerationOutput,
  DecisionAnswer,
  DecisionInput,
  DecisionKind,
  DecisionOutput,
  SessionView,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { Icon } from '../../app/Menu.tsx';
import { Select } from '../../app/Select.tsx';
import { errorText, formatDate, type Translate } from '../../l10n.ts';
import { Failure, validate } from '../../protocol.ts';
import type { Bound } from '../configuration/roster.ts';
import { place } from '../folders/folders.ts';
import { FormDialog, Segments } from '../inspector/parts.tsx';
import { trial, trialSessions } from './trialClient.ts';
import './trials.css';

/** The trial a binding offers, by the capability it serves. */
export function trialOf(item: Bound): 'Decisions' | 'Music' | undefined {
  if (item.kind !== 'CapabilityBindings') return;
  if (item.tags.includes('Text.Decide')) return 'Decisions';
  if (item.tags.includes('Audio.Generate')) return 'Music';
}

/** Active sessions a trial may run in, and the session chosen. */
export function useTrialSessions(api: Api, t: Translate, failed: (error: unknown) => void) {
  const [sessions, setSessions] = useState<SessionView[]>([]);
  const [session, setSession] = useState('');
  useEffect(() => {
    trialSessions(api)
      .then((active) => {
        setSessions(active);
        if (!active.length) failed(new Failure('Session.NotActive', t('trialNoSession'), true));
      })
      .catch(failed);
  }, [api]);
  return { sessions, session, setSession };
}

export function TrialSession({
  t,
  sessions,
  session,
  choose,
}: {
  t: Translate;
  sessions: SessionView[];
  session: string;
  choose: (id: string) => void;
}) {
  return (
    <label>
      {t('trialSession')}
      <Select value={session} onChange={(e) => choose(e.target.value)} aria-label={t('trialSession')}>
        <option value="" disabled>
          {t('trialSelectSession')}
        </option>
        {sessions.map((s) => (
          <option key={s.Id} value={s.Id}>
            {s.Name || s.Recipe.Id} · {place(s)} · {formatDate(s.CreatedAt, true)}
          </option>
        ))}
      </Select>
    </label>
  );
}

function message(t: Translate, e: unknown) {
  return e instanceof Failure ? (e.rejected ? e.message : errorText(t, e, e.message)) : t('trialFailed');
}

const percent = (value: number) => `${Math.round(value * 1000) / 10}%`;

// ---------------------------------------------------------------- decisions

type Draft = { kind: DecisionKind; question: string; options: string };

const KINDS: readonly DecisionKind[] = ['Binary', 'Choice', 'Score', 'Box'];
const kindKey = {
  Binary: 'decisionBinary',
  Choice: 'decisionChoice',
  Score: 'decisionScore',
  Box: 'decisionBox',
} as const;

/** Option names from one per line: the line's own words, as an option name allows. */
function optionNames(text: string) {
  return text
    .split('\n')
    .map((line) =>
      line
        .trim()
        .replace(/[^A-Za-z0-9_-]+/g, '-')
        .replace(/^[^A-Za-z]+/, '')
        .slice(0, 64),
    )
    .filter(Boolean);
}

function decisionInput(state: string, drafts: Draft[], image: string | undefined): DecisionInput {
  return {
    State: state,
    ...(image ? { Images: [image] } : {}),
    Questions: drafts.map((d, i) => ({
      Name: `Q${i + 1}`,
      Kind: d.kind,
      Question: d.question,
      ...(d.kind === 'Choice' || d.kind === 'Score'
        ? { Options: optionNames(d.options).map((Name) => ({ Name })) }
        : {}),
    })),
  };
}

function Bars({ answer, t }: { answer: DecisionAnswer; t: Translate }) {
  const rows =
    answer.Kind === 'Binary'
      ? [
          { Name: t('decisionYes'), Probability: answer.Probability ?? 0 },
          { Name: t('decisionNo'), Probability: 1 - (answer.Probability ?? 0) },
        ]
      : (answer.Probabilities ?? []);
  const best = rows.reduce((top, row) => (row.Probability > top.Probability ? row : top), rows[0]!);
  return (
    <div className="decision-bars">
      {rows.map((row) => (
        <div key={row.Name} className={row === best ? 'best' : undefined}>
          <span>{row.Name}</span>
          <span className="decision-bar">
            <span style={{ width: percent(row.Probability) }} />
          </span>
          <span>{percent(row.Probability)}</span>
        </div>
      ))}
    </div>
  );
}

function Region({ answer, picture }: { answer: DecisionAnswer; picture: string | undefined }) {
  const region = answer.Box;
  if (!region || !picture) return null;
  return (
    <div className="decision-picture">
      <img src={picture} alt="" />
      <span
        style={{
          left: percent(region.Left),
          top: percent(region.Top),
          width: percent(region.Right - region.Left),
          height: percent(region.Bottom - region.Top),
        }}
      />
    </div>
  );
}

export function DecisionTrial({ api, t, item, close }: { api: Api; t: Translate; item: Bound; close: () => void }) {
  const [error, setError] = useState('');
  const failed = (e: unknown) => setError(message(t, e));
  const { sessions, session, setSession } = useTrialSessions(api, t, failed);
  const [state, setState] = useState('');
  const [drafts, setDrafts] = useState<Draft[]>([{ kind: 'Binary', question: '', options: '' }]);
  const [file, setFile] = useState<File>();
  const [picture, setPicture] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [answers, setAnswers] = useState<DecisionAnswer[]>([]);
  useEffect(() => {
    if (!file) return setPicture(undefined);
    const url = URL.createObjectURL(file);
    setPicture(url);
    return () => URL.revokeObjectURL(url);
  }, [file]);
  const change = (i: number, value: Partial<Draft>) => {
    setDrafts(drafts.with(i, { ...drafts[i]!, ...value }));
    setAnswers([]);
  };
  async function run() {
    setBusy(true);
    setError('');
    setAnswers([]);
    try {
      const image = file ? (await api.importMedia(session, file)).Id : undefined;
      const input = decisionInput(state, drafts, image);
      validate('DecisionInput', input);
      const result = await trial(api, session, item, input);
      validate('DecisionOutput', result.Data);
      setAnswers((result.Data as DecisionOutput).Answers);
    } catch (e) {
      failed(e);
    } finally {
      setBusy(false);
    }
  }
  return (
    <FormDialog wide label={t('decisionTrial') + ' · ' + item.Id} close={close}>
      <form
        className="capability-trial"
        onSubmit={(e) => {
          e.preventDefault();
          e.stopPropagation();
          void run();
        }}
      >
        <fieldset disabled={busy}>
          <TrialSession t={t} sessions={sessions} session={session} choose={setSession} />
          <label>
            {t('decisionState')}
            <textarea required maxLength={32768} rows={4} value={state} onChange={(e) => setState(e.target.value)} />
          </label>
          <label>
            {t('decisionImage')}
            <input type="file" accept="image/png,image/jpeg" onChange={(e) => setFile(e.target.files?.[0])} />
          </label>
          <ol className="decision-questions">
            {drafts.map((d, i) => {
              const answer = answers.find((a) => a.Name === `Q${i + 1}`);
              return (
                <li key={i}>
                  <div className="decision-head">
                    <Segments
                      label={t('decisionQuestion')}
                      items={KINDS.filter((k) => k !== 'Box' || file).map((k) => [k, t(kindKey[k])] as const)}
                      value={d.kind}
                      choose={(kind) => change(i, { kind })}
                    />
                    {drafts.length > 1 && (
                      <button
                        type="button"
                        className="icon-button"
                        aria-label={t('decisionRemove')}
                        title={t('decisionRemove')}
                        onClick={() => {
                          setDrafts(drafts.filter((_, j) => j !== i));
                          setAnswers([]);
                        }}
                      >
                        <Icon name="close" />
                      </button>
                    )}
                  </div>
                  <input
                    required
                    maxLength={2048}
                    aria-label={t('decisionQuestion')}
                    placeholder={t('decisionQuestion')}
                    value={d.question}
                    onChange={(e) => change(i, { question: e.target.value })}
                  />
                  {(d.kind === 'Choice' || d.kind === 'Score') && (
                    <textarea
                      required
                      rows={3}
                      aria-label={t(d.kind === 'Score' ? 'decisionLevels' : 'decisionOptions')}
                      placeholder={t(d.kind === 'Score' ? 'decisionLevels' : 'decisionOptions')}
                      value={d.options}
                      onChange={(e) => change(i, { options: e.target.value })}
                    />
                  )}
                  {answer &&
                    (answer.Outcome === 'Refused' ? (
                      <p className="decision-refused">{t('decisionRefused')}</p>
                    ) : answer.Kind === 'Box' ? (
                      <Region answer={answer} picture={picture} />
                    ) : (
                      <Bars answer={answer} t={t} />
                    ))}
                </li>
              );
            })}
          </ol>
          {drafts.length < 16 && (
            <button
              type="button"
              className="quiet add-question"
              onClick={() => {
                setDrafts([...drafts, { kind: 'Binary', question: '', options: '' }]);
                setAnswers([]);
              }}
            >
              <Icon name="plus" /> {t('decisionQuestion')}
            </button>
          )}
        </fieldset>
        {error && <div role="alert">{error}</div>}
        <div className="actions">
          <button type="button" className="quiet" onClick={close}>
            {t('dismiss')}
          </button>
          <button className="primary" disabled={busy || !session}>
            {t(busy ? 'trialRunning' : 'trialRun')}
          </button>
        </div>
      </form>
    </FormDialog>
  );
}

// ---------------------------------------------------------------- music

export function MusicTrial({ api, t, item, close }: { api: Api; t: Translate; item: Bound; close: () => void }) {
  const [error, setError] = useState('');
  const failed = (e: unknown) => setError(message(t, e));
  const { sessions, session, setSession } = useTrialSessions(api, t, failed);
  const [prompt, setPrompt] = useState('');
  const [instrumental, setInstrumental] = useState(true);
  const [lyrics, setLyrics] = useState('');
  const [seconds, setSeconds] = useState('');
  const [reference, setReference] = useState<File>();
  const [busy, setBusy] = useState(false);
  const [piece, setPiece] = useState<{ url: string; output: AudioGenerationOutput }>();
  useEffect(() => () => piece && URL.revokeObjectURL(piece.url), [piece]);
  async function run() {
    setBusy(true);
    setError('');
    setPiece(undefined);
    try {
      const input: AudioGenerationInput = {
        Prompt: prompt,
        Instrumental: instrumental,
        ...(!instrumental && lyrics.trim() ? { Lyrics: lyrics } : {}),
        ...(seconds ? { DurationSeconds: Number(seconds) } : {}),
        ...(reference ? { ReferenceArtifactId: (await api.importMedia(session, reference)).Id } : {}),
      };
      validate('AudioGenerationInput', input);
      const result = await trial(api, session, item, input);
      validate('AudioGenerationOutput', result.Data);
      const output = result.Data as AudioGenerationOutput;
      const ref = result.Artifacts.find((a) => a.Id === output.AudioArtifactId);
      if (!ref) throw new Failure('Artifact.Identity', t('trialFailed'));
      setPiece({ url: URL.createObjectURL(await api.artifact(session, ref)), output });
    } catch (e) {
      failed(e);
    } finally {
      setBusy(false);
    }
  }
  return (
    <FormDialog wide label={t('musicTrial') + ' · ' + item.Id} close={close}>
      <form
        className="capability-trial"
        onSubmit={(e) => {
          e.preventDefault();
          e.stopPropagation();
          void run();
        }}
      >
        <fieldset disabled={busy}>
          <TrialSession t={t} sessions={sessions} session={session} choose={setSession} />
          <label>
            {t('musicPrompt')}
            <textarea required maxLength={4096} rows={3} value={prompt} onChange={(e) => setPrompt(e.target.value)} />
          </label>
          <div className="music-settings">
            <label className="check">
              <input type="checkbox" checked={instrumental} onChange={(e) => setInstrumental(e.target.checked)} />
              {t('musicInstrumental')}
            </label>
            <label>
              {t('musicDuration')}
              <input
                type="number"
                min={5}
                max={300}
                step={1}
                value={seconds}
                onChange={(e) => setSeconds(e.target.value)}
              />
            </label>
            <label>
              {t('musicReference')}
              <input type="file" accept="audio/wav" onChange={(e) => setReference(e.target.files?.[0])} />
            </label>
          </div>
          {!instrumental && (
            <label>
              {t('musicLyrics')}
              <textarea maxLength={8192} rows={5} value={lyrics} onChange={(e) => setLyrics(e.target.value)} />
            </label>
          )}
        </fieldset>
        {error && <div role="alert">{error}</div>}
        {piece && (
          <div className="music-piece">
            <audio controls src={piece.url} />
            <span className="muted">
              {t('musicFormat', {
                Seconds: piece.output.DurationSeconds.toFixed(1),
                Rate: String(piece.output.SampleRate),
                Channels: String(piece.output.Channels),
              })}
            </span>
            {piece.output.Text && <pre>{piece.output.Text}</pre>}
          </div>
        )}
        <div className="actions">
          <button type="button" className="quiet" onClick={close}>
            {t('dismiss')}
          </button>
          <button className="primary" disabled={busy || !session}>
            {t(busy ? 'trialRunning' : 'trialRun')}
          </button>
        </div>
      </form>
    </FormDialog>
  );
}
