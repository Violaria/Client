import test from 'node:test';
import assert from 'node:assert/strict';
import { lines, checkBytes, pixels, imageSize, preview, elements } from '../src/features/gateway/tensor.ts';
const spec = (Datatype, ...Shape) => ({ Name: 'x', Shape, Datatype });
test('BYTES lengths use UTF-8 bytes, including empty elements and CRLF', () => {
  const data = lines('猫\r\n\nz');
  assert.deepEqual([...new Uint8Array(data)], [3, 0, 0, 0, 231, 140, 171, 0, 0, 0, 0, 1, 0, 0, 0, 122]);
  assert.deepEqual(
    preview(spec('BYTES', 3), data).map((x) => x.value),
    ['猫', '', 'z'],
  );
  assert.throws(() => checkBytes(spec('BYTES', 3), data.slice(0, -1)));
  assert.throws(() => checkBytes(spec('BYTES', 2), data));
});
test('Image layout follows the model for batched and unbatched RGB and BGR input', () => {
  const rgba = new Uint8ClampedArray([255, 0, 0, 255, 0, 128, 255, 255]);
  assert.deepEqual([...new Uint8Array(pixels(spec('UINT8', 1, 1, 2, 3), rgba, 'raw', true))], [0, 0, 255, 255, 128, 0]);
  assert.deepEqual(
    [...new Float32Array(pixels(spec('FP32', 3, 1, 2), rgba, 'scale', false))],
    [1, 0, 0, Math.fround(128 / 255), 0, 1],
  );
  assert.equal(
    new Float32Array(pixels(spec('FP32', 1, 3, 1, 2), rgba, 'imageNet', false))[0],
    Math.fround((1 - 0.485) / 0.229),
  );
  assert.equal(
    new Float32Array(pixels(spec('FP32', 3, 1, 2), rgba, 'clip', true))[0],
    Math.fround(-0.40821073 / 0.27577711),
  );
  assert.equal(imageSize(spec('FP32', 2, 3, 224, 224)), undefined);
});
test('Raw bytes must match the shape and fit an artifact before inference', () => {
  assert.throws(() => elements(spec('FP32', 2147483647, 2147483647)));
  assert.throws(() => elements(spec('FP32', -1)));
  assert.equal(elements(spec('BOOL')), 1);
  assert.throws(() => checkBytes(spec('FP32', 3), new ArrayBuffer(11)));
});
test('Top five indices retain ties, half floats and 64-bit integer precision', () => {
  assert.deepEqual(
    preview(spec('FP32', 2, 4), new Float32Array([3, -1, 0, 4, 4, 8, 2, NaN]).buffer).map((x) => x.index),
    [5, 3, 4, 0, 6],
  );
  assert.deepEqual(preview(spec('BF16', 1), new Uint16Array([0x3f80]).buffer), [{ index: 0, value: '1' }]);
  assert.deepEqual(preview(spec('FP16', 2), new Uint16Array([0xc000, 0x3c00]).buffer), [
    { index: 1, value: '1' },
    { index: 0, value: '-2' },
  ]);
  assert.equal(
    preview(spec('UINT64', 2), new BigUint64Array([2n ** 63n, 2n ** 63n + 1n]).buffer)[0].value,
    '9223372036854775809',
  );
});
