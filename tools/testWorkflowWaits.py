#!/usr/bin/env python3
"""Exercise durable waits, restart and owned signals through both Hosts and three-language clients."""

import argparse, hashlib, http.server, json, os, re, signal, socket, sqlite3, subprocess, tempfile, threading, time, uuid, urllib.request
from pathlib import Path
import serverKey
from ptyTerminal import Screen

ROOT = Path(__file__).resolve().parents[1]
p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--binary', type=Path, default=ROOT / 'target/debug/armillary')
p.add_argument('--serverBinary', type=Path, required=True)
p.add_argument('--evidence', type=Path, required=True)
p.add_argument('--browser', action='store_true')
p.add_argument('--loop', action='store_true')
p.add_argument('--modelEndpoint')
p.add_argument('--model', default='fixture')
p.add_argument('--keyFile', type=Path)
a = p.parse_args()
a.evidence.mkdir(parents=True, exist_ok=True)


class Fixture(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        last = body['messages'][-1]
        delta = (
            {'content': 'Submitted.'}
            if last['role'] == 'tool'
            else {
                'tool_calls': [
                    {
                        'index': 0,
                        'id': uuid.uuid4().hex,
                        'type': 'function',
                        'function': {
                            'name': 'StartJob',
                            'arguments': json.dumps(
                                {'kind': 'escapement', 'input': {'workflow': 'main', 'input': {}}}
                            ),
                        },
                    }
                ]
            }
        )
        data = (
            'data: '
            + json.dumps(
                {
                    'choices': [
                        {'index': 0, 'delta': delta, 'finish_reason': 'tool_calls' if 'tool_calls' in delta else 'stop'}
                    ]
                }
            )
            + '\n\ndata: [DONE]\n\n'
        ).encode()
        try:
            self.send_response(200)
            self.send_header('Content-Type', 'text/event-stream')
            self.end_headers()
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError):
            pass


fixture = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Fixture)
threading.Thread(target=fixture.serve_forever, daemon=True).start()
endpoint = f'http://127.0.0.1:{fixture.server_port}'
reports = []


def node(name, kind, input, config):
    return {
        'id': name,
        'kind': kind,
        'input': input,
        'config': config,
        'dependsOn': [],
        'timeoutSeconds': 3600 if kind in ['wait', 'subflow', 'loop'] else 30,
        'maxAttempts': 1,
    }


def flow(name, nodes, output):
    return {
        'id': name,
        'revision': 1,
        'inputSchema': {'type': 'object'},
        'outputSchema': {},
        'nodes': nodes,
        'output': output,
        'maxConcurrent': 2,
        'timeoutSeconds': 3600,
    }


try:
    for mode in ['local', 'remote']:
        with tempfile.TemporaryDirectory(prefix='waits-', dir=a.evidence) as tmp:
            root = Path(tmp)
            work = root / 'work'
            work.mkdir()
            cfg = root / 'host.json'
            host = None
            log = None
            env = {
                **os.environ,
                'XDG_CONFIG_HOME': str(root / 'settings'),
                'XDG_STATE_HOME': str(root / 'state'),
                'TERM': 'xterm-256color',
            }
            config = {
                'dataDir': str(root / 'data'),
                'workspaces': {'work': str(work)},
                'secrets': {'brain': str(a.keyFile.resolve())} if a.keyFile else {},
                'workers': [],
                'jobs': {
                    'workflowDescription': 'Submit escapement using workflow alias and input. The entire pinned plan requires approval.',
                    'maxConcurrent': 1,
                    'maxActivePerSession': 4,
                    'descriptions': {
                        'StartJob': 'Submit a Job.',
                        'GetJob': 'Read a Job.',
                        'CancelJob': 'Cancel a Job.',
                    },
                },
            }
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

            def start_server():
                global host, log
                log = (a.evidence / 'server.log').open('a')
                if not token.exists():
                    serverKey.issue(a.serverBinary.resolve(), cfg, token)
                host = subprocess.Popen(
                    [str(a.serverBinary.resolve()), 'serve', '--config', str(cfg)], stdout=log, stderr=log
                )
                for _ in range(150):
                    assert host.poll() is None, 'Server stopped'
                    try:
                        request = urllib.request.Request(
                            url + '/api/v2/health',
                            headers={'Authorization': 'Bearer ' + token.read_text(), 'Armillary-Protocol': '2.0'},
                        )
                        with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(
                            request, timeout=1
                        ) as response:
                            assert json.load(response)['storageReady']
                            return
                    except Exception:
                        time.sleep(0.05)
                raise AssertionError('Readiness timeout')

            try:
                if mode == 'remote':
                    start_server()

                def cli(*args):
                    result = subprocess.run(
                        base + ['--json', *args], env=env, capture_output=True, text=True, timeout=240
                    )
                    assert result.returncode == 0, result.stdout + result.stderr
                    return json.loads(result.stdout)

                def publish(kind, value):
                    file = root / 'publish.json'
                    file.write_text(json.dumps(value))
                    return cli('config', 'publish', kind, '--file', str(file))

                instance = {
                    'id': 'brain',
                    'revision': 1,
                    'driver': 'vLLM',
                    'endpoint': a.modelEndpoint or endpoint,
                    'resourceGroup': 'brain',
                    'maxConcurrency': 1,
                    'parameters': {'contextMeter': 'utf8Estimate'},
                }
                if a.keyFile:
                    instance['secretRef'] = 'brain'
                publish('instances', instance)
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
                childOutput = {'$step': 'timer', 'pointer': ''}
                if a.loop:
                    childOutput = {'state': childOutput, 'done': False, 'result': childOutput}
                publish(
                    'workflows',
                    flow(
                        'child',
                        [
                            node('gate', 'wait', {}, {'signal': 'continue'}),
                            node('timer', 'wait', {'$step': 'gate', 'pointer': ''}, {'seconds': 1}),
                        ],
                        childOutput,
                    ),
                )
                publish(
                    'workflows',
                    flow(
                        'main',
                        [
                            node(
                                'child',
                                'loop' if a.loop else 'subflow',
                                {},
                                {
                                    'workflow': 'child',
                                    **({'maxIterations': 2, 'stateSchema': {'type': 'object'}} if a.loop else {}),
                                },
                            ),
                            node('parallel', 'value', {'parallel': 'committed'}, {}),
                        ],
                        {'$step': 'child', 'pointer': ''},
                    ),
                )
                publish(
                    'recipes',
                    {
                        'id': 'waits',
                        'revision': 1,
                        'modelBinding': {'id': 'brain', 'revision': 1},
                        'workflowBindings': {x: {'id': x, 'revision': 1} for x in ['main', 'child']},
                        'prompts': {'system': {'mode': 'none'}},
                        'permissions': {
                            'allowedTools': ['StartJob', 'GetJob', 'CancelJob'],
                            'requireApproval': ['StartJob'],
                        },
                        'budget': {'maxTurns': 6, 'maxOutputTokens': 8192, 'timeoutSeconds': 300},
                    },
                )

                def rows(sid, table):
                    assert table in ['runs', 'jobs', 'approvals', 'workflowWaits']
                    with sqlite3.connect('file:' + str(root / 'data/armillarium.sqlite3') + '?mode=ro', uri=True) as db:
                        db.row_factory = sqlite3.Row
                        return [
                            dict(r)
                            for r in db.execute(
                                'SELECT w.* FROM workflowWaits w JOIN jobs j ON j.id=w.jobId WHERE j.sessionId=? ORDER BY w.rowid'
                                if table == 'workflowWaits'
                                else f'SELECT * FROM {table} WHERE sessionId=? ORDER BY rowid',
                                (sid,),
                            )
                        ]

                for language in ['zh-Hans'] if a.modelEndpoint else ['en', 'zh-Hans', 'la']:
                    sid = cli('session', 'create', '--recipe', 'waits', '--workspace', 'work')['id']
                    before = cli('session', 'get', sid)['configSnapshot']
                    screen = Screen(base + ['--lang', language, 'session', 'open', sid], env)
                    try:
                        screen.until(lambda: sid.encode() in screen.output)
                        screen.drain(0.4)
                        screen.paste(
                            'Call StartJob exactly once with {"kind":"escapement","input":{"workflow":"main","input":{}}}. After acceptance acknowledge it; do not poll or retry.'
                        )
                        screen.drain(0.4)
                        screen.send(b'\x13')
                        screen.until(lambda: any(r['state'] == 'pending' for r in rows(sid, 'approvals')), timeout=180)
                        screen.drain(0.4)
                        screen.send(b'\x1b[17~')
                        screen.drain(0.4)
                        screen.send('a')
                        screen.until(
                            lambda: rows(sid, 'jobs') and rows(sid, 'jobs')[0]['state'] == 'waiting', timeout=180
                        )
                        jid = rows(sid, 'jobs')[0]['id']
                        screen.until(lambda: rows(sid, 'runs')[-1]['state'] == 'completed', timeout=90)
                        screen.send(b'\x1b')
                        screen.drain(0.3)
                        screen.paste('/job get ' + jid)
                        screen.drain(0.3)
                        screen.send(b'\x13')
                        screen.drain(0.8)
                        screen.resize(134, 54)
                        screen.drain(0.3)
                        screen.resize(135, 55)
                        screen.process.send_signal(signal.SIGWINCH)
                        label = {'en': 'Workflow waits', 'zh-Hans': '流程等待', 'la': 'Exspectationes cursus'}[language]
                        screen.until(
                            lambda: (
                                re.sub(r'\s', '', label)
                                in re.sub(
                                    r'\s',
                                    '',
                                    re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]', '', screen.output.decode(errors='replace')),
                                )
                            )
                        )
                        screen.finish()
                    finally:
                        (a.evidence / f'{mode}-{language}-park.ansi').write_bytes(screen.output)
                        screen.close()
                    if mode == 'remote':
                        host.terminate()
                        host.wait(timeout=15)
                        log.close()
                        start_server()
                    view = cli('job', 'get', sid, jid)
                    assert view['summary']['state'] == 'waiting'
                    firstPath = 'child/iterations/0/gate' if a.loop else 'child/gate'
                    assert view['workflowWaits'][0]['stepPath'] == firstPath
                    if a.loop:
                        cli('session', 'pause', sid)
                        parked = cli('job', 'get', sid, jid)
                        assert parked['workflowSteps'] == cli('job', 'get', sid, jid)['workflowSteps']
                        if language != 'en':
                            if language == 'zh-Hans':
                                cli('job', 'cancel', sid, jid)
                            else:
                                cli('session', 'close', sid)
                            cancelled = cli('job', 'get', sid, jid)
                            assert cancelled['summary']['state'] == 'cancelled', cancelled['summary']
                            assert all(w['state'] == 'cancelled' for w in cancelled['workflowWaits'])
                            request = {
                                'stepPath': firstPath,
                                'signal': 'continue',
                                'idempotencyKey': str(uuid.uuid4()),
                                'payload': None,
                            }
                            file = root / 'late-signal.json'
                            file.write_text(json.dumps(request))
                            rejected = subprocess.run(
                                base + ['--json', 'workflow', 'signal', sid, jid, '--file', str(file)],
                                env=env,
                                capture_output=True,
                            )
                            assert rejected.returncode != 0
                            reports.append(
                                {
                                    'mode': mode,
                                    'language': language,
                                    'loop': True,
                                    'pause': True,
                                    'cancel' if language == 'zh-Hans' else 'close': True,
                                    'lateSignalRejected': True,
                                    'passed': True,
                                }
                            )
                            print(mode, language, 'loop cancellation passed', flush=True)
                            continue
                        cli('session', 'resume', sid)
                        if cli('job', 'get', sid, jid)['summary']['state'] == 'interrupted':
                            cli('workflow', 'resume', sid, jid)
                    for iteration in range(2 if a.loop else 1):
                        stepPath = f'child/iterations/{iteration}/gate' if a.loop else 'child/gate'
                        request = {
                            'stepPath': stepPath,
                            'signal': 'continue',
                            'idempotencyKey': str(uuid.uuid4()),
                            'payload': {'answer': language, 'marker': 'armillary-wait-evidence'},
                        }
                        file = root / 'signal.json'
                        file.write_text(json.dumps(request))
                        screen = Screen(base + ['--lang', language, 'session', 'open', sid], env)
                        try:
                            screen.until(lambda: sid.encode() in screen.output)
                            screen.drain(0.4)
                            screen.until(
                                lambda: any(
                                    w['stepPath'] == stepPath and w['state'] == 'waiting'
                                    for w in rows(sid, 'workflowWaits')
                                ),
                                timeout=30,
                            )
                            screen.paste('/workflow signal ' + jid + ' ' + str(file))
                            screen.drain(0.4)
                            screen.send(b'\x13')
                            if a.loop and iteration == 0:
                                screen.until(
                                    lambda: any(
                                        w['stepPath'] == 'child/iterations/1/gate' and w['state'] == 'waiting'
                                        for w in rows(sid, 'workflowWaits')
                                    ),
                                    timeout=30,
                                )
                            else:
                                screen.until(
                                    lambda: rows(sid, 'jobs')[0]['state'] in ['completed', 'failed', 'interrupted'],
                                    timeout=30,
                                )
                                assert rows(sid, 'jobs')[0]['state'] == 'completed', rows(sid, 'jobs')
                            screen.finish()
                        finally:
                            (a.evidence / f'{mode}-{language}-wake-{iteration}.ansi').write_bytes(screen.output)
                            screen.close()
                    view = cli('job', 'get', sid, jid)
                    assert all(s['attempt'] == 1 and s['state'] == 'completed' for s in view['workflowSteps'])
                    assert all(w['state'] == 'completed' for w in view['workflowWaits'])
                    assert cli('workflow', 'signal', sid, jid, '--file', str(file))['state'] == 'completed'
                    ref = view['outcome']['artifacts'][0]
                    output = root / f'output-{language}.json'
                    cli('artifact', 'export', sid, ref['id'], '--file', str(output))
                    assert hashlib.sha256(output.read_bytes()).hexdigest() == ref['sha256']
                    result = json.loads(output.read_text())
                    assert (result['result'] if a.loop else result) == request['payload']
                    assert cli('session', 'get', sid)['configSnapshot'] == before
                    if a.loop:
                        assert result['status'] == 'exhausted' and len(view['workflowIterations']) == 2
                    reports.append(
                        {
                            'mode': mode,
                            'language': language,
                            'realModel': bool(a.modelEndpoint),
                            'passed': True,
                            'loop': a.loop,
                            'pauseResume': a.loop,
                            'persistedAcrossHostRestart': True,
                            'nestedSignalAndTimer': True,
                            'sameAttempt': True,
                            'cliIdempotentRetry': True,
                            'artifactVerified': True,
                            'terminalRestored': True,
                        }
                    )
                    print(mode, language, 'passed', flush=True)
                if a.browser and mode == 'remote':
                    subprocess.run(
                        ['node', str(ROOT / 'tools/testWorkflowWaitsBrowser.mjs')],
                        env={
                            **os.environ,
                            'CAP_TEST_URL': url,
                            'CAP_TEST_TOKEN': str(token),
                            'CAP_TEST_EVIDENCE': str(a.evidence),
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
(a.evidence / 'waits-acceptance.json').write_text(json.dumps(reports, ensure_ascii=False, indent=2) + '\n')
