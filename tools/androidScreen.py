"""On-demand Android display for a co-located Armillarium. Shared video or one-shot capture."""

import argparse
import asyncio
import hashlib
import io
import json
import os
from pathlib import Path
import re
import struct
from base64 import b64encode
from urllib.parse import urlencode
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


async def verified(args):
    entry = await asyncio.to_thread(lookup, args.profile, args.registration)
    target = entry['Configuration']['Target']
    rows = [line.split() for line in (await adb('devices', '-l')).decode().splitlines()]
    (row,) = [fields for fields in rows if fields[:2] == [target, 'device']]
    (transport,) = [field[13:] for field in row if re.fullmatch(r'transport_id:[0-9]+', field)]
    identity = (await adb('-t', transport, 'exec-out', 'settings get secure android_id')).strip()
    if not re.fullmatch(b'[0-9a-fA-F]{16}', identity) or hashlib.sha256(identity).hexdigest() != entry['Identity']:
        raise ValueError()
    return entry, transport


class VideoGap(ValueError):
    """The decoder stopped without a fresh frame."""


class Video:
    """One decoder per phone. Readers skip frames and never back up the decoder."""

    def __init__(self, args):
        self.args = args
        self.worker = self.latest = self.binding = None
        self.changed = asyncio.Event()
        self.until = 0
        self.lock = asyncio.Lock()

    async def next(self, binding):
        async with self.lock:
            if self.worker and not self.worker.done() and self.binding != binding:
                raise ValueError()
            self.until = time.monotonic() + 5
            if not self.worker or self.worker.done():
                self.binding = binding
                self.worker = asyncio.create_task(self.run(binding))
        start = time.monotonic()
        async with asyncio.timeout(3):
            while self.binding == binding and not self.worker.done():
                if self.latest and self.latest[0] >= start:
                    return self.latest[1]
                await self.changed.wait()
        raise VideoGap()

    def signal(self):
        self.changed.set()
        self.changed = asyncio.Event()

    async def decode(self, pipe):
        data = bytearray()
        while chunk := await pipe.read(65536):
            data.extend(chunk)
            if len(data) > 1024 * 1024:
                raise ValueError()
            while (end := data.find(b'\xff\xd9')) >= 0:
                frame = bytes(data[: end + 2])
                del data[: end + 2]
                if frame.startswith(b'\xff\xd8') and len(frame) <= 512 * 1024:
                    self.latest = time.monotonic(), frame
                    self.signal()

    async def run(self, binding):
        import websocket

        target = binding[0]['Configuration']['Target']
        url = 'ws://127.0.0.1:%d/?' % self.args.video_port + urlencode(
            dict(action='proxy-adb', remote='tcp:8886', udid=target)
        )
        ws = process = reader = None
        try:
            ws = await asyncio.to_thread(
                websocket.create_connection, url, timeout=2, http_no_proxy=['127.0.0.1'], redirect_limit=0
            )
            await asyncio.to_thread(ws.recv)
            # scrcpy video parameters only. Input travels through the attested bridge.
            await asyncio.to_thread(
                ws.send_binary,
                struct.pack('>Biibhhhhhhbbiii', 101, 3500000, 15, 1, 720, 1600, 0, 0, 0, 0, 0, -1, 0, 0, 0),
            )
            process = await asyncio.create_subprocess_exec(
                'ffmpeg',
                '-nostdin',
                '-loglevel',
                'error',
                '-threads',
                '1',
                '-flags',
                'low_delay',
                '-probesize',
                '32',
                '-analyzeduration',
                '0',
                '-f',
                'h264',
                '-i',
                'pipe:0',
                '-an',
                '-fps_mode',
                'passthrough',
                '-threads',
                '1',
                '-q:v',
                '6',
                '-vcodec',
                'mjpeg',
                '-flush_packets',
                '1',
                '-f',
                'image2pipe',
                'pipe:1',
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
            )
            reader = asyncio.create_task(self.decode(process.stdout))
            check = time.monotonic()
            while time.monotonic() < self.until and not reader.done():
                message = await asyncio.to_thread(ws.recv)
                if not message:
                    break
                if time.monotonic() >= check:
                    if await verified(self.args) != binding:
                        break
                    check = time.monotonic() + 1
                if isinstance(message, bytes) and message.startswith(b'\0\0\0\1'):
                    process.stdin.write(message)
                    await asyncio.wait_for(process.stdin.drain(), 1)
        except (OSError, ValueError, KeyError, TypeError, websocket.WebSocketException):
            pass
        finally:
            self.latest = None
            self.binding = None
            self.signal()
            if ws:
                ws.shutdown()
            if process:
                process.stdin.close()
                if process.returncode is None:
                    process.kill()
                await asyncio.gather(reader, process.wait(), return_exceptions=True)

    async def frame(self):
        binding = await verified(self.args)
        # A static display may stop emitting H.264. Leave time for a
        # verified one-shot read inside the Host's three-second budget.
        try:
            result = await asyncio.wait_for(self.next(binding), 0.85)
        except (TimeoutError, VideoGap):
            if binding != await verified(self.args):
                return None
            result = await capture(self.args.profile, self.args.registration)
        if binding == await verified(self.args):
            return result

    async def subscribe(self, reader, writer):
        binding = await verified(self.args)
        request = json.loads(await asyncio.wait_for(reader.readline(), 1))
        if request == {'Mode': 'Stream'}:
            while not reader.at_eof():
                frame = await self.next(binding)
                writer.write(struct.pack('>I', len(frame)) + frame)
                await asyncio.wait_for(writer.drain(), 1)
        elif request['Mode'] == 'Frame' and request['Transport'] == binding[1]:
            frame = await self.next(binding)
            data = await asyncio.to_thread(crop, frame, request['Area'])
            if binding == await verified(self.args):
                writer.write(data)
                await asyncio.wait_for(writer.drain(), 1)


def crop(frame, area):
    with Image.open(io.BytesIO(frame), formats=['JPEG']) as image:
        if image.width * image.height > 4000000:
            raise ValueError()
        x, y, r, b = [area[k] for k in ('Left', 'Top', 'Right', 'Bottom')]
        if not (0 <= x < r <= 1000 and 0 <= y < b <= 1000):
            raise ValueError()
        region = image.crop(
            (image.width * x // 1000, image.height * y // 1000, image.width * r // 1000, image.height * b // 1000)
        )
        output = io.BytesIO()
        region.save(output, 'JPEG', quality=85)
        if output.tell() > 512 * 1024:
            raise ValueError()
        sample = region.convert('L').resize((48, 96), Image.Resampling.BOX)
        return json.dumps(
            dict(
                Frame=b64encode(output.getvalue()).decode(),
                Sample=b64encode(sample.tobytes()).decode(),
                Width=image.width,
                Height=image.height,
            )
        ).encode()


def prepare(path):
    directory = path.parent.stat()
    if directory.st_uid != os.getuid() or directory.st_mode & 0o077:
        raise PermissionError('Use a private socket directory')
    if path.is_socket() and path.lstat().st_uid == os.getuid():
        path.unlink()


async def serve(args):
    path = args.socket
    prepare(path)
    video = Video(args) if args.video_port else None
    active = []
    clients = 0
    next_capture = 0

    async def shared_frame(start):
        await asyncio.sleep(max(0, start - time.monotonic()))
        return await video.frame() if video else await capture(args.profile, args.registration)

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

    async def send(reader, writer, live=False):
        nonlocal clients
        clients += 1
        try:
            if clients > 16:
                return
            if live:
                return await video.subscribe(reader, writer)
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
        if video:
            prepare(args.feed)
            async with await asyncio.start_unix_server(lambda r, w: send(r, w, True), path=args.feed, limit=1024):
                await server.serve_forever()
        else:
            await server.serve_forever()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--socket', type=Path, required=True)
    parser.add_argument('--profile', type=Path, required=True)
    parser.add_argument('--registration', required=True)
    os.umask(0o177)
    parser.add_argument('--video-port', type=int)
    parser.add_argument('--feed', type=Path)
    args = parser.parse_args()
    if bool(args.video_port) != bool(args.feed) or args.socket == args.feed:
        parser.error('Video needs a separate private feed socket')
    asyncio.run(serve(args))
