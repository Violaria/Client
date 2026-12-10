#!/usr/bin/env python3
"""Terminal panels against isolated local/remote Hosts, real holders and the built browser."""

import argparse, hashlib, http.server, json, os, shutil, signal, socket, sqlite3, subprocess, tempfile, threading, time, urllib.request, uuid
from pathlib import Path
import serverKey
from ptyTerminal import Screen

ROOT = Path(__file__).resolve().parents[1]
p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--binary', type=Path, required=True)
p.add_argument('--serverBinary', type=Path, required=True)
p.add_argument('--holder', type=Path, required=True)
p.add_argument('--evidence', type=Path, required=True)
p.add_argument('--browserOnly', action='store_true')
a = p.parse_args()
a.evidence.mkdir(parents=True, exist_ok=True)
# Keep acceptance on one immutable executable set while the shared build directory changes.
artifacts = a.evidence / 'bin'
artifacts.mkdir(exist_ok=True)
for attribute, name in [('binary', 'armillary'), ('serverBinary', 'armillarium'), ('holder', 'armillaryPty')]:
    source = getattr(a, attribute).resolve()
    destination = (artifacts / name).resolve()
    if source != destination:
        staged = artifacts / (name + '.next')
        shutil.copy2(source, staged)
        os.replace(staged, destination)
    setattr(a, attribute, destination)


def script(path):
    return (
        "printf '\\033[31mREADY 中文 é\\033[0m\\n\\033]52;c;c2VjcmV0\\007\\033]0;REMOTE-TITLE\\007\\033]7501;state=working:app=fixture-agent\\007\\033[6n'; while IFS= read -r line; do printf 'ACK:%s\\n' \"$line\"; printf '%s\\n' \"$line\" >> "
        + path
        + '; done'
    )


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        messages = body['messages']
        index = max(i for i, m in enumerate(messages) if m['role'] == 'user')
        task = json.loads(messages[index]['content'])
        finished = any(m['role'] == 'tool' for m in messages[index + 1 :])
        delta = (
            {'content': 'Terminal accepted.'}
            if finished
            else {
                'tool_calls': [
                    {
                        'index': 0,
                        'id': 'terminal-' + uuid.uuid4().hex,
                        'type': 'function',
                        'function': {
                            'name': 'StartJob',
                            'arguments': json.dumps(
                                {
                                    'kind': 'terminal',
                                    'input': {
                                        'command': {'program': 'bash', 'arguments': ['-c', script(task['path'])]},
                                        'size': {'rows': 24, 'columns': 80},
                                    },
                                }
                            ),
                        },
                    }
                ]
            }
        )
        stream = (
            'data: '
            + json.dumps(
                {'choices': [{'index': 0, 'delta': delta, 'finish_reason': 'stop' if finished else 'tool_calls'}]}
            )
            + '\n\ndata: [DONE]\n\n'
        )
        self.send_response(200)
        self.send_header('Content-Type', 'text/event-stream')
        self.end_headers()
        self.wfile.write(stream.encode())


def executable(path):
    path = str(path)
    return {'path': path, 'sha256': hashlib.sha256(Path(path).read_bytes()).hexdigest()}


model = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Model)
threading.Thread(target=model.serve_forever, daemon=True).start()
reports = []
try:
    for mode in ['remote'] if a.browserOnly else ['local', 'remote']:
        with tempfile.TemporaryDirectory(prefix='armillary-panels-') as directory:
            root = Path(directory)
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
                'secrets': {},
                'workers': [],
                'readDescription': 'Read.',
                'execution': {
                    'driver': 'bubblewrap',
                    'launcher': executable('/usr/bin/bwrap'),
                    'programs': {'bash': executable('/usr/bin/bash')},
                    'description': 'Approved terminal.',
                    'timeoutSeconds': 300,
                    'outputLimitBytes': 4096,
                },
                'jobs': {
                    'maxConcurrent': 2,
                    'maxActivePerSession': 4,
                    'descriptions': {'StartJob': 'Start.', 'GetJob': 'Get.', 'CancelJob': 'Cancel.'},
                    'terminal': {'holder': executable(a.holder.resolve()), 'interactionDescription': 'Explicit input.'},
                },
            }
            host = None
            if mode == 'local':
                base = [str(a.binary.resolve()), '--local', str(cfg)]
            else:
                with socket.socket() as sock:
                    sock.bind(('127.0.0.1', 0))
                    port = sock.getsockname()[1]
                url = f'http://127.0.0.1:{port}'
                token = root / 'token'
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
            try:
                if mode == 'remote':
                    serverKey.issue(a.serverBinary.resolve(), cfg, token)
                    log = (a.evidence / 'host.log').open('w')
                    host = subprocess.Popen(
                        [str(a.serverBinary.resolve()), 'serve', '--config', str(cfg)], stdout=log, stderr=log
                    )
                    for _ in range(300):
                        assert host.poll() is None, (a.evidence / 'host.log').read_text()
                        try:
                            req = urllib.request.Request(
                                url + '/api/v2/health',
                                headers={
                                    'Authorization': 'Bearer ' + token.read_text().strip(),
                                    'Armillary-Protocol': '2.0',
                                },
                            )
                            with urllib.request.urlopen(req, timeout=1) as response:
                                if json.load(response)['storageReady']:
                                    break
                        except OSError:
                            time.sleep(0.05)
                    else:
                        raise AssertionError('Host readiness timeout')

                def cli(*args):
                    result = subprocess.run(
                        base + ['--json', *args], env=env, capture_output=True, text=True, timeout=25
                    )
                    assert result.returncode == 0, result.stdout + result.stderr
                    return json.loads(result.stdout)

                for kind, value in [
                    (
                        'instances',
                        {
                            'id': 'model',
                            'revision': 1,
                            'driver': 'vLLM',
                            'endpoint': f'http://127.0.0.1:{model.server_port}',
                            'resourceGroup': 'fixture',
                            'maxConcurrency': 1,
                            'parameters': {'contextMeter': 'utf8Estimate'},
                        },
                    ),
                    (
                        'bindings',
                        {
                            'id': 'brain',
                            'revision': 1,
                            'instance': {'id': 'model', 'revision': 1},
                            'providerModel': 'fixture',
                            'contextTokens': 32768,
                            'maxOutputTokens': 2048,
                            'capabilities': ['chat'],
                            'parameters': {},
                            'recipe': {'version': '1', 'profile': 'agent'},
                        },
                    ),
                    (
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
                    ),
                ]:
                    path = root / (kind + '.json')
                    path.write_text(json.dumps(value))
                    cli('config', 'publish', kind, '--file', str(path))

                def rows(query, args=()):
                    with sqlite3.connect('file:' + str(root / 'data/armillarium.sqlite3') + '?mode=ro', uri=True) as db:
                        return db.execute(query, args).fetchall()

                for language in [] if a.browserOnly else ['en', 'zh-Hans', 'la']:
                    sid = cli('session', 'create', '--recipe', 'jobs', '--workspace', 'work')['id']
                    screen = Screen(base + ['--lang', language, 'session', 'open', sid], env)
                    try:
                        screen.until(lambda: screen.shows(sid))
                        path = f'input-{language}.txt'
                        screen.paste(json.dumps({'path': path}), shown=path)
                        screen.send(b'\x13')
                        screen.until(
                            lambda: rows('select state from approvals where sessionId=?', (sid,)) == [('pending',)]
                        )
                        preview = json.loads(rows('select body from approvals where sessionId=?', (sid,))[0][0])[
                            'preview'
                        ]['digest']
                        approvalOpened = len(screen.output)
                        for _ in range(30):
                            screen.send(b'\x1b[17~')
                            if screen.shows(preview[:24], approvalOpened):
                                break
                            screen.drain(0.15)
                        else:
                            raise AssertionError('Approval preview did not reach the terminal')
                        screen.send('a')
                        screen.until(
                            lambda: rows('select state from runs where sessionId=?', (sid,)) == [('completed',)]
                        )
                        job = rows('select id from jobs where sessionId=?', (sid,))[0][0]
                        screen.paste('conversation draft 草稿', shown='draft')
                        screen.send(b'\x1b[18~')
                        screen.drain(1.1)
                        screen.send(b'\r')
                        screen.drain(0.5)
                        screen.send(b'\x02\x03')
                        screen.drain(0.2)
                        assert rows('select state from jobs where id=?', (job,)) == [('running',)]
                        opened = len(screen.output)
                        screen.send('t')
                        screen.until(lambda: screen.shows('READY', opened))
                        statusLabel = {
                            'en': 'External Program Report',
                            'zh-Hans': '外部程序自报',
                            'la': 'Relatio Programmatīs Externī',
                        }[language]
                        screen.until(lambda: screen.shows(statusLabel, opened))
                        assert not rows('select sequence from jobInteractions where jobId=?', (job,))
                        assert b'\x1b]52;' not in screen.output and b'REMOTE-TITLE' not in screen.output[opened:]
                        screen.paste('输入 é', shown='输入')
                        screen.resize(125, 42)
                        screen.process.send_signal(signal.SIGWINCH)
                        screen.drain(0.4)
                        assert not rows('select sequence from jobInteractions where jobId=?', (job,))
                        screen.send(b'\r')
                        screen.until(lambda: (work / path).exists())
                        assert (work / path).read_text() == '输入 é\n'
                        screen.until(
                            lambda: rows(
                                'select sequence from jobInteractions where jobId=? and receipt is not null', (job,)
                            )
                            == [(1,)]
                        )
                        screen.drain(1.5)
                        screen.send(b'\x1bOS')
                        screen.until(
                            lambda: rows('select sequence from jobInteractions where jobId=?', (job,)) == [(2,)]
                        )
                        screen.send(b'\x1b')
                        screen.until(lambda: screen.shows('conversation draft'))
                        assert rows('select state from jobs where id=?', (job,)) == [('running',)]
                        screen.send('t')
                        screen.drain(0.5)
                        assert (work / path).read_text() == '输入 é\n'
                        screen.send(b'\x1b')
                        screen.finish()
                        reports.append(
                            {
                                'mode': mode,
                                'language': language,
                                'inputOnce': True,
                                'explicitResize': True,
                                'inertPasteAndViewport': True,
                                'detachedJobAlive': True,
                                'reportedExternalState': True,
                                'conversationDraft': True,
                            }
                        )
                        (a.evidence / 'terminal-panels-acceptance.json').write_text(
                            json.dumps(reports, indent=2) + '\n'
                        )
                    finally:
                        (a.evidence / f'{mode}-{language}-terminal.bin').write_bytes(screen.output)
                        screen.close()
                    cli('job', 'cancel', sid, job)
                if mode == 'remote':
                    subprocess.run(
                        ['node', '--experimental-strip-types', 'tools/testTerminalPanelsBrowser.mjs'],
                        cwd=ROOT,
                        env={
                            **env,
                            'PANEL_URL': url,
                            'PANEL_TOKEN': str(token),
                            'PANEL_EVIDENCE': str(a.evidence.resolve()),
                            'PANEL_WORK': str(work),
                        },
                        check=True,
                        timeout=180,
                    )
            finally:
                database = root / 'data/armillarium.sqlite3'
                if database.exists():
                    for session, job in rows(
                        "select sessionId,id from jobs where state in ('queued','running','waiting')"
                    ):
                        cleanup = subprocess.run(
                            base + ['--json', 'job', 'cancel', session, job],
                            env=env,
                            capture_output=True,
                            text=True,
                            timeout=25,
                        )
                        if cleanup.returncode:
                            print('Fixture cleanup failed:', cleanup.stderr or cleanup.stdout)
                if host:
                    host.terminate()
                    host.wait(timeout=15)
                    log.close()
finally:
    model.shutdown()
if reports:
    (a.evidence / 'terminal-panels-acceptance.json').write_text(json.dumps(reports, indent=2) + '\n')
print(json.dumps(reports, indent=2))
