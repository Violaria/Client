import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import {
  HOURS,
  cast,
  chances,
  sameDraft,
  switched,
  toned,
  unknownNames,
  witchChances,
} from '../src/features/stage/cast.ts';
import { publish, settings } from '../src/features/stage/client.ts';
import { translator } from '../src/l10n.ts';
import { Failure, validate } from '../src/protocol.ts';

const stored = { version: 3, without: ['dragon'], maxObjects: 2, emptyPercent: 33 };

test('the page reckons the chances of every figure as the client does, for each sample of figures kept away', () => {
  assert.ok(cast.samples.length >= 4);
  for (const sample of cast.samples) {
    const away = new Set(sample.without);
    for (const figure of cast.figures) {
      const expected = sample.chances[figure.name];
      chances(cast, figure, away).forEach((value, hours) => {
        assert.ok(
          Math.abs(value - expected[hours]) < 1e-9,
          `${figure.name} ${HOURS[hours]} without ${sample.without.join(',')}: ${value} is not ${expected[hours]}`,
        );
      });
    }
    assert.deepEqual(witchChances(cast, away), sample.witch);
  }
  const dragon = cast.figures.find((figure) => figure.name === 'dragon');
  const whale = cast.figures.find((figure) => figure.name === 'whale');
  assert.deepEqual(chances(cast, dragon, new Set(['dragon'])), [0, 0, 0]);
  // The wonders that stay share the chance of the one kept away.
  assert.ok(chances(cast, whale, new Set(['dragon']))[2] > chances(cast, whale, new Set())[2]);
});

test('every figure of the cast has drawings in known tones and words in three languages', () => {
  const pixels = new Set(cast.tones.map((tone) => tone.pixel));
  assert.equal(new Set(cast.figures.map((figure) => figure.name)).size, cast.figures.length);
  for (const figure of cast.figures) {
    assert.ok(figure.frames.length > 0, figure.name);
    for (const frame of figure.frames) {
      assert.ok(frame.rows.length > 0 && frame.rows.every((row) => row.length === frame.rows[0].length));
      for (const row of frame.rows) for (const pixel of row) assert.ok(pixel === '.' || pixels.has(pixel));
      assert.equal(frame.seconds > 0, figure.frames.length > 1, figure.name);
    }
  }
  for (const language of ['en', 'zh-Hans', 'la']) {
    const t = translator(language);
    const fallback = t('stageElementName', { element: 'noFigureOfThisName' });
    const names = cast.figures.map((figure) => t('stageElementName', { element: figure.name }));
    assert.equal(new Set(names).size, names.length, language);
    assert.ok(!names.includes(fallback), language);
    for (const figure of cast.figures) {
      for (const text of [
        t('stagePlace', { place: figure.place }),
        t('stageMotion', { motion: figure.motion }),
        t('stageTime', { time: figure.time }),
        t('stageGroup', { group: figure.group }),
      ])
        assert.ok(text.length > 0);
    }
    assert.equal(new Set(HOURS.map((hours) => t('stageHours', { hours }))).size, 3);
    for (const key of ['stageTitle', 'stageReadOnly', 'stageUnsaved', 'stageDiscard', 'stageSkyChoice'])
      assert.notEqual(t(key), key);
    assert.match(t('stageConflict', { version: '4' }), /4/);
    assert.match(t('stageSaved', { version: '4' }), /4/);
  }
});

test('a light keeps its colour and another tone is dimmer before the night than before the day', () => {
  const light = cast.tones.find((tone) => tone.light);
  const plain = cast.tones.find((tone) => !tone.light && tone.colour.some((part) => part > 120));
  assert.equal(toned(cast, light.pixel, cast.skies.night), `rgb(${light.colour.join(' ')})`);
  const sum = (text) => text.match(/\d+/g).reduce((all, part) => all + Number(part), 0);
  assert.ok(sum(toned(cast, plain.pixel, cast.skies.night)) < sum(toned(cast, plain.pixel, cast.skies.day)));
  assert.equal(toned(cast, '.', cast.skies.night), null);
});

test('a switch keeps the names in the order of the cast and the names this cast does not have', () => {
  const without = switched(cast, ['phoenix', 'whale'], 'tree', false);
  assert.deepEqual(without, ['tree', 'whale', 'phoenix']);
  assert.deepEqual(switched(cast, without, 'whale', true), ['tree', 'phoenix']);
  assert.deepEqual(unknownNames(cast, without), ['phoenix']);
  assert.ok(sameDraft(stored, { ...stored, without: ['dragon'] }));
  assert.ok(!sameDraft(stored, { ...stored, emptyPercent: 34 }));
  assert.ok(!sameDraft(stored, { ...stored, without: [] }));
});

test('the settings are read and written by the two operations of a Host that declares them', async () => {
  const calls = [];
  const api = {
    features: [],
    request: async (target, body) => {
      calls.push([target.method, target.path, body]);
      return target.method === 'GET' ? stored : { ...stored, version: 4, without: body.without };
    },
  };
  await assert.rejects(settings(api), { code: 'stage.unsupported' });
  await assert.rejects(publish(api, 3, stored), { code: 'stage.unsupported' });
  assert.equal(calls.length, 0);
  api.features = ['stageSettings'];
  assert.deepEqual(await settings(api), stored);
  const result = await publish(api, 3, { without: ['owl'], maxObjects: 2, emptyPercent: 33 });
  assert.deepEqual(result, { stored: { ...stored, version: 4, without: ['owl'] }, conflict: false });
  assert.deepEqual(calls, [
    ['GET', '/api/v2/stage', undefined],
    ['POST', '/api/v2/stage', { expectedVersion: 3, without: ['owl'], maxObjects: 2, emptyPercent: 33 }],
  ]);
  // A draft outside the ranges of the Protocol is not sent.
  await assert.rejects(publish(api, 4, { without: [], maxObjects: 3, emptyPercent: 33 }), { code: 'protocol.invalid' });
  assert.equal(calls.length, 2);
});

test('after a conflict the page has the settings of the Host and other failures stay failures', async () => {
  const current = { version: 7, without: ['whale'], maxObjects: 1, emptyPercent: 50 };
  const api = {
    features: ['stageSettings'],
    request: async (target) => {
      if (target.method === 'GET') return current;
      throw new Failure('stage.conflict', 'Stage settings changed since they were read', true);
    },
  };
  assert.deepEqual(await publish(api, 3, stored), { stored: current, conflict: true });
  api.request = async () => {
    throw new Failure('auth.scopeMissing', 'Scope missing', true);
  };
  await assert.rejects(publish(api, 3, stored), { code: 'auth.scopeMissing' });
});

test('the fixtures of the Protocol for the stage settings validate as the Protocol states', () => {
  const fixtures = JSON.parse(
    readFileSync(new URL('../../vendor/armillaryProtocolRust/fixtures.json', import.meta.url)),
  );
  const stage = fixtures.filter((fixture) => fixture.type.startsWith('StageSettings'));
  assert.equal(stage.length, 5);
  for (const fixture of stage) {
    if (fixture.valid) assert.doesNotThrow(() => validate(fixture.type, fixture.value), fixture.name);
    else assert.throws(() => validate(fixture.type, fixture.value), fixture.name);
  }
});
