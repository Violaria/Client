import { useState, useEffect, useRef } from 'react';
import type { ScreenComponent, ScreenOffering, ScreenConfiguration, ScreenScan } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Select } from '../../app/Select.tsx';
import { toast } from '../../app/Toast.tsx';
import { DialogHead } from './DialogParts.tsx';
import { component, partId, readScreen, saveScreen, available } from './screenDirectory.ts';

// Common capabilities have localized names. A new capability can still be shown
// verbatim without requiring a console release.
const fields = [
  ['VideoMode', 'screenVideoMode'],
  ['FrameRetention', 'screenFieldFrameRetention'],
  ['Session', 'screenFieldSession'],
  ['Transient', 'screenFieldTransient'],
  ['GuideColor', 'screenFieldGuideColor'],
  ['Amber', 'screenFieldAmber'],
  ['Blue', 'screenFieldBlue'],
  ['Crimson', 'screenFieldCrimson'],
  ['OperationMode', 'screenFieldOperationMode'],
  ['Drive', 'screenFieldDrive'],
  ['Guide', 'screenFieldGuide'],
  ['DryRun', 'screenFieldDryRun'],
  ['Background', 'screenFieldBackground'],
  ['StepLimit', 'screenFieldStepLimit'],
  ['TimeLimitSeconds', 'screenFieldTimeLimitSeconds'],

  ['Distribution', 'screenFieldDistribution'],
  ['Uniform', 'screenFieldUniform'],
  ['Short', 'screenFieldShort'],
  ['HoldMs', 'screenFieldHoldMs'],
  ['KeyGapMs', 'screenFieldKeyGapMs'],
  ['ButtonGapMs', 'screenFieldButtonGapMs'],
  ['Auto', 'screenFieldAuto'],
  ['ClickRadius', 'screenFieldClickRadius'],
  ['MaximumOffset', 'screenFieldMaximumOffset'],
  ['Trajectory', 'screenFieldTrajectory'],
  ['Smooth', 'screenFieldSmooth'],
  ['Direct', 'screenFieldDirect'],
  ['Decelerate', 'screenFieldDecelerate'],
  ['Absolute', 'screenFieldAbsolute'],
  ['MotionSpeed', 'screenFieldMotionSpeed'],
  ['MotionTimeoutMs', 'screenFieldMotionTimeoutMs'],
  ['Precision', 'screenFieldPrecision'],
  ['WheelMode', 'screenFieldWheelMode'],
  ['Manual', 'screenFieldManual'],

  ['WatchdogMs', 'screenFieldWatchdogMs'],
  ['Speed', 'screenFieldSpeed'],
  ['Relaxed', 'screenFieldRelaxed'],
  ['Balanced', 'screenFieldBalanced'],
  ['Fast', 'screenFieldFast'],
  ['Contacts', 'screenFieldContacts'],
  ['TouchRange', 'screenFieldTouchRange'],
  ['InputMethod', 'screenFieldInputMethod'],
  ['OperatorTouch', 'screenOperatorTouch'],
  ['IdleMs', 'screenIdleMs'],
  ['ControlTree', 'screenFieldControlTree'],
  ['ConsumerKeys', 'screenFieldConsumerKeys'],
  ['Back', 'screenFieldBack'],
  ['Home', 'screenFieldHome'],
  ['VolumeUp', 'screenFieldVolumeUp'],
  ['VolumeDown', 'screenFieldVolumeDown'],
  ['CalibrationPending', 'screenFieldCalibrationPending'],
  ['CalibrationFeedback', 'screenFieldCalibrationFeedback'],
  ['CalibrationErrors', 'screenFieldCalibrationErrors'],
  ['CalibrationLimit', 'screenFieldCalibrationLimit'],
  ['CalibrationFailed', 'screenFieldCalibrationFailed'],
  ['KeyboardKeys', 'screenFieldKeyboardKeys'],
  ['Layouts', 'screenFieldLayouts'],
  ['RelativeRange', 'screenFieldRelativeRange'],
  ['AbsoluteRange', 'screenFieldAbsoluteRange'],
  ['Buttons', 'screenFieldButtons'],
  ['Wheel', 'screenFieldWheel'],
  ['ResetTimeoutMs', 'screenFieldResetTimeoutMs'],
  ['PositionFeedback', 'screenFieldPositionFeedback'],
  ['Clipboard', 'screenFieldClipboard'],
  ['LedReadback', 'screenFieldLedReadback'],
] as const;
function field(t: Translate, name: string) {
  for (const [id, message] of fields) if (id === name) return t(message);
  return name;
}
function description(t: Translate, item: ScreenOffering) {
  return item.Capabilities.map((c) => {
    const label = field(t, c.Name);
    if (c.Value === 'true') return label;
    const value =
      c.Name === 'ConsumerKeys'
        ? c.Value.split(',')
            .map((v) => field(t, v))
            .join(' / ')
        : c.Value;
    return label + ' ' + value;
  }).join(' · ');
}
function Properties({
  t,
  item,
  part,
  update,
}: {
  t: Translate;
  item: ScreenOffering;
  part: ScreenComponent;
  update: (p: ScreenComponent) => void;
}) {
  const parameters = item.Parameters.map((p) => {
    const value = part.Settings[p.Name] ?? p.Default;
    const set = (v: string) => update({ ...part, Settings: { ...part.Settings, [p.Name]: v } });
    return (
      <label key={p.Name}>
        {field(t, p.Name)}
        {p.Choices.length ? (
          <Select value={value} onChange={(e) => set(e.target.value)}>
            {p.Choices.map((v) => (
              <option key={v} value={v}>
                {field(t, v)}
              </option>
            ))}
          </Select>
        ) : (
          <input value={value} required maxLength={192} onChange={(e) => set(e.target.value)} />
        )}
      </label>
    );
  });
  return (
    <>
      {item.Capabilities.length > 0 && <small>{description(t, item)}</small>}
      {parameters.length <= 3 ? (
        parameters
      ) : (
        <>
          {parameters[0]}
          <details>
            <summary>{t('screenFieldMore')}</summary>
            <div className="screen-parameters">{parameters.slice(1)}</div>
          </details>
        </>
      )}
    </>
  );
}

export function ScreenSettings({
  api,
  t,
  target,
  close,
  editable,
}: {
  api: Api;
  t: Translate;
  target: ScreenScan & { Name: string };
  close: () => void;
  editable: boolean;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [items, setItems] = useState<ScreenOffering[]>([]);
  const [draft, setDraft] = useState<ScreenConfiguration>();
  const [error, setError] = useState<'phoneScanError' | 'screenConflict'>();
  const [saving, setSaving] = useState(false);
  const [attempt, rescan] = useState(0);
  const { TargetId, Name, BindingRevision } = target;
  useEffect(() => {
    dialog.current?.showModal();
  }, []);
  useEffect(() => {
    let active = true;
    setDraft(undefined);
    setError(undefined);
    setItems([]);
    readScreen(api, { TargetId, BindingRevision })
      .then(({ Catalog, Configuration }) => {
        if (!active) return;
        const list = Catalog.Items;
        const first = (role: ScreenOffering['Role']) => {
          const choices = list.filter((i) => i.Role === role);
          return choices.length === 1 ? component(choices[0]!) : { Driver: '', Endpoint: '', Settings: {} };
        };
        setItems(list);
        setDraft(
          Configuration ?? {
            TargetId,
            BindingRevision,
            Revision: 0,
            Name,
            Source: first('Source'),
            Input: first('Input'),
            Extras: [],
          },
        );
      })
      .catch(() => {
        if (active) setError('phoneScanError');
      });
    return () => {
      active = false;
    };
  }, [api, TargetId, BindingRevision, attempt]);
  async function save() {
    if (!draft || !editable || saving || !available(items, draft) || !draft.Name.trim()) return;
    setSaving(true);
    try {
      const selection = { ...draft, Name: draft.Name.trim() };
      await saveScreen(api, selection);
      toast(t('screenSaved'));
      close();
    } catch {
      setDraft(undefined);
      setError('screenConflict');
    } finally {
      setSaving(false);
    }
  }
  function picker(role: 'Source' | 'Input', current: ScreenConfiguration) {
    const options = items.filter((i) => i.Role === role);
    const part = current[role];
    const selected = options.find((i) => partId(i) === partId(part));
    const set = (v: ScreenComponent) => setDraft({ ...current, [role]: v });
    return (
      <section>
        <label>
          {t(role === 'Source' ? 'screenSource' : 'screenInput')}
          <Select
            value={selected ? partId(selected) : ''}
            disabled={!options.length}
            onChange={(e) => {
              const option = options.find((i) => partId(i) === e.target.value);
              if (option) set(component(option));
            }}
          >
            {!selected && (
              <option value="" disabled>
                {part.Driver
                  ? part.Driver + ' · ' + t('stateUnavailable')
                  : t(options.length ? 'screenPick' : 'stateUnavailable')}
              </option>
            )}
            {options.map((i) => (
              <option key={partId(i)} value={partId(i)}>
                {i.Role === 'Input' && !i.Capabilities.length ? t('screenReadOnly') : i.Title}
                {options.filter((x) => x.Title === i.Title).length > 1 ? ' · ' + i.Endpoint : ''}
              </option>
            ))}
          </Select>
        </label>
        {selected && <Properties t={t} item={selected} part={part} update={set} />}
      </section>
    );
  }
  const extra = items.filter((i) => i.Role === 'Extra');
  const valid = draft && available(items, draft);
  return (
    <dialog
      ref={dialog}
      className="device-dialog screen-settings"
      aria-label={t('screenSettings')}
      onCancel={(e) => {
        if (saving) e.preventDefault();
      }}
      onClose={close}
    >
      <DialogHead
        icon="device"
        title={t('screenSettings')}
        t={t}
        close={() => {
          if (!saving) close();
        }}
      />
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        {!draft && !error && <p role="status">{t('loading')}</p>}
        {draft && (
          <fieldset disabled={!editable || saving}>
            <label>
              {t('screenName')}
              <input
                required
                maxLength={96}
                value={draft.Name}
                onChange={(e) => setDraft({ ...draft, Name: e.target.value })}
              />
            </label>
            {picker('Source', draft)}
            {picker('Input', draft)}
            {(extra.length > 0 || draft.Extras.length > 0) && (
              <section>
                <strong>{t('screenExtra')}</strong>
                {[...extra, ...draft.Extras.filter((p) => !extra.some((i) => partId(i) === partId(p)))].map((item) => {
                  const current = draft.Extras.find((p) => partId(p) === partId(item));
                  const rest = draft.Extras.filter((p) => partId(p) !== partId(item));
                  const set = (p?: ScreenComponent) => setDraft({ ...draft, Extras: p ? [...rest, p] : rest });
                  return (
                    <div key={partId(item)}>
                      <label className="screen-option">
                        <input
                          type="checkbox"
                          checked={!!current}
                          onChange={(e) => set(e.target.checked && 'Title' in item ? component(item) : undefined)}
                        />
                        {'Title' in item ? (
                          <span>
                            {field(t, item.Title)}
                            {item.Capabilities.length > 0 && description(t, item) !== field(t, item.Title) && (
                              <small> · {description(t, item)}</small>
                            )}
                          </span>
                        ) : (
                          item.Driver + ' · ' + t('stateUnavailable')
                        )}
                      </label>
                      {current && 'Title' in item && <Properties t={t} item={item} part={current} update={set} />}
                    </div>
                  );
                })}
              </section>
            )}
          </fieldset>
        )}
        {error ? (
          <p className="phone-alert" role="alert">
            {t(error)}
          </p>
        ) : !editable ? (
          <p>{t('screenBusy')}</p>
        ) : (
          draft &&
          !valid && (
            <p role="status">{t(items.some((item) => item.Role === 'Source') ? 'screenMissing' : 'screenNoSource')}</p>
          )
        )}
        <footer>
          <button type="button" disabled={saving} onClick={() => rescan(attempt + 1)}>
            {t('phoneScan')}
          </button>
          <button
            type="submit"
            className="primary"
            disabled={!editable || !valid || !draft?.Name.trim() || saving || !!error}
          >
            {t('save')}
          </button>
        </footer>
      </form>
    </dialog>
  );
}
