const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const vm = require('node:vm')
const ts = require('typescript')
const listeners = new Map()
let removed = 0
function load(file) {
  const output = ts.transpileModule(fs.readFileSync(file, 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  }).outputText
  const exports = {}
  vm.runInNewContext(`(function(exports, require) { ${output}\n})`, { console, URL })(exports, name => {
    if (name === '@tauri-apps/api/core') return { invoke: async () => null }
    if (name === '@tauri-apps/api/event') return { listen: async (event, callback) => {
      listeners.set(event, callback)
      return () => { listeners.delete(event); removed++ }
    } }
    if (name.startsWith('@shared/')) return load(path.resolve(__dirname, '../src/shared', name.slice(8) + '.ts'))
    throw new Error(`Unexpected dependency ${name}`)
  })
  return exports
}
async function main() {
  const { tauriApiBridge: api } = load(path.resolve(__dirname, '../src/renderer/src/bridge/tauri-bridge.ts'))
  const { IPC_CHANNELS } = load(path.resolve(__dirname, '../src/shared/ipc.ts'))
  const batches = []
  const unsubscribe = api.events.onLogs(batch => batches.push(batch))
  await Promise.resolve()
  const emit = data => listeners.get(IPC_CHANNELS.EVENT_LOG)({ payload: data })
  emit({ type: 'info', payload: 'level=warning msg="DNS failed"' })
  assert.equal(batches[0].length, 1)
  assert.equal(batches[0][0].type, 'warning')
  assert.equal(batches[0][0].source, 'mihomo')
  emit([{ type: 'error', payload: 'https://host.example/private?token=secret' }, { type: 'debug', payload: 'trace', source: 'app' }])
  assert.equal(batches[1].length, 2)
  assert.ok(!batches[1][0].payload.includes('secret'))
  assert.equal(batches[1][1].source, 'app')
  unsubscribe()
  assert.equal(removed, 1)
  const entries = []
  const unsubscribeSingle = api.events.onLog(entry => entries.push(entry))
  await Promise.resolve()
  emit([{ type: 'info', payload: 'one' }, { type: 'info', payload: 'two' }])
  assert.equal(entries.length, 2)
  unsubscribeSingle()
  const unsubscribeEarly = api.events.onLogs(() => assert.fail('disposed listener called'))
  unsubscribeEarly()
  await Promise.resolve()
  assert.equal(removed, 3)
  console.log('Tauri bridge: single logs, batches, parsing, redaction and listener disposal passed')
}
main().catch(error => { console.error(error); process.exitCode = 1 })
