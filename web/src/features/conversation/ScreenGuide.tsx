import { useId, useState } from 'react';
import type { ToolResult } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import type { Api } from '../../api.ts';
import { useArtifactUrl } from '../capabilities/Artifacts.tsx';
import { screenGuide, screenTiming } from './screenTiming.ts';

type Props = { t: Translate; api: Api; session: string; report: (error: unknown) => void };
export function ScreenGuide({ result, ...props }: Props & { result?: ToolResult }) {
  const guide = screenGuide(result);
  const label = guide && screenTiming(result, props.t)?.label;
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
  const { url, failed } = useArtifactUrl(api, session, picture, open, report);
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
