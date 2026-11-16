const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const net = require('node:net')
const { spawn, execFile } = require('node:child_process')
const { promisify } = require('node:util')
const { once } = require('node:events')
const root = path.resolve(__dirname, '..')
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms))
const runFile = promisify(execFile)
async function coreProcesses(parentPid) {
  const powershell = path.join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe')
  const { stdout } = await runFile(powershell, ['-NoProfile', '-NonInteractive', '-Command',
    `Get-CimInstance Win32_Process -Filter "ParentProcessId = ${parentPid} AND Name = 'mihomo.exe'" | Select-Object -ExpandProperty ProcessId | ConvertTo-Json -Compress`
  ], { windowsHide: true, timeout: 10000 })
  const result = stdout.trim() ? JSON.parse(stdout) : []
  return Array.isArray(result) ? result : [result]
}
async function resourceSnapshot(parentPid) {
  const powershell = path.join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe')
  const script = `$all = @(Get-CimInstance Win32_Process); $ids = [System.Collections.Generic.HashSet[int]]::new(); [void]$ids.Add(${parentPid}); do { $changed = $false; foreach ($entry in $all) { if ($ids.Contains([int]$entry.ParentProcessId) -and $ids.Add([int]$entry.ProcessId)) { $changed = $true } } } while ($changed); $rows = @(foreach ($entry in $all) { if ($ids.Contains([int]$entry.ProcessId)) { try { $proc = Get-Process -Id $entry.ProcessId -ErrorAction Stop; [pscustomobject]@{pid=$entry.ProcessId; name=$entry.Name; commandLine=$entry.CommandLine; workingSetBytes=$proc.WorkingSet64; privateBytes=$proc.PrivateMemorySize64; cpuMs=$proc.TotalProcessorTime.TotalMilliseconds} } catch {} } }); ConvertTo-Json -InputObject $rows -Compress`
  const { stdout } = await runFile(powershell, ['-NoProfile', '-NonInteractive', '-Command', script], { windowsHide: true, timeout: 15000 })
  const processes = JSON.parse(stdout)
  return { measuredAt: Date.now(), processes, workingSetBytes: processes.reduce((sum, proc) => sum + proc.workingSetBytes, 0), privateBytes: processes.reduce((sum, proc) => sum + proc.privateBytes, 0), cpuMs: processes.reduce((sum, proc) => sum + proc.cpuMs, 0) }
}
function processAlive(pid) {
  try { process.kill(pid, 0); return true } catch (error) {
    if (error.code === 'ESRCH') return false
    throw error
  }
}
async function freePort() {
  const server = net.createServer()
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  const port = server.address().port
  await new Promise(resolve => server.close(resolve))
  return port
}
async function main() {
  const startedAt = Date.now()
  const measurements = {}
  const autoConnect = process.argv.includes('--auto-connect')
  const silentStart = process.argv.includes('--silent-start')
  const lowMemory = process.argv.includes('--low-memory')
  const binary = path.join(root, 'src-tauri/target/debug/qzyrium-clash.exe')
  assert.ok(fs.existsSync(binary), 'Build first: pnpm tauri build --debug --no-bundle')
  const directory = path.join(root, 'artifacts', `native-${Date.now()}`)
  fs.mkdirSync(directory, { recursive: true })
  const dataDir = path.join(directory, 'data')
  const instanceId = `native-${Date.now()}`
  fs.mkdirSync(dataDir)
  const [debugPort, mixedPort, controllerPort] = await Promise.all([freePort(), freePort(), freePort()])
  fs.writeFileSync(path.join(dataDir, 'settings.json'), JSON.stringify({
    general: { language: 'en', autoConnect, lowMemoryMode: lowMemory, autoCheckUpdates: false, closeAction: 'quit' },
    kernel: { mixedPort, controllerPort, controllerSecret: 'smoke&?#secret' }, sysProxy: { enable: false }
  }))
  const child = spawn(binary, silentStart ? ['--silent'] : [], { cwd: root, windowsHide: true, env: {
    ...process.env, QZYRIUM_TEST_DATA_DIR: dataDir, QZYRIUM_TEST_INSTANCE_ID: instanceId,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${debugPort}`, RUST_BACKTRACE: '1'
  }, stdio: ['ignore', 'pipe', 'pipe'] })
  fs.writeFileSync(path.join(directory, 'session.json'), JSON.stringify({pid:child.pid,debugPort,mixedPort,controllerPort}))
  const exit = once(child, 'exit')
  let output = ''
  child.stdout.on('data', chunk => { output += chunk })
  child.stderr.on('data', chunk => { output += chunk })
  let socket
  let cleanupCore
  let sequence = 0
  const pending = new Map()
  const errors = []
  try {
    if (silentStart) {
      assert.ok(autoConnect, 'silent startup scenario requires autoconnect')
      let connected = false
      for (let attempt = 0; attempt < 100; attempt++) {
        try { connected = (await fetch(`http://127.0.0.1:${controllerPort}/version`, {headers:{Authorization:'Bearer smoke&?#secret'}})).ok } catch {}
        if (connected) break
        await sleep(100)
      }
      assert.ok(connected, 'silent startup connects without creating the interface')
      let pages = []
      try { pages = await fetch(`http://127.0.0.1:${debugPort}/json/list`).then(r => r.json()) } catch {}
      assert.ok(!pages.some(page => page.type === 'page'), 'silent startup keeps WebView absent')
      const wake = spawn(binary, [], {cwd:root, windowsHide:true, env:{...process.env,QZYRIUM_TEST_DATA_DIR:path.join(directory,'wake-data'),QZYRIUM_TEST_INSTANCE_ID:instanceId},stdio:'ignore'})
      assert.equal((await once(wake, 'exit'))[0], 0, 'second launch opens silent instance')
    }
    let target
    for (let attempt = 0; attempt < 150; attempt++) {
      assert.equal(child.exitCode, null, `Application exited early: ${output}`)
      try {
        const pages = await fetch(`http://127.0.0.1:${debugPort}/json/list`).then(r => r.json())
        target = pages.find(page => page.type === 'page' && page.webSocketDebuggerUrl && page.url !== 'about:blank' && (/tauri\.localhost|tauri:\/\/|127\.0\.0\.1/.test(page.url) || !page.url.startsWith('chrome-extension:')))
        if (target) break
        if (attempt === 100) console.log('Pending WebView targets:', JSON.stringify(pages.map(page=>({url:page.url,type:page.type}))))
      } catch {}
      await sleep(200)
    }
    assert.ok(target, `WebView2 debugging endpoint unavailable: ${output}`)
    const connect = async nextTarget => {
      socket = new WebSocket(nextTarget.webSocketDebuggerUrl)
    await once(socket, 'open')
    socket.addEventListener('message', event => {
      const message = JSON.parse(event.data)
      if (message.method === 'Runtime.exceptionThrown') errors.push(message.params.exceptionDetails.text + ': ' + (message.params.exceptionDetails.exception?.description || ''))
      const waiter = pending.get(message.id)
      if (waiter) {
        pending.delete(message.id)
        clearTimeout(waiter.timer)
        message.error ? waiter.reject(new Error(JSON.stringify(message.error))) : waiter.resolve(message.result)
      }
    })
    }
    await connect(target)
    const send = (method, params = {}) => new Promise((resolve, reject) => {
      const id = ++sequence
      const timer = setTimeout(() => { pending.delete(id); reject(new Error(`CDP timeout: ${method}`)) }, 15000)
      pending.set(id, { resolve, reject, timer })
      socket.send(JSON.stringify({ id, method, params }))
    })
    const evaluate = async expression => {
      const result = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }).catch(error => { throw new Error(`${error.message}: ${expression}`) })
      if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description || JSON.stringify(result.exceptionDetails))
      return result.result?.value
    }
    cleanupCore = () => evaluate('window.api.kernel.stop()')
    await send('Runtime.enable')
    let ready = false
    for (let attempt = 0; attempt < 100; attempt++) {
      ready = await evaluate('Boolean(window.api && document.querySelector("button"))')
      if (ready) break
      await sleep(100)
    }
    assert.ok(ready, `Application did not render: ${target.url}`)
    console.log('Native interface ready')
    const boot = await evaluate('window.api.app.getBootSnapshot()')
    assert.equal(boot.settings.kernel.mixedPort, mixedPort, 'isolated test settings loaded')
    if (autoConnect) {
      for (let attempt = 0; attempt < 100 && await evaluate('window.api.kernel.getStatus()') !== 'running'; attempt++) await sleep(100)
      assert.equal(await evaluate('window.api.kernel.getStatus()'), 'running', 'autoConnect starts Mihomo without a UI action')
    } else assert.equal(boot.coreStatus, 'stopped')
    measurements.interfaceReadyMs = Date.now() - startedAt
    const profileName = 'Профиль с длинным русским названием для проверки трея'
    const profile = await evaluate(`window.api.profiles.add(${JSON.stringify({ name: profileName, type: 'local', content: 'proxies: []\nrules:\n  - MATCH,DIRECT\n' })})`)
    assert.ok(profile.id)
    const ruleDraft = [
      { id: 'native-block', type: 'DOMAIN', payload: 'blocked.example', proxy: 'REJECT', position: 'top' },
      { id: 'native-invalid', type: 'INVALID-RULE-TYPE', payload: 'bad.example', proxy: 'DIRECT' }
    ]
    const checkedRules = await evaluate(`window.api.profiles.validateCustomRules(${JSON.stringify(profile.id)}, ${JSON.stringify(ruleDraft)})`)
    assert.ok(checkedRules[1].validationError, 'invalid user rule quarantined by Mihomo')
    await evaluate(`window.api.profiles.saveCustomRules(${JSON.stringify(profile.id)}, ${JSON.stringify(ruleDraft)})`)
    const preview = await evaluate('window.api.mihomo.getConfigPreview({kernel:{mode:"global"}})')
    assert.equal(preview.profileName, profileName)
    assert.match(preview.effective, /mode: global/)
    assert.match(preview.effective, /DOMAIN,blocked.example,REJECT/)
    assert.ok(!preview.effective.includes('INVALID-RULE-TYPE'))
    const effective = await evaluate('window.api.mihomo.getEffectiveCore()')
    assert.equal(effective.ports['mixed-port'].value, mixedPort)
    await evaluate('window.__smokeLogs=[]; window.__smokeTraffic=[]; window.api.events.onLogs(logs=>window.__smokeLogs.push(...logs)); window.api.events.onTraffic(value=>window.__smokeTraffic.push(value)); true')
    await sleep(100)
    console.log('Starting native core')
    await evaluate('window.api.kernel.start()')
    assert.equal(await evaluate('window.api.kernel.getStatus()'), 'running')
    const configs = await evaluate('window.api.mihomo.getConfigs()')
    assert.equal(configs['mixed-port'], mixedPort)
    assert.ok((await evaluate('window.api.mihomo.getRules()')).some(rule => rule.payload === 'blocked.example' && rule.proxy === 'REJECT'), 'saved custom rule reaches live core')
    const liveDraft = [{ id: 'native-live', type: 'DOMAIN', payload: 'live.example', proxy: 'REJECT' }]
    await evaluate(`window.api.profiles.saveCustomRules(${JSON.stringify(profile.id)}, ${JSON.stringify(liveDraft)})`)
    assert.ok((await evaluate('window.api.mihomo.getRules()')).some(rule => rule.payload === 'live.example'), 'rule changes applied to running core')
    const originalRaw = await evaluate(`window.api.profiles.getRawConfig(${JSON.stringify(profile.id)})`)
    const inheritedPort = await freePort()
    await evaluate(`window.api.profiles.saveRawConfig(${JSON.stringify(profile.id)}, ${JSON.stringify(originalRaw + '\nmixed-port: ')} + ${inheritedPort})`)
    await evaluate('window.api.settings.update({kernel:{inheritMixedPort:true}})')
    assert.equal((await evaluate('window.api.sysproxy.getStatus()')).port, inheritedPort)
    assert.equal((await evaluate('window.api.app.getBootSnapshot()')).sysProxy.port, inheritedPort, 'boot and standalone proxy status agree on inherited port')
    await evaluate('window.api.settings.update({kernel:{inheritMixedPort:false}})')
    await evaluate(`window.api.profiles.saveRawConfig(${JSON.stringify(profile.id)}, ${JSON.stringify(originalRaw)})`)

    assert.ok(await evaluate(`window.api.profiles.saveRawConfig(${JSON.stringify(profile.id)}, 'rules: [').then(() => false, () => true)`), 'invalid raw YAML rejected')
    assert.equal(await evaluate(`window.api.profiles.getRawConfig(${JSON.stringify(profile.id)})`), originalRaw, 'invalid edit preserves profile')
    assert.equal(await evaluate('window.api.kernel.getStatus()'), 'running')
    const editedRaw = 'proxies: []\nrules:\n  - DOMAIN,base.example,DIRECT\n  - MATCH,DIRECT\n'
    await evaluate(`window.api.profiles.saveRawConfig(${JSON.stringify(profile.id)}, ${JSON.stringify(editedRaw)})`)
    assert.ok((await evaluate('window.api.mihomo.getRules()')).some(rule => rule.payload === 'base.example'), 'raw profile edit applied to running core')
    const alternate = await evaluate(`window.api.profiles.add(${JSON.stringify({name: 'Alternate profile', type: 'local', content: 'proxies: []\nrules:\n  - DOMAIN,alternate.example,DIRECT\n  - MATCH,DIRECT\n'})})`)
    await evaluate(`window.api.profiles.setActive(${JSON.stringify(alternate.id)})`)
    assert.ok((await evaluate('window.api.mihomo.getRules()')).some(rule => rule.payload === 'alternate.example'), 'profile activation applied to running core')
    await evaluate(`window.api.profiles.delete(${JSON.stringify(alternate.id)})`)
    assert.equal((await evaluate('window.api.profiles.getActive()')).id, profile.id)
    assert.ok((await evaluate('window.api.mihomo.getRules()')).some(rule => rule.payload === 'live.example'), 'deleting active profile applies its replacement')
    const converted = await evaluate(`window.api.profiles.add(${JSON.stringify({
      name: 'Converted URIs',
      type: 'local',
      content: 'ss://YWVzLTI1Ni1nY206cGFzc3dvcmQ=@example.com:8388/#Proxy1\\nss://YWVzLTI1Ni1nY206cGFzc3dvcmQ=@example.com:8389/#Proxy2\\n'
    })})`)
    assert.ok(converted.id)
    const convertedRaw = await evaluate(`window.api.profiles.getRawConfig(${JSON.stringify(converted.id)})`)
    assert.ok(convertedRaw.includes('Proxy1') && convertedRaw.includes('Proxy2') && convertedRaw.includes('PROXY'), 'subscription proxy URIs converted to Clash YAML')
    const patched = await evaluate(`window.api.profiles.updateInfo(${JSON.stringify(converted.id)}, { interval: 120, autoUpdate: true, customUA: "CustomUA/1.0" })`)
    assert.equal(patched.interval, 120)
    assert.equal(patched.customUA, 'CustomUA/1.0')
    const ssrfBlocked = await evaluate(`window.api.profiles.add(${JSON.stringify({ type: 'remote', url: 'http://127.0.0.1/sub' })}).then(() => false, () => true)`)
    assert.ok(ssrfBlocked, 'loopback subscription blocked by SSRF policy')
    await evaluate(`window.api.profiles.delete(${JSON.stringify(converted.id)})`)
    const testBackupFile = path.join(directory, 'backup-export.json').replace(/\\/g, '/')
    const backupExported = await evaluate(`window.api.app.exportBackup(${JSON.stringify(testBackupFile)})`)
    assert.equal(backupExported, true, 'backup export completed')
    assert.ok(fs.existsSync(testBackupFile), 'backup file written to disk')
    const backupContent = JSON.parse(fs.readFileSync(testBackupFile, 'utf8'))
    assert.equal(backupContent.format, 'qzyrium-backup')
    assert.ok(backupContent.profiles.length > 0)

    const testDiagFile = path.join(directory, 'diag-export.zip').replace(/\\/g, '/')
    const diagExported = await evaluate(`window.api.app.exportDiagnostics(${JSON.stringify(testDiagFile)})`)
    assert.equal(diagExported, true, 'diagnostics export completed')
    assert.ok(fs.existsSync(testDiagFile), 'diagnostics zip written to disk')
    assert.ok(fs.statSync(testDiagFile).size > 100, 'diagnostics zip is non-empty')

    const testConfigFile = path.join(directory, 'custom-config.json').replace(/\\/g, '/')
    const configSaved = await evaluate(`window.api.theme.saveConfigFile(${JSON.stringify(testConfigFile)}, ${JSON.stringify('{"custom": true}')})`)
    assert.equal(configSaved, true, 'config file saved')
    assert.equal(fs.readFileSync(testConfigFile, 'utf8'), '{"custom": true}')

    const backupImported = await evaluate(`window.api.app.importBackup(${JSON.stringify(testBackupFile)})`)
    assert.equal(backupImported, true, 'backup restore staged')
    assert.ok(fs.existsSync(path.join(dataDir, 'restore-pending.json')), 'restore-pending staged in data directory')
    fs.rmSync(path.join(dataDir, 'restore-pending.json'), { force: true })

    const coreInfo = await evaluate('window.api.kernel.getCoreInfo()')
    assert.ok(coreInfo.installedVersion, 'core version info resolved')
    assert.equal(coreInfo.channel, 'stable', 'default channel is stable')
    assert.equal(coreInfo.isBundled, true, 'bundled sidecar detected')

    const updaterStatus = await evaluate('window.api.app.getUpdaterStatus()')
    assert.ok(updaterStatus.state, 'updater status returned')

    const whatsNew = await evaluate('window.api.app.getWhatsNew()')
    assert.equal(whatsNew, null, 'first launch whats-new is null')

    const procIcon = await evaluate('window.api.app.getProcessIcon("cmd.exe")')
    assert.ok(procIcon && procIcon.startsWith('data:image/bmp;base64,'), 'process icon extracted as bmp base64')

    const globeLocations = await evaluate('window.api.mihomo.getGlobeLocations()')
    assert.ok(globeLocations && Array.isArray(globeLocations.routes), 'globe locations structure returned')

    const initialProxy = await evaluate('window.api.sysproxy.getStatus()')
    assert.equal(typeof initialProxy.enabled, 'boolean', 'sysproxy status has boolean enabled')
    assert.equal(initialProxy.mode, 'manual', 'default sysproxy mode is manual')

    await evaluate('window.api.settings.update({sysProxy:{mode:"pac"}})')
    const pacProxy = await evaluate('window.api.sysproxy.getStatus()')
    assert.equal(pacProxy.mode, 'pac', 'sysproxy mode switched to pac')
    await evaluate('window.api.settings.update({sysProxy:{mode:"manual"}})')

    const testClipToken = `clip-test-${Date.now()}`
    const copied = await evaluate(`window.api.app.copyToClipboard(${JSON.stringify(testClipToken)})`)
    assert.equal(copied, true, 'native clipboard write succeeded')
    const readBack = await evaluate('window.api.app.readClipboard()')
    assert.equal(readBack, testClipToken, 'native clipboard read succeeded without browser permission dialog')

    await evaluate('window.api.settings.setShortcutRecording(true)')
    await evaluate('window.api.settings.setShortcutRecording(false)')

    assert.ok(Array.isArray(await evaluate('window.api.mihomo.getProviders("proxies")')))
    for (let attempt = 0; attempt < 60; attempt++) {
      if (await evaluate('window.__smokeTraffic.length > 0 && window.__smokeLogs.length > 0')) break
      await sleep(100)
    }
    assert.ok(await evaluate('window.__smokeTraffic.length > 0'), 'native traffic events arrive')
    assert.ok(await evaluate('window.__smokeLogs.length > 0'), 'native log batches arrive')
    await evaluate('window.api.settings.update({kernel:{mode:"global"}})')
    assert.equal((await evaluate('window.api.mihomo.getConfigs()')).mode, 'global', 'settings applied to running core')
    await evaluate('window.api.kernel.restart()')
    assert.equal(await evaluate('window.api.kernel.getStatus()'), 'running')
    // Install an isolated local candidate to exercise switching without downloading.
    const alphaDir = path.join(dataDir, 'cores', 'alpha')
    fs.mkdirSync(alphaDir, { recursive: true })
    fs.copyFileSync(path.join(root, 'resources', 'sidecar', 'mihomo.exe'), path.join(alphaDir, 'mihomo.exe'))
    const beforeSwitch = await coreProcesses(child.pid)
    await evaluate('window.api.kernel.switchChannel("alpha")')
    assert.equal((await evaluate('window.api.settings.get()')).kernel.channel, 'alpha')
    assert.equal(await evaluate('window.api.kernel.getStatus()'), 'running')
    const afterSwitch = await coreProcesses(child.pid)
    assert.equal(afterSwitch.length, 1, 'channel switch leaves exactly one core')
    assert.ok(beforeSwitch.every(pid => !processAlive(pid)), 'channel switch terminates previous core')
    await evaluate('window.api.kernel.switchChannel("stable")')
    assert.equal((await evaluate('window.api.settings.get()')).kernel.channel, 'stable')
    await evaluate('window.api.settings.update({general:{autoRestartCore:true,coreRestartDelaySeconds:0}})')
    await evaluate('window.api.kernel.stop()')
    await sleep(500)
    assert.equal(await evaluate('window.api.kernel.getStatus()'), 'stopped')
    await evaluate('window.api.settings.update({general:{autoRestartCore:false}})')
    // Leave the core running to verify cleanup on normal application exit.
    console.log('Starting native core')
    await evaluate('window.api.kernel.start()')
    await sleep(300)
    await evaluate(`Array.from(document.querySelectorAll('button')).find(button => button.textContent.trim() === 'Skip')?.click(); true`)
    const messages = require('../src/renderer/src/i18n/messages/en/common.json')
    for (const label of ['proxies', 'profiles', 'connections', 'rules', 'logs', 'settings', 'dashboard'].map(key => messages[key])) {
      assert.ok(await evaluate(`(() => { const button = document.querySelector('nav button[aria-label="${label}"]'); button?.click(); return Boolean(button) })()`), `navigation: ${label}`)
      await sleep(300)
      assert.equal(await evaluate(`document.querySelector('nav button[aria-current="page"]')?.getAttribute('aria-label')`), label, `navigation ${label}: ${JSON.stringify(errors)}`)
    }
    const screenshot = await send('Page.captureScreenshot', { format: 'png' })
    fs.writeFileSync(path.join(directory, 'window.png'), Buffer.from(screenshot.data, 'base64'))
    assert.deepEqual(errors, [], 'no unhandled WebView exceptions')
    const corePids = await coreProcesses(child.pid)
    assert.equal(corePids.length, 1, 'exactly one Mihomo process after all starts and restarts')
    const nativeKeys = async keys => {
      const keyMap = {
        '^%{F10}': 589993,
        '^%{F11}': 589994,
        '^%{F12}': 589995
      }
      const hotkeyId = keyMap[keys]
      const powershell = path.join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe')
      const script = `
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public class NativeKeysHelper {
    [DllImport("user32.dll")] public static extern IntPtr FindWindow(string lpClassName, string lpWindowName);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);
}
"@
$hwnd = [NativeKeysHelper]::FindWindow("global_hotkey_app", $null)
if ($hwnd -ne [IntPtr]::Zero -and ${hotkeyId ? 1 : 0} -eq 1) {
    [NativeKeysHelper]::PostMessage($hwnd, 0x0312, [IntPtr]${hotkeyId || 0}, [IntPtr]::Zero)
} else {
    $shell = New-Object -ComObject WScript.Shell
    $shell.SendKeys('${keys}')
}
`
      await runFile(powershell, ['-NoProfile', '-NonInteractive', '-Command', script], { windowsHide: true, timeout: 10000 })
    }
    await evaluate('window.api.settings.update({general:{shortcuts:{showWindow:"Ctrl+Alt+F12",ruleMode:"Ctrl+Alt+F11",globalMode:"Ctrl+Alt+F10"}}})')
    await nativeKeys('^%{F11}')
    for (let attempt = 0; attempt < 100; attempt++) {
      if ((await evaluate('window.api.mihomo.getConfigs()')).mode === 'rule') break
      await sleep(100)
    }
    assert.equal((await evaluate('window.api.mihomo.getConfigs()')).mode, 'rule', 'OS global shortcut reaches the core')
    await evaluate('window.api.settings.setShortcutRecording(true)')
    await nativeKeys('^%{F10}')
    await sleep(300)
    assert.equal((await evaluate('window.api.mihomo.getConfigs()')).mode, 'rule', 'recording releases global shortcuts')
    await evaluate('window.api.settings.setShortcutRecording(false)')
    await nativeKeys('^%{F10}')
    for (let attempt = 0; attempt < 100; attempt++) {
      if ((await evaluate('window.api.mihomo.getConfigs()')).mode === 'global') break
      await sleep(100)
    }
    assert.equal((await evaluate('window.api.mihomo.getConfigs()')).mode, 'global', 'shortcuts resume after recording')
    assert.deepEqual(await coreProcesses(child.pid), corePids, "routing shortcuts preserve existing core process")
    assert.equal(corePids.length, 1)
    await evaluate('window.api.window.setReleaseBlocked(true)')
    await evaluate('window.api.app.enterCoreOnly()')
    await sleep(400)
    assert.equal(await evaluate('window.api.kernel.getStatus()'), 'running', 'release guard preserves an editor window')
    await evaluate('window.api.window.setReleaseBlocked(false)')
    measurements.visible = await resourceSnapshot(child.pid)
    await sleep(2000)
    const visibleIdle = await resourceSnapshot(child.pid)
    measurements.visibleIdleCpuPercent = Math.max(0, (visibleIdle.cpuMs - measurements.visible.cpuMs) / (visibleIdle.measuredAt - measurements.visible.measuredAt) * 100)
    if (lowMemory) {
      console.log('Waiting for automatic interface release in memory mode')
      await evaluate('window.api.settings.update({general:{closeAction:"tray"}})')
      await evaluate('window.api.window.close()')
      await sleep(33000)
    } else await evaluate('window.api.app.enterCoreOnly()')
    await sleep(1200)
    let released = false
    try { released = !(await fetch(`http://127.0.0.1:${debugPort}/json/list`).then(r => r.json())).some(page => page.type === 'page') }
    catch { released = true }
    assert.ok(released, 'core-only actually destroys the WebView')
    assert.deepEqual(await coreProcesses(child.pid), corePids, 'core-only preserves the running core')
    await sleep(2000)
    measurements.released = await resourceSnapshot(child.pid)
    assert.ok(!measurements.released.processes.some(proc => proc.name === 'msedgewebview2.exe' && /renderer/i.test(proc.commandLine || '')), 'released window has no renderer')
    await nativeKeys('^%{F12}')
    let restored
    for (let attempt = 0; attempt < 100; attempt++) {
      try { restored = (await fetch(`http://127.0.0.1:${debugPort}/json/list`).then(r => r.json())).find(page => page.type === 'page' && page.webSocketDebuggerUrl) } catch {}
      if (restored) break
      await sleep(100)
    }
    assert.ok(restored, 'show-window shortcut recreates the WebView')
    socket?.close()
    await connect(restored)
    await send('Runtime.enable')
    for (let attempt = 0; attempt < 100; attempt++) {
      if (await evaluate('Boolean(window.api && document.querySelector("button"))')) break
      await sleep(100)
    }
    assert.equal(await evaluate('window.api.kernel.getStatus()'), 'running')
    assert.deepEqual(await coreProcesses(child.pid), corePids, 'restoring interface preserves the core PID')
    if (lowMemory) await evaluate('window.api.settings.update({general:{closeAction:"quit"}})')
    measurements.restored = await resourceSnapshot(child.pid)
    await evaluate('window.api.window.minimize()')
    const duplicateData = path.join(directory, 'duplicate-data')
    const duplicate = spawn(binary, ['qzyrium://install-config?url=https%3A%2F%2Fexample.com%2Fnative-import&name=Native%20Import'], { cwd: root, windowsHide: true, env: {
      ...process.env, QZYRIUM_TEST_DATA_DIR: duplicateData, QZYRIUM_TEST_INSTANCE_ID: instanceId
    }, stdio: 'ignore' })
    const duplicateDeadline = setTimeout(() => duplicate.kill(), 15000)
    const [duplicateCode] = await once(duplicate, 'exit')
    clearTimeout(duplicateDeadline)
    assert.equal(duplicateCode, 0, 'second instance exits cleanly')
    assert.ok(!fs.existsSync(duplicateData), 'second instance never initializes application data or core')
    assert.deepEqual(await coreProcesses(child.pid), corePids, 'second launch leaves exactly the original core')
    assert.equal(await evaluate('window.__TAURI_INTERNALS__.invoke("plugin:window|is_minimized", {label:"main"})'), false, 'second launch restores the running window')
    await evaluate('window.api.settings.update({general:{reconnectAfterSleep:true,resumeDelaySeconds:0}})')
    await evaluate('window.__TAURI_INTERNALS__.invoke("ipc_invoke", {channel:"app:test-power-event",payload:[true]})')
    await sleep(200)
    await evaluate('window.__TAURI_INTERNALS__.invoke("ipc_invoke", {channel:"app:test-power-event",payload:[false]})')
    for (let attempt = 0; attempt < 30 && !output.includes('Power resume event:'); attempt++) await sleep(100)
    assert.ok(output.includes('Power suspend event recorded'), 'native power suspend event reaches recovery manager')
    assert.ok(output.includes('Power resume event:'), 'native power resume event reaches recovery manager')
    assert.equal(await evaluate('window.api.kernel.getStatus()'), 'running')
    for (let attempt = 0; attempt < 100; attempt++) {
      if (await evaluate(`Array.from(document.querySelectorAll('[role="dialog"] input')).some(input => input.value === "https://example.com/native-import")`)) break
      await sleep(100)
    }
    assert.ok(await evaluate(`Array.from(document.querySelectorAll('[role="dialog"] input')).some(input => input.value === "https://example.com/native-import")`), 'queued deep link reaches ready renderer')
    await evaluate(`Array.from(document.querySelectorAll('[role="dialog"] button')).find(button => button.textContent.trim() === "Cancel")?.click(); true`)
    const crash = process.argv.includes('--crash')
    if (crash) {
      console.log('Force-killing only the Tauri parent process')
      child.kill()
    } else {
      console.log('Closing native application')
      await send('Runtime.evaluate', { expression: 'window.api.window.close(); true', returnByValue: true })
    }
    const timeout = setTimeout(() => child.kill(), 15000)
    const [code] = await exit
    clearTimeout(timeout)
    if (!crash) assert.equal(code, 0, 'native application exits cleanly')
    for (let attempt = 0; attempt < 100 && corePids.some(processAlive); attempt++) await sleep(50)
    assert.ok(corePids.every(pid => !processAlive(pid)), 'original Mihomo PID has terminated after application exit')
    let portAvailable = false
    for (let attempt = 0; attempt < 50; attempt++) {
      portAvailable = await new Promise(resolve => {
        const test = net.createServer()
        test.once('error', () => resolve(false))
        test.listen(controllerPort, '127.0.0.1', () => test.close(() => resolve(true)))
      })
      if (portAvailable) break
      await sleep(100)
    }
    assert.ok(portAvailable, 'core controller released after application exit')
    console.log(`Native runtime passed: profiles, subscriptions, backups, diagnostics, rules, YAML editing, preview, core lifecycle, shortcuts, power notifications, WebView release/restoration, logs, traffic, navigation, single instance, ${crash ? 'forced parent termination' : 'normal shutdown'}. Artifacts: ${directory}`)
  } finally {
    if (child.exitCode === null && socket?.readyState === WebSocket.OPEN) {
      await cleanupCore?.().catch(() => {})
    }
    socket?.close()
    for (const waiter of pending.values()) clearTimeout(waiter.timer)
    if (child.exitCode === null) child.kill()
    fs.writeFileSync(path.join(directory, 'runtime.log'), output)
    fs.writeFileSync(path.join(directory, 'measurements.json'), JSON.stringify(measurements, null, 2))
  }
}
main().catch(error => { console.error(error); process.exitCode = 1 })
