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

const stored = { Version: 3, Without: ['Dragon'], MaxObjects: 2, EmptyPercent: 33 };

test('the page reckons the chances of every figure as the client does, for each sample of figures kept away', () => {
  assert.ok(cast.Samples.length >= 4);
  for (const sample of cast.Samples) {
    const away = new Set(sample.Without);
    for (const figure of cast.Figures) {
      const expected = sample.Chances[figure.Name];
      chances(cast, figure, away).forEach((value, hours) => {
        assert.ok(
          Math.abs(value - expected[hours]) < 1e-9,
          `${figure.Name} ${HOURS[hours]} without ${sample.Without.join(',')}: ${value} is not ${expected[hours]}`,
        );
      });
    }
    assert.deepEqual(witchChances(cast, away), sample.Witch);
  }
  const dragon = cast.Figures.find((figure) => figure.Name === 'Dragon');
  const whale = cast.Figures.find((figure) => figure.Name === 'Whale');
  assert.deepEqual(chances(cast, dragon, new Set(['Dragon'])), [0, 0, 0]);
  // The wonders that stay share the chance of the one kept away.
  assert.ok(chances(cast, whale, new Set(['Dragon']))[2] > chances(cast, whale, new Set())[2]);
});

test('every figure of the cast has drawings in known tones and words in three languages', () => {
  const pixels = new Set(cast.Tones.map((tone) => tone.Pixel));
  assert.equal(new Set(cast.Figures.map((figure) => figure.Name)).size, cast.Figures.length);
  for (const figure of cast.Figures) {
    assert.ok(figure.Frames.length > 0, figure.Name);
    for (const frame of figure.Frames) {
      assert.ok(frame.Rows.length > 0 && frame.Rows.every((row) => row.length === frame.Rows[0].length));
      for (const row of frame.Rows) for (const pixel of row) assert.ok(pixel === '.' || pixels.has(pixel));
      assert.equal(frame.Seconds > 0, figure.Frames.length > 1, figure.Name);
    }
  }
  for (const language of ['en', 'zh-Hans', 'la']) {
    const t = translator(language);
    const fallback = t('stageElementName', { Element: 'noFigureOfThisName' });
    const names = cast.Figures.map((figure) => t('stageElementName', { Element: figure.Name }));
    assert.equal(new Set(names).size, names.length, language);
    assert.ok(!names.includes(fallback), language);
    for (const figure of cast.Figures) {
      for (const text of [
        t('stagePlace', { Place: figure.Place }),
        t('stageMotion', { Motion: figure.Motion }),
        t('stageTime', { Time: figure.Time }),
        t('stageGroup', { Group: figure.Group }),
      ])
        assert.ok(text.length > 0);
    }
    assert.equal(new Set(HOURS.map((hours) => t('stageHours', { Hours: hours }))).size, 3);
    for (const key of ['stageTitle', 'stageReadOnly', 'stageUnsaved', 'stageDiscard', 'stageSkyChoice'])
      assert.notEqual(t(key), key);
    assert.match(t('stageConflict', { Version: '4' }), /4/);
    assert.match(t('stageSaved', { Version: '4' }), /4/);
  }
});

test('a light keeps its colour and another tone is dimmer before the night than before the day', () => {
  const light = cast.Tones.find((tone) => tone.Light);
  const plain = cast.Tones.find((tone) => !tone.Light && tone.Colour.some((part) => part > 120));
  assert.equal(toned(cast, light.Pixel, cast.Skies.Night), `rgb(${light.Colour.join(' ')})`);
  const sum = (text) => text.match(/\d+/g).reduce((all, part) => all + Number(part), 0);
  assert.ok(sum(toned(cast, plain.Pixel, cast.Skies.Night)) < sum(toned(cast, plain.Pixel, cast.Skies.Day)));
  assert.equal(toned(cast, '.', cast.Skies.Night), null);
});

test('a switch keeps the names in the order of the cast and the names this cast does not have', () => {
  const without = switched(cast, ['Phoenix', 'Whale'], 'Tree', false);
  assert.deepEqual(without, ['Tree', 'Whale', 'Phoenix']);
  assert.deepEqual(switched(cast, without, 'Whale', true), ['Tree', 'Phoenix']);
  assert.deepEqual(unknownNames(cast, without), ['Phoenix']);
  assert.ok(sameDraft(stored, { ...stored, Without: ['Dragon'] }));
  assert.ok(!sameDraft(stored, { ...stored, EmptyPercent: 34 }));
  assert.ok(!sameDraft(stored, { ...stored, Without: [] }));
});

test('the settings are read and written by the two operations of a Host that declares them', async () => {
  const calls = [];
  const api = {
    features: [],
    request: async (target, body) => {
      calls.push([target.method, target.path, body]);
      return target.method === 'GET' ? stored : { ...stored, Version: 4, Without: body.Without };
    },
  };
  await assert.rejects(settings(api), { code: 'Stage.Unsupported' });
  await assert.rejects(publish(api, 3, stored), { code: 'Stage.Unsupported' });
  assert.equal(calls.length, 0);
  api.features = ['StageSettings'];
  assert.deepEqual(await settings(api), stored);
  const result = await publish(api, 3, { Without: ['Owl'], MaxObjects: 2, EmptyPercent: 33 });
  assert.deepEqual(result, { stored: { ...stored, Version: 4, Without: ['Owl'] }, conflict: false });
  assert.deepEqual(calls, [
    ['GET', '/Api/V3/Stage', undefined],
    ['POST', '/Api/V3/Stage', { ExpectedVersion: 3, Without: ['Owl'], MaxObjects: 2, EmptyPercent: 33 }],
  ]);
  // A draft outside the ranges of the Protocol is not sent.
  await assert.rejects(publish(api, 4, { Without: [], MaxObjects: 3, EmptyPercent: 33 }), { code: 'Protocol.Invalid' });
  assert.equal(calls.length, 2);
});

test('after a conflict the page has the settings of the Host and other failures stay failures', async () => {
  const current = { Version: 7, Without: ['Whale'], MaxObjects: 1, EmptyPercent: 50 };
  const api = {
    features: ['StageSettings'],
    request: async (target) => {
      if (target.method === 'GET') return current;
      throw new Failure('Stage.Conflict', 'Stage settings changed since they were read', true);
    },
  };
  assert.deepEqual(await publish(api, 3, stored), { stored: current, conflict: true });
  api.request = async () => {
    throw new Failure('Auth.ScopeMissing', 'Scope missing', true);
  };
  await assert.rejects(publish(api, 3, stored), { code: 'Auth.ScopeMissing' });
});

test('the fixtures of the Protocol for the stage settings validate as the Protocol states', () => {
  const fixtures = JSON.parse(
    readFileSync(new URL('../../vendor/armillaryProtocolRust/fixtures.json', import.meta.url)),
  );
  const stage = fixtures.filter((fixture) => fixture.Type.startsWith('StageSettings'));
  assert.equal(stage.length, 5);
  for (const fixture of stage) {
    if (fixture.Valid) assert.doesNotThrow(() => validate(fixture.Type, fixture.Value), fixture.Name);
    else assert.throws(() => validate(fixture.Type, fixture.Value), fixture.Name);
  }
});
