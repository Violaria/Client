import { useCallback, useId, useState } from 'react';
import type { ToolCall, ToolResult } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import type { Api } from '../../api.ts';
import { Failure } from '../../protocol.ts';
import { useArtifactUrl } from '../capabilities/Artifacts.tsx';
import { screenGuide, screenShown, screenTiming, screenUse } from './screenTiming.ts';

type Props = { t: Translate; api: Api; session: string; report: (error: unknown) => void };
/** A Session's pictures can be deleted while its record stays. */
function useUnlessDeleted(report: (error: unknown) => void) {
  return useCallback(
    (error: unknown) => {
      if (!(error instanceof Failure && error.code === 'Artifact.NotFound')) report(error);
    },
    [report],
  );
}

export function ScreenGuide({ call, result, ...props }: Props & { call?: ToolCall; result?: ToolResult }) {
  const guide = screenGuide(result);
  const label = guide && (screenUse(call, result, props.t) ?? screenTiming(result, props.t))?.label;
  if (!guide || !label || !result) return null;
  return (
    <Plan
      key={JSON.stringify([props.session, result.CallId, guide.number, guide.picture?.Id])}
      guide={guide}
      label={label}
      {...props}
    />
  );
}

/** The picture of a computer's screen that the model received with this answer. */
export function ScreenShown({ result, t, api, session, report }: Props & { result?: ToolResult }) {
  const [open, show] = useState(false);
  const picture = screenShown(result);
  const { url, failed } = useArtifactUrl(api, session, picture, open, useUnlessDeleted(report));
  if (!picture) return null;
  return (
    <div>
      <button type="button" className="quiet" aria-expanded={open} onClick={() => show(!open)}>
        {t(open ? 'screenShownHide' : 'phoneWatch')}
      </button>
      {open && failed && <small>{t('screenPictureGone')}</small>}
      {open && !failed && (
        <figure className="screen-shown">
          {url ? <img src={url} alt={t('phoneWatch')} /> : <span className="late">{t('loading')}</span>}
        </figure>
      )}
    </div>
  );
}

function Plan({
  guide,
  label,
  t,
  api,
  session,
  report,
}: Props & { guide: NonNullable<ReturnType<typeof screenGuide>>; label: string }) {
  const [open, show] = useState(false);
  const marker = useId();
  const { w, h, picture, color, paths } = guide;
  const { url, failed } = useArtifactUrl(api, session, picture, open, useUnlessDeleted(report));
  const radius = Math.min(w, h) * 0.038;
  return (
    <div>
      <button type="button" className="quiet" aria-expanded={open} onClick={() => show(!open)}>
        {t(open ? 'screenFieldHideGuide' : 'screenFieldShowGuide')}
      </button>
      {open && (
        <figure style={{ margin: '0.4em 0', maxWidth: '26rem' }}>
          <figcaption>{label}</figcaption>
          {picture && !url && !failed ? (
            <span role="status">{t('loading')}</span>
          ) : (
            <>
              {!url && <small>{t('screenFieldDiagram')}</small>}
              <svg
                role="img"
                aria-label={label}
                viewBox={'0 0 ' + w + ' ' + h}
                style={{ display: 'block', width: '100%', maxHeight: '50vh' }}
              >
                <defs>
                  <marker id={marker} markerWidth="4" markerHeight="4" refX="3" refY="2" orient="auto">
                    <path d="M0 0 L4 2 L0 4Z" fill={color} />
                  </marker>
                </defs>
                <rect width={w} height={h} fill="#17202b" />
                {url && <image href={url} width={w} height={h} preserveAspectRatio="none" />}
                {paths.map(({ start, end }, i) => (
                  <g
                    key={i}
                    stroke={color}
                    strokeWidth={radius * 0.2}
                    fill="none"
                    style={{ filter: 'drop-shadow(0 1px 1px #000)' }}
                  >
                    {end && <line x1={start.x} y1={start.y} x2={end.x} y2={end.y} markerEnd={'url(#' + marker + ')'} />}
                    <circle cx={start.x} cy={start.y} r={radius} fill={paths.length > 1 ? color : 'none'} />
                    {paths.length > 1 && (
                      <text
                        x={start.x}
                        y={start.y}
                        textAnchor="middle"
                        dominantBaseline="central"
                        fill="#101c2d"
                        stroke="none"
                        fontSize={radius * 1.5}
                      >
                        {i + 1}
                      </text>
                    )}
                  </g>
                ))}
              </svg>
            </>
          )}
        </figure>
      )}
    </div>
  );
}
