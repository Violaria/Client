"""On-demand Android display for a co-located Armillarium. One JPEG per connection."""

import argparse
import asyncio
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import time

from PIL import Image


frame_interval = 0.1
max_parallel = 2


async def adb(*args, limit=64 * 1024):
    process = await asyncio.create_subprocess_exec(
        'adb', *args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL
    )
    data = bytearray()
    try:
        async with asyncio.timeout(2):
            while chunk := await process.stdout.read(65536):
                if len(data) + len(chunk) > limit:
                    raise ValueError('Overlong ADB reply')
                data.extend(chunk)
            if await process.wait():
                raise OSError('Android display unavailable')
            return bytes(data)
    finally:
        if process.returncode is None:
            try:
                process.kill()
            except ProcessLookupError:
                pass
            await process.communicate()


def lookup(profile, registration):
    entries = json.loads(profile.read_bytes())['Phones']
    (entry,) = [row for row in entries if row['Registration'] == registration]
    return entry


async def capture(profile, registration):
    entry = await asyncio.to_thread(lookup, profile, registration)
    target = entry['Configuration']['Target']
    rows = [line.split() for line in (await adb('devices', '-l')).decode().splitlines()]
    (row,) = [fields for fields in rows if fields[:2] == [target, 'device']]
    (transport,) = [field[13:] for field in row if re.fullmatch(r'transport_id:[0-9]+', field)]
    # No input or target from the viewer. Check the Android identity in the
    # same ADB transport as the pixels so a reconnect cannot retarget a read.
    raw = await adb('-t', transport, 'exec-out', 'settings get secure android_id; screencap -p', limit=24 * 1024 * 1024)
    identity, _, png = raw.partition(b'\n')
    if not re.fullmatch(b'[0-9a-fA-F]{16}', identity) or hashlib.sha256(identity).hexdigest() != entry['Identity']:
        return None
    jpeg = await asyncio.to_thread(encode, png)
    if entry == await asyncio.to_thread(lookup, profile, registration):
        return jpeg


def encode(png):
    with Image.open(io.BytesIO(png), formats=['PNG']) as image:
        if image.width * image.height > 16_777_216:
            return None
        image = image.convert('RGB')
        image.thumbnail((1200, 1200), Image.Resampling.BILINEAR)
        output = io.BytesIO()
        image.save(output, 'JPEG', quality=77)
        if output.tell() <= 512 * 1024:
            return output.getvalue()


async def serve(args):
    path = args.socket
    directory = path.parent.stat()
    if directory.st_uid != os.getuid() or directory.st_mode & 0o077:
        raise PermissionError('Use a private socket directory')
    if path.is_socket() and path.lstat().st_uid == os.getuid():
        path.unlink()
    active = []
    clients = 0
    next_capture = 0

    async def shared_frame(start):
        await asyncio.sleep(max(0, start - time.monotonic()))
        return await capture(args.profile, args.registration)

    def request():
        nonlocal next_capture
        now = time.monotonic()
        # Coalesce simultaneous viewers. A second request may start while
        # the previous PNG is in transit. Never prefetch without a reader.
        if active and (len(active) >= max_parallel or now < next_capture - frame_interval / 2):
            return active[-1]
        start = max(now, next_capture)
        next_capture = start + frame_interval
        task = asyncio.create_task(shared_frame(start))
        active.append(task)
        task.add_done_callback(active.remove)
        return task

    async def send(_reader, writer):
        nonlocal clients
        clients += 1
        try:
            if clients > 16:
                return
            frame = await request()
            if frame:
                writer.write(frame)
                await asyncio.wait_for(writer.drain(), 1)
        except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError, Image.DecompressionBombError):
            pass  # Missing, disconnected or mismatched devices produce no frame.
        finally:
            clients -= 1
            writer.close()

    async with await asyncio.start_unix_server(send, path=path, limit=1024) as server:
        await server.serve_forever()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--socket', type=Path, required=True)
    parser.add_argument('--profile', type=Path, required=True)
    parser.add_argument('--registration', required=True)
    os.umask(0o177)
    asyncio.run(serve(parser.parse_args()))
