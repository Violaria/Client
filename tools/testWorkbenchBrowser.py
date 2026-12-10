#!/usr/bin/env python3
"""Browser acceptance of the page workbench against a real Host: live panes, attention jumps, settled tabs and the stored layout."""

import argparse, http.server, json, os, socket, subprocess, tempfile, threading, time, urllib.request, uuid
from pathlib import Path
import serverKey

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, default=Path(__file__).resolve().parents[1] / 'target/debug/armillary')
parser.add_argument('--serverBinary', type=Path)
parser.add_argument('--evidence', type=Path)
parser.add_argument('--web', type=Path, default=Path(__file__).resolve().parents[1] / 'dist/web')
args = parser.parse_args()
binary = args.binary.resolve()
requests = []
slow = threading.Event()
release_slow = threading.Event()


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        # The browser driver asks whether the slow reply is waiting, and releases it.
        if self.path == '/slow':
            answer = b'waiting' if slow.is_set() else b'idle'
        elif self.path == '/release':
            release_slow.set()
            answer = b'released'
        else:
            self.send_response(404)
            self.end_headers()
            return
        self.send_response(200)
        self.end_headers()
        self.wfile.write(answer)

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        requests.append(body)
        last = body['messages'][-1]
        if last['content'] == 'slow':
            slow.set()
            release_slow.wait(30)
        if last['role'] == 'tool':
            delta = {'content': last['content']}
            finish = 'stop'
        elif last['content'] == 'slow':
            delta = {'content': 'finished'}
            finish = 'stop'
        else:
            delta = {
                'tool_calls': [
                    {
                        'index': 0,
                        'id': 'read-' + uuid.uuid4().hex,
                        'type': 'function',
                        'function': {'name': 'Read', 'arguments': '{"path":"value.txt"}'},
                    }
                ]
            }
            finish = 'tool_calls'
        stream = (
            'data: '
            + json.dumps({'choices': [{'index': 0, 'delta': delta, 'finish_reason': finish}]})
            + '\n\ndata: [DONE]\n\n'
        )
        try:
            self.send_response(200)
            self.send_header('Content-Type', 'text/event-stream')
            self.end_headers()
            self.wfile.write(stream.encode())
        except (BrokenPipeError, ConnectionResetError):
            pass


server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Model)
threading.Thread(target=server.serve_forever, daemon=True).start()

results = []
try:
    for mode in ['remote']:
        with tempfile.TemporaryDirectory(prefix='armillary-workbench-web-') as temp:
            root = Path(temp)
            workspace = root / 'work'
            workspace.mkdir()
            proof = 'terminal-proof-' + uuid.uuid4().hex
            (workspace / 'value.txt').write_text(proof)
            env = {
                **os.environ,
                'XDG_CONFIG_HOME': str(root / 'settings'),
                'XDG_STATE_HOME': str(root / 'state'),
                'TERM': 'xterm-256color',
            }
            config = {
                'dataDir': str(root / 'data'),
                'workspaces': {'work': str(workspace)},
                'secrets': {},
                'workers': [],
                'readDescription': 'Read workspace text',
            }
            host = None
            try:
                if mode == 'local':
                    cfg = root / 'host.json'
                    cfg.write_text(json.dumps(config))
                    base = [str(binary), '--local', str(cfg)]
                else:
                    with socket.socket() as sock:
                        sock.bind(('127.0.0.1', 0))
                        port = sock.getsockname()[1]
                    token = root / 'token'
                    config.update(
                        bind=f'127.0.0.1:{port}',
                        allowLan=False,
                        displayName='Workbench Host',
                        browserKeyFile=str(root / 'browser.key'),
                        allowedOrigins=[],
                        webDirectory=str(args.web.resolve()),
                    )
                    cfg = root / 'server.json'
                    cfg.write_text(json.dumps(config))
                    log = (root / 'server.log').open('w')
                    serverKey.issue(args.serverBinary, cfg, token)
                    host = subprocess.Popen(
                        [str(args.serverBinary), 'serve', '--config', str(cfg)], stdout=log, stderr=log
                    )
                    base = [str(binary), '--server', f'http://127.0.0.1:{port}', '--keyFile', str(token)]
                    for _ in range(300):
                        if host.poll() is not None:
                            raise AssertionError((root / 'server.log').read_text())
                        try:
                            request = urllib.request.Request(
                                f'http://127.0.0.1:{port}/api/v2/health',
                                headers={'Authorization': 'Bearer ' + token.read_text(), 'Armillary-Protocol': '2.0'},
                            )
                            with urllib.request.urlopen(request, timeout=1) as response:
                                assert json.load(response)['storageReady']
                                break
                        except OSError:
                            time.sleep(0.05)
                    else:
                        raise AssertionError('Server readiness timeout')

                def invoke(*command):
                    output = subprocess.run(
                        base + ['--json'] + list(command), env=env, capture_output=True, text=True, timeout=10
                    )
                    assert output.returncode == 0, output.stdout + output.stderr
                    return json.loads(output.stdout)

                def publish(kind, body):
                    path = root / (kind + '.json')
                    path.write_text(json.dumps(body))
                    invoke('config', 'publish', kind, '--file', str(path))

                publish(
                    'instances',
                    {
                        'id': 'local',
                        'revision': 1,
                        'driver': 'vLLM',
                        'endpoint': f'http://127.0.0.1:{server.server_port}',
                        'resourceGroup': 'fixture',
                        'maxConcurrency': 2,
                        'parameters': {'contextMeter': 'utf8Estimate'},
                    },
                )
                publish(
                    'bindings',
                    {
                        'id': 'brain',
                        'revision': 1,
                        'instance': {'id': 'local', 'revision': 1},
                        'providerModel': 'fixture',
                        'contextTokens': 32768,
                        'maxOutputTokens': 1024,
                        'capabilities': ['chat'],
                        'parameters': {},
                        'recipe': {'version': '1', 'profile': 'agent'},
                    },
                )
                publish(
                    'recipes',
                    {
                        'id': 'approval',
                        'revision': 1,
                        'modelBinding': {'id': 'brain', 'revision': 1},
                        'prompts': {'system': {'mode': 'none'}},
                        'permissions': {'allowedTools': ['Read'], 'requireApproval': ['Read']},
                        'budget': {'maxTurns': 4, 'maxOutputTokens': 4096, 'timeoutSeconds': 60},
                    },
                )
                sid = invoke('session', 'create', '--recipe', 'approval', '--workspace', 'work')['id']

                sidB = invoke('session', 'create', '--recipe', 'approval', '--workspace', 'work')['id']
                driver = subprocess.run(
                    ['node', str(Path(__file__).with_name('testWorkbenchBrowser.mjs'))],
                    env={
                        **env,
                        'WORKBENCH_URL': f'http://127.0.0.1:{port}',
                        'WORKBENCH_KEY': str(token),
                        'WORKBENCH_SESSIONS': json.dumps([sid, sidB]),
                        'WORKBENCH_CONTROL': f'http://127.0.0.1:{server.server_port}',
                        'WORKBENCH_EVIDENCE': str(args.evidence or ''),
                    },
                    timeout=300,
                )
                assert driver.returncode == 0, 'browser driver failed'
                results.append({'mode': mode, 'passed': True})
            finally:
                release_slow.set()
                if host:
                    host.terminate()
                    host.wait(timeout=10)
                    log.close()
finally:
    release_slow.set()
    server.shutdown()
    server.server_close()
print(json.dumps(results, ensure_ascii=False, indent=2))
