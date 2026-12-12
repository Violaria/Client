"""The owner key an isolated Armillarium test server is reached with."""

import json, socket, time
from contextlib import contextmanager
import subprocess
from pathlib import Path


def issue(serverBinary: Path, config: Path, key: Path) -> None:
    """Creates the owner principal in the server's store and writes one of its keys to `key`, readable by its owner only.

    The server must not be running: the commands open its store directly.
    """

    def run(*arguments: str) -> str:
        return subprocess.run(
            [str(serverBinary), *arguments, '--config', str(config)], check=True, capture_output=True, text=True
        ).stdout

    run('principal', 'create', '--id', 'owner', '--name', 'Owner')
    secret = run('key', 'create', '--principal', 'owner', '--name', 'test').strip().splitlines()[-1]
    key.write_text(secret)
    key.chmod(0o600)


@contextmanager
def isolated(server, root, **settings):
    """Run an additional Host for a test that needs its own independent store."""
    root.mkdir()
    config = root / 'server.json'
    key = root / 'owner.key'
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        address = f'127.0.0.1:{sock.getsockname()[1]}'
    config.write_text(
        json.dumps(
            dict(
                Bind=address,
                AllowLan=False,
                BrowserKeyFile=str(root / 'browser.key'),
                DataDir=str(root / 'data'),
                **settings,
            )
        )
    )
    config.chmod(0o600)
    issue(server, config, key)
    with (root / 'server.log').open('w') as log:
        process = subprocess.Popen([server, 'serve', '--config', config], stdout=log, stderr=log)
        try:
            for _ in range(200):
                if process.poll() is not None:
                    raise RuntimeError((root / 'server.log').read_text())
                try:
                    with socket.create_connection(('127.0.0.1', int(address.split(':')[1])), timeout=0.1):
                        break
                except OSError:
                    time.sleep(0.05)
            else:
                raise TimeoutError('Armillarium did not start')
            yield 'http://' + address, key
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5)
                    raise
