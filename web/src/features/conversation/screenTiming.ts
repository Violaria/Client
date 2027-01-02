import type { ArtifactRef, ToolCall, ToolResult } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { allowanceOf } from '../devices/screenTimes.ts';

function measured(n: unknown): n is number {
  return typeof n === 'number' && Number.isSafeInteger(n) && n >= 0;
}

function point(value: unknown) {
  const p = value as Record<string, unknown> | undefined;
  if (p && measured(p.X) && measured(p.Y)) return '(' + p.X + ', ' + p.Y + ')';
}

function plannedAction(data: Record<string, unknown>, t: Translate) {
  if (typeof data.Kind !== 'string') return;
  const kinds = [
    ['Open', 'phoneLaunch'],
    ['Click', 'phoneTap'],
    ['Key', 'phoneKey'],
    ['Type', 'phoneInput'],
    ['Move', 'screenStepMove'],
    ['DoubleClick', 'screenStepDoubleClick'],
    ['Drag', 'screenStepDrag'],
    ['LongPress', 'screenStepLongPress'],
    ['Scroll', 'screenStepScroll'],
    ['Touch', 'screenStepTouch'],
    ['Wait', 'screenStepWait'],
    ['Say', 'screenStepSay'],
    ['Done', 'screenStepDone'],
  ] as const;
  const match = kinds.find(([id]) => id === data.Kind);
  if (!match) return;
  const line = [point(data.Point), point(data.End)].filter(Boolean).join(' → ');
  const duration = measured(data.WaitMs)
    ? data.WaitMs + ' ms'
    : measured(data.DurationMs)
      ? data.DurationMs + (measured(data.MaximumMs) ? '–' + data.MaximumMs : '') + ' ms'
      : undefined;
  // What the model says is the whole of this step. Typed text stays out.
  const said = data.Kind === 'Say' && typeof data.Text === 'string' ? data.Text : undefined;
  return [t(match[1]), line, duration, said].filter(Boolean).join(' ');
}

/** How much of its limit a run has used, and whether that ends it. */
function loopUse(value: unknown, t: Translate) {
  const mode = value as Record<string, unknown> | undefined;
  if (
    !mode ||
    !measured(mode.Steps) ||
    !measured(mode.StepLimit) ||
    !mode.StepLimit ||
    mode.Steps > mode.StepLimit ||
    !measured(mode.UsedMs) ||
    !measured(mode.LimitMs) ||
    !mode.LimitMs
  )
    return;
  const prefix =
    mode.Mode === 'Guide'
      ? t('screenFieldGuide')
      : mode.Mode === 'DryRun'
        ? t('screenFieldDryRun')
        : mode.Mode === 'Background'
          ? t('screenFieldBackground')
          : mode.Mode === 'Drive'
            ? t('screenFieldDrive')
            : undefined;
  if (!prefix) return;
  const detail = t('screenFieldLoopUse', {
    steps: String(mode.Steps),
    limit: String(mode.StepLimit),
    seconds: String(Math.floor(mode.UsedMs / 1000)),
    total: String(mode.LimitMs / 1000),
  });
  const state =
    mode.Ended === true
      ? t('screenFieldLoopEnd')
      : mode.Exhausted === true
        ? t('screenFieldLoopLimit')
        : mode.Half === true
          ? t('screenFieldLoopHalf')
          : '';
  return [prefix, state, detail].filter(Boolean).join(' · ');
}

export function screenTiming(result: ToolResult | undefined, t: Translate) {
  if (
    !result ||
    result.IsError ||
    !['PhoneObserve', 'PhoneTap', 'PhoneDelete', 'PhoneSwipe', 'PhoneKey', 'PhoneInput', 'ScreenStep'].includes(
      result.Name,
    )
  )
    return;
  const screen = (result.Content as { Screen?: Record<string, unknown> } | null)?.Screen;
  if (!screen || !measured(screen.Number)) return;
  let frame = [loopUse(screen.Loop, t), allowanceOf(result.Content, t), '#' + screen.Number]
    .filter(Boolean)
    .join(' · ');
  if (result.Name === 'ScreenStep') {
    const data = result.Content as Record<string, unknown>;
    const action = plannedAction(data, t);
    const preview = data.Preview === true ? t('screenFieldPreviewOnly') : undefined;
    frame = [preview, action, frame].filter(Boolean).join(' · ');
  }
  if (result.Name === 'PhoneObserve' && measured(screen.ObservationMs) && typeof screen.Stable === 'boolean') {
    return {
      label: frame + ' · ' + screen.ObservationMs + ' ms' + (screen.Stable ? '' : ' · ' + t('screenUnsettled')),
      hint: t('screenTimeObserve'),
    };
  }
  if (result.Name !== 'PhoneObserve' && measured(screen.FrameToCallMs) && measured(screen.ActionMs)) {
    return {
      label: frame + ' · ' + screen.FrameToCallMs + ' + ' + screen.ActionMs + ' ms',
      hint: t(result.Name === 'PhoneTap' || result.Name === 'PhoneDelete' ? 'screenTimeTap' : 'commandDuration'),
    };
  }
}

function operates(tool: string | undefined) {
  return tool === 'ScreenOperate' || tool === 'ScreenDelete';
}

/** One step on a computer's screen: the requested action and the use of the limit. Typed text stays out. */
export function screenUse(
  call: Pick<ToolCall, 'Name' | 'Arguments'> | undefined,
  result: ToolResult | undefined,
  t: Translate,
) {
  if (call?.Name === 'ScreenObserve') {
    const { Width, Height } = (result?.Content ?? {}) as Record<string, unknown>;
    if (!measured(Width) || !measured(Height)) return;
    const size = Width + ' × ' + Height;
    return { label: [size, allowanceOf(result?.Content, t)].filter(Boolean).join(' · '), hint: t('phoneWatch') };
  }
  if (!operates(call?.Name)) return;
  const action = (call?.Arguments as Record<string, unknown> | null)?.Action;
  const content = result && !result.IsError ? (result.Content as Record<string, unknown> | null) : undefined;
  const planned =
    typeof action === 'object' && action ? plannedAction(action as Record<string, unknown>, t) : undefined;
  const pressed = (action as Record<string, unknown> | undefined)?.Name;
  const key = typeof pressed === 'string' && /^[A-Za-z0-9+]{1,40}$/.test(pressed) ? pressed : undefined;
  const label = [
    content?.Preview === true ? t('screenFieldPreviewOnly') : undefined,
    [planned, key].filter(Boolean).join(' '),
    loopUse(content?.Loop, t),
    allowanceOf(content, t),
  ]
    .filter(Boolean)
    .join(' · ');
  return label ? { label, hint: t('screenStepRequested') } : undefined;
}

export function screenShown(result?: ToolResult): ArtifactRef | undefined {
  if (!result || result.IsError || (result.Name !== 'ScreenObserve' && !operates(result.Name))) return;
  const picture = (result.Content as { Picture?: ArtifactRef } | null)?.Picture;
  const origin = (picture?.Metadata as { Origin?: string } | null | undefined)?.Origin;
  return picture?.MediaType === 'image/jpeg' && typeof picture.Id === 'string' && origin === result.Name
    ? picture
    : undefined;
}

type Mark = { x: number; y: number };
/** A computer's step names its action apart from the answer. Both forms carry the same marks. */
function previewed(result: ToolResult) {
  const data = result.Content as Record<string, unknown> | null;
  if (!data || data.Preview !== true || (data.Mode !== 'Guide' && data.Mode !== 'DryRun')) return;
  if (operates(result.Name))
    return data.Delivered === false && typeof data.Action === 'object' && data.Action
      ? { ...(data.Action as Record<string, unknown>), ...data }
      : undefined;
  const screen = data.Screen as Record<string, unknown> | undefined;
  const frame = data.Frame as Record<string, unknown> | undefined;
  return result.Name === 'ScreenStep' && data.Applied === false && frame && screen && frame.Number === screen.Number
    ? data
    : undefined;
}
export function screenGuide(result?: ToolResult) {
  if (!result || result.IsError) return;
  const data: Record<string, unknown> | undefined = previewed(result);
  if (!data) return;
  const frame = data.Frame as Record<string, unknown> | undefined;
  if (!frame || !measured(frame.Number)) return;
  const { Width: w, Height: h } = frame;
  if (!measured(w) || !measured(h) || !w || !h || w > 16384 || h > 16384) return;
  function pixel(value: unknown): Mark | undefined {
    const p = value as Record<string, unknown> | null;
    if (p && measured(p.X) && measured(p.Y) && p.X < Number(w) && p.Y < Number(h))
      return { x: p.X + 0.5, y: p.Y + 0.5 };
  }
  const contacts =
    data.Kind === 'Touch'
      ? data.Contacts
      : typeof data.Kind === 'string' &&
          ['Click', 'DoubleClick', 'LongPress', 'Move', 'Drag', 'Scroll'].includes(data.Kind)
        ? [{ Start: data.Point, End: data.End }]
        : [];
  if (!Array.isArray(contacts) || !contacts.length || contacts.length > 32) return;
  const paths: { start: Mark; end?: Mark }[] = [];
  for (const contact of contacts) {
    const start = pixel(contact?.Start);
    const end = pixel(contact?.End);
    if (!start || ((contact?.End !== undefined || data.Kind === 'Drag') && !end)) return;
    paths.push({ start, end });
  }
  const color = data.GuideColor === 'Blue' ? '#329aff' : data.GuideColor === 'Crimson' ? '#f53c60' : '#ffb322';
  const picture = data.Picture as ArtifactRef | undefined;
  if (
    picture &&
    (picture.MediaType !== 'image/jpeg' ||
      typeof picture.Id !== 'string' ||
      !(operates(result.Name) ? ['ScreenObserve', 'ScreenOperate', 'ScreenDelete'] : ['PhoneObserve']).includes(
        (picture.Metadata as { Origin?: string } | null)?.Origin ?? '',
      ))
  )
    return;
  return { w, h, color, paths, picture, number: frame.Number };
}
