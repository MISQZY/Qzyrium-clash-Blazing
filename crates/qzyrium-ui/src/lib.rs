use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "dist/"]
pub struct UiAssets;

pub fn get_asset(path: &str) -> Option<(Vec<u8>, &'static str)> {
    let clean_path = path.trim_start_matches('/').trim_start_matches('\\');
    let target = if clean_path.is_empty() {
        "index.html"
    } else {
        clean_path
    };

    if let Some(file) = UiAssets::get(target) {
        let mime = mime_guess::from_path(target).first_raw().unwrap_or("application/octet-stream");
        return Some((file.data.to_vec(), mime));
    }

    // SPA fallback: return index.html for route paths that don't match static files
    if !target.contains('.') {
        if let Some(file) = UiAssets::get("index.html") {
            return Some((file.data.to_vec(), "text/html"));
        }
    }

    None
}

pub const PRELOAD_SCRIPT: &str = r#"
(function() {
  if (window.__QZYRIUM_INITIALIZED__) return;
  window.__QZYRIUM_INITIALIZED__ = true;

  const pending = new Map();
  let nextId = 1;
  const eventListeners = new Map();

  window.__qzyrium_ipc_reply = function(id, result, error) {
    const p = pending.get(id);
    if (p) {
      pending.delete(id);
      if (error) {
        p.reject(new Error(error));
      } else {
        p.resolve(result);
      }
    }
  };

  window.__qzyrium_ipc_emit = function(event, data) {
    const listeners = eventListeners.get(event) || [];
    for (const cb of listeners) {
      try {
        cb(data);
      } catch (e) {
        console.error("IPC listener error:", e);
      }
    }
  };

  function invoke(channel, ...args) {
    return new Promise((resolve, reject) => {
      const id = nextId++;
      pending.set(id, { resolve, reject });
      try {
        if (window.ipc && window.ipc.postMessage) {
          window.ipc.postMessage(JSON.stringify({ id, channel, args }));
        } else {
          pending.delete(id);
          reject(new Error("IPC runtime not available"));
        }
      } catch (err) {
        pending.delete(id);
        reject(err);
      }
    });
  }

  function addEventListener(event, callback) {
    if (!eventListeners.has(event)) {
      eventListeners.set(event, []);
    }
    eventListeners.get(event).push(callback);
    return () => {
      const list = eventListeners.get(event) || [];
      const idx = list.indexOf(callback);
      if (idx !== -1) {
        list.splice(idx, 1);
      }
    };
  }

  window.api = {
    platform: 'win32',
    bootAppearance: undefined,
    kernel: {
      getFailure: () => invoke('kernel:get-failure'),
      getRuleWarning: () => invoke('kernel:get-rule-warning'),
      getSessionStartedAt: () => invoke('kernel:get-session-started-at'),
      getStatus: () => invoke('kernel:get-status'),
      start: () => invoke('kernel:start'),
      stop: () => invoke('kernel:stop'),
      restart: () => invoke('kernel:restart'),
      getVersion: () => invoke('kernel:get-version'),
      getCoreInfo: () => invoke('kernel:get-core-info'),
      checkCoreUpdate: (channel) => invoke('kernel:check-core-update', channel),
      installCoreUpdate: (channel) => invoke('kernel:install-core-update', channel),
      switchChannel: (channel) => invoke('kernel:switch-channel', channel),
      updateGeoData: () => invoke('kernel:update-geo-data')
    },
    mihomo: {
      getConfigs: () => invoke('mihomo:get-configs'),
      getEffectiveCore: (patch) => invoke('mihomo:get-effective-core', patch),
      getConfigPreview: (patch) => invoke('mihomo:get-config-preview', patch),
      patchConfigs: (patch) => invoke('mihomo:patch-configs', patch),
      getProxies: () => invoke('mihomo:get-proxies'),
      getProviders: (kind) => invoke('mihomo:get-providers', kind),
      updateProvider: (kind, name) => invoke('mihomo:update-provider', kind, name),
      selectProxy: (group, proxy) => invoke('mihomo:select-proxy', group, proxy),
      testDelay: (name, url, timeout) => invoke('mihomo:test-delay', name, url, timeout),
      checkServices: (name, targets) => invoke('mihomo:check-services', name, targets),
      getRules: (scope) => invoke('mihomo:get-rules', scope),
      getConnections: () => invoke('mihomo:get-connections'),
      getGlobeLocations: () => invoke('mihomo:get-globe-locations'),
      closeConnection: (id) => invoke('mihomo:close-connection', id),
      closeAllConnections: () => invoke('mihomo:close-all-connections')
    },
    profiles: {
      getList: () => invoke('profile:get-list'),
      getActive: () => invoke('profile:get-active'),
      setActive: (id) => invoke('profile:set-active', id),
      add: (dto) => invoke('profile:add', dto),
      delete: (id) => invoke('profile:delete', id),
      update: (id) => invoke('profile:update', id),
      getCustomRules: (profileId) => invoke('profile:get-custom-rules', profileId),
      saveCustomRules: (profileId, rules) => invoke('profile:save-custom-rules', profileId, rules),
      validateCustomRules: (profileId, rules) => invoke('profile:validate-custom-rules', profileId, rules),
      getRawConfig: (profileId) => invoke('profile:get-raw-config', profileId),
      saveRawConfig: (profileId, content) => invoke('profile:save-raw-config', profileId, content),
      updateInfo: (id, patch) => invoke('profile:update-info', id, patch)
    },
    sysproxy: {
      getStatus: () => invoke('sysproxy:get-status'),
      set: (enable) => invoke('sysproxy:set', enable)
    },
    settings: {
      setShortcutRecording: (recording) => invoke('app:set-shortcut-recording', recording),
      get: () => invoke('app:get-settings'),
      update: (patch) => invoke('app:update-settings', patch)
    },
    window: {
      releaseUnusedMemory: () => invoke('app:release-memory'),
      minimize: () => invoke('app:minimize'),
      maximize: () => invoke('app:maximize'),
      close: () => invoke('app:close'),
      startDragging: () => invoke('window:start-dragging'),
      openFolder: (target) => invoke('app:open-folder', target),
      setTitleBarOverlay: (overlay) => invoke('window:set-titlebar-overlay', overlay)
    },
    theme: {
      getCustomThemes: () => invoke('theme:get-custom-themes'),
      saveCustomTheme: (pack) => invoke('theme:save-custom-theme', pack),
      deleteCustomTheme: (id) => invoke('theme:delete-custom-theme', id),
      openConfigFile: () => invoke('config:open-json-file'),
      saveConfigFile: (defaultFileName, content) => invoke('config:save-text-file', defaultFileName, content)
    },
    app: {
      exportBackup: () => invoke('app:export-backup'),
      importBackup: () => invoke('app:import-backup'),
      exportDiagnostics: () => invoke('app:export-diagnostics'),
      enterCoreOnly: () => invoke('app:enter-core-only'),
      isElevated: () => invoke('app:is-elevated'),
      restartAsAdmin: () => invoke('app:restart-as-admin'),
      getProcessIcon: (processPath) => invoke('app:get-process-icon', processPath),
      getVersion: () => invoke('app:get-app-version'),
      checkUpdates: () => invoke('app:check-updates'),
      getUpdaterStatus: () => invoke('app:get-updater-status'),
      downloadUpdate: () => invoke('app:download-update'),
      getWhatsNew: (force) => invoke('app:get-whats-new', force),
      openUrl: (url) => invoke('app:open-url', url),
      copyToClipboard: (text) => invoke('app:copy-to-clipboard', text),
      readClipboard: () => invoke('app:read-clipboard'),
      getBootSnapshot: () => invoke('app:get-boot-snapshot'),
      completeProfileImport: (id) => invoke('app:complete-profile-import', id)
    },
    events: {
      onCoreFailure: (cb) => addEventListener('event:core-failure', cb),
      onWarning: (cb) => addEventListener('event:warning', cb),
      onUpdaterStatus: (cb) => addEventListener('event:updater-status', cb),
      onSettingsChanged: (cb) => addEventListener('event:settings-changed', cb),
      onTraffic: (cb) => addEventListener('event:traffic', cb),
      onLogs: (cb) => addEventListener('event:log', cb),
      onLog: (cb) => addEventListener('event:log', cb),
      onCoreStatus: (cb) => addEventListener('event:core-status', cb),
      onCoreUpdateStatus: (cb) => addEventListener('event:core-update-status', cb),
      onTunError: (cb) => addEventListener('event:tun-error', cb),
      onImportProfile: (cb) => addEventListener('event:import-profile', cb),
      onWindowVisibility: (cb) => addEventListener('event:window-visibility', cb)
    }
  };

  document.addEventListener('mousedown', (e) => {
    const target = e.target;
    if (!target) return;
    const dragElem = target.closest && target.closest('.app-titlebar-content, [style*="drag"]');
    if (dragElem && !target.closest('button, a, input, select, textarea, [style*="no-drag"]')) {
      if (e.detail === 2) {
        window.api.window.maximize();
      } else if (e.button === 0) {
        window.api.window.startDragging();
      }
    }
  });
})();
"#;
