import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { once } from 'node:events'
import { createServer } from 'node:net'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'

const helper = fileURLToPath(new URL('./androidChannel.mjs', import.meta.url))
const packet = text => text.length.toString(16).padStart(4, '0') + text

for (const accept of [false, true]) {
  test(accept ? 'authenticated stream' : 'reject malformed readiness', { timeout: 5000 }, async t => {
    const name = 'armillary-' + randomUUID()
    const proof = randomUUID()
    let peers = 0
    const server = createServer(socket => {
      t.after(() => socket.destroy())
      const owner = ++peers === 1
      const service = owner
        ? 'shell:am instrument -w -e Stream 1 org.armillary.controls/.Bridge'
        : 'localabstract:' + name
      const expected = [packet('host:transport-id:7'), packet(service)]
      if (!owner) expected.push(proof + 'request')
      let buffer = ''
      socket.on('data', chunk => {
        buffer += chunk.toString()
        while (expected.length && buffer.length >= expected[0].length) {
          const next = expected.shift()
          assert.equal(buffer.slice(0, next.length), next)
          buffer = buffer.slice(next.length)
          if (expected.length || owner) socket.write('OKAY')
          if (expected.length) continue
          if (!owner) socket.write('response')
          else if (accept) {
            socket.write('INSTRUMENTATION_STATUS: Chan')
            socket.write('nel=' + name + ' ' + proof + '\r\n')
          } else socket.end('INSTRUMENTATION_STATUS: Channel=' + name + ' invalid\n')
        }
      })
    })
    server.listen({ port: 0, host: 'localhost', family: 4 })
    await once(server, 'listening')
    t.after(() => server.close())
    const worker = spawn(process.execPath, [helper, '7'], {
      env: { ANDROID_ADB_SERVER_PORT: String(server.address().port) }
    })
    t.after(() => worker.kill())
    const closed = once(worker, 'close')
    let reply = ''
    worker.stdout.on('data', data => { reply += data })
    worker.stdin.write('request')
    if (accept) {
      await once(worker.stdout, 'data')
      worker.kill()
    }
    const [code] = await closed
    if (!accept) assert.equal(code, 1)
    assert.equal(peers, accept ? 2 : 1)
    assert.equal(reply, accept ? 'response' : '')
  })
}
