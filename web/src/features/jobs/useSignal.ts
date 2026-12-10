import { randomId } from '../../id.ts';
import { useRef, useState } from 'react';
import type { WorkflowWait, WorkflowSignalRequest } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, validate } from '../../protocol.ts';
export function signalRequest(wait: WorkflowWait, key: string, payload: string): WorkflowSignalRequest {
  let value: unknown;
  try {
    value = JSON.parse(payload);
  } catch {
    throw new Failure('request.invalidJson', 'Signal payload must be JSON');
  }
  const request = { stepPath: wait.stepPath, signal: wait.signal, idempotencyKey: key, payload: value };
  validate('WorkflowSignalRequest', request);
  return request as WorkflowSignalRequest;
}
export function signalResponse(value: unknown, request: WorkflowSignalRequest): WorkflowWait {
  validate('WorkflowWait', value);
  const wait = value as WorkflowWait;
  if (
    wait.kind !== 'signal' ||
    wait.stepPath !== request.stepPath ||
    wait.signal !== request.signal ||
    wait.idempotencyKey !== request.idempotencyKey
  )
    throw new Failure('protocol.identity', 'Signal response belongs to another wait');
  return wait;
}
export function useSignal(
  api: Api,
  session: string,
  job: string,
  wait: WorkflowWait,
  refresh: () => void,
  report: (error: unknown) => void,
) {
  const [key, setKey] = useState<string>(() => randomId()),
    [payload, setPayload] = useState('{}'),
    [busy, setBusy] = useState(false);
  const inFlight = useRef(false);
  async function send() {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(true);
    try {
      const request = signalRequest(wait, key, payload);
      signalResponse(await api.request(route('signalWorkflow', { sessionId: session, jobId: job }), request), request);
      refresh();
    } catch (error) {
      report(error);
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
  }
  return { key, setKey, payload, setPayload, busy, send };
}
