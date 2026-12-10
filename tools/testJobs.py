#!/usr/bin/env python3
"""Background job acceptance through both Hosts, the real terminal and optional browser."""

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
p.add_argument('--browserOnly', action='store_true')
p.add_argument('--modelEndpoint')
p.add_argument('--model', default='fixture')
p.add_argument('--keyFile', type=Path)
a = p.parse_args()
a.evidence.mkdir(parents=True, exist_ok=True)


def script(task):
    return (
        "printf 'start 星月\\n'; printf 'once' >> "
        + task['path']
        + '; sleep '
        + str(task['delay'])
        + "; printf 'end ē\\n'"
    )


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        messages = body['messages']
        index = max(i for i, m in enumerate(messages) if m['role'] == 'user')
        task = json.loads(messages[index]['content'])
        results = [m for m in messages[index + 1 :] if m['role'] == 'tool']
        if results:
            delta = {'content': 'Job accepted; follow its status separately.'}
        else:
            delta = {
                'tool_calls': [
                    {
                        'index': 0,
                        'id': 'job-' + uuid.uuid4().hex,
                        'type': 'function',
                        'function': {
                            'name': 'StartJob',
                            'arguments': json.dumps(
                                {'kind': 'command', 'input': {'program': 'bash', 'arguments': ['-c', script(task)]}},
                                ensure_ascii=False,
                            ),
                        },
                    }
                ]
            }
        stream = (
            'data: '
            + json.dumps(
                {'choices': [{'index': 0, 'delta': delta, 'finish_reason': 'stop' if results else 'tool_calls'}]}
            )
            + '\n\ndata: [DONE]\n\n'
        )
        try:
            self.send_response(200)
            self.send_header('Content-Type', 'text/event-stream')
            self.end_headers()
            self.wfile.write(stream.encode())
        except (BrokenPipeError, ConnectionResetError):
            pass


def executable(path):
    return {'path': path, 'sha256': hashlib.sha256(Path(path).read_bytes()).hexdigest()}


model = None
if a.modelEndpoint:
    endpoint = a.modelEndpoint
else:
    model = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Model)
    threading.Thread(target=model.serve_forever, daemon=True).start()
    endpoint = f'http://127.0.0.1:{model.server_port}'
reports = []
try:
    for mode in ['local', 'remote']:
        with tempfile.TemporaryDirectory(prefix='jobs-', dir=a.evidence) as temp:
            root = Path(temp)
            work = root / 'work'
            work.mkdir()
            env = {
                **os.environ,
                'XDG_CONFIG_HOME': str(root / 'settings'),
                'XDG_STATE_HOME': str(root / 'state'),
                'TERM': 'xterm-256color',
            }
            cfg = root / 'host.json'
            config = {
                'dataDir': str(root / 'data'),
                'workspaces': {'work': str(work)},
                'secrets': {'model': str(a.keyFile.resolve())} if a.keyFile else {},
                'workers': [],
                'readDescription': 'Read relative workspace text.',
                'toolDescriptions': {},
                'execution': {
                    'driver': 'bubblewrap',
                    'launcher': executable('/usr/bin/bwrap'),
                    'programs': {'bash': executable('/usr/bin/bash')},
                    'description': 'Execute an approved command.',
                    'timeoutSeconds': 60,
                    'outputLimitBytes': 4096,
                },
                'jobs': {
                    'maxConcurrent': 2,
                    'maxActivePerSession': 4,
                    'descriptions': {
                        'StartJob': 'Submit a background job. kind must be command; input contains program bash and arguments ["-c", "script"]. The accepted receipt is not completion. Do not resubmit it.',
                        'GetJob': 'Look up a job in this session by jobId.',
                        'CancelJob': 'Request cancellation of a job in this session by jobId.',
                    },
                },
            }
            host = None
            log = None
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
                        allowLan=False,
                        browserKeyFile=str(root / 'browser.key'),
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
                            request = urllib.request.Request(
                                url + '/api/v2/health',
                                headers={'Authorization': 'Bearer ' + token.read_text(), 'Armillary-Protocol': '2.0'},
                            )
                            with urllib.request.urlopen(request, timeout=1) as response:
                                assert json.load(response)['storageReady']
                                break
                        except Exception:
                            time.sleep(0.05)
                    else:
                        raise AssertionError('Server readiness timeout')

                def cli(*args):
                    r = subprocess.run(
                        base + ['--json'] + list(args), env=env, capture_output=True, text=True, timeout=25
                    )
                    assert r.returncode == 0, r.stdout + r.stderr
                    return json.loads(r.stdout)

                def publish(kind, body):
                    path = root / (kind + '.json')
                    path.write_text(json.dumps(body))
                    cli('config', 'publish', kind, '--file', str(path))

                instance = {
                    'id': 'model',
                    'revision': 1,
                    'driver': 'vLLM',
                    'endpoint': endpoint,
                    'resourceGroup': 'fixture',
                    'maxConcurrency': 1,
                    'parameters': {'contextMeter': 'utf8Estimate'},
                }
                if a.keyFile:
                    instance['secretRef'] = 'model'
                publish('instances', instance)
                publish(
                    'bindings',
                    {
                        'id': 'brain',
                        'revision': 1,
                        'instance': {'id': 'model', 'revision': 1},
                        'providerModel': a.model,
                        'contextTokens': 32768,
                        'maxOutputTokens': 2048,
                        'capabilities': ['chat'],
                        'parameters': {},
                        'recipe': {'version': '1', 'profile': 'agent'},
                    },
                )
                publish(
                    'recipes',
                    {
                        'id': 'jobs',
                        'revision': 1,
                        'modelBinding': {'id': 'brain', 'revision': 1},
                        'prompts': {'system': {'mode': 'none'}},
                        'permissions': {
                            'allowedTools': ['StartJob', 'GetJob', 'CancelJob'],
                            'requireApproval': ['StartJob'],
                        },
                        'budget': {'maxTurns': 8, 'maxOutputTokens': 16384, 'timeoutSeconds': 300},
                    },
                )

                def state(sid):
                    with sqlite3.connect('file:' + str(root / 'data/armillarium.sqlite3') + '?mode=ro', uri=True) as db:
                        db.row_factory = sqlite3.Row
                        return {
                            name: [dict(r) for r in db.execute(query, (sid,))]
                            for name, query in [
                                ('runs', 'select * from runs where sessionId=? order by rowid'),
                                ('jobs', 'select * from jobs where sessionId=? order by ordinal'),
                                ('approvals', 'select * from approvals where sessionId=?'),
                            ]
                        }

                for language in [] if a.browserOnly else ['zh-Hans'] if a.modelEndpoint else ['en', 'zh-Hans', 'la']:
                    for action in ['complete'] if a.modelEndpoint else ['complete', 'cancel']:
                        sid = cli('session', 'create', '--recipe', 'jobs', '--workspace', 'work')['id']
                        terminal = Screen(base + ['--lang', language, 'session', 'open', sid], env)
                        job_id = None
                        try:
                            terminal.until(lambda: sid.encode() in terminal.output)
                            terminal.drain(0.3)
                            task = {
                                'path': language + '-' + action + '.txt',
                                'delay': 20 if a.modelEndpoint else 6 if action == 'complete' else 25,
                            }
                            prompt = (
                                json.dumps(task)
                                if not a.modelEndpoint
                                else 'Call StartJob exactly once with kind command and input '
                                + json.dumps({'program': 'bash', 'arguments': ['-c', script(task)]}, ensure_ascii=False)
                                + '. After acceptance, immediately reply with the job ID. Do not wait, retry, poll, or call another tool.'
                            )
                            terminal.paste(prompt)
                            terminal.until(lambda: task['path'].encode() in terminal.output)
                            terminal.drain(0.5)
                            terminal.send(b'\x13')
                            terminal.until(
                                lambda: any(x['state'] == 'pending' for x in state(sid)['approvals']), timeout=120
                            )
                            pending = next(x for x in state(sid)['approvals'] if x['state'] == 'pending')
                            preview = json.loads(pending['body'])['preview']
                            assert preview['kind'] == 'job' and preview['job']['kind'] == 'command'
                            assert not (work / task['path']).exists()
                            terminal.drain(0.5)
                            terminal.send(b'\x1b[17~')
                            terminal.drain(0.3)
                            terminal.resize(132, 52)
                            terminal.process.send_signal(signal.SIGWINCH)
                            terminal.drain(0.3)
                            text = re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]', '', terminal.output.decode(errors='replace'))
                            assert preview['digest'] in text and 'command' in text
                            terminal.send('a')
                            terminal.until(lambda: state(sid)['runs'][-1]['state'] == 'completed', timeout=120)
                            snapshot = state(sid)
                            assert len(snapshot['jobs']) == 1, snapshot
                            job_id = snapshot['jobs'][0]['id']
                            assert snapshot['jobs'][0]['state'] == 'running', snapshot['jobs']
                            assert snapshot['jobs'][0]['outcome'] is None
                            opened = len(terminal.output)
                            terminal.send(b'\x1b[18~')
                            terminal.drain(1.1)
                            terminal.resize(133, 53)
                            terminal.process.send_signal(signal.SIGWINCH)
                            terminal.until(lambda: job_id.encode() in terminal.output[opened:])
                            terminal.drain(0.3)
                            terminal.send(b'\r')
                            terminal.until(lambda: b'stdout' in terminal.output, timeout=15)
                            terminal.resize(134, 54)
                            terminal.process.send_signal(signal.SIGWINCH)
                            terminal.drain(0.3)
                            if action == 'cancel':
                                terminal.send('c')
                                expected = 'reconcileRequired'
                            else:
                                expected = 'completed'
                            terminal.until(lambda: state(sid)['jobs'][0]['state'] == expected, timeout=60)
                            final = state(sid)['jobs'][0]
                            assert (work / task['path']).read_text() == 'once'
                            if action == 'complete':
                                outcome = json.loads(final['outcome'])
                                assert not outcome['isError']
                                assert outcome['receipt']['command']['stdout'] == 'start 星月\nend ē\n'
                            else:
                                assert final['outcome'] is None and final['cancelRequested'] == 1
                            terminal.finish()
                            reports.append(
                                {
                                    'mode': mode,
                                    'language': language,
                                    'action': action,
                                    'model': a.model,
                                    'passed': True,
                                    'runCompletedBeforeJob': True,
                                    'previewDigestChecked': True,
                                    'jobPanel': True,
                                    'terminalRestored': True,
                                }
                            )
                            observed = cli('job', 'get', sid, job_id)
                            assert observed['summary']['state'] == expected
                            output = cli('job', 'output', sid, job_id)
                            assert output['entries'] and 'start' in output['entries'][0]['text']
                            if action == 'cancel':
                                request = root / 'reconcile.json'
                                request.write_text(
                                    json.dumps(
                                        {
                                            'outcome': {
                                                'content': {'observed': 'once; command cancelled before final output'},
                                                'isError': True,
                                                'artifacts': [],
                                            },
                                            'note': 'Verified workspace proof file and termination; no re-execution.',
                                        }
                                    )
                                )
                                cli('job', 'reconcile', sid, job_id, '--file', str(request))
                                assert cli('job', 'get', sid, job_id)['summary']['state'] == 'failed'
                            print(mode, language, action, 'passed', flush=True)
                        finally:
                            (a.evidence / (mode + '-' + language + '-' + action + '.ansi')).write_bytes(terminal.output)
                            terminal.close()
                if a.browser and mode == 'remote':
                    subprocess.run(
                        ['node', str(ROOT / 'tools/testJobsBrowser.mjs')],
                        env={
                            **os.environ,
                            'JOB_TEST_URL': url,
                            'JOB_TEST_TOKEN': str(token),
                            'JOB_TEST_EVIDENCE': str(a.evidence),
                        },
                        check=True,
                    )
            finally:
                if host:
                    host.terminate()
                    host.wait(timeout=15)
                    log.close()
finally:
    if model:
        model.shutdown()
        model.server_close()
(a.evidence / 'jobs-acceptance.json').write_text(json.dumps(reports, ensure_ascii=False, indent=2) + '\n')
