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
    throw new Failure('Request.InvalidJson', 'Signal payload must be JSON');
  }
  const request = { StepPath: wait.StepPath, Signal: wait.Signal, IdempotencyKey: key, Payload: value };
  validate('WorkflowSignalRequest', request);
  return request as WorkflowSignalRequest;
}
export function signalResponse(value: unknown, request: WorkflowSignalRequest): WorkflowWait {
  validate('WorkflowWait', value);
  const wait = value as WorkflowWait;
  if (
    wait.Kind !== 'Signal' ||
    wait.StepPath !== request.StepPath ||
    wait.Signal !== request.Signal ||
    wait.IdempotencyKey !== request.IdempotencyKey
  )
    throw new Failure('Protocol.Identity', 'Signal response belongs to another wait');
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
      signalResponse(await api.request(route('SignalWorkflow', { SessionId: session, JobId: job }), request), request);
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
