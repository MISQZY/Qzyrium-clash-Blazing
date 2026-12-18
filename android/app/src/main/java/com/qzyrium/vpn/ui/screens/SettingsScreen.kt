package com.qzyrium.vpn.ui.screens

import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Upload
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.BuildConfig
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.R
import com.qzyrium.vpn.core.AppIconStyle
import com.qzyrium.vpn.data.SplitTunnelMode
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.DesktopSwitch
import com.qzyrium.vpn.ui.components.DesktopTextField
import com.qzyrium.vpn.ui.components.QzyriumFocusableCard
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tr
import com.qzyrium.vpn.vpn.HevTunBridge

/**
 * Settings Hub ported 1-to-1 from Desktop `crates/qzyrium-gpui/src/pages/settings.rs`:
 * - Connection Modes card (`TUN` vs `Proxy`)
 * - Interface group with exact Desktop `settings_select` dropdowns for Language & Theme
 *   + collapsible `Пользовательские темы` (`pack_manager`) with Download Example, Upload JSON, and list.
 * - Network, DNS & Sniffer, Mihomo Core Ports, Geodata & Backup, Split Tunneling.
 */
@Composable
fun SettingsScreen(
    state: QzyriumUiState,
    onSetLanguage: (String) -> Unit,
    onSelectThemeId: (String) -> Unit,
    onSelectAppIcon: (String) -> Unit,
    onImportThemeJson: (String) -> Unit,
    onImportThemeFile: () -> Unit,
    onExportThemeTemplate: () -> Unit,
    onDeleteCustomTheme: (String) -> Unit,
    onSetTun: (Boolean) -> Unit,
    onSetIpv6: (Boolean) -> Unit,
    onSetAllowLan: (Boolean) -> Unit,
    onSetAutoConnectBoot: (Boolean) -> Unit,
    onSetTvOverscan: (Boolean) -> Unit,
    onSetSplitMode: (SplitTunnelMode) -> Unit,
    onToggleSplitPackage: (String) -> Unit,
    onLoadInstalledApps: () -> Unit,
    onSetDnsOverride: (Boolean) -> Unit,
    onSetDnsFakeIp: (Boolean) -> Unit,
    onSetSnifferOverride: (Boolean) -> Unit,
    onSetSnifferEnabled: (Boolean) -> Unit,
    onSaveNetworkPorts: (mixedPort: Int, ctrlPort: Int, delayUrl: String, userAgent: String) -> Boolean,
    onDownloadGeo: (String) -> Unit,
    onExportBackup: () -> Unit,
    onImportBackup: () -> Unit,
    onCheckAppUpdate: () -> Unit,
    onDownloadAppUpdate: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val deviceClass = LocalDeviceClass.current
    val isTv = deviceClass == UiDeviceClass.TV
    val isPhone = deviceClass == UiDeviceClass.PHONE
    val s = state.settings
    val hevAvailable = remember { HevTunBridge.isLibraryAvailable() }

    var showAppPicker by remember { mutableStateOf(false) }
    var customThemesExpanded by remember { mutableStateOf(false) }
    var networkExpanded by remember { mutableStateOf(false) }
    var dnsSnifferExpanded by remember { mutableStateOf(false) }
    var corePortsExpanded by remember { mutableStateOf(false) }
    var resourcesExpanded by remember { mutableStateOf(false) }
    var showPasteThemeDialog by remember { mutableStateOf(false) }
    var showTvPortsDialog by remember { mutableStateOf(false) }
    var showWhatsNewDialog by remember { mutableStateOf(false) }
    var pasteThemeJson by remember { mutableStateOf("") }
    var mixedPortText by remember(s.mixedPort) { mutableStateOf(s.mixedPort.toString()) }
    var ctrlPortText by remember(s.controllerPort) { mutableStateOf(s.controllerPort.toString()) }
    var delayUrlText by remember(s.delayTestUrl) { mutableStateOf(s.delayTestUrl) }
    var uaText by remember(s.userAgent) { mutableStateOf(s.userAgent) }

    val languageOptions = remember {
        listOf("ru" to "Русский", "en" to "English")
    }

    val darkLbl = tr("Тёмная", "Dark")
    val lightLbl = tr("Светлая", "Light")
    val systemLbl = tr("Системная", "System")
    val themeOptions = remember(state.customThemes, darkLbl, lightLbl, systemLbl) {
        buildList {
            add("dark" to darkLbl)
            add("light" to lightLbl)
            add("system" to systemLbl)
            for (pack in state.customThemes) {
                add(pack.id to pack.name)
            }
        }
    }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = if (isTv) 24.dp else 14.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item(key = "settings-title") {
            SectionTitle(title = tr("Настройки", "Settings"))
        }

        // 0. App Version Banner (clean for everyday users; technical core details live in the collapsible Core group below)
        item(key = "settings-version") {
            AppVersionBannerCard(
                appVersion = BuildConfig.VERSION_NAME,
                checking = state.checkingAppUpdate,
                downloading = state.downloadingAppUpdate,
                downloadProgress = state.appUpdateDownloadProgress,
                updateVersion = state.appUpdateVersion,
                updateUrl = state.appUpdateUrl,
                onOpenWhatsNew = { showWhatsNewDialog = true },
                onCheckUpdate = onCheckAppUpdate,
                onDownloadUpdate = onDownloadAppUpdate,
            )
        }

        // 1. Interface Card (always expanded like Desktop `interface` group)
        item(key = "settings-interface") {
            QzyriumFocusableCard(modifier = Modifier.fillMaxWidth()) {
                SettingsSectionHeader(
                    iconRes = R.drawable.ic_tabler_settings,
                    title = tr("Интерфейс", "Interface"),
                )
                Spacer(Modifier.height(10.dp))

                // Language dropdown row (`setting_row` + `settings_select`)
                DesktopSelectSettingRow(
                    title = tr("Язык", "Language"),
                    hint = tr("Язык интерфейса приложения", "Application interface language"),
                    selectedId = s.language,
                    options = languageOptions,
                    onSelect = onSetLanguage,
                )

                Spacer(Modifier.height(14.dp))

                // Theme dropdown row (`setting_row` + `settings_select` — exact Desktop!)
                DesktopSelectSettingRow(
                    title = tr("Тема", "Theme"),
                    hint = tr(
                        "Следовать системной теме или выбрать вручную",
                        "Follow your system theme or choose one explicitly",
                    ),
                    selectedId = s.activeThemeId,
                    options = themeOptions,
                    onSelect = onSelectThemeId,
                )

                Spacer(Modifier.height(12.dp))

                // Exact Desktop collapsible `pack_manager(themes = true)` box
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(10.dp))
                        .background(c.muted.copy(alpha = 0.35f)),
                ) {
                    var headerFocused by remember { mutableStateOf(false) }
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .then(
                                if (headerFocused) {
                                    Modifier.border(1.5.dp, c.primary, RoundedCornerShape(8.dp))
                                } else {
                                    Modifier
                                },
                            )
                            .dpadClickable(
                                onFocusChange = { headerFocused = it },
                                onClick = { customThemesExpanded = !customThemesExpanded },
                            )
                            .padding(12.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = tr("Пользовательские темы", "Custom themes"),
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Medium,
                            color = if (customThemesExpanded || headerFocused) c.foreground else c.mutedForeground,
                        )
                        Icon(
                            imageVector = if (customThemesExpanded) Icons.Rounded.KeyboardArrowDown else Icons.Rounded.ChevronRight,
                            contentDescription = null,
                            tint = c.mutedForeground,
                            modifier = Modifier.size(16.dp),
                        )
                    }

                    if (customThemesExpanded) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(start = 12.dp, end = 12.dp, bottom = 12.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            if (!isTv) {
                                LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    item(key = "theme-example") {
                                        QzyriumFocusableChip(
                                            label = tr("Скачать пример", "Download example"),
                                            icon = Icons.Rounded.Download,
                                            active = false,
                                            onClick = onExportThemeTemplate,
                                        )
                                    }
                                    item(key = "theme-upload") {
                                        QzyriumFocusableChip(
                                            label = tr("Загрузить", "Upload"),
                                            icon = Icons.Rounded.Upload,
                                            active = false,
                                            onClick = onImportThemeFile,
                                        )
                                    }
                                    item(key = "theme-paste") {
                                        QzyriumFocusableChip(
                                            label = tr("Вставить JSON", "Paste JSON"),
                                            icon = Icons.Rounded.Upload,
                                            active = false,
                                            onClick = { showPasteThemeDialog = true },
                                        )
                                    }
                                }
                            } else {
                                Text(
                                    text = tr(
                                        "На Android TV выберите установленную тему ниже.",
                                        "On Android TV, select an installed custom theme below.",
                                    ),
                                    fontSize = 13.sp,
                                    color = c.mutedForeground,
                                )
                            }

                            if (state.customThemes.isEmpty()) {
                                if (!isTv) {
                                    Text(
                                        text = tr(
                                            "Пользовательские темы ещё не загружены. Импортируйте JSON-файл темы из десктопной версии.",
                                            "No custom themes installed yet. Upload a desktop theme JSON file.",
                                        ),
                                        fontSize = 13.sp,
                                        color = c.mutedForeground,
                                    )
                                } else {
                                    Text(
                                        text = tr(
                                            "Пользовательские темы ещё не установлены.",
                                            "No custom themes installed yet.",
                                        ),
                                        fontSize = 13.sp,
                                        color = c.mutedForeground,
                                    )
                                }
                            } else {
                                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                    state.customThemes.forEach { pack ->
                                        val isActive = s.activeThemeId == pack.id
                                        var rowFocused by remember { mutableStateOf(false) }
                                        val modeLbl = if (pack.mode.equals("light", ignoreCase = true)) {
                                            tr("светлая", "light")
                                        } else {
                                            tr("тёмная", "dark")
                                        }
                                        val rowShape = RoundedCornerShape(8.dp)
                                        Row(
                                            modifier = Modifier
                                                .fillMaxWidth()
                                                .clip(rowShape)
                                                .background(if (rowFocused) mixColor(c.primary, 0.14f, c.card) else c.card)
                                                .border(
                                                    if (rowFocused) 1.8.dp else 1.dp,
                                                    when {
                                                        rowFocused -> c.primary
                                                        isActive -> c.primary
                                                        else -> c.border
                                                    },
                                                    rowShape,
                                                )
                                                .padding(horizontal = 10.dp, vertical = 7.dp),
                                            horizontalArrangement = Arrangement.SpaceBetween,
                                            verticalAlignment = Alignment.CenterVertically,
                                        ) {
                                            Column(
                                                modifier = Modifier
                                                    .weight(1f)
                                                    .clip(RoundedCornerShape(6.dp))
                                                    .dpadClickable(
                                                        onFocusChange = { rowFocused = it },
                                                        onClick = { onSelectThemeId(pack.id) },
                                                    )
                                                    .padding(end = 8.dp),
                                            ) {
                                                Text(
                                                    text = pack.name,
                                                    fontSize = 14.sp,
                                                    fontWeight = FontWeight.Medium,
                                                    color = if (isActive || rowFocused) c.primary else c.foreground,
                                                    maxLines = 1,
                                                    overflow = TextOverflow.Ellipsis,
                                                )
                                                Text(
                                                    text = "${pack.id} · $modeLbl",
                                                    fontSize = 12.sp,
                                                    color = c.mutedForeground,
                                                    maxLines = 1,
                                                )
                                            }
                                            QzyriumFocusableChip(
                                                label = tr("Удалить", "Delete"),
                                                icon = Icons.Rounded.DeleteOutline,
                                                active = false,
                                                accentColor = c.destructive,
                                                onClick = { onDeleteCustomTheme(pack.id) },
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                Spacer(Modifier.height(14.dp))

                // App Launcher Icon Picker (Dark, Light, Monochrome Dark/Light, Sapphire, Amethyst, Crimson)
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Column {
                        Text(
                            text = tr("Иконка приложения", "App Icon"),
                            fontSize = 15.sp,
                            fontWeight = FontWeight.Medium,
                            color = c.foreground,
                        )
                        Text(
                            text = tr(
                                "Тёмная, светлая, монохромная или цветная иконка на рабочем столе",
                                "Dark, light, monochrome, or colored launcher icon",
                            ),
                            fontSize = 13.sp,
                            color = c.mutedForeground,
                        )
                    }
                    LazyRow(
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        items(AppIconStyle.entries, key = { it.id }) { style ->
                            val selected = s.appIcon.equals(style.id, ignoreCase = true)
                            var tileFocused by remember { mutableStateOf(false) }
                            val tileShape = RoundedCornerShape(12.dp)
                            Column(
                                modifier = Modifier
                                    .width(if (isTv) 100.dp else 88.dp)
                                    .clip(tileShape)
                                    .background(
                                        when {
                                            tileFocused -> mixColor(c.primary, 0.16f, c.muted)
                                            selected -> c.primarySoft
                                            else -> c.muted.copy(alpha = 0.42f)
                                        },
                                    )
                                    .border(
                                        width = if (tileFocused || selected) 1.8.dp else 1.dp,
                                        color = if (tileFocused || selected) c.primary else c.border.copy(alpha = 0.45f),
                                        shape = tileShape,
                                    )
                                    .dpadClickable(
                                        onFocusChange = { tileFocused = it },
                                        onClick = { onSelectAppIcon(style.id) },
                                    )
                                    .padding(horizontal = 6.dp, vertical = 9.dp),
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Box {
                                    Image(
                                        painter = painterResource(id = style.previewRes),
                                        contentDescription = tr(style.labelRu, style.labelEn),
                                        contentScale = ContentScale.Crop,
                                        modifier = Modifier
                                            .size(if (isTv) 52.dp else 46.dp)
                                            .clip(RoundedCornerShape(11.dp))
                                            .border(
                                                width = 0.8.dp,
                                                color = c.border.copy(alpha = 0.6f),
                                                shape = RoundedCornerShape(11.dp),
                                            ),
                                    )
                                    if (selected) {
                                        Box(
                                            modifier = Modifier
                                                .align(Alignment.BottomEnd)
                                                .size(18.dp)
                                                .clip(CircleShape)
                                                .background(c.primary),
                                            contentAlignment = Alignment.Center,
                                        ) {
                                            Icon(
                                                imageVector = Icons.Rounded.Check,
                                                contentDescription = null,
                                                tint = c.primaryForeground,
                                                modifier = Modifier.size(12.dp),
                                            )
                                        }
                                    }
                                }
                                Box(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .height(30.dp),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Text(
                                        text = tr(style.labelRu, style.labelEn),
                                        fontSize = 12.sp,
                                        lineHeight = 14.sp,
                                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                                        color = if (selected || tileFocused) c.primary else c.mutedForeground,
                                        textAlign = TextAlign.Center,
                                        maxLines = 2,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2. Startup Card (always expanded like Desktop `startup` group)
        item(key = "settings-startup") {
            QzyriumFocusableCard(modifier = Modifier.fillMaxWidth()) {
                SettingsSectionHeader(
                    iconRes = R.drawable.ic_tabler_device_desktop_cog,
                    title = tr("Запуск", "Startup"),
                )
                Spacer(Modifier.height(6.dp))
                SettingsToggleRow(
                    title = tr("Автоподключение при загрузке", "Auto-connect on Boot"),
                    description = tr(
                        "Запускать VPN автоматически после включения устройства.",
                        "Start VPN automatically when device boots.",
                    ),
                    checked = s.autoConnectOnBoot,
                    onToggle = { onSetAutoConnectBoot(!s.autoConnectOnBoot) },
                )
                if (isTv) {
                    Spacer(Modifier.height(4.dp))
                    SettingsToggleRow(
                        title = tr("Безопасные отступы TV (Overscan)", "TV Overscan Safe Area"),
                        description = tr("Отступы по краям экрана телевизора.", "Safe margins around TV screen edges."),
                        checked = s.tvOverscanPadding,
                        onToggle = { onSetTvOverscan(!s.tvOverscanPadding) },
                    )
                }
            }
        }

        // 3. Split Tunneling (everyday user feature)
        item(key = "settings-split-tunnel") {
            QzyriumFocusableCard(modifier = Modifier.fillMaxWidth()) {
                SettingsSectionHeader(
                    iconRes = R.drawable.ic_tabler_radar,
                    title = tr("Раздельное туннелирование", "Per-App Split Tunneling"),
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    text = if (s.enableTun) {
                        tr(
                            "Исключите выбранные приложения из VPN или направляйте только их.",
                            "Bypass selected apps from VPN or route only selected apps.",
                        )
                    } else {
                        tr(
                            "Доступно только в режиме TUN (сейчас включён режим Прокси).",
                            "Applies only in TUN mode (currently in Proxy mode).",
                        )
                    },
                    fontSize = 13.sp,
                    color = c.mutedForeground,
                )
                Spacer(Modifier.height(10.dp))
                LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    item(key = "split-off") {
                        QzyriumFocusableChip(
                            label = tr("Выкл", "Off"),
                            active = s.splitTunnelMode == SplitTunnelMode.DISABLED,
                            onClick = { onSetSplitMode(SplitTunnelMode.DISABLED) },
                        )
                    }
                    item(key = "split-bypass") {
                        QzyriumFocusableChip(
                            label = tr("Исключить", "Bypass"),
                            active = s.splitTunnelMode == SplitTunnelMode.BYPASS_SELECTED,
                            onClick = { onSetSplitMode(SplitTunnelMode.BYPASS_SELECTED) },
                        )
                    }
                    item(key = "split-only") {
                        QzyriumFocusableChip(
                            label = tr("Только выбранные", "Proxy Only"),
                            active = s.splitTunnelMode == SplitTunnelMode.PROXY_ONLY_SELECTED,
                            onClick = { onSetSplitMode(SplitTunnelMode.PROXY_ONLY_SELECTED) },
                        )
                    }
                }
                if (s.splitTunnelMode != SplitTunnelMode.DISABLED) {
                    Spacer(Modifier.height(10.dp))
                    QzyriumFocusableChip(
                        label = "${tr("Выбрать приложения", "Choose Apps")} (${s.splitTunnelPackages.size})",
                        active = true,
                        onClick = {
                            if (state.installedApps.isEmpty()) {
                                onLoadInstalledApps()
                            }
                            showAppPicker = true
                        },
                    )
                }
            }
        }

        // --- Collapsible Technical Groups (collapsed by default like Desktop `settings.rs`) ---

        // 4. Collapsible: Connection Mode & Network
        item(key = "settings-network-collapsible") {
            val proxyLbl = tr("Прокси", "Proxy")
            val connModeOptions = remember(proxyLbl) { listOf("TUN", proxyLbl) }
            val modeText = if (s.enableTun) "TUN" else "$proxyLbl :${s.mixedPort}"
            val netSummary = buildString {
                append(modeText)
                if (s.ipv6) append(" · IPv6")
                if (s.allowLan) append(" · LAN")
            }
            CollapsibleSettingsGroupCard(
                iconRes = R.drawable.ic_tabler_network,
                title = tr("Режим подключения и сеть", "Connection Mode & Network"),
                summary = netSummary,
                expanded = networkExpanded,
                onToggle = { networkExpanded = !networkExpanded },
            ) {
                QzyriumSegmentedControl(
                    options = connModeOptions,
                    selectedIndex = if (s.enableTun) 0 else 1,
                    onSelect = { onSetTun(it == 0) },
                    accentSelected = true,
                )
                Spacer(Modifier.height(8.dp))
                Text(
                    text = if (s.enableTun) {
                        tr(
                            "Системный VPN-туннель перехватывает трафик выбранных приложений автоматически.",
                            "System VPN tunnel intercepts traffic from selected apps automatically.",
                        )
                    } else {
                        tr(
                            "Только локальный HTTP/SOCKS5 прокси на 127.0.0.1:${s.mixedPort} (Split-Tunnel и IPv6 TUN не применяются).",
                            "Local HTTP/SOCKS5 proxy only on 127.0.0.1:${s.mixedPort} (Split-Tunnel & IPv6 TUN do not apply).",
                        )
                    },
                    fontSize = 13.sp,
                    color = c.mutedForeground,
                )
                Spacer(Modifier.height(10.dp))
                SettingsToggleRow(
                    title = "IPv6",
                    description = tr("Маршрутизация IPv6 внутри VPN-туннеля.", "Route IPv6 packets inside VPN tunnel."),
                    checked = s.ipv6,
                    onToggle = { onSetIpv6(!s.ipv6) },
                )
                Spacer(Modifier.height(4.dp))
                SettingsToggleRow(
                    title = tr("Доступ по LAN (Allow LAN)", "Allow LAN Proxy"),
                    description = tr(
                        "Разрешить устройствам в Wi-Fi доступ к прокси :${s.mixedPort}.",
                        "Allow LAN devices to connect to local proxy :${s.mixedPort}.",
                    ),
                    checked = s.allowLan,
                    onToggle = { onSetAllowLan(!s.allowLan) },
                )
            }
        }

        // 5. Collapsible: DNS & Sniffer
        item(key = "settings-dns-sniffer") {
            val dnsSummary = when {
                s.dnsOverrideEnabled && s.snifferOverrideEnabled -> "DNS · Sniffer"
                s.dnsOverrideEnabled -> if (s.dnsFakeIp) "DNS · Fake-IP" else "DNS · Redir-Host"
                s.snifferOverrideEnabled -> if (s.snifferEnabled) "Sniffer" else tr("Sniffer выкл", "Sniffer off")
                else -> tr("По умолчанию (из профиля)", "Default (from profile)")
            }
            CollapsibleSettingsGroupCard(
                iconRes = R.drawable.ic_tabler_world_search,
                title = tr("DNS и Sniffer", "DNS & Sniffer"),
                summary = dnsSummary,
                expanded = dnsSnifferExpanded,
                onToggle = { dnsSnifferExpanded = !dnsSnifferExpanded },
            ) {
                SettingsToggleRow(
                    title = tr("Переопределять DNS (127.0.0.1:1053)", "Override DNS (127.0.0.1:1053)"),
                    description = tr("Использовать встроенный DNS Mihomo.", "Use Mihomo built-in DNS resolver."),
                    checked = s.dnsOverrideEnabled,
                    onToggle = { onSetDnsOverride(!s.dnsOverrideEnabled) },
                )
                if (s.dnsOverrideEnabled) {
                    Spacer(Modifier.height(4.dp))
                    SettingsToggleRow(
                        title = tr("Режим Fake-IP", "Fake-IP Mode"),
                        description = tr("Рекомендуется для TUN-режима.", "Recommended for TUN mode."),
                        checked = s.dnsFakeIp,
                        onToggle = { onSetDnsFakeIp(!s.dnsFakeIp) },
                    )
                }
                Spacer(Modifier.height(4.dp))
                SettingsToggleRow(
                    title = tr("Переопределять Sniffer", "Override Sniffer"),
                    description = tr("Переопределение параметров TLS/HTTP sniffer.", "Override TLS/HTTP domain sniffer."),
                    checked = s.snifferOverrideEnabled,
                    onToggle = { onSetSnifferOverride(!s.snifferOverrideEnabled) },
                )
                if (s.snifferOverrideEnabled) {
                    Spacer(Modifier.height(4.dp))
                    SettingsToggleRow(
                        title = tr("Включить Sniffer (TLS/HTTP)", "Enable Sniffer (TLS/HTTP)"),
                        description = tr("Определять домены по SNI/Host.", "Detect domains via SNI/Host headers."),
                        checked = s.snifferEnabled,
                        onToggle = { onSetSnifferEnabled(!s.snifferEnabled) },
                    )
                }
            }
        }

        // 6. Collapsible: Mihomo Core Info, Ports & Latency Test
        item(key = "settings-ports") {
            val coreLabel = state.mihomoVersion ?: "Mihomo · ${if (hevAvailable) "hev-socks5" else "TUN"}"
            CollapsibleSettingsGroupCard(
                iconRes = R.drawable.ic_tabler_cpu,
                title = tr("Ядро Mihomo и порты", "Mihomo Core & Ports"),
                summary = "Mixed :${s.mixedPort} · API :${s.controllerPort}",
                expanded = corePortsExpanded,
                onToggle = { corePortsExpanded = !corePortsExpanded },
            ) {
                // Technical Core Info badge row (hidden until user expands this technical group)
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(10.dp))
                        .background(c.muted.copy(alpha = 0.42f))
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(
                        modifier = Modifier.weight(1f).padding(end = 8.dp),
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        Text(
                            text = coreLabel,
                            fontSize = 14.sp,
                            fontFamily = FontFamily.Monospace,
                            color = c.foreground,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = "${tr("ядро", "core")} ${state.coreVersion.ifBlank { "…" }} · ${s.userAgent}",
                            fontSize = 12.sp,
                            fontFamily = FontFamily.Monospace,
                            color = c.mutedForeground,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Text(
                        text = if (NativeCore.isLoaded) "JNI" else tr("Резерв", "Fallback"),
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Medium,
                        color = c.primary,
                        modifier = Modifier
                            .clip(RoundedCornerShape(6.dp))
                            .background(c.primarySoft)
                            .padding(horizontal = 7.dp, vertical = 3.dp),
                    )
                }

                Spacer(Modifier.height(10.dp))

                if (isTv) {
                    QzyriumFocusableChip(
                        label = tr("Изменить порты и параметры", "Edit Ports & Parameters"),
                        active = false,
                        onClick = {
                            mixedPortText = s.mixedPort.toString()
                            ctrlPortText = s.controllerPort.toString()
                            delayUrlText = s.delayTestUrl
                            uaText = s.userAgent
                            showTvPortsDialog = true
                        },
                        modifier = Modifier.fillMaxWidth(),
                    )
                } else {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        DesktopTextField(
                            value = mixedPortText,
                            onValueChange = { mixedPortText = it.filter(Char::isDigit).take(5) },
                            label = tr("Порт прокси (Mixed)", "Mixed Port"),
                            monospace = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                            modifier = Modifier.weight(1f),
                        )
                        DesktopTextField(
                            value = ctrlPortText,
                            onValueChange = { ctrlPortText = it.filter(Char::isDigit).take(5) },
                            label = tr("Порт API (Controller)", "Controller Port"),
                            monospace = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                            modifier = Modifier.weight(1f),
                        )
                    }
                    Spacer(Modifier.height(8.dp))
                    DesktopTextField(
                        value = delayUrlText,
                        onValueChange = { delayUrlText = it },
                        label = tr("URL теста задержки", "Delay Test URL"),
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Spacer(Modifier.height(8.dp))
                    DesktopTextField(
                        value = uaText,
                        onValueChange = { uaText = it },
                        label = "User-Agent",
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Spacer(Modifier.height(10.dp))
                    QzyriumFocusableChip(
                        label = tr("Сохранить параметры", "Save Network Settings"),
                        active = true,
                        onClick = {
                            onSaveNetworkPorts(
                                mixedPortText.toIntOrNull() ?: -1,
                                ctrlPortText.toIntOrNull() ?: -1,
                                delayUrlText,
                                uaText,
                            )
                        },
                    )
                }
            }
        }

        // 7. Collapsible: Resources (GeoIP / GeoSite) & Backup
        item(key = "settings-resources") {
            CollapsibleSettingsGroupCard(
                iconRes = R.drawable.ic_tabler_database,
                title = tr("Ресурсы и резервные копии", "Resources & Backup"),
                summary = if (isTv) "GeoIP · GeoSite" else tr("GeoIP / GeoSite · Бэкап", "GeoIP / GeoSite · Backup"),
                expanded = resourcesExpanded,
                onToggle = { resourcesExpanded = !resourcesExpanded },
            ) {
                val geoBusy = state.downloadingGeo
                LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    item(key = "geo-mmdb") {
                        QzyriumFocusableChip(
                            label = if (state.downloadingGeoTarget == "geoip") "Country.mmdb…" else "Country.mmdb",
                            active = state.downloadingGeoTarget == "geoip",
                            onClick = { if (!geoBusy) onDownloadGeo("geoip") },
                        )
                    }
                    item(key = "geo-ip") {
                        QzyriumFocusableChip(
                            label = if (state.downloadingGeoTarget == "geoip-dat") "geoip.dat…" else "geoip.dat",
                            active = state.downloadingGeoTarget == "geoip-dat",
                            onClick = { if (!geoBusy) onDownloadGeo("geoip-dat") },
                        )
                    }
                    item(key = "geo-site") {
                        QzyriumFocusableChip(
                            label = if (state.downloadingGeoTarget == "geosite") "geosite.dat…" else "geosite.dat",
                            active = state.downloadingGeoTarget == "geosite",
                            onClick = { if (!geoBusy) onDownloadGeo("geosite") },
                        )
                    }
                }
                if (!isTv) {
                    Spacer(Modifier.height(8.dp))
                    LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        item(key = "backup-export") {
                            QzyriumFocusableChip(
                                label = tr("Экспорт бэкапа", "Export Backup"),
                                active = true,
                                onClick = onExportBackup,
                            )
                        }
                        item(key = "backup-import") {
                            QzyriumFocusableChip(
                                label = tr("Восстановить", "Restore"),
                                active = false,
                                onClick = onImportBackup,
                            )
                        }
                    }
                }
            }
        }
    }

    if (showAppPicker && s.splitTunnelMode != SplitTunnelMode.DISABLED) {
        SplitTunnelAppsDialog(
            state = state,
            onTogglePackage = onToggleSplitPackage,
            onReloadApps = onLoadInstalledApps,
            onDismiss = { showAppPicker = false },
        )
    }

    if (showTvPortsDialog) {
        var tvPortsError by remember { mutableStateOf<String?>(null) }
        val invalidPortsMsg = tr(
            "Проверьте порты (1024–65535, не совпадают), URL и User-Agent",
            "Check ports (1024–65535, distinct), delay URL, and User-Agent",
        )
        QzyriumModalDialog(
            title = tr("Ядро Mihomo и порты", "Mihomo Core & Ports"),
            onDismiss = {
                mixedPortText = s.mixedPort.toString()
                ctrlPortText = s.controllerPort.toString()
                delayUrlText = s.delayTestUrl
                uaText = s.userAgent
                showTvPortsDialog = false
            },
            primaryActionLabel = tr("Сохранить", "Save"),
            onPrimaryAction = {
                val saved = onSaveNetworkPorts(
                    mixedPortText.toIntOrNull() ?: -1,
                    ctrlPortText.toIntOrNull() ?: -1,
                    delayUrlText,
                    uaText,
                )
                if (saved) {
                    if (delayUrlText.isBlank()) delayUrlText = s.delayTestUrl
                    if (uaText.isBlank()) uaText = s.userAgent
                    tvPortsError = null
                    showTvPortsDialog = false
                } else {
                    tvPortsError = invalidPortsMsg
                }
            },
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                DesktopTextField(
                    value = mixedPortText,
                    onValueChange = {
                        mixedPortText = it.filter(Char::isDigit).take(5)
                        tvPortsError = null
                    },
                    label = tr("Порт прокси (Mixed)", "Mixed Port"),
                    monospace = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    modifier = Modifier.weight(1f),
                )
                DesktopTextField(
                    value = ctrlPortText,
                    onValueChange = {
                        ctrlPortText = it.filter(Char::isDigit).take(5)
                        tvPortsError = null
                    },
                    label = tr("Порт API (Controller)", "Controller Port"),
                    monospace = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    modifier = Modifier.weight(1f),
                )
            }
            DesktopTextField(
                value = delayUrlText,
                onValueChange = {
                    delayUrlText = it
                    tvPortsError = null
                },
                label = tr("URL теста задержки", "Delay Test URL"),
                modifier = Modifier.fillMaxWidth(),
            )
            DesktopTextField(
                value = uaText,
                onValueChange = {
                    uaText = it
                    tvPortsError = null
                },
                label = "User-Agent",
                modifier = Modifier.fillMaxWidth(),
            )
            tvPortsError?.let { err ->
                Text(text = err, fontSize = 14.sp, color = c.destructive)
            }
        }
    }

    if (showPasteThemeDialog) {
        var pasteThemeError by remember { mutableStateOf<String?>(null) }
        val emptyThemeErr = tr("Вставьте JSON темы", "Paste theme JSON first")
        QzyriumModalDialog(
            title = tr("Импорт кастомной темы (JSON)", "Import Custom Theme (JSON)"),
            onDismiss = { showPasteThemeDialog = false },
            primaryActionLabel = tr("Применить", "Import"),
            onPrimaryAction = {
                if (pasteThemeJson.isBlank()) {
                    pasteThemeError = emptyThemeErr
                } else {
                    onImportThemeJson(pasteThemeJson)
                    pasteThemeJson = ""
                    pasteThemeError = null
                    showPasteThemeDialog = false
                }
            },
        ) {
            DesktopTextField(
                value = pasteThemeJson,
                onValueChange = {
                    pasteThemeJson = it
                    pasteThemeError = null
                },
                singleLine = false,
                minLines = 6,
                maxLines = 12,
                monospace = true,
                placeholder = """{"id":"my-theme","name":"My Theme","mode":"dark","colors":{"--primary":"#38bdf8"}}""",
                modifier = Modifier.fillMaxWidth(),
            )
            pasteThemeError?.let { err ->
                Text(text = err, fontSize = 14.sp, color = c.destructive)
            }
        }
    }

    if (showWhatsNewDialog) {
        val hasNewRelease = !state.appUpdateVersion.isNullOrBlank()
        val displayVer = state.appUpdateVersion ?: BuildConfig.VERSION_NAME
        QzyriumModalDialog(
            title = "${tr("Что нового", "What's New")} · v$displayVer",
            onDismiss = { showWhatsNewDialog = false },
        ) {
            val notes = state.appUpdateNotes?.takeIf { it.isNotBlank() } ?: if (hasNewRelease) {
                tr(
                    "Доступно обновление v$displayVer. Подробный список изменений опубликован на странице релизов GitHub.",
                    "Update v$displayVer is available. Full release notes are published on the GitHub Releases page.",
                )
            } else {
                tr(
                    "• Обновлённый интерфейс Qzyrium Clash Blaze для Android и Android TV\n" +
                        "• Сворачиваемые категории прокси с точным порядком групп профиля\n" +
                        "• Быстрые правила маршрутизации, Split-Tunnel приложений и пресеты\n" +
                        "• Нативное ядро Mihomo + hev-socks5-tunnel и поддержка тем десктопа",
                    "• Redesigned Qzyrium Clash Blaze UI for Android & Android TV\n" +
                        "• Collapsible proxy categories matching desktop group ordering\n" +
                        "• One-tap routing presets, per-app split tunneling & simple site rules\n" +
                        "• Native Mihomo + hev-socks5-tunnel core and Desktop JSON themes",
                )
            }
            Text(
                text = notes,
                fontSize = 15.sp,
                color = c.foreground,
                lineHeight = 22.sp,
            )
        }
    }
}

/**
 * Exact Desktop App Version card (`crates/qzyrium-gpui/src/pages/settings.rs:1862-2005`):
 * - Druse brand icon + "Версия приложения" + "Blaze" emerald tag
 * - Monospace version `v0.7.0` + inline sparkles "What's New" button
 * - Optional "Доступна vX.Y.Z" + Download action when a newer release exists
 * - Full-width "Проверить обновления" action button
 */
@Composable
private fun AppVersionBannerCard(
    appVersion: String,
    checking: Boolean,
    downloading: Boolean,
    downloadProgress: Int?,
    updateVersion: String?,
    updateUrl: String?,
    onOpenWhatsNew: () -> Unit,
    onCheckUpdate: () -> Unit,
    onDownloadUpdate: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    QzyriumFocusableCard(
        modifier = modifier.fillMaxWidth(),
        contentPadding = 16.dp,
    ) {
        Column(
            modifier = Modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // Top row: Druse logo + "Версия приложения" + "Blaze" badge
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    modifier = Modifier.weight(1f).padding(end = 8.dp),
                ) {
                    Image(
                        painter = painterResource(id = R.drawable.ic_brand_druse),
                        contentDescription = "Qzyrium",
                        modifier = Modifier.size(24.dp),
                    )
                    Text(
                        text = tr("Версия приложения", "App Version"),
                        fontSize = 16.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.foreground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Text(
                    text = "Blaze",
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Medium,
                    color = c.primary,
                    modifier = Modifier
                        .clip(RoundedCornerShape(6.dp))
                        .background(c.primary.copy(alpha = 0.14f))
                        .padding(horizontal = 8.dp, vertical = 2.dp),
                )
            }

            // Middle row: v0.7.0 + sparkles What's New icon
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = "v$appVersion",
                    fontSize = 15.sp,
                    fontFamily = FontFamily.Monospace,
                    color = c.mutedForeground,
                )
                QzyriumIconButton(
                    icon = Icons.Rounded.AutoAwesome,
                    contentDescription = tr("Что нового", "What's New"),
                    tint = c.primary,
                    onClick = onOpenWhatsNew,
                    size = 30.dp,
                    iconSize = 15.dp,
                )
            }

            // Optional update available banner
            if (!updateVersion.isNullOrBlank()) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = tr("Доступно обновление v$updateVersion", "Update v$updateVersion available"),
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Medium,
                        color = c.success,
                        modifier = Modifier.weight(1f).padding(end = 8.dp),
                    )
                    if (!updateUrl.isNullOrBlank()) {
                        val dlLabel = if (downloading) {
                            if (downloadProgress != null && downloadProgress > 0) {
                                tr("Загрузка $downloadProgress%", "Downloading $downloadProgress%")
                            } else {
                                tr("Загрузка…", "Downloading…")
                            }
                        } else {
                            tr("Установить", "Install")
                        }
                        QzyriumFocusableChip(
                            label = dlLabel,
                            active = true,
                            onClick = { if (!downloading) onDownloadUpdate() },
                        )
                    }
                }
            }

            // Bottom button: Check for updates
            QzyriumFocusableChip(
                label = if (checking) tr("Проверка обновлений…", "Checking for updates…") else tr("Проверить обновления", "Check for updates"),
                icon = Icons.Rounded.Refresh,
                active = checking,
                onClick = { if (!checking) onCheckUpdate() },
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

/**
 * Exact Desktop `setting_row` + `settings_select` dropdown control (`settings.rs` lines 3838-3858).
 * Works cleanly with both touch taps and Android TV D-Pad Enter/Select.
 */
@Composable
private fun DesktopSelectSettingRow(
    title: String,
    hint: String,
    selectedId: String,
    options: List<Pair<String, String>>,
    onSelect: (String) -> Unit,
) {
    val c = LocalQzyriumColors.current
    val deviceClass = LocalDeviceClass.current
    val isPhone = deviceClass == UiDeviceClass.PHONE
    val isTv = deviceClass == UiDeviceClass.TV
    var expanded by remember { mutableStateOf(false) }
    var focused by remember { mutableStateOf(false) }
    val selectedLabel = options.firstOrNull { it.first.equals(selectedId, ignoreCase = true) }?.second ?: selectedId

    val dropdownBox: @Composable (Modifier) -> Unit = { boxMod ->
        Box(modifier = boxMod) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(if (isTv) 46.dp else 42.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(
                        if (focused && isTv) mixColor(c.primary, 0.14f, c.muted) else c.muted.copy(alpha = 0.58f),
                    )
                    .then(
                        if (focused || expanded) {
                            Modifier.border(1.8.dp, c.primary, RoundedCornerShape(10.dp))
                        } else {
                            Modifier
                        },
                    )
                    .dpadClickable(onFocusChange = { focused = it }, onClick = { expanded = true })
                    .padding(horizontal = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = selectedLabel,
                    fontSize = if (isTv) 15.sp else 14.sp,
                    fontWeight = FontWeight.Medium,
                    color = c.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f).padding(end = 6.dp),
                )
                Icon(
                    imageVector = Icons.Rounded.KeyboardArrowDown,
                    contentDescription = null,
                    tint = if (focused) c.primary else c.mutedForeground,
                    modifier = Modifier.size(18.dp),
                )
            }

            if (!isTv) {
                DropdownMenu(
                    expanded = expanded,
                    onDismissRequest = { expanded = false },
                    containerColor = c.popover,
                ) {
                    options.forEach { (id, label) ->
                        val isSelected = id.equals(selectedId, ignoreCase = true)
                        DropdownMenuItem(
                            text = {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    if (isSelected) {
                                        Icon(
                                            imageVector = Icons.Rounded.Check,
                                            contentDescription = null,
                                            tint = c.primary,
                                            modifier = Modifier.size(15.dp),
                                        )
                                    } else {
                                        Spacer(Modifier.size(15.dp))
                                    }
                                    Text(
                                        text = label,
                                        fontSize = 15.sp,
                                        fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Normal,
                                        color = if (isSelected) c.primary else c.foreground,
                                    )
                                }
                            },
                            onClick = {
                                expanded = false
                                onSelect(id)
                            },
                        )
                    }
                }
            }
        }
    }

    // On Android TV, show clean 10-foot modal with top-right ✕ close button (no bottom Close button)
    if (isTv && expanded) {
        QzyriumModalDialog(
            title = title,
            onDismiss = { expanded = false },
            maxWidth = 420.dp,
        ) {
            options.forEach { (id, label) ->
                val isSelected = id.equals(selectedId, ignoreCase = true)
                QzyriumFocusableCard(
                    selected = isSelected,
                    cornerRadius = 10.dp,
                    contentPadding = 12.dp,
                    onClick = {
                        expanded = false
                        onSelect(id)
                    },
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = label,
                            fontSize = 17.sp,
                            fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Normal,
                            color = if (isSelected) c.primary else c.foreground,
                        )
                        if (isSelected) {
                            Icon(
                                imageVector = Icons.Rounded.Check,
                                contentDescription = null,
                                tint = c.primary,
                                modifier = Modifier.size(18.dp),
                            )
                        }
                    }
                }
            }
        }
    }

    if (isPhone) {
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Column {
                Text(title, fontSize = 15.sp, fontWeight = FontWeight.Medium, color = c.foreground)
                Text(hint, fontSize = 13.sp, color = c.mutedForeground)
            }
            dropdownBox(Modifier.fillMaxWidth())
        }
    } else {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f).padding(end = 16.dp)) {
                Text(title, fontSize = 15.sp, fontWeight = FontWeight.Medium, color = c.foreground)
                Text(hint, fontSize = 13.sp, color = c.mutedForeground)
            }
            dropdownBox(Modifier.width(220.dp))
        }
    }
}

@Composable
private fun CollapsibleSettingsGroupCard(
    @DrawableRes iconRes: Int,
    title: String,
    summary: String,
    expanded: Boolean,
    onToggle: () -> Unit,
    content: @Composable ColumnScope.() -> Unit,
) {
    val c = LocalQzyriumColors.current
    var headerFocused by remember { mutableStateOf(false) }
    val headerShape = RoundedCornerShape(10.dp)

    QzyriumFocusableCard(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(headerShape)
                .then(
                    if (headerFocused) {
                        Modifier
                            .background(mixColor(c.primary, 0.10f, c.card))
                            .border(1.6.dp, c.primary, headerShape)
                    } else {
                        Modifier
                    },
                )
                .dpadClickable(onFocusChange = { headerFocused = it }, onClick = onToggle)
                .padding(horizontal = 4.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(
                modifier = Modifier.weight(1f).padding(end = 10.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                SettingsSectionHeader(
                    iconRes = iconRes,
                    title = title,
                )
                if (!expanded && summary.isNotBlank()) {
                    Text(
                        text = summary,
                        fontSize = 13.sp,
                        color = c.mutedForeground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(start = 24.dp),
                    )
                }
            }
            Icon(
                imageVector = if (expanded) Icons.Rounded.KeyboardArrowDown else Icons.Rounded.ChevronRight,
                contentDescription = if (expanded) tr("Свернуть", "Collapse") else tr("Развернуть", "Expand"),
                tint = if (expanded || headerFocused) c.primary else c.mutedForeground,
                modifier = Modifier.size(20.dp),
            )
        }

        AnimatedVisibility(
            visible = expanded,
            enter = expandVertically() + fadeIn(),
            exit = shrinkVertically() + fadeOut(),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 10.dp),
                content = content,
            )
        }
    }
}

@Composable
private fun SettingsSectionHeader(
    @DrawableRes iconRes: Int,
    title: String,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    Row(
        modifier = modifier,
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(
            painter = painterResource(id = iconRes),
            contentDescription = null,
            tint = c.primary,
            modifier = Modifier.size(16.dp),
        )
        Text(
            text = title,
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            color = c.foreground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun SettingsToggleRow(
    title: String,
    description: String,
    checked: Boolean,
    onToggle: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(8.dp))
            .then(
                if (focused) {
                    Modifier
                        .background(mixColor(c.primary, 0.08f, c.card))
                        .border(1.5.dp, c.primary, RoundedCornerShape(8.dp))
                } else {
                    Modifier
                },
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = onToggle)
            .padding(horizontal = 6.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
            Text(
                text = title,
                fontSize = 15.sp,
                fontWeight = FontWeight.Medium,
                color = c.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = description,
                fontSize = 13.sp,
                color = c.mutedForeground,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        DesktopSwitch(checked = checked, onCheckedChange = null, focusable = false)
    }
}
