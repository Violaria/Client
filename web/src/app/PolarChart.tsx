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

function drawChart(ctx: CanvasRenderingContext2D) {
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
  ring(RADIUS + 19, '#806b57');
  ring(RADIUS + 12, '#45566c');
  ring(RADIUS, '#9a8162');
  for (let angle = 0; angle < 360; angle += 2) {
    const major = angle % 30 === 0;
    line(polar(angle, RADIUS + 13), polar(angle, RADIUS + (major ? 24 : 17)), major ? '#d7ad7b' : '#696b6d');
    if (major) {
      line(polar(angle, 6), polar(angle, RADIUS), '#2b4057');
      ctx.font = '14px monospace';
      ctx.fillStyle = '#b9bbb9';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(String(angle / 15) + 'ʰ', ...polar(angle, RADIUS + 41));
    }
  }
  for (let dec = 15; dec < 90; dec += 15) ring(((90 - dec) / 90) * RADIUS, '#31475c');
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
  ctx.strokeStyle = '#a48157';
  ctx.setLineDash([5, 4]);
  ctx.stroke();
  ctx.setLineDash([]);
  for (const {
    xy: [x, y],
    magnitude,
  } of stars) {
    const radius = Math.max(0.7, 2.6 - 0.31 * magnitude);
    ctx.beginPath();
    ctx.fillStyle = magnitude < 2 ? '#fff2d2' : magnitude < 4 ? '#ced9ed' : '#94a8c4';
    ctx.arc(x, y, radius, 0, Math.PI * 2);
    ctx.fill();
    if (magnitude < 1.5) {
      line([x - 5, y], [x + 5, y], '#c6bba3');
      line([x, y - 5], [x, y + 5], '#c6bba3');
    }
  }
}

export function PolarChart() {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const ctx = canvas.current?.getContext('2d');
    if (!ctx) return;
    ctx.clearRect(0, 0, EXTENT, EXTENT);
    ctx.save();
    ctx.translate(EXTENT / 2, EXTENT / 2);
    drawChart(ctx);
    ctx.restore();
  }, []);
  return <canvas className="polar-chart" ref={canvas} width={EXTENT} height={EXTENT} aria-hidden="true" />;
}
