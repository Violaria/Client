import { useEffect, useRef } from 'react';
import catalogue from '../../../assets/sky/stars.csv?raw';

const DEGREE = Math.PI / 180;
const RADIUS = 288;
const EXTENT = 720;

function polar(angle: number, radius: number): [number, number] {
  return [Math.sin(angle * DEGREE) * radius, -Math.cos(angle * DEGREE) * radius];
}

// Azimuthal equidistant projection about the north celestial pole. The rim is the equator.
const stars = catalogue
  .trim()
  .split('\n')
  .slice(1)
  .map((row) => {
    const [ra, dec, magnitude] = row.split(',').map(Number) as [number, number, number];
    return { xy: polar(ra, (RADIUS * (90 - dec)) / 90), dec, magnitude };
  })
  .filter((star) => star.dec >= 0);

/** The chart's colours, read from the theme's `--chart-*` variables. */
type Ink = Record<
  | 'rimOuter'
  | 'rimInner'
  | 'rim'
  | 'tick'
  | 'tickMinor'
  | 'label'
  | 'grid'
  | 'parallel'
  | 'ecliptic'
  | 'starBright'
  | 'star'
  | 'starFaint'
  | 'cross',
  string
>;
function inkOf(element: Element): Ink {
  const style = getComputedStyle(element);
  const read = (name: string) => style.getPropertyValue(`--chart-${name}`).trim();
  return {
    rimOuter: read('rim-outer'),
    rimInner: read('rim-inner'),
    rim: read('rim'),
    tick: read('tick'),
    tickMinor: read('tick-minor'),
    label: read('label'),
    grid: read('grid'),
    parallel: read('parallel'),
    ecliptic: read('ecliptic'),
    starBright: read('star-bright'),
    star: read('star'),
    starFaint: read('star-faint'),
    cross: read('cross'),
  };
}

function drawChart(ctx: CanvasRenderingContext2D, ink: Ink) {
  function ring(radius: number, colour: string) {
    ctx.strokeStyle = colour;
    ctx.beginPath();
    ctx.arc(0, 0, radius, 0, 2 * Math.PI);
    ctx.stroke();
  }
  function line(a: [number, number], b: [number, number], colour: string) {
    ctx.strokeStyle = colour;
    ctx.beginPath();
    ctx.moveTo(...a);
    ctx.lineTo(...b);
    ctx.stroke();
  }
  // A separate scale keeps the twenty-four right ascension hours readable above the graticule.
  ctx.lineWidth = 1.2;
  ring(RADIUS + 19, ink.rimOuter);
  ring(RADIUS + 12, ink.rimInner);
  ring(RADIUS, ink.rim);
  for (let angle = 0; angle < 360; angle += 2) {
    const major = angle % 30 === 0;
    line(polar(angle, RADIUS + 13), polar(angle, RADIUS + (major ? 24 : 17)), major ? ink.tick : ink.tickMinor);
    if (major) {
      line(polar(angle, 6), polar(angle, RADIUS), ink.grid);
      ctx.font = '14px monospace';
      ctx.fillStyle = ink.label;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(String(angle / 15) + 'ʰ', ...polar(angle, RADIUS + 41));
    }
  }
  for (let dec = 15; dec < 90; dec += 15) ring(((90 - dec) / 90) * RADIUS, ink.parallel);
  // Draw the northern half of the ecliptic in the same equatorial coordinates as the stars.
  ctx.beginPath();
  const tilt = 23.44 * DEGREE;
  for (let longitude = 0; longitude <= 180; longitude++) {
    const lambda = longitude * DEGREE;
    const ra = Math.atan2(Math.sin(lambda) * Math.cos(tilt), Math.cos(lambda)) / DEGREE;
    const dec = Math.asin(Math.sin(lambda) * Math.sin(tilt)) / DEGREE;
    const xy = polar(ra, (RADIUS * (90 - dec)) / 90);
    if (longitude === 0) ctx.moveTo(...xy);
    else ctx.lineTo(...xy);
  }
  ctx.strokeStyle = ink.ecliptic;
  ctx.setLineDash([5, 4]);
  ctx.stroke();
  ctx.setLineDash([]);
  for (const {
    xy: [x, y],
    magnitude,
  } of stars) {
    const radius = Math.max(0.7, 2.6 - 0.31 * magnitude);
    ctx.beginPath();
    ctx.fillStyle = magnitude < 2 ? ink.starBright : magnitude < 4 ? ink.star : ink.starFaint;
    ctx.arc(x, y, radius, 0, Math.PI * 2);
    ctx.fill();
    if (magnitude < 1.5) {
      line([x - 5, y], [x + 5, y], ink.cross);
      line([x, y - 5], [x, y + 5], ink.cross);
    }
  }
}

export function PolarChart() {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const element = canvas.current;
    const ctx = element?.getContext('2d');
    if (!element || !ctx) return;
    const draw = () => {
      ctx.clearRect(0, 0, EXTENT, EXTENT);
      ctx.save();
      ctx.translate(EXTENT / 2, EXTENT / 2);
      drawChart(ctx, inkOf(element));
      ctx.restore();
    };
    draw();
    // A change of theme redraws the chart in the new theme's colours.
    const watch = new MutationObserver(draw);
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
    return () => watch.disconnect();
  }, []);
  return <canvas className="polar-chart" ref={canvas} width={EXTENT} height={EXTENT} aria-hidden="true" />;
}
