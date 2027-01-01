import type { ToolResult } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';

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
  return [t(match[1]), line, duration].filter(Boolean).join(' ');
}

export function screenTiming(result: ToolResult | undefined, t: Translate) {
  if (
    !result ||
    result.IsError ||
    !['PhoneObserve', 'PhoneTap', 'PhoneSwipe', 'PhoneKey', 'PhoneInput', 'ScreenStep'].includes(result.Name)
  )
    return;
  const screen = (result.Content as { Screen?: Record<string, unknown> } | null)?.Screen;
  if (!screen || !measured(screen.Number)) return;
  const mode = screen.Loop as Record<string, unknown> | undefined;
  let frame = '#' + screen.Number;
  if (
    mode &&
    measured(mode.Steps) &&
    measured(mode.StepLimit) &&
    mode.StepLimit > 0 &&
    mode.Steps <= mode.StepLimit &&
    measured(mode.UsedMs) &&
    measured(mode.LimitMs) &&
    mode.LimitMs > 0
  ) {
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
    if (prefix) {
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
      frame = [prefix, state, detail, frame].filter(Boolean).join(' · ');
    }
  }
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
      hint: t(result.Name === 'PhoneTap' ? 'screenTimeTap' : 'commandDuration'),
    };
  }
}

type Mark = { x: number; y: number };
export function screenGuide(result?: ToolResult) {
  if (!result || result.IsError || result.Name !== 'ScreenStep') return;
  const data = result.Content as Record<string, unknown> | null;
  if (!data || data.Preview !== true || data.Applied !== false || (data.Mode !== 'Guide' && data.Mode !== 'DryRun'))
    return;
  const screen = data.Screen as Record<string, unknown> | undefined;
  const frame = data.Frame as Record<string, unknown> | undefined;
  if (!frame || !screen || !measured(frame.Number) || frame.Number !== screen.Number) return;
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
  const picture = data.Picture as import('@armillary/protocol').ArtifactRef | undefined;
  if (
    picture &&
    (picture.MediaType !== 'image/jpeg' ||
      typeof picture.Id !== 'string' ||
      (picture.Metadata as { Origin?: string } | null)?.Origin !== 'PhoneObserve')
  )
    return;
  return { w, h, color, paths, picture, number: frame.Number };
}
