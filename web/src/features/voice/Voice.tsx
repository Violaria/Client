/** The voice bar of a Session: speak with the Session and hear its replies, through the local pipeline or a provider realtime model. */
import { useEffect, useRef, useState } from 'react';
import type { ScreenTimeUse, VoiceHostFrame, VoiceMode, VoiceSettings } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Icon, Menu } from '../../app/Menu.tsx';
import { Select } from '../../app/Select.tsx';
import { Segments } from '../inspector/parts.tsx';
import { listed } from '../configuration/publishing.ts';
import type { Data } from '../configuration/editor.ts';
import { allowanceLeft } from '../devices/screenTimes.ts';
import { VoiceConnection } from './voiceClient.ts';
import './voice.css';

/** What the person chose, by binding ID; each connection uses the newest revision of each. */
interface Choice {
  Mode: VoiceMode;
  Transcribe?: string;
  Synthesize?: string;
  ConvertVoice?: string;
  Decide?: string;
  Language: string;
  Realtime?: string;
  Voice?: string;
  Instructions?: string;
  /** Whether the realtime model may hand work to the Recipe; on unless turned off. */
  Delegate?: boolean;
}
const STORE = 'armillary.voice';
const LANGUAGES = ['auto', 'zh', 'en', 'ja', 'ko'] as const;
type Slot = 'Transcribe' | 'Synthesize' | 'ConvertVoice' | 'Decide' | 'Realtime';
const CAPABILITY: Record<Slot, string> = {
  Transcribe: 'Audio.Transcribe',
  Synthesize: 'Audio.Synthesize',
  ConvertVoice: 'Audio.ConvertVoice',
  Decide: 'Text.Decide',
  Realtime: 'Audio.Realtime',
};

function remembered(): Choice {
  try {
    const value = JSON.parse(localStorage.getItem(STORE) ?? '') as Choice;
    if (value.Mode === 'Pipeline' || value.Mode === 'Provider') return value;
  } catch {
    // Nothing remembered yet.
  }
  return { Mode: 'Pipeline', Language: 'auto' };
}

/** The connection settings for `choice`, or nothing while a required binding is missing. */
function settings(choice: Choice, bindings: readonly Data[]): VoiceSettings | null {
  const ref = (slot: Slot) => {
    const binding = bindings.find((item) => item.Id === choice[slot] && capabilityOf(item) === CAPABILITY[slot]);
    return binding ? { Id: String(binding.Id), Revision: Number(binding.Revision) } : undefined;
  };
  if (choice.Mode === 'Provider') {
    const Realtime = ref('Realtime');
    if (!Realtime) return null;
    return {
      Mode: 'Provider',
      Realtime,
      Delegate: choice.Delegate !== false,
      ...(choice.Voice?.trim() ? { Voice: choice.Voice.trim() } : {}),
      ...(choice.Instructions?.trim() ? { Instructions: choice.Instructions.trim() } : {}),
    };
  }
  const Transcribe = ref('Transcribe');
  const Synthesize = ref('Synthesize');
  if (!Transcribe || !Synthesize) return null;
  const ConvertVoice = ref('ConvertVoice');
  const Decide = ref('Decide');
  return {
    Mode: 'Pipeline',
    Transcribe,
    Synthesize,
    ...(ConvertVoice ? { ConvertVoice } : {}),
    ...(Decide ? { Decide } : {}),
    Language: choice.Language as VoiceSettings['Language'],
  };
}

function capabilityOf(binding: Data): string | undefined {
  return (binding.Capability as { Id?: string } | undefined)?.Id;
}

interface Turn {
  turn: number;
  heard: string;
  reply: string;
  cut?: number;
  /** What was said started no work: it was meant for someone else, or stopped the work. */
  passed?: boolean;
}

type State = 'idle' | 'connecting' | 'listening';

export function VoiceBar({
  api,
  session,
  t,
  report,
  close,
}: {
  api: Api;
  session: string;
  t: Translate;
  report: (error: unknown) => void;
  close: () => void;
}) {
  const [choice, setChoice] = useState(remembered);
  // Screen access is intentionally absent from remembered voice preferences.
  const [sharing, setSharing] = useState<VoiceSettings['ScreenSpeed']>();
  const [bindings, setBindings] = useState<Data[] | null>(null);
  const [state, setState] = useState<State>('idle');
  const [speaking, setSpeaking] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [turns, setTurns] = useState<Turn[]>([]);
  const [allowed, setAllowed] = useState<ScreenTimeUse>();
  const connection = useRef<VoiceConnection | null>(null);

  useEffect(() => {
    setSharing(undefined);
  }, [api, session, choice.Mode, choice.Realtime]);
  useEffect(() => {
    const controller = new AbortController();
    void listed(api, 'CapabilityBindings', controller.signal)
      .then((items) => !controller.signal.aborted && setBindings(items))
      .catch((error) => !controller.signal.aborted && report(error));
    return () => controller.abort();
  }, [api, report]);
  useEffect(() => () => connection.current?.stop(), []);
  useEffect(() => localStorage.setItem(STORE, JSON.stringify(choice)), [choice]);

  const ready = bindings ? settings(choice, bindings) : null;
  const choose = (change: Partial<Choice>) => setChoice((old) => ({ ...old, ...change }));
  const update = (turn: number, change: (old: Turn) => Turn) =>
    setTurns((old) => {
      const known = old.find((item) => item.turn === turn) ?? { turn, heard: '', reply: '' };
      return [...old.filter((item) => item.turn !== turn), change(known)].sort((a, b) => a.turn - b.turn).slice(-2);
    });
  const frame = (frame: VoiceHostFrame) => {
    const turn = frame.Turn ?? 0;
    if (frame.Type === 'Ready') setState('listening');
    if (frame.Type === 'Allowance') setAllowed(frame.Allowance);
    if (frame.Type === 'Speech') setSpeaking(!!frame.Speaking);
    if (frame.Type === 'Heard') update(turn, (old) => ({ ...old, heard: frame.Text ?? '' }));
    if (frame.Type === 'Reply') update(turn, (old) => ({ ...old, reply: old.reply + (frame.Text ?? '') }));
    if (frame.Type === 'TurnEnded' && !frame.RunId)
      update(turn, (old) => ({ ...old, passed: !!old.heard && !old.reply }));
    if (frame.Type === 'Interrupted') update(turn, (old) => ({ ...old, cut: frame.HeardMilliseconds ?? 0 }));
  };
  const start = () => {
    if (!ready) return;
    setTurns([]);
    setAllowed(undefined);
    setState('connecting');
    const startSettings = sharing && ready.Mode === 'Provider' ? { ...ready, ScreenSpeed: sharing } : ready;
    connection.current = new VoiceConnection(session, startSettings, {
      frame,
      playing: setPlaying,
      closed: (failure) => {
        connection.current = null;
        setSharing(undefined);
        setState('idle');
        setSpeaking(false);
        if (failure) report(failure);
      },
    });
  };
  const stop = () => connection.current?.stop();

  const options = (slot: Slot) =>
    (bindings ?? [])
      .filter((item) => capabilityOf(item) === CAPABILITY[slot])
      .map((item) => (
        <option key={String(item.Id)} value={String(item.Id)}>
          {String(item.Id)}
        </option>
      ));
  const picker = (slot: Slot, label: string, none?: string) => (
    <label className="voice-field">
      <span>{label}</span>
      <Select
        value={choice[slot] ?? ''}
        onChange={(event) => choose({ [slot]: event.target.value || undefined })}
        aria-label={label}
      >
        <option value="" disabled={!none}>
          {none ?? t('voiceSelectBinding')}
        </option>
        {options(slot)}
      </Select>
    </label>
  );
  const names = new Intl.DisplayNames([document.documentElement.lang || navigator.language], { type: 'language' });
  const live = state !== 'idle';
  const status =
    state === 'connecting'
      ? t('voiceConnecting')
      : speaking
        ? t('voiceHearing')
        : playing
          ? t('voicePlaying')
          : t('voiceListening');

  return (
    <section className="voice-bar" aria-label={t('voiceConversation')}>
      <button
        type="button"
        className={`voice-orb${live ? ' live' : ''}${speaking ? ' speaking' : ''}${playing ? ' playing' : ''}`}
        aria-label={live ? t('voiceStop') : t('voiceStart')}
        title={live ? t('voiceStop') : t('voiceStart')}
        disabled={!live && !ready}
        onClick={live ? stop : start}
      >
        <Icon name={live ? 'stop' : 'mic'} />
      </button>
      <div className="voice-captions" aria-live="polite">
        {live && sharing && <span className="voice-status">{t('voiceShareRequested')}</span>}
        {live && turns.length === 0 && <span className="voice-status">{status}</span>}
        {allowanceLeft(allowed, t) && <span className="voice-status warning">{allowanceLeft(allowed, t)}</span>}
        {!live && !ready && bindings && <span className="voice-status">{t('voiceIncomplete')}</span>}
        {turns.map((turn) => (
          <p key={turn.turn}>
            {turn.heard && <q className="voice-heard">{turn.heard}</q>}
            {turn.reply && <span className="voice-reply">{turn.reply}</span>}
            {turn.passed && <span className="voice-status">{t('voicePassed')}</span>}
            {turn.cut !== undefined && (
              <span className="voice-cut">{t('voiceCut', { Seconds: (turn.cut / 1000).toFixed(1) })}</span>
            )}
          </p>
        ))}
        {live && turns.length > 0 && <span className="voice-status">{status}</span>}
      </div>
      <Menu
        icon="tune"
        label={t('voiceSettings')}
        disabled={live}
        panel
        content={
          <div className="voice-settings">
            <Segments
              label={t('voiceMode')}
              items={[
                ['Pipeline', t('voicePipeline')],
                ['Provider', t('voiceProvider')],
              ]}
              value={choice.Mode}
              choose={(Mode) => choose({ Mode })}
            />
            {choice.Mode === 'Pipeline' ? (
              <>
                {picker('Transcribe', t('voiceTranscribe'))}
                {picker('Synthesize', t('voiceSynthesize'))}
                {picker('ConvertVoice', t('voiceConvert'), t('voiceConvertNone'))}
                {picker('Decide', t('voiceDecide'), t('voiceDecideNone'))}
                <label className="voice-field">
                  <span>{t('voiceLanguage')}</span>
                  <Select
                    value={choice.Language}
                    onChange={(event) => choose({ Language: event.target.value })}
                    aria-label={t('voiceLanguage')}
                  >
                    {LANGUAGES.map((code) => (
                      <option key={code} value={code}>
                        {code === 'auto' ? t('voiceLanguageAuto') : names.of(code)}
                      </option>
                    ))}
                  </Select>
                </label>
              </>
            ) : (
              <>
                {picker('Realtime', t('voiceRealtime'))}
                <label className="voice-switch">
                  <input
                    type="checkbox"
                    checked={choice.Delegate !== false}
                    onChange={(event) => choose({ Delegate: event.target.checked })}
                  />
                  <span>{t('voiceDelegate')}</span>
                </label>
                <label className="voice-field">
                  <span>{t('voiceShareScreen')}</span>
                  <Select
                    value={sharing ?? ''}
                    aria-label={t('voiceShareScreen')}
                    onChange={(event) =>
                      setSharing(
                        event.target.value === 'Fastest'
                          ? 'Fastest'
                          : event.target.value === 'Default'
                            ? 'Default'
                            : undefined,
                      )
                    }
                  >
                    <option value="">{t('settingsIdleOff')}</option>
                    <option value="Default">{t('settingsControlDefault')}</option>
                    <option value="Fastest">{t('voiceFastest')}</option>
                  </Select>
                  {sharing && <span>{t('voiceShareScope')}</span>}
                </label>
                <label className="voice-field">
                  <span>{t('voiceName')}</span>
                  <input
                    value={choice.Voice ?? ''}
                    pattern="[A-Za-z][A-Za-z0-9_\-]*"
                    maxLength={64}
                    onChange={(event) => choose({ Voice: event.target.value })}
                  />
                </label>
                <label className="voice-field">
                  <span>{t('voiceInstructions')}</span>
                  <textarea
                    rows={3}
                    maxLength={4000}
                    value={choice.Instructions ?? ''}
                    onChange={(event) => choose({ Instructions: event.target.value })}
                  />
                </label>
              </>
            )}
          </div>
        }
      />
      <button
        type="button"
        className="icon-button quiet"
        aria-label={t('voiceClose')}
        title={t('voiceClose')}
        onClick={() => {
          stop();
          close();
        }}
      >
        <Icon name="close" />
      </button>
    </section>
  );
}
