import { EditorActions } from '../../app/EditorActions.tsx';
import { useEffect, useRef, useState } from 'react';
import type { StageSettings } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { HOURS, cast, chances, sameDraft, switched, toned, unknownNames, witchChances } from './cast.ts';
import type { Draft, Figure, Hours } from './cast.ts';
import { publish, settings } from './client.ts';
import { toast } from '../../app/Toast.tsx';

/** A quarter of a cell is one unit: so many pixels of the canvas, and so many of the screen. */
const DRAWN = 2;
const SHOWN = 4;
/** The sky around a figure, in units: two cells beside it and over it. */
const MARGIN = 4;

/** The height of a frame in units: a row of a detailed drawing is one unit, a row of another is two. */
function unitsHigh(rows: readonly string[], detailed: boolean): number {
  return rows.length * (detailed ? 1 : 2);
}

/** A figure before a sky, on the horizon line where it stands, with its frames in their time. */
function Picture({ figure, sky }: { figure: Figure; sky: Hours }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [shown, setShown] = useState(0);
  const frame = figure.Frames[shown] ?? figure.Frames[0];
  const stands = figure.Place === 'Horizon';
  const wide = Math.max(...figure.Frames.map((each) => each.Rows[0]?.length ?? 0));
  const high = Math.max(...figure.Frames.map((each) => unitsHigh(each.Rows, each.Detailed)));
  const columns = wide + MARGIN * 2;
  const rows = high + MARGIN + (stands ? 0 : MARGIN);
  useEffect(() => {
    if (!frame || frame.Seconds <= 0 || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const timer = setTimeout(() => setShown((shown + 1) % figure.Frames.length), frame.Seconds * 1000);
    return () => clearTimeout(timer);
  }, [figure, frame, shown]);
  useEffect(() => {
    const context = canvas.current?.getContext('2d');
    if (!context || !frame) return;
    const back = cast.Skies[sky];
    context.fillStyle = `rgb(${back.join(' ')})`;
    context.fillRect(0, 0, columns * DRAWN, rows * DRAWN);
    const step = frame.Detailed ? 1 : 2;
    const height = unitsHigh(frame.Rows, frame.Detailed);
    const left = MARGIN + Math.floor((wide - (frame.Rows[0]?.length ?? 0)) / 2);
    const top = MARGIN + (stands ? high - height : Math.floor((high - height) / 2));
    frame.Rows.forEach((row, y) => {
      [...row].forEach((pixel, x) => {
        const colour = pixel === '.' ? null : toned(cast, pixel, back);
        if (!colour) return;
        context.fillStyle = colour;
        context.fillRect((left + x) * DRAWN, (top + y * step) * DRAWN, DRAWN, step * DRAWN);
      });
    });
    if (stands) {
      context.fillStyle = `rgb(${cast.Line.join(' ')})`;
      context.fillRect(0, rows * DRAWN - 1, columns * DRAWN, 1);
    }
  }, [frame, sky, columns, rows, wide, high, stands]);
  return (
    <canvas
      ref={canvas}
      width={columns * DRAWN}
      height={rows * DRAWN}
      style={{ width: columns * SHOWN, aspectRatio: `${columns} / ${rows}` }}
      aria-hidden="true"
    />
  );
}

function percent(value: number): string {
  return (value * 100).toFixed(0);
}

/** A whole number of a field within its range; none while the field holds no number. */
function within(text: string, most: number): number | null {
  const value = Number(text);
  return text.trim() !== '' && Number.isInteger(value) && value >= 0 && value <= most ? value : null;
}

function FigureInspector({
  figure,
  sky,
  away,
  t,
  close,
}: {
  figure: Figure;
  sky: Hours;
  away: Set<string>;
  t: Translate;
  close: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    dialog.current?.showModal();
  }, []);
  function dismiss() {
    dialog.current?.close();
    close();
  }
  const [day, twilight, night] = chances(cast, figure, away).map(percent);
  return (
    <dialog
      ref={dialog}
      className="figure-inspector"
      aria-labelledby="figure-name"
      onCancel={(event) => {
        event.preventDefault();
        dismiss();
      }}
    >
      <div className="section-head">
        <h2 id="figure-name">{t('stageElementName', { Element: figure.Name })}</h2>
        <button type="button" onClick={dismiss} aria-label={t('workbenchClosePane')} title={t('workbenchClosePane')}>
          ×
        </button>
      </div>
      <div className="stage-picture" style={{ backgroundColor: `rgb(${cast.Skies[sky].join(' ')})` }}>
        <Picture figure={figure} sky={sky} />
      </div>
      <code>{figure.Name}</code>
      <dl>
        <dt>{t('columnStagePlace')}</dt>
        <dd>
          {t('stagePlace', { Place: figure.Place })} · {t('stageMotion', { Motion: figure.Motion })}
        </dd>
        <dt>{t('columnStageGroup')}</dt>
        <dd>{t('stageGroup', { Group: figure.Group })}</dd>
        <dt>{t('columnStageTime')}</dt>
        <dd>{t('stageTime', { Time: figure.Time })}</dd>
        <dt>{t('columnStageChance')}</dt>
        <dd>{t('stageChance', { Day: day ?? '0', Twilight: twilight ?? '0', Night: night ?? '0' })}</dd>
      </dl>
    </dialog>
  );
}

/**
 * The cast of the sky clock's stage and the settings the Host keeps for it: which figures are kept away and the two
 * limits of a picture. A session that may write the configuration changes them; another reads them.
 */
export function Stage({ api, t, report }: { api: Api; t: Translate; report: (error: unknown) => void }) {
  const [stored, setStored] = useState<StageSettings | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [busy, setBusy] = useState(false);
  const [view, setView] = useState<'gallery' | 'settings'>('gallery');
  const [inspected, inspect] = useState<Figure | null>(null);
  const [sky, setSky] = useState<Hours>('Night');
  const mounted = useRef(true);
  const working = useRef(false);
  const canWrite = api.holds('Configuration:Write');

  function adopt(value: StageSettings) {
    setStored(value);
    setDraft({ Without: value.Without, MaxObjects: value.MaxObjects, EmptyPercent: value.EmptyPercent });
  }
  async function run(action: () => Promise<void>) {
    if (working.current) return;
    working.current = true;
    setBusy(true);
    try {
      await action();
    } catch (error) {
      if (mounted.current) report(error);
    } finally {
      working.current = false;
      if (mounted.current) setBusy(false);
    }
  }
  const load = () =>
    run(async () => {
      const value = await settings(api);
      if (!mounted.current) return;
      adopt(value);
    });
  const save = () =>
    run(async () => {
      if (!stored || !draft) return;
      const result = await publish(api, stored.Version, draft);
      if (!mounted.current) return;
      toast(
        t(result.conflict ? 'stageConflict' : 'stageSaved', { Version: String(result.stored.Version) }),
        result.conflict ? 'wait' : 'good',
      );
      adopt(result.stored);
    });
  useEffect(() => {
    mounted.current = true;
    void load();
    return () => {
      mounted.current = false;
    };
  }, [api]);

  const away = new Set(draft?.Without ?? []);
  const dirty = Boolean(stored && draft && !sameDraft(stored, draft));
  const locked = !canWrite || busy || !draft;
  const strangers = unknownNames(cast, draft?.Without ?? []);
  const witch = witchChances(cast, away);
  const change = (next: Partial<Draft>) => {
    setDraft((current) => (current ? { ...current, ...next } : current));
  };
  return (
    <main className="stage">
      <h1>{t('stageTitle')}</h1>
      <section className="stage-settings">
        <div className="stage-views" role="group" aria-label={t('stageTitle')}>
          <button aria-pressed={view === 'gallery'} onClick={() => setView('gallery')}>
            {t('stageFigures')}
          </button>
          <button aria-pressed={view === 'settings'} onClick={() => setView('settings')}>
            {t('stageSettingsHeading')}
          </button>
        </div>
        {!canWrite && <p>{t('stageReadOnly')}</p>}
        {!stored && busy && (
          <p className="late" role="status">
            {t('stagePending')}
          </p>
        )}
        {dirty && <span className="tag wait stage-unsaved">{t('stageUnsaved')}</span>}
        <div className="stage-actions">
          <EditorActions
            t={t}
            items={[
              { label: t('refresh'), icon: 'refresh', disabled: busy, select: () => void load() },
              canWrite &&
                dirty && {
                  label: t('stageDiscard'),
                  icon: 'undo',
                  disabled: locked,
                  select: () => stored && adopt(stored),
                },
            ]}
            save={canWrite ? { disabled: locked || !dirty, select: () => void save() } : undefined}
          />
        </div>
      </section>
      <section className="stage-options" hidden={view !== 'settings'}>
        {stored && <p>{t('stageVersion', { Version: String(stored.Version) })}</p>}

        {draft && (
          <div className="stage-limits">
            <label>
              {t('stageMaxObjects')}
              <input
                type="number"
                min={0}
                max={cast.Limits.MostObjects}
                value={draft.MaxObjects}
                disabled={locked}
                onChange={(event) => {
                  const value = within(event.target.value, cast.Limits.MostObjects);
                  if (value !== null) change({ MaxObjects: value });
                }}
              />
            </label>
            <label>
              {t('stageEmptyPercent')}
              <input
                type="number"
                min={0}
                max={cast.Limits.MostPercent}
                value={draft.EmptyPercent}
                disabled={locked}
                onChange={(event) => {
                  const value = within(event.target.value, cast.Limits.MostPercent);
                  if (value !== null) change({ EmptyPercent: value });
                }}
              />
            </label>
          </div>
        )}
        <p>{t('stageCasting', { Minutes: String(cast.SceneSeconds / 60) })}</p>
        <p>{t('stageWitchChance', { Halloween: percent(witch.Halloween), Walpurgis: percent(witch.Walpurgis) })}</p>
        {strangers.length > 0 && <p>{t('stageUnknownNames', { Names: strangers.join(', ') })}</p>}
      </section>
      <section hidden={view !== 'gallery'}>
        <div className="stage-skies" role="group" aria-label={t('stageSkyChoice')}>
          <span>{t('stageSkyChoice')}</span>
          {HOURS.map((hours) => (
            <button
              key={hours}
              className={sky === hours ? 'chosen' : ''}
              aria-pressed={sky === hours}
              onClick={() => setSky(hours)}
            >
              {t('stageHours', { Hours: hours })}
            </button>
          ))}
        </div>
        <div className="stage-cast">
          {cast.Figures.map((figure) => {
            const title = t('stageElementName', { Element: figure.Name });

            return (
              <article className={away.has(figure.Name) ? 'stage-figure away' : 'stage-figure'} key={figure.Name}>
                <button className="figure-open" type="button" aria-haspopup="dialog" onClick={() => inspect(figure)}>
                  <span className="stage-picture" style={{ backgroundColor: `rgb(${cast.Skies[sky].join(' ')})` }}>
                    <Picture figure={figure} sky={sky} />
                  </span>
                  <span className="figure-caption">{title}</span>
                </button>
                <label>
                  <input
                    type="checkbox"
                    checked={!away.has(figure.Name)}
                    disabled={locked}
                    onChange={(event) =>
                      draft && change({ Without: switched(cast, draft.Without, figure.Name, event.target.checked) })
                    }
                  />
                  <span className="sr-only">{t('stageEnableFigure', { Element: title })}</span>
                </label>
              </article>
            );
          })}
        </div>
      </section>
      {inspected && <FigureInspector figure={inspected} sky={sky} away={away} t={t} close={() => inspect(null)} />}
    </main>
  );
}
