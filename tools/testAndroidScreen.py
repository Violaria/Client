"""Private display invariants with synthetic frames. No phone required."""

import asyncio
import io
import json
import unittest
from base64 import b64decode, b64encode
from unittest.mock import AsyncMock, Mock, patch

from PIL import Image
import androidScreen as screen


class Display(unittest.IsolatedAsyncioTestCase):
    def test_excluded_areas_are_masked_in_display_space(self):
        data = io.BytesIO()
        Image.new('RGB', (250, 180), 'white').save(data, 'JPEG')
        area = dict(Left=100, Top=0, Right=1000, Bottom=1000, Excluded=[[400, 0, 600, 1000]])
        result = json.loads(screen.crop(data.getvalue(), area))
        with Image.open(io.BytesIO(b64decode(result['Frame']))) as view:
            self.assertLess(max(view.getpixel((100, 90))), 5)
            self.assertGreater(min(view.getpixel((177, 90))), 245)
        with self.assertRaises(ValueError):
            screen.crop(data.getvalue(), dict(area, Excluded=[[400, 0, 300, 1000]]))

    async def test_identity_uses_the_fixed_node_query_on_the_selected_transport(self):
        identity = 'a1' * 8
        entry = dict(Configuration=dict(Target='phone'), Identity=screen.hashlib.sha256(identity.encode()).hexdigest())
        listing = b'List of devices attached\nphone device usb:1 transport_id:7\n'
        for reply, valid in [
            (f'\n{identity}\nboot\n', True),
            (f'\n{"b2" * 8}\nboot\n', False),
            (f'{identity}\n', False),
            ('\n\nboot\n', False),
        ]:
            with (
                patch.object(screen, 'lookup', return_value=entry),
                patch.object(screen, 'adb', AsyncMock(side_effect=[listing, reply.encode()])) as adb,
            ):
                if valid:
                    self.assertEqual(await screen.verified(Mock()), (entry, '7'))
                else:
                    with self.assertRaises(ValueError):
                        await screen.verified(Mock())
                adb.assert_awaited_with('-t', '7', 'shell', screen.identify)

    def test_calibration_requires_current_surface_and_single_marker(self):
        from PIL import ImageDraw

        challenge = 0x5A6BF430

        def make(count, dots):
            img = Image.new('RGB', (410, 600), '#101010')
            draw = ImageDraw.Draw(img)
            for i in range(35):
                color = 'white' if (challenge << 3 | count) >> i & 1 else '#0040ff'
                draw.rectangle((30 + 10 * i, 188, 39 + 10 * i, 212), fill=color)
            for x, y in dots:
                draw.ellipse((x - 10, y - 10, x + 10, y + 10), fill='red')
            buf = io.BytesIO()
            img.save(buf, 'JPEG')
            return buf.getvalue()

        blank = make(0, [])
        self.assertEqual(screen.marker(blank, challenge, 0), dict(Width=410, Height=600))
        self.assertIsNone(screen.marker(blank, challenge, 1))
        frame = make(3, [(78, 98)])
        evidence = screen.marker(frame, challenge, 3)
        self.assertLessEqual(abs(evidence['X2'] - 157), 2)
        self.assertLessEqual(abs(evidence['Y2'] - 197), 2)
        self.assertIsNone(screen.marker(frame, challenge + 1, 3))
        self.assertIsNone(screen.marker(frame, challenge, 4))
        self.assertIsNone(screen.marker(make(3, []), challenge, 3))
        self.assertIsNone(screen.marker(make(3, [(78, 98), (90, 300)]), challenge, 3))
        self.assertIsNone(screen.marker(make(0, [(78, 98)]), challenge, 0))
        for code, count in [(0, 1), (challenge, 6), (1 << 32, 2), (True, 0)]:
            with self.assertRaises(ValueError):
                screen.marker(frame, code, count)

    async def test_calibration_transport_is_rechecked_after_decode(self):
        video = screen.Video(None)
        video.next = AsyncMock(return_value=b'frame')
        reader = asyncio.StreamReader()
        reader.feed_data(b'{"Mode":"Calibration","Transport":"one","Challenge":3,"Count":2}\n')
        writer = AsyncMock()
        with (
            patch.object(screen, 'verified', side_effect=[('a', 'one'), ('b', 'one')]),
            patch.object(screen, 'marker', return_value={'X2': 4}),
        ):
            await video.subscribe(reader, writer)
        writer.write.assert_not_called()

    def test_stability_restarts_on_drift_change_and_resize(self):
        def grid(value, width=4):
            return dict(Width=width, Height=8, Sample=b64encode(bytes([value]) * 4608))

        window = screen.Stability()
        self.assertFalse(window.update(0, grid(0)))
        self.assertFalse(window.update(0.15, grid(2)))
        self.assertFalse(window.update(0.3, grid(4)))  # gradual movement
        self.assertFalse(window.update(0.59, grid(4)))
        self.assertTrue(window.update(0.61, grid(4)))
        self.assertFalse(window.update(0.62, grid(4, 9)))
        self.assertFalse(window.update(0.96, grid(200, 9)))
        with self.assertRaises(ValueError):
            window.update(1, {'Sample': 'AAAA'})

    async def test_unstable_timeout_returns_the_last_crop_only_for_live_binding(self):
        video = screen.Video(None)
        video.binding = 'live'

        async def wait(binding):
            await asyncio.sleep(2)

        result = dict(Width=2, Height=4, Sample=b64encode(bytes(4608)).decode(), Frame='sample')
        with (
            patch.object(screen.Stability, 'limit', 0.06),
            patch.object(screen, 'crop', return_value=json.dumps(result).encode()),
        ):
            for key in ('live', 'lost'):
                frames = [b'sample']

                async def next_frame(binding):
                    if frames:
                        return frames.pop()
                    return await wait(binding)

                video.next = next_frame
                if key == 'live':
                    answer = json.loads(await video.settled(key, {}))
                    self.assertFalse(answer['Stable'])
                    self.assertEqual(answer['Frame'], 'sample')
                else:
                    with self.assertRaises(TimeoutError):
                        await video.settled(key, {})

    def test_viewport(self):
        image = Image.new('RGB', (320, 640), 'white')
        image.paste('black', (0, 0, 320, 200))
        buf = io.BytesIO()
        image.save(buf, 'JPEG')
        box = dict(Left=0, Top=500, Right=1000, Bottom=750)
        result = json.loads(screen.crop(buf.getvalue(), box))
        frame = Image.open(io.BytesIO(b64decode(result['Frame'])))
        self.assertEqual(frame.size, (320, 160))
        self.assertEqual(b64decode(result['Sample']), bytes([255]) * (48 * 96))
        for invalid in (dict(Top=-1), dict(Right=1001), dict(Bottom=500)):
            with self.assertRaises(ValueError):
                screen.crop(buf.getvalue(), box | invalid)

    async def test_fanout_and_no_reuse_after_disconnect(self):
        video = screen.Video(None)
        ready = asyncio.Event()
        close = asyncio.Event()

        async def run(binding):
            await ready.wait()
            video.latest = screen.time.monotonic(), b'new'
            video.signal()
            await close.wait()
            video.latest = None
            video.binding = None
            video.signal()

        video.run = AsyncMock(side_effect=run)
        video.latest = 0, b'expired'
        readers = [asyncio.create_task(video.next('one')) for _ in range(2)]
        await asyncio.sleep(0)
        with self.assertRaises(ValueError):
            await video.next('two')
        ready.set()
        self.assertEqual(await asyncio.gather(*readers), [b'new', b'new'])
        video.run.assert_awaited_once()
        stale = asyncio.create_task(video.next('one'))
        await asyncio.sleep(0)
        close.set()
        with self.assertRaises(ValueError):
            await stale

    async def test_gap_only_falls_back_for_same_viewer(self):
        video = screen.Video(screen.argparse.Namespace(profile='p', registration='r'))
        for cause in (TimeoutError(), screen.VideoGap()):
            video.next = AsyncMock(side_effect=cause)
            with (
                patch.object(screen, 'verified', return_value='a'),
                patch.object(screen, 'capture', return_value=b'new') as read,
            ):
                self.assertEqual(await video.frame(), b'new')
                read.assert_awaited_once_with('p', 'r')
            with patch.object(screen, 'verified', side_effect=['a', 'b']), patch.object(screen, 'capture') as read:
                self.assertIsNone(await video.frame())
                read.assert_not_called()
            with (
                patch.object(screen, 'verified', side_effect=['a', 'a', 'b']),
                patch.object(screen, 'capture', return_value=b'stale'),
            ):
                self.assertIsNone(await video.frame())
        video.next = AsyncMock(side_effect=ValueError())
        with patch.object(screen, 'verified', return_value='a'), patch.object(screen, 'capture') as read:
            with self.assertRaises(ValueError):
                await video.frame()
            read.assert_not_called()

    async def test_video_challenges_original_transport_after_every_frame(self):
        args = screen.argparse.Namespace(profile='profile', registration='entry')
        identity = b'0123456789abcdef'
        entry = {'Identity': screen.hashlib.sha256(identity).hexdigest()}
        proof = screen.ViewerProof((entry, '42'))
        proc = AsyncMock(returncode=None)
        proc.stdin.write = Mock()
        proc.stdin.close = Mock()
        proc.kill = Mock()
        proc.stdout.readline.side_effect = lambda: proc.stdin.write.call_args.args[0].strip() + b' ' + identity + b'\n'
        with (
            patch.object(screen.asyncio, 'create_subprocess_exec', return_value=proc) as opened,
            patch.object(screen, 'lookup', side_effect=[entry, entry, {}]),
            patch.object(screen, 'verified') as slow,
        ):
            self.assertTrue(await proof.check(args))
            self.assertTrue(await proof.check(args))
            proc.stdout.readline.side_effect = None
            proc.stdout.readline.return_value = proc.stdin.write.call_args.args[0].strip() + b' ' + identity + b'\n'
            self.assertFalse(await proof.check(args))  # replay
            identity = b'aaaaaaaaaaaaaaaa'
            proc.stdout.readline.side_effect = lambda: (
                proc.stdin.write.call_args.args[0].strip() + b' ' + identity + b'\n'
            )
            self.assertFalse(await proof.check(args))  # other phone
            identity = b'0123456789abcdef'
            self.assertFalse(await proof.check(args))  # profile changed
            proc.stdout.readline.side_effect = None
            proc.stdout.readline.return_value = b''
            self.assertFalse(await proof.check(args))  # lost transport
            slow.assert_not_called()
            opened.assert_awaited_once()
            self.assertEqual(opened.call_args.args[:3], ('adb', '-t', '42'))
            await proof.close()
            self.assertFalse(await proof.check(args))
            proc.kill.assert_called_once()
            proc.wait.assert_awaited_once()

    async def test_no_stdin_requires_full_verification_for_each_frame(self):
        proof = screen.ViewerProof(('entry', '42'))
        proc = AsyncMock(returncode=1)
        proc.stdin.write = Mock(side_effect=BrokenPipeError())
        with (
            patch.object(screen.asyncio, 'create_subprocess_exec', return_value=proc),
            patch.object(screen, 'verified', side_effect=[proof.binding, ('entry', '43')]) as verify,
        ):
            self.assertTrue(await proof.check(None))
            self.assertFalse(proof.connected())
            self.assertFalse(await proof.check(None))
            self.assertEqual(verify.await_count, 2)

    async def test_viewer_drops_frame_on_generation_change_or_proof_failure(self):
        video = screen.Video(screen.argparse.Namespace(profile='profile', registration='entry'))
        proof = video.proof = screen.ViewerProof(('entry', '42'))
        proof.connected = Mock(return_value=True)
        video.next = AsyncMock(return_value=b'frame')
        video.worker = Mock()

        async def replace(_):
            video.proof = screen.ViewerProof(proof.binding)
            return True

        with (
            patch.object(screen, 'lookup', side_effect=['entry', 'entry', 'entry', 'other']),
            patch.object(screen, 'capture') as capture,
        ):
            proof.check = AsyncMock(return_value=True)
            self.assertEqual(await video.frame(), b'frame')
            proof.check = AsyncMock(side_effect=replace)
            self.assertIsNone(await video.frame())
            video.worker.cancel.assert_not_called()
            video.proof = proof
            proof.check = AsyncMock(return_value=False)
            self.assertIsNone(await video.frame())
            video.worker.cancel.assert_called_once()
            self.assertIsNone(await video.frame())
            self.assertEqual(video.next.await_count, 3)
            capture.assert_not_called()

    async def test_rebind_discards_pixels(self):
        video = screen.Video(None)
        video.next = AsyncMock(return_value=b'pixels')
        with patch.object(screen, 'verified', side_effect=['old', 'new']):
            self.assertIsNone(await video.frame())


if __name__ == '__main__':
    unittest.main()
