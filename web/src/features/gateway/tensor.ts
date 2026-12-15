import { ProtocolLimits, type TensorSpec } from '@armillary/protocol';

type Type = TensorSpec['Datatype'];
const widths: Record<Type, number> = {
  BOOL: 1,
  UINT8: 1,
  INT8: 1,
  UINT16: 2,
  INT16: 2,
  FP16: 2,
  BF16: 2,
  UINT32: 4,
  INT32: 4,
  FP32: 4,
  UINT64: 8,
  INT64: 8,
  FP64: 8,
  BYTES: 4,
};
export function elements({ Shape, Datatype }: TensorSpec) {
  if (Shape.some((n) => !Number.isInteger(n) || n < 0 || n > 2147483647)) throw RangeError();
  const n = Shape.reduce((n, d) => n * d, 1);
  if (!Number.isSafeInteger(n) || n * widths[Datatype] > ProtocolLimits.ArtifactBytes) throw RangeError();
  return n;
}

export function lines(text: string) {
  const encoder = new TextEncoder();
  const rows = text.split(/\r?\n/).map((row) => encoder.encode(row));
  const size = rows.reduce((n, row) => n + 4 + row.length, 0);
  if (size > ProtocolLimits.ArtifactBytes) throw RangeError();
  const data = new Uint8Array(size),
    view = new DataView(data.buffer);
  let offset = 0;
  for (const row of rows) {
    view.setUint32(offset, row.length, true);
    data.set(row, offset + 4);
    offset += 4 + row.length;
  }
  return data.buffer;
}

// The same bounds apply to raw files, generated input and downloaded results.
export function checkBytes(spec: TensorSpec, data: ArrayBuffer) {
  const count = elements(spec);
  if (spec.Datatype !== 'BYTES') {
    if (data.byteLength !== count * widths[spec.Datatype]) throw RangeError();
  } else {
    const view = new DataView(data);
    let pos = 0;
    for (let i = 0; i < count; i++) pos += 4 + view.getUint32(pos, true);
    if (pos !== data.byteLength) throw RangeError();
  }
  return count;
}

export function imageSize({ Datatype, Shape }: TensorSpec) {
  if (!['UINT8', 'FP32', 'FP64'].includes(Datatype)) return;
  const shape = Shape.length === 4 && Shape[0] === 1 ? Shape.slice(1) : Shape;
  if (shape.length !== 3 || shape.some((x) => x <= 0)) return;
  if (shape[0] === 3) return { height: shape[1]!, width: shape[2]!, planar: true };
  if (shape[2] === 3) return { height: shape[0]!, width: shape[1]!, planar: false };
}

const normalization = {
  imageNet: [
    [0.485, 0.456, 0.406],
    [0.229, 0.224, 0.225],
  ],
  clip: [
    [0.48145466, 0.4578275, 0.40821073],
    [0.26862954, 0.26130258, 0.27577711],
  ],
  scale: [
    [0, 0, 0],
    [1, 1, 1],
  ],
  raw: [
    [0, 0, 0],
    [1, 1, 1],
  ],
} as const;
export type Scale = keyof typeof normalization;
export function pixels(spec: TensorSpec, rgba: Uint8ClampedArray, scale: Scale, bgr: boolean) {
  const size = imageSize(spec),
    count = elements(spec);
  if (!size || rgba.length !== (count / 3) * 4) throw RangeError();
  const data = new DataView(new ArrayBuffer(count * widths[spec.Datatype]));
  const [mean, std] = normalization[scale];
  for (let p = 0; p < count / 3; p++)
    for (let c = 0; c < 3; c++) {
      const channel = bgr ? 2 - c : c;
      const raw = rgba[p * 4 + channel]!;
      const offset = size.planar ? c * (count / 3) + p : p * 3 + c;
      const v = scale === 'raw' ? raw : (raw / 255 - mean[channel]!) / std[channel]!;
      if (spec.Datatype === 'UINT8') data.setUint8(offset, raw);
      else if (spec.Datatype === 'FP64') data.setFloat64(offset * 8, v, true);
      else data.setFloat32(offset * 4, v, true);
    }
  return data.buffer;
}
export async function picture(spec: TensorSpec, file: File, scale: Scale, bgr: boolean, crop: boolean) {
  elements(spec);
  const { width, height } = imageSize(spec)!;
  const image = await createImageBitmap(file);
  try {
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext('2d')!;
    const factor = Math.max(width / image.width, height / image.height);
    const sw = crop ? width / factor : image.width,
      sh = crop ? height / factor : image.height;
    ctx.drawImage(image, (image.width - sw) / 2, (image.height - sh) / 2, sw, sh, 0, 0, width, height);
    return pixels(spec, ctx.getImageData(0, 0, width, height).data, scale, bgr);
  } finally {
    image.close();
  }
}

function reader(data: DataView, type: Type): (pos: number) => number | bigint {
  switch (type) {
    case 'BOOL':
    case 'UINT8':
      return (i) => data.getUint8(i);
    case 'INT8':
      return (i) => data.getInt8(i);
    case 'UINT16':
      return (i) => data.getUint16(i, true);
    case 'INT16':
      return (i) => data.getInt16(i, true);
    case 'UINT32':
      return (i) => data.getUint32(i, true);
    case 'INT32':
      return (i) => data.getInt32(i, true);
    case 'UINT64':
      return (i) => data.getBigUint64(i, true);
    case 'INT64':
      return (i) => data.getBigInt64(i, true);
    case 'FP32':
      return (i) => data.getFloat32(i, true);
    case 'FP64':
      return (i) => data.getFloat64(i, true);
    case 'BF16': {
      const scratch = new DataView(new ArrayBuffer(4));
      return (i) => {
        scratch.setUint16(0, data.getUint16(i, true));
        return scratch.getFloat32(0);
      };
    }
    case 'FP16':
      return (i) => {
        const x = data.getUint16(i, true),
          sign = x & 32768 ? -1 : 1,
          exp = (x >> 10) & 31,
          m = x & 1023;
        if (exp === 31) return m ? NaN : sign * Infinity;
        return sign * (exp ? (1 + m / 1024) * 2 ** (exp - 15) : m * 2 ** -24);
      };
    default:
      throw RangeError();
  }
}

// Keep at most five values, with row-major indices. Never sort the full output.
export function preview(spec: TensorSpec, buffer: ArrayBuffer) {
  const count = checkBytes(spec, buffer),
    data = new DataView(buffer),
    type = spec.Datatype;
  if (type === 'BYTES') {
    const decoder = new TextDecoder();
    let pos = 0;
    return Array.from({ length: Math.min(count, 5) }, (_, index) => {
      const size = data.getUint32(pos, true);
      const value = decoder.decode(new Uint8Array(buffer, pos + 4, Math.min(size, 256))) + (size > 256 ? '…' : '');
      pos += 4 + size;
      return { index, value };
    });
  }
  const read = reader(data, type);
  const best: { index: number; value: number | bigint }[] = [];
  for (let index = 0; index < count; index++) {
    const value = read(index * widths[type]);
    if (Number.isNaN(value) || (best.length === 5 && best[4]!.value >= value)) continue;
    let at = best.length;
    while (at > 0 && best[at - 1]!.value < value) at--;
    best.splice(at, 0, { index, value });
    if (best.length > 5) best.pop();
  }
  return best.map(({ index, value }) => ({ index, value: String(value) }));
}
