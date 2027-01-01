#!/usr/bin/env node
// Run beside the local ADB server. The node has already verified the transport
// and the signed controls APK. Only the two fixed services below are requested.
import { createConnection } from 'node:net'
import { once } from 'node:events'

const [, , transport] = process.argv
const port = Number(process.env.ANDROID_ADB_SERVER_PORT ?? 5037)
const stop = () => process.exit(1)
if (!/^[1-9][0-9]{0,9}$/.test(transport) || !Number.isInteger(port) || port < 1 || port > 65535) stop()

async function read(stream, count) {
  for (;;) {
    const data = stream.read(count)
    if (data) return data.toString('ascii')
    if (stream.readableEnded) stop()
    await once(stream, 'readable')
  }
}

async function open(service) {
  const stream = createConnection({ host: 'localhost', family: 4, port })
  stream.on('error', stop).on('close', stop)
  await once(stream, 'connect')
  if (!stream.remoteAddress.startsWith('127.')) stop()
  for (const request of ['host:transport-id:' + transport, service]) {
    stream.write(request.length.toString(16).padStart(4, '0') + request)
    if ((await read(stream, 4)) !== 'OKAY') stop()
  }
  return stream
}

async function main() {
  const timer = setTimeout(stop, 7000)
  const owner = await open('shell:am instrument -w -e Stream 1 org.armillary.controls/.Bridge')
  let line = ''
  for (let i = 0; i < 4096; i++) {
    const c = await read(owner, 1)
    if (c !== '\n') {
      line += c
      continue
    }
    const match = /^INSTRUMENTATION_STATUS: Channel=(armillary-[0-9a-f-]{36}) ([0-9a-f-]{36})$/.exec(line.trim())
    if (match) {
      const wire = await open('localabstract:' + match[1])
      wire.write(match[2])
      clearTimeout(timer)
      owner.resume()
      process.stdin.pipe(wire).pipe(process.stdout)
      return
    }
    line = ''
  }
  stop()
}

main().catch(stop)
