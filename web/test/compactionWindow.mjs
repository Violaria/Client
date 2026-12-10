import test from 'node:test';
import assert from 'node:assert/strict';
import { parseWindow, tokenLabel } from '../src/features/conversation/compactionWindow.ts';

test('windows read as the CLI reads them', () => {
  assert.equal(parseWindow('600000'), 600_000);
  assert.equal(parseWindow('600k'), 600_000);
  assert.equal(parseWindow('1M'), 1_000_000);
  assert.equal(parseWindow(' 1.5m '), 1_500_000);
  assert.equal(parseWindow('200'), 200_000);
  assert.equal(parseWindow('50k'), undefined);
  assert.equal(parseWindow('99999'), undefined);
  assert.equal(parseWindow('auto'), undefined);
});

test('window labels match the CLI', () => {
  assert.equal(tokenLabel(400_000), '400K');
  assert.equal(tokenLabel(1_048_576), '1.05M');
  assert.equal(tokenLabel(262_144), '262.1K');
  assert.equal(tokenLabel(512), '512');
});
