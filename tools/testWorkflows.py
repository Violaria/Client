#!/usr/bin/env python3
"""Escapement DAG approval, pinned steps and result artifacts through both Hosts."""

import argparse, re, hashlib, http.server, json, os, signal, socket, sqlite3, subprocess, tempfile, threading, time, uuid, urllib.request
from pathlib import Path
import serverKey
from ptyTerminal import Screen

ROOT = Path(__file__).resolve().parents[1]
p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--binary', type=Path, default=ROOT / 'target/debug/armillary')
p.add_argument('--serverBinary', type=Path, required=True)
p.add_argument('--evidence', type=Path, required=True)
p.add_argument('--browser', action='store_true')
p.add_argument('--languages', nargs='+', choices=['en', 'zh-Hans', 'la'])
p.add_argument('--composition', action='store_true')
p.add_argument('--realServices', action='store_true')
p.add_argument('--modelEndpoint')
p.add_argument('--model', default='fixture')
p.add_argument('--keyFile', type=Path)
a = p.parse_args()
a.evidence.mkdir(parents=True, exist_ok=True)
attempts = {}


class Fixture(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        if self.path.endswith('/chat/completions'):
            last = body['messages'][-1]
            task = json.loads(last['content']) if last['role'] == 'user' else None
            delta = (
                {'content': 'Result accepted.'}
                if task is None
                else {
                    'tool_calls': [
                        {
                            'index': 0,
                            'id': uuid.uuid4().hex,
                            'type': 'function',
                            'function': {'name': task['tool'], 'arguments': json.dumps(task['arguments'])},
                        }
                    ]
                }
            )
            data = (
                'data: '
                + json.dumps(
                    {
                        'choices': [
                            {'index': 0, 'delta': delta, 'finish_reason': 'stop' if task is None else 'tool_calls'}
                        ]
                    }
                )
                + '\n\ndata: [DONE]\n\n'
            ).encode()
            mime = 'text/event-stream'
        else:
            texts = body.get('input', [])
            if texts and texts[0].startswith('retry/'):
                key = texts[0]
                attempts[key] = attempts.get(key, 0) + 1
                if attempts[key] == 1:
                    self.send_response(400)
                    self.end_headers()
                    self.wfile.write(b'{"error":"transient fixture failure"}')
                    return
            if self.path.endswith('/embeddings'):
                result = {
                    'model': body['model'],
                    'data': [{'index': i, 'embedding': [1.0, float(i)]} for i, _ in enumerate(body['input'])],
                }
            elif self.path.endswith('/api/embed'):
                result = {'model': body['model'], 'embeddings': [[1.0, float(i)] for i, _ in enumerate(body['input'])]}
            else:
                result = {'results': [{'index': i, 'relevance_score': float(-i)} for i in range(body['top_n'])]}
            data = json.dumps(result).encode()
            mime = 'application/json'
        try:
            self.send_response(200)
            self.send_header('Content-Type', mime)
            self.end_headers()
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError):
            pass


fixture = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Fixture)
threading.Thread(target=fixture.serve_forever, daemon=True).start()
endpoint = f'http://127.0.0.1:{fixture.server_port}'
reports = []
try:
    for mode in ['local', 'remote']:
        with tempfile.TemporaryDirectory(prefix='workflows-', dir=a.evidence) as tmp:
            root = Path(tmp)
            work = root / 'work'
            work.mkdir()
            env = {
                **os.environ,
                'XDG_CONFIG_HOME': str(root / 'settings'),
                'XDG_STATE_HOME': str(root / 'state'),
                'TERM': 'xterm-256color',
            }
            cfg = root / 'host.json'
            host = None
            log = None
            config = {
                'dataDir': str(root / 'data'),
                'workspaces': {'work': str(work)},
                'secrets': {'brain': str(a.keyFile.resolve())} if a.keyFile else {},
                'workers': [],
                'capabilityDescription': 'Invoke a configured capability once using binding alias and typed input. Full output is an artifact; do not copy vectors into text.',
                'jobs': {
                    'workflowDescription': 'Submit escapement with input containing workflow alias and input. Acceptance is not completion; the complete pinned plan requires approval.',
                    'capabilityDescription': 'Submit a capability job with input containing binding and input. The fixed plan requires approval. Acceptance is not completion.',
                    'maxConcurrent': 2,
                    'maxActivePerSession': 4,
                    'descriptions': {
                        'StartJob': 'Submit an approved capability job with input containing binding and input. Acceptance is separate from completion.',
                        'GetJob': 'Get a job by jobId.',
                        'CancelJob': 'Cancel a job by jobId.',
                    },
                },
            }
            try:
                if mode == 'local':
                    base = [str(a.binary.resolve()), '--local', str(cfg)]
                else:
                    with socket.socket() as sock:
                        sock.bind(('127.0.0.1', 0))
                        port = sock.getsockname()[1]
                    token = root / 'token'
                    url = f'http://127.0.0.1:{port}'
                    config.update(
                        bind=f'127.0.0.1:{port}',
                        browserKeyFile=str(root / 'browser.key'),
                        allowLan=False,
                        allowedOrigins=[],
                        webDirectory=str(ROOT / 'dist/web'),
                    )
                    base = [str(a.binary.resolve()), '--server', url, '--keyFile', str(token)]
                cfg.write_text(json.dumps(config))
                cfg.chmod(0o600)
                if mode == 'remote':
                    log = (a.evidence / 'server.log').open('w')
                    serverKey.issue(a.serverBinary.resolve(), cfg, token)
                    host = subprocess.Popen(
                        [str(a.serverBinary.resolve()), 'serve', '--config', str(cfg)], stdout=log, stderr=log
                    )
                    for _ in range(150):
                        if host.poll() is not None:
                            raise AssertionError('Server stopped')
                        try:
                            with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(
                                urllib.request.Request(
                                    url + '/api/v2/health',
                                    headers={
                                        'Authorization': 'Bearer ' + token.read_text(),
                                        'Armillary-Protocol': '2.0',
                                    },
                                ),
                                timeout=1,
                            ) as response:
                                assert json.load(response)['storageReady']
                                break
                        except Exception:
                            time.sleep(0.05)
                    else:
                        raise AssertionError('Readiness timeout')

                def cli(*args):
                    r = subprocess.run(
                        base + ['--json'] + list(args), env=env, capture_output=True, text=True, timeout=30
                    )
                    assert r.returncode == 0, r.stdout + r.stderr
                    return json.loads(r.stdout)

                def publish(kind, body):
                    path = root / 'publish.json'
                    path.write_text(json.dumps(body))
                    cli('config', 'publish', kind, '--file', str(path))

                chat = {
                    'id': 'brain',
                    'revision': 1,
                    'driver': 'vLLM',
                    'endpoint': a.modelEndpoint or endpoint,
                    'resourceGroup': 'chat',
                    'maxConcurrency': 1,
                    'parameters': {'contextMeter': 'utf8Estimate'},
                }
                if a.keyFile:
                    chat['secretRef'] = 'brain'
                publish('instances', chat)
                publish(
                    'bindings',
                    {
                        'id': 'brain',
                        'revision': 1,
                        'instance': {'id': 'brain', 'revision': 1},
                        'providerModel': a.model,
                        'contextTokens': 65536,
                        'maxOutputTokens': 2048,
                        'capabilities': ['chat'],
                        'parameters': {},
                        'recipe': {'version': '1', 'profile': 'agent'},
                    },
                )
                for definition in json.loads((ROOT / 'fixtures/capabilities.json').read_text()):
                    publish('capabilities', definition)
                for alias, driver, capability, port, model in [
                    ('embed', 'openaiEmbeddings', 'text.embedding', 8180, 'bge-m3'),
                    ('rerank', 'cohereRerank', 'text.rerank', 8104, 'llama-nemotron-rerank-1b-v2'),
                    ('ollama', 'ollamaEmbed', 'text.embedding', 11434, 'bge-m3:latest'),
                ]:
                    publish(
                        'instances',
                        {
                            'id': alias,
                            'revision': 1,
                            'driver': driver,
                            'endpoint': f'http://127.0.0.1:{port}' if a.realServices else endpoint,
                            'resourceGroup': alias,
                            'maxConcurrency': 1,
                            'parameters': {'numGpu': 0, 'keepAliveSeconds': 0} if alias == 'ollama' else {},
                        },
                    )
                    publish(
                        'capabilityBindings',
                        {
                            'id': alias,
                            'revision': 1,
                            'capability': {'id': capability, 'revision': 1},
                            'instance': {'id': alias, 'revision': 1},
                            'model': model,
                            'parameters': {},
                            'timeoutSeconds': 120,
                            'maxOutputBytes': 1048576,
                        },
                    )

                def node(name, kind, input, config=None, depends=None, when=None):
                    n = {
                        'id': name,
                        'kind': kind,
                        'config': config or {},
                        'input': input,
                        'dependsOn': depends or [],
                        'timeoutSeconds': 120,
                        'maxAttempts': 2,
                    }
                    if when is not None:
                        n['when'] = when
                    return n

                nodes = [
                    node('prepare', 'value', {'$input': ''}),
                    node(
                        'embed',
                        'capability',
                        {'texts': {'$step': 'prepare', 'pointer': '/texts'}},
                        {'binding': 'embed'},
                    ),
                    node(
                        'rank',
                        'capability',
                        {
                            'query': 'What regulates a mechanical clock?',
                            'documents': ['An escapement releases energy in intervals.', 'A bowl of apples.'],
                            'topN': 2,
                        },
                        {'binding': 'rerank'},
                        ['prepare'],
                    ),
                    node('cpu', 'capability', {'texts': ['armillary sphere']}, {'binding': 'ollama'}, ['prepare']),
                    node('unused', 'value', 'skipped', when=False),
                    node(
                        'join',
                        'value',
                        {alias: {'$step': alias, 'pointer': '/output'} for alias in ['embed', 'rank', 'cpu']},
                    ),
                ]
                workflow = {
                    'id': 'clock',
                    'revision': 1,
                    'inputSchema': {
                        'type': 'object',
                        'properties': {'texts': {'type': 'array', 'items': {'type': 'string'}, 'minItems': 1}},
                        'required': ['texts'],
                        'additionalProperties': False,
                    },
                    'outputSchema': {'type': 'object'},
                    'nodes': nodes,
                    'output': {'$step': 'join', 'pointer': ''},
                    'maxConcurrent': 3,
                    'timeoutSeconds': 300,
                }
                publish('workflows', workflow)
                publish(
                    'instances',
                    {
                        'id': 'fault',
                        'revision': 1,
                        'driver': 'openaiEmbeddings',
                        'endpoint': endpoint,
                        'resourceGroup': 'fault',
                        'maxConcurrency': 1,
                        'parameters': {},
                    },
                )
                publish(
                    'capabilityBindings',
                    {
                        'id': 'fault',
                        'revision': 1,
                        'capability': {'id': 'text.embedding', 'revision': 1},
                        'instance': {'id': 'fault', 'revision': 1},
                        'model': 'fixture',
                        'parameters': {},
                        'timeoutSeconds': 30,
                        'maxOutputBytes': 1048576,
                    },
                )
                recovery = {
                    **workflow,
                    'id': 'recovery',
                    'nodes': [
                        node('saved', 'value', {'$input': ''}),
                        node('retry', 'capability', {'$step': 'saved', 'pointer': ''}, {'binding': 'fault'}),
                    ],
                    'output': {'$step': 'retry', 'pointer': ''},
                }
                publish('workflows', recovery)
                if a.composition:
                    child = workflow
                    middle = {
                        **workflow,
                        'id': 'nested',
                        'nodes': [node('child', 'subflow', {'$input': ''}, {'workflow': 'clock'})],
                        'output': {'$step': 'child', 'pointer': ''},
                        'maxConcurrent': 1,
                    }
                    publish('workflows', middle)
                    workflow = {
                        **workflow,
                        'id': 'batch',
                        'inputSchema': {'type': 'array'},
                        'outputSchema': {'type': 'array'},
                        'nodes': [node('items', 'foreach', {'$input': ''}, {'workflow': 'nested', 'maxItems': 2})],
                        'output': {'$step': 'items', 'pointer': ''},
                        'maxConcurrent': 1,
                    }
                    publish('workflows', workflow)
                    recovery_batch = {
                        **workflow,
                        'id': 'recovery_batch',
                        'nodes': [node('items', 'foreach', {'$input': ''}, {'workflow': 'recovery', 'maxItems': 2})],
                    }
                    publish('workflows', recovery_batch)
                manifests = cli('workflow', 'nodes')['items']
                assert {'value', 'capability', 'subflow', 'foreach'} <= {m['kind'] for m in manifests}
                assert all(m['configSchema'] is not None and m['implementationDigest'] for m in manifests)
                publish(
                    'recipes',
                    {
                        'id': 'workflows',
                        'revision': 1,
                        'modelBinding': {'id': 'brain', 'revision': 1},
                        'capabilityBindings': {
                            x: {'id': x, 'revision': 1} for x in ['embed', 'rerank', 'ollama', 'fault']
                        },
                        'workflowBindings': {
                            'clock': {'id': 'clock', 'revision': 1},
                            'recovery': {'id': 'recovery', 'revision': 1},
                            **(
                                {name: {'id': name, 'revision': 1} for name in ['nested', 'batch', 'recovery_batch']}
                                if a.composition
                                else {}
                            ),
                        },
                        'prompts': {'system': {'mode': 'none'}},
                        'permissions': {
                            'allowedTools': ['CallCapability', 'StartJob', 'GetJob', 'CancelJob'],
                            'requireApproval': ['StartJob'],
                        },
                        'budget': {'maxTurns': 6, 'maxOutputTokens': 8192, 'timeoutSeconds': 300},
                    },
                )

                def rows(sid, table):
                    assert table in ['runs', 'jobs', 'approvals']
                    with sqlite3.connect('file:' + str(root / 'data/armillarium.sqlite3') + '?mode=ro', uri=True) as db:
                        db.row_factory = sqlite3.Row
                        return [
                            dict(r)
                            for r in db.execute(f'select * from {table} where sessionId=? order by rowid', (sid,))
                        ]

                for language in a.languages or (['zh-Hans'] if a.modelEndpoint else ['en', 'zh-Hans', 'la']):
                    sid = cli('session', 'create', '--recipe', 'workflows', '--workspace', 'work')['id']
                    before = cli('session', 'get', sid)['configSnapshot']
                    draft = json.loads(
                        (ROOT / 'vendor/armillaryRuntime/fixtures/workflows/conditionalDelivery.json').read_text()
                    )
                    check_file = root / 'check.json'
                    check_file.write_text(json.dumps({'sessionId': sid, 'definition': draft}))
                    ports = cli('workflow', 'check', '--file', str(check_file))['nodes']
                    assert ports['deliver']['inputSchema'] == {'type': 'string'}
                    assert ports['approval']['outputSchema'] == {'type': 'boolean'}
                    assert cli('session', 'get', sid)['configSnapshot'] == before

                    terminal = Screen(base + ['--lang', language, 'session', 'open', sid], env)
                    arguments = {
                        'kind': 'escapement',
                        'input': {
                            'workflow': 'clock',
                            'input': {'texts': ['mechanical escapement 星', 'armillary sphere']},
                        },
                    }
                    if a.composition:
                        arguments['input'] = {
                            'workflow': 'batch',
                            'input': [arguments['input']['input'], {'texts': ['second collection item']}],
                        }
                    try:
                        terminal.until(lambda: sid.encode() in terminal.output)
                        terminal.drain(0.5)
                        prompt = (
                            json.dumps({'tool': 'StartJob', 'arguments': arguments})
                            if not a.modelEndpoint
                            else 'Call StartJob exactly once with these exact arguments: '
                            + json.dumps(arguments)
                            + '. After acceptance briefly acknowledge it. Do not retry or poll.'
                        )
                        terminal.paste(prompt)
                        terminal.drain(0.5)
                        terminal.send(b'\x13')
                        terminal.until(
                            lambda: any(r['state'] == 'pending' for r in rows(sid, 'approvals')), timeout=180
                        )
                        pending = next(r for r in rows(sid, 'approvals') if r['state'] == 'pending')
                        approval = json.loads(pending['body'])
                        assert approval['arguments'] == arguments, approval
                        assert approval['preview']['job']['prepared']['definition'] == workflow
                        terminal.drain(0.5)
                        terminal.send(b'\x1b[17~')
                        terminal.drain(0.5)
                        terminal.send('a')
                        terminal.until(
                            lambda: (
                                rows(sid, 'jobs')
                                and rows(sid, 'jobs')[0]['state'] in ['completed', 'failed', 'cancelled', 'interrupted']
                            ),
                            timeout=240,
                        )
                        assert rows(sid, 'jobs')[0]['state'] == 'completed', rows(sid, 'jobs')[0]
                        terminal.until(lambda: rows(sid, 'runs')[-1]['state'] == 'completed', timeout=90)
                        terminal.send(b'\x1b')
                        terminal.drain(0.3)
                        terminal.paste('/job get ' + rows(sid, 'jobs')[0]['id'])
                        terminal.drain(0.3)
                        terminal.send(b'\x13')
                        terminal.drain(0.8)
                        terminal.resize(135, 55)
                        terminal.process.send_signal(signal.SIGWINCH)
                        label = {'en': 'Workflow steps', 'zh-Hans': '流程步骤', 'la': 'Gradūs ordinis operum'}[language]
                        terminal.until(
                            lambda: (
                                re.sub(r'\s', '', label)
                                in re.sub(
                                    r'\s',
                                    '',
                                    re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]', '', terminal.output.decode(errors='replace')),
                                )
                            )
                        )
                        terminal.send(b'\x1b')
                        terminal.finish()
                    finally:
                        (a.evidence / f'{mode}-{language}.ansi').write_bytes(terminal.output)
                        terminal.close()
                    job = cli('job', 'get', sid, rows(sid, 'jobs')[0]['id'])
                    assert len(job['workflowSteps']) == (15 if a.composition else 6)
                    assert all(
                        s['state'] == ('skipped' if s['nodeId'] == 'unused' else 'completed')
                        for s in job['workflowSteps']
                    )
                    if a.composition:
                        assert {s.get('stepPath', s['nodeId']) for s in job['workflowSteps']} == {'items'} | {
                            f'items/{i}/child' for i in range(2)
                        } | {f'items/{i}/child/{n["id"]}' for i in range(2) for n in nodes}
                    assert all(s['attempt'] == 1 for s in job['workflowSteps'])
                    assert cli('session', 'get', sid)['configSnapshot'] == before
                    ref = job['outcome']['artifacts'][0]
                    path = root / f'{language}-result.json'
                    cli('artifact', 'export', sid, ref['id'], '--file', str(path))
                    assert hashlib.sha256(path.read_bytes()).hexdigest() == ref['sha256']
                    result = json.loads(path.read_bytes())
                    results = result if a.composition else [result]
                    assert len(results) == (2 if a.composition else 1)
                    assert all(set(r) == {'embed', 'rank', 'cpu'} for r in results)
                    for name, ref in [(f'{i}-{k}', v) for i, r in enumerate(results) for k, v in r.items()]:
                        path = root / f'{language}-{name}.json'
                        cli('artifact', 'export', sid, ref['id'], '--file', str(path))
                        assert hashlib.sha256(path.read_bytes()).hexdigest() == ref['sha256']
                        value = json.loads(path.read_bytes())
                        assert ref['owner'] == {'kind': 'session', 'id': sid}
                        if name.endswith('-rank'):
                            assert value['rankings'][0]['index'] == 0
                        else:
                            assert value['dimensions'] == (1024 if a.realServices else 2)
                    reports.append(
                        {
                            'mode': mode,
                            'language': language,
                            'passed': True,
                            'realServices': a.realServices,
                            'brain': a.model,
                            'approvalPinned': True,
                            'steps': len(job['workflowSteps']),
                            'composition': a.composition,
                            'nodeDiscovery': True,
                            'conditionSkipped': True,
                            'artifactsVerified': (7 if a.composition else 4),
                            'oldSnapshotUnchanged': True,
                            'terminalRestored': True,
                        }
                    )
                    print(mode, language, 'passed', flush=True)
                    if language == ('zh-Hans' if a.modelEndpoint else 'en'):
                        recovery_sid = cli('session', 'create', '--recipe', 'workflows', '--workspace', 'work')['id']
                        terminal = Screen(base + ['--lang', language, 'session', 'open', recovery_sid], env)
                        args = {
                            'kind': 'escapement',
                            'input': {'workflow': 'recovery', 'input': {'texts': ['retry/' + uuid.uuid4().hex]}},
                        }
                        if a.composition:
                            args['input'] = {
                                'workflow': 'recovery_batch',
                                'input': [{'texts': ['first/' + uuid.uuid4().hex]}, args['input']['input']],
                            }
                        try:
                            terminal.until(lambda: recovery_sid.encode() in terminal.output)
                            terminal.drain(0.4)
                            prompt = (
                                json.dumps({'tool': 'StartJob', 'arguments': args})
                                if not a.modelEndpoint
                                else 'Call StartJob exactly once with these exact arguments: '
                                + json.dumps(args)
                                + '. After acceptance acknowledge it. Do not retry or poll.'
                            )
                            terminal.paste(prompt)
                            terminal.drain(0.4)
                            terminal.send(b'\x13')
                            terminal.until(
                                lambda: any(r['state'] == 'pending' for r in rows(recovery_sid, 'approvals')),
                                timeout=180,
                            )
                            terminal.drain(0.5)
                            terminal.send(b'\x1b[17~')
                            terminal.drain(0.5)
                            terminal.send('a')
                            terminal.until(
                                lambda: (
                                    rows(recovery_sid, 'jobs') and rows(recovery_sid, 'jobs')[0]['state'] == 'failed'
                                ),
                                timeout=180,
                            )
                            terminal.until(lambda: rows(recovery_sid, 'runs')[-1]['state'] == 'completed', timeout=90)
                            terminal.finish()
                        finally:
                            terminal.close()
                        recovery_job = rows(recovery_sid, 'jobs')[0]['id']
                        old_job = cli('job', 'get', recovery_sid, recovery_job)
                        old_snapshot = cli('session', 'get', recovery_sid)['configSnapshot']
                        # The gateway retains the original dispatched call; a new workflow attempt
                        # cannot replace its ownership fence or silently resend a permanent failure.
                        resumed = cli('workflow', 'resume', recovery_sid, recovery_job)
                        for _ in range(100):
                            recovered = cli('job', 'get', recovery_sid, recovery_job)
                            if recovered['summary']['state'] == 'failed':
                                break
                            assert recovered['summary']['state'] in ['queued', 'running'], recovered
                            time.sleep(0.05)
                        else:
                            raise AssertionError('Unsafe capability replay was not rejected')
                        if a.composition:
                            assert [
                                r['attempt'] for r in recovered['workflowSteps'] if r.get('stepPath') == 'items/0/retry'
                            ] == [1]
                            assert [
                                r['attempt'] for r in recovered['workflowSteps'] if r.get('stepPath') == 'items/1/saved'
                            ] == [1]
                            assert [
                                r['state'] for r in recovered['workflowSteps'] if r.get('stepPath') == 'items/1/retry'
                            ] == ['failed', 'failed']
                        else:
                            assert [r['attempt'] for r in recovered['workflowSteps'] if r['nodeId'] == 'saved'] == [1]
                            assert [r['state'] for r in recovered['workflowSteps'] if r['nodeId'] == 'retry'] == [
                                'failed',
                                'failed',
                            ]
                        assert any(
                            step.get('error', {}).get('code') == 'gateway.reconcileRequired'
                            for step in recovered['workflowSteps']
                        )
                        assert all(count == 1 for count in attempts.values())
                        reports[-1]['capabilityReplayRejected'] = True
                        reports[-1]['completedChildrenPreserved'] = True
                        assert recovered['preview'] == old_job['preview']
                        assert cli('session', 'get', recovery_sid)['configSnapshot'] == old_snapshot
                    if a.browser and mode == 'remote' and language == 'la':
                        subprocess.run(
                            ['node', str(ROOT / 'tools/testWorkflowsBrowser.mjs')],
                            env={
                                **os.environ,
                                'CAP_TEST_URL': url,
                                'CAP_TEST_TOKEN': str(token),
                                'CAP_TEST_SESSION': sid,
                                'CAP_TEST_EVIDENCE': str(a.evidence),
                                'FLOW_TEST_JOB': job['summary']['id'],
                                'FLOW_TEST_COMPOSITION': '1' if a.composition else '0',
                            },
                            check=True,
                        )
            finally:
                if host:
                    host.terminate()
                    host.wait(timeout=15)
                    log.close()
finally:
    fixture.shutdown()
    fixture.server_close()
(a.evidence / 'workflows-acceptance.json').write_text(json.dumps(reports, ensure_ascii=False, indent=2) + '\n')
