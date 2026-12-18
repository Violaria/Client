/** Session-backed tensor trials use the standard artifact reader and gateway dispatch. */
import {
  ProtocolLimits,
  type TensorSpec,
  type TensorData,
  type TensorContract,
  type TensorOutput,
  type ArtifactRef,
} from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { Failure, validate, ownedBySession } from '../../protocol.ts';
import { route } from '../../routes.ts';
import type { Api } from '../../api.ts';
import type { Bound } from '../configuration/roster.ts';
import { checkBytes, picture, preview, lines, type Scale } from './tensor.ts';
import { trial } from './trialClient.ts';
export type Draft = {
  spec: TensorSpec;
  mode: string;
  file?: File | undefined;
  text: string;
  scale: Scale;
  bgr: boolean;
  crop: boolean;
};
async function prepare(drafts: Draft[], t: Translate) {
  let total = 0;
  const payloads = [];
  for (const d of drafts) {
    try {
      if (d.mode !== 'text' && (!d.file || d.file.size > ProtocolLimits.ArtifactBytes)) throw RangeError();
      const data =
        d.mode === 'text'
          ? lines(d.text)
          : d.mode === 'image'
            ? await picture(d.spec, d.file!, d.scale, d.bgr, d.crop)
            : await d.file!.arrayBuffer();
      checkBytes(d.spec, data);
      total += data.byteLength;
      if (total > ProtocolLimits.ArtifactBytes) throw RangeError();
      payloads.push({ spec: d.spec, data: new Blob([data]) });
    } catch {
      throw new Failure('Tensor.Input', t('tensorInvalid', { Name: d.spec.Name }), true);
    }
  }
  return payloads;
}

export async function infer(
  api: Api,
  SessionId: string,
  item: Bound,
  contract: TensorContract,
  drafts: Draft[],
  t: Translate,
) {
  const Inputs: TensorData[] = [];
  for (const { spec, data } of await prepare(drafts, t)) {
    const ref = (await api.request(route('ImportTensor', { SessionId }), data)) as ArtifactRef;
    validate('ArtifactRef', ref);
    if (!ownedBySession(ref, SessionId) || Number(ref.Size) !== data.size)
      throw new Failure('Artifact.Identity', t('tensorInvalid', { Name: spec.Name }));
    Inputs.push({ ...spec, ArtifactId: ref.Id });
  }
  const Input = { Inputs, Outputs: contract.Outputs.map((o) => o.Name) };
  const result = await trial(api, SessionId, item, Input);
  validate('TensorOutput', result.Data);
  const outputs = (result.Data as TensorOutput).Outputs;
  const rows = [];
  for (const spec of contract.Outputs) {
    const output = outputs.find((v) => v.Name === spec.Name);
    const ref = result.Artifacts.find((v) => v.Id === output?.ArtifactId);
    if (
      !ref ||
      !output ||
      output.Datatype !== spec.Datatype ||
      output.Shape.length !== spec.Shape.length ||
      spec.Shape.some((d, i) => d !== -1 && d !== output.Shape[i])
    )
      throw new Failure('Tensor.Response', t('tensorInvalid', { Name: spec.Name }));
    const blob = await api.artifact(SessionId, ref);
    rows.push({ spec: output, values: preview(output, await blob.arrayBuffer()) });
  }
  return rows;
}
