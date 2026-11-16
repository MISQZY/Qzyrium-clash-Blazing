import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { parseMihomoLog } from '@shared/logs'
import {
  AddProfileDto,
  IElectronApi,
  IPC_CHANNELS,
  SysProxyStatus,
  BootSnapshot
} from '@shared/ipc'
import { ProfileInfoPatch, CustomRuleItem, ProfileItem } from '@shared/profile'
import { AppConfig } from '@shared/app-config'
import { CoreState, LogEntry, MihomoVersion, TrafficStats } from '@shared/types'
import { CustomThemePack } from '@shared/theme'
import { KernelFailure } from '@shared/kernel-failure'
import { CoreChannel, CoreUpdateStatus, CoreVersionInfo } from '@shared/core-version'
import { AppUpdaterStatus, WhatsNewPayload } from '@shared/updater'
import { EffectiveCoreValues, ConfigPreview } from '@shared/effective-core'
import { ServiceCheckResult } from '@shared/service-check'
import { GlobeLocations } from '@shared/geo'
import { ConnectionsSnapshot, MihomoRule, ProviderKind, ProviderSummary, ProxyNode } from '@shared/mihomo'

async function callIpc<T>(channel: string, ...payload: unknown[]): Promise<T> {
  return await invoke<T>('ipc_invoke', { channel, payload })
}

function subscribeIpc<T>(event: string, callback: (data: T) => void, onReady?: () => void): () => void {
  let disposed = false
  let unlistenFn: (() => void) | null = null

  listen<T>(event, (eventObj) => {
    if (!disposed) {
      callback(eventObj.payload)
    }
  }).then((unlisten) => {
    if (disposed) {
      unlisten()
    } else {
      unlistenFn = unlisten
      onReady?.()
    }
  }).catch((err) => {
    console.error(`Failed to subscribe to event ${event}:`, err)
  })

  return () => {
    disposed = true
    if (unlistenFn) {
      unlistenFn()
      unlistenFn = null
    }
  }
}

function normalizeLogs(data: LogEntry | LogEntry[]): LogEntry[] {
  return (Array.isArray(data) ? data : [data]).flatMap(entry => {
    if (entry.source === 'app') return [entry]
    const parsed = parseMihomoLog(entry.payload, entry.type)
    return parsed ? [parsed] : []
  })
}

export const tauriApiBridge: IElectronApi = {
  platform: typeof navigator === 'undefined' || /Windows/i.test(navigator.userAgent) ? 'win32' : /Macintosh|Mac OS X/i.test(navigator.userAgent) ? 'darwin' : 'linux',
  kernel: {
    getFailure: () => callIpc<KernelFailure | null>(IPC_CHANNELS.KERNEL_GET_FAILURE),
    getRuleWarning: () => callIpc<string | null>(IPC_CHANNELS.KERNEL_GET_RULE_WARNING),
    getSessionStartedAt: () => callIpc<number | null>(IPC_CHANNELS.KERNEL_GET_SESSION_STARTED_AT),
    getStatus: () => callIpc<CoreState>(IPC_CHANNELS.KERNEL_GET_STATUS),
    start: () => callIpc<void>(IPC_CHANNELS.KERNEL_START),
    stop: () => callIpc<void>(IPC_CHANNELS.KERNEL_STOP),
    restart: () => callIpc<void>(IPC_CHANNELS.KERNEL_RESTART),
    getVersion: () => callIpc<MihomoVersion>(IPC_CHANNELS.KERNEL_GET_VERSION),
    getCoreInfo: () => callIpc<CoreVersionInfo>(IPC_CHANNELS.KERNEL_GET_CORE_INFO),
    checkCoreUpdate: (channel?: CoreChannel) => callIpc<CoreUpdateStatus>(IPC_CHANNELS.KERNEL_CHECK_CORE_UPDATE, channel),
    installCoreUpdate: (channel: CoreChannel) => callIpc<CoreVersionInfo>(IPC_CHANNELS.KERNEL_INSTALL_CORE_UPDATE, channel),
    switchChannel: (channel: CoreChannel) => callIpc<CoreVersionInfo>(IPC_CHANNELS.KERNEL_SWITCH_CHANNEL, channel)
  },
  mihomo: {
    getConfigs: () => callIpc<Record<string, unknown>>(IPC_CHANNELS.MIHOMO_GET_CONFIGS),
    getEffectiveCore: (patch?: Partial<AppConfig>) => callIpc<EffectiveCoreValues>(IPC_CHANNELS.MIHOMO_GET_EFFECTIVE_CORE, patch),
    getConfigPreview: (patch?: Partial<AppConfig>) => callIpc<ConfigPreview>(IPC_CHANNELS.MIHOMO_GET_CONFIG_PREVIEW, patch),
    patchConfigs: (patch: Record<string, unknown>) => callIpc<void>(IPC_CHANNELS.MIHOMO_PATCH_CONFIGS, patch),
    getProxies: () => callIpc<Record<string, ProxyNode>>(IPC_CHANNELS.MIHOMO_GET_PROXIES),
    getProviders: (kind: ProviderKind) => callIpc<ProviderSummary[]>(IPC_CHANNELS.MIHOMO_GET_PROVIDERS, kind),
    updateProvider: (kind: ProviderKind, name: string) => callIpc<void>(IPC_CHANNELS.MIHOMO_UPDATE_PROVIDER, kind, name),
    selectProxy: (group: string, proxy: string) => callIpc<void>(IPC_CHANNELS.MIHOMO_SELECT_PROXY, group, proxy),
    testDelay: (name: string, url?: string, timeout?: number) => callIpc<number>(IPC_CHANNELS.MIHOMO_TEST_DELAY, name, url, timeout),
    checkServices: (name: string) => callIpc<ServiceCheckResult[]>(IPC_CHANNELS.MIHOMO_CHECK_SERVICES, name),
    getRules: (scope?: 'summary') => callIpc<MihomoRule[]>(IPC_CHANNELS.MIHOMO_GET_RULES, scope),
    getConnections: () => callIpc<ConnectionsSnapshot>(IPC_CHANNELS.MIHOMO_GET_CONNECTIONS),
    getGlobeLocations: () => callIpc<GlobeLocations>(IPC_CHANNELS.MIHOMO_GET_GLOBE_LOCATIONS),
    closeConnection: (id: string) => callIpc<void>(IPC_CHANNELS.MIHOMO_CLOSE_CONNECTION, id),
    closeAllConnections: () => callIpc<void>(IPC_CHANNELS.MIHOMO_CLOSE_ALL_CONNECTIONS)
  },
  profiles: {
    getList: () => callIpc<ProfileItem[]>(IPC_CHANNELS.PROFILE_GET_LIST),
    getActive: () => callIpc<ProfileItem | null>(IPC_CHANNELS.PROFILE_GET_ACTIVE),
    setActive: (id: string) => callIpc<void>(IPC_CHANNELS.PROFILE_SET_ACTIVE, id),
    add: (dto: AddProfileDto) => callIpc<ProfileItem>(IPC_CHANNELS.PROFILE_ADD, dto),
    delete: (id: string) => callIpc<void>(IPC_CHANNELS.PROFILE_DELETE, id),
    update: (id: string) => callIpc<void>(IPC_CHANNELS.PROFILE_UPDATE, id),
    getCustomRules: (profileId: string) => callIpc<CustomRuleItem[]>(IPC_CHANNELS.PROFILE_GET_CUSTOM_RULES, profileId),
    saveCustomRules: (profileId: string, rules: CustomRuleItem[]) => callIpc<void>(IPC_CHANNELS.PROFILE_SAVE_CUSTOM_RULES, profileId, rules),
    validateCustomRules: (profileId: string, rules: CustomRuleItem[]) => callIpc<CustomRuleItem[]>(IPC_CHANNELS.PROFILE_VALIDATE_CUSTOM_RULES, profileId, rules),
    getRawConfig: (profileId: string) => callIpc<string | null>(IPC_CHANNELS.PROFILE_GET_RAW_CONFIG, profileId),
    saveRawConfig: (profileId: string, content: string) => callIpc<void>(IPC_CHANNELS.PROFILE_SAVE_RAW_CONFIG, profileId, content),
    updateInfo: (id: string, patch: ProfileInfoPatch) => callIpc<ProfileItem>(IPC_CHANNELS.PROFILE_UPDATE_INFO, id, patch)
  },
  sysproxy: {
    getStatus: () => callIpc<SysProxyStatus>(IPC_CHANNELS.SYSPROXY_GET_STATUS),
    set: (enable: boolean) => callIpc<void>(IPC_CHANNELS.SYSPROXY_SET, enable)
  },
  settings: {
    setShortcutRecording: (recording: boolean) => callIpc<void>(IPC_CHANNELS.APP_SET_SHORTCUT_RECORDING, recording),
    get: () => callIpc<AppConfig>(IPC_CHANNELS.APP_GET_SETTINGS),
    update: (patch: Partial<AppConfig>) => callIpc<AppConfig>(IPC_CHANNELS.APP_UPDATE_SETTINGS, patch)
  },
  window: {
    setReleaseBlocked: (blocked: boolean) => callIpc<void>(IPC_CHANNELS.APP_SET_WINDOW_RELEASE_BLOCKED, blocked),
    releaseUnusedMemory: () => {},
    minimize: () => callIpc<void>(IPC_CHANNELS.APP_MINIMIZE),
    maximize: () => callIpc<void>(IPC_CHANNELS.APP_MAXIMIZE),
    close: () => callIpc<void>(IPC_CHANNELS.APP_CLOSE),
    openFolder: (target: 'logs' | 'appLogs' | 'connectionLogs' | 'data' | 'profiles') => callIpc<void>(IPC_CHANNELS.APP_OPEN_FOLDER, target),
    setTitleBarOverlay: (overlay: { color?: string; symbolColor?: string }) => callIpc<void>(IPC_CHANNELS.WINDOW_SET_TITLEBAR_OVERLAY, overlay)
  },
  theme: {
    getCustomThemes: () => callIpc<{ themes: CustomThemePack[]; skippedFiles: string[] }>(IPC_CHANNELS.THEME_GET_CUSTOM_THEMES),
    saveCustomTheme: (pack: CustomThemePack) => callIpc<CustomThemePack[]>(IPC_CHANNELS.THEME_SAVE_CUSTOM_THEME, pack),
    deleteCustomTheme: (id: string) => callIpc<CustomThemePack[]>(IPC_CHANNELS.THEME_DELETE_CUSTOM_THEME, id),
    openConfigFile: (targetPath?: string) => callIpc<{ fileName: string; content: string } | null>(IPC_CHANNELS.CONFIG_OPEN_JSON_FILE, ...(targetPath ? [targetPath] : [])),
    saveConfigFile: (defaultFileName: string, content: string) => callIpc<boolean>(IPC_CHANNELS.CONFIG_SAVE_TEXT_FILE, defaultFileName, content)
  },
  app: {
    exportBackup: (targetPath?: string) => callIpc<boolean>(IPC_CHANNELS.APP_EXPORT_BACKUP, ...(targetPath ? [targetPath] : [])),
    importBackup: (targetPath?: string) => callIpc<boolean>(IPC_CHANNELS.APP_IMPORT_BACKUP, ...(targetPath ? [targetPath] : [])),
    exportDiagnostics: (targetPath?: string) => callIpc<boolean>(IPC_CHANNELS.APP_EXPORT_DIAGNOSTICS, ...(targetPath ? [targetPath] : [])),
    enterCoreOnly: () => callIpc<void>(IPC_CHANNELS.APP_ENTER_CORE_ONLY),
    isElevated: () => callIpc<boolean>(IPC_CHANNELS.APP_IS_ELEVATED),
    restartAsAdmin: () => callIpc<boolean | void>(IPC_CHANNELS.APP_RESTART_AS_ADMIN),
    getProcessIcon: (processPath: string) => callIpc<string | null>(IPC_CHANNELS.APP_GET_PROCESS_ICON, processPath),
    getVersion: () => callIpc<string>(IPC_CHANNELS.APP_GET_APP_VERSION),
    checkUpdates: () => callIpc<AppUpdaterStatus>(IPC_CHANNELS.APP_CHECK_UPDATES),
    getUpdaterStatus: () => callIpc<AppUpdaterStatus>(IPC_CHANNELS.APP_GET_UPDATER_STATUS),
    downloadUpdate: () => callIpc<void>(IPC_CHANNELS.APP_DOWNLOAD_UPDATE),
    getWhatsNew: () => callIpc<WhatsNewPayload | null>(IPC_CHANNELS.APP_GET_WHATS_NEW),
    openUrl: (url: string) => callIpc<void>(IPC_CHANNELS.APP_OPEN_URL, url),
    copyToClipboard: (text: string) => callIpc<boolean>(IPC_CHANNELS.APP_COPY_TO_CLIPBOARD, text),
    readClipboard: () => callIpc<string>(IPC_CHANNELS.APP_READ_CLIPBOARD),
    getBootSnapshot: () => callIpc<BootSnapshot>(IPC_CHANNELS.APP_GET_BOOT_SNAPSHOT),
    completeProfileImport: (id: string) => callIpc<void>(IPC_CHANNELS.APP_COMPLETE_PROFILE_IMPORT, id)
  },
  events: {
    onCoreFailure: (callback: (failure: KernelFailure) => void) => subscribeIpc<KernelFailure>(IPC_CHANNELS.EVENT_CORE_FAILURE, callback),
    onWarning: (callback: (message: string) => void) => subscribeIpc<string>(IPC_CHANNELS.EVENT_WARNING, callback),
    onUpdaterStatus: (callback: (status: AppUpdaterStatus) => void) => subscribeIpc<AppUpdaterStatus>(IPC_CHANNELS.EVENT_UPDATER_STATUS, callback),
    onSettingsChanged: (callback: () => void) => subscribeIpc<void>(IPC_CHANNELS.EVENT_SETTINGS_CHANGED, callback),
    onTraffic: (callback: (data: TrafficStats) => void) => subscribeIpc<TrafficStats>(IPC_CHANNELS.EVENT_TRAFFIC, callback),
    onLogs: (callback: (logs: LogEntry[]) => void) => subscribeIpc<LogEntry | LogEntry[]>(IPC_CHANNELS.EVENT_LOG, data => callback(normalizeLogs(data))),
    onLog: (callback: (log: LogEntry) => void) => subscribeIpc<LogEntry | LogEntry[]>(IPC_CHANNELS.EVENT_LOG, data => normalizeLogs(data).forEach(callback)),
    onCoreStatus: (callback: (status: CoreState) => void) => subscribeIpc<CoreState>(IPC_CHANNELS.EVENT_CORE_STATUS, callback),
    onCoreUpdateStatus: (callback: (status: CoreUpdateStatus) => void) => subscribeIpc<CoreUpdateStatus>(IPC_CHANNELS.EVENT_CORE_UPDATE_STATUS, callback),
    onTunError: (callback: (errorText: string) => void) => subscribeIpc<string>(IPC_CHANNELS.EVENT_TUN_ERROR, callback),
    onImportProfile: (callback: (data: { id?: string; url: string; name?: string }) => void) => subscribeIpc<{ id?: string; url: string; name?: string }>(IPC_CHANNELS.EVENT_IMPORT_PROFILE, callback, () => { void callIpc<void>(IPC_CHANNELS.APP_IMPORT_RENDERER_READY).catch(() => {}) }),
    onWindowVisibility: (callback: (visible: boolean) => void) => subscribeIpc<boolean>(IPC_CHANNELS.EVENT_WINDOW_VISIBILITY, callback)
  }
}

if (typeof window !== 'undefined') {
  ;(window as unknown as { api: IElectronApi }).api = tauriApiBridge
}
