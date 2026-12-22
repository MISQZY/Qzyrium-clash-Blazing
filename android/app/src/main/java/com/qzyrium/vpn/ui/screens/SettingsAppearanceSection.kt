package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.BlurOn
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Upload
import androidx.compose.material3.Icon
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.R
import com.qzyrium.vpn.core.AppIconStyle
import com.qzyrium.vpn.core.MAX_BACKGROUND_BLUR
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.ui.components.DesktopTextField
import com.qzyrium.vpn.ui.components.QzyriumFocusableCard
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumToggleRow
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.components.dpadFocusableSurface
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.cardBorderColor
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tonalTrackBg
import com.qzyrium.vpn.ui.theme.tonalWellBg
import com.qzyrium.vpn.ui.theme.tr
import kotlin.math.roundToInt

@Composable
internal fun SettingsInterfaceCard(
    settings: AppSettings,
    customThemes: List<CustomThemePack>,
    isTv: Boolean,
    customThemesExpanded: Boolean,
    onToggleCustomThemesExpanded: () -> Unit,
    languageOptions: List<Pair<String, String>>,
    themeOptionGroups: List<SelectOptionGroup>,
    onSetLanguage: (String) -> Unit,
    onSelectThemeId: (String) -> Unit,
    onSelectAppIcon: (String) -> Unit,
    onImportThemeFile: () -> Unit,
    onExportThemeTemplate: () -> Unit,
    onOpenPasteThemeDialog: () -> Unit,
    onDeleteCustomTheme: (String) -> Unit,
    backgroundLoading: Boolean,
    hasProfileBackground: Boolean,
    onPickBackgroundImage: () -> Unit,
    onClearBackgroundImage: () -> Unit,
    onSetBackgroundEnabled: (Boolean) -> Unit,
    onSetGlobeTwinkle: (Boolean) -> Unit,
    onSetBackgroundBlur: (Int, Boolean) -> Unit,
    onClearLiveBackgroundBlur: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    DisposableEffect(Unit) {
        onDispose { onClearLiveBackgroundBlur() }
    }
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
            selectedId = settings.language,
            options = languageOptions,
            onSelect = onSetLanguage,
        )

        Spacer(Modifier.height(14.dp))

        // Theme dropdown row (`setting_row` + `settings_select` — grouped Built-in / Dark / Light with Moon/Sun/Monitor icons)
        DesktopGroupedSelectSettingRow(
            title = tr("Тема", "Theme"),
            hint = tr(
                "Следовать системной теме или выбрать вручную",
                "Follow your system theme or choose one explicitly",
            ),
            selectedId = settings.activeThemeId,
            groups = themeOptionGroups,
            onSelect = onSelectThemeId,
        )

        Spacer(Modifier.height(12.dp))

        // Exact Desktop collapsible `pack_manager(themes = true)` box
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(10.dp))
                .background(tonalWellBg(c)),
        ) {
            var headerFocused by remember { mutableStateOf(false) }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .dpadFocusableSurface(
                        focused = headerFocused,
                        shape = RoundedCornerShape(8.dp),
                        focusedBorderColor = c.primary,
                        focusedBorderWidth = 1.5.dp,
                    )
                    .dpadClickable(
                        onFocusChange = { headerFocused = it },
                        onClick = onToggleCustomThemesExpanded,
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
                                    onClick = onOpenPasteThemeDialog,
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

                    if (customThemes.isEmpty()) {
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
                            customThemes.forEach { pack ->
                                key(pack.id) {
                                    val isActive = settings.activeThemeId == pack.id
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
                                            .dpadFocusableSurface(
                                                focused = rowFocused,
                                                shape = rowShape,
                                                backgroundColor = if (isActive) mixColor(c.primary, 0.10f, tonalWellBg(c)) else tonalWellBg(c),
                                                focusedBackgroundColor = mixColor(c.primary, 0.14f, c.card),
                                                borderColor = if (isActive) c.primary.copy(alpha = 0.55f) else cardBorderColor(c),
                                                focusedBorderColor = c.primary,
                                                borderWidth = 1.dp,
                                                focusedBorderWidth = 1.8.dp,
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
        }

        Spacer(Modifier.height(14.dp))

        // Page Background (wallpaper picker + clear + blur slider + enable toggle — mirrors Desktop)
        val hasCustomBg = !settings.customBackgroundPath.isNullOrBlank()
        var sliderBlur by remember(settings.backgroundBlur) {
            mutableFloatStateOf(settings.backgroundBlur.coerceIn(0, MAX_BACKGROUND_BLUR).toFloat())
        }
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(10.dp))
                .background(tonalWellBg(c))
                .padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            QzyriumToggleRow(
                title = tr("Фон страницы", "Page Background"),
                description = when {
                    hasCustomBg -> tr("Установлено пользовательское изображение", "Custom image active")
                    hasProfileBackground -> tr("Используется фон из активной подписки", "Using background from active profile")
                    else -> tr("Своё изображение или фон из подписки", "Custom image or subscription wallpaper")
                },
                checked = settings.backgroundEnabled,
                onToggle = { onSetBackgroundEnabled(!settings.backgroundEnabled) },
                horizontalPadding = 4.dp,
                verticalPadding = 4.dp,
            )

            if (!isTv) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    QzyriumFocusableChip(
                        label = if (backgroundLoading) {
                            tr("Загрузка…", "Loading…")
                        } else {
                            tr("Выбрать изображение", "Choose image")
                        },
                        icon = Icons.Rounded.Image,
                        active = hasCustomBg,
                        onClick = { if (!backgroundLoading) onPickBackgroundImage() },
                    )
                    if (hasCustomBg) {
                        QzyriumIconButton(
                            icon = Icons.Rounded.DeleteOutline,
                            contentDescription = tr("Сбросить фон", "Clear background"),
                            tint = c.destructive,
                            onClick = onClearBackgroundImage,
                            size = 36.dp,
                            iconSize = 18.dp,
                        )
                    }
                }
            }

            if (isTv) {
                val currentBlur = settings.backgroundBlur.coerceIn(0, MAX_BACKGROUND_BLUR)
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .alpha(if (settings.backgroundEnabled) 1f else 0.45f),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(
                        imageVector = Icons.Rounded.BlurOn,
                        contentDescription = tr("Размытие фона", "Background blur"),
                        tint = c.mutedForeground,
                        modifier = Modifier.size(18.dp),
                    )
                    Text(
                        text = tr("Размытие", "Blur"),
                        fontSize = 14.sp,
                        color = c.foreground,
                        modifier = Modifier.weight(1f),
                    )
                    QzyriumFocusableChip(
                        label = "−",
                        active = false,
                        onClick = {
                            if (settings.backgroundEnabled) {
                                val next = (currentBlur - 4).coerceIn(0, MAX_BACKGROUND_BLUR)
                                sliderBlur = next.toFloat()
                                onSetBackgroundBlur(next, true)
                            }
                        },
                    )
                    Text(
                        text = "${currentBlur}px",
                        fontSize = 13.sp,
                        fontFamily = FontFamily.Monospace,
                        color = c.mutedForeground,
                        maxLines = 1,
                        softWrap = false,
                    )
                    QzyriumFocusableChip(
                        label = "+",
                        active = false,
                        onClick = {
                            if (settings.backgroundEnabled) {
                                val next = (currentBlur + 4).coerceIn(0, MAX_BACKGROUND_BLUR)
                                sliderBlur = next.toFloat()
                                onSetBackgroundBlur(next, true)
                            }
                        },
                    )
                }
            } else {
                // Blur slider with generous spacing so thumb never overlaps the icon
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .alpha(if (settings.backgroundEnabled) 1f else 0.45f),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(
                        imageVector = Icons.Rounded.BlurOn,
                        contentDescription = tr("Размытие фона", "Background blur"),
                        tint = c.mutedForeground,
                        modifier = Modifier.size(18.dp),
                    )
                    Slider(
                        value = sliderBlur,
                        onValueChange = {
                            sliderBlur = it
                            onSetBackgroundBlur(it.roundToInt(), false)
                        },
                        onValueChangeFinished = {
                            onSetBackgroundBlur(sliderBlur.roundToInt(), true)
                        },
                        valueRange = 0f..MAX_BACKGROUND_BLUR.toFloat(),
                        enabled = settings.backgroundEnabled,
                        colors = SliderDefaults.colors(
                            thumbColor = c.primary,
                            activeTrackColor = c.primary,
                            inactiveTrackColor = tonalTrackBg(c),
                        ),
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        text = "${sliderBlur.roundToInt()}px",
                        fontSize = 12.sp,
                        fontFamily = FontFamily.Monospace,
                        color = c.mutedForeground,
                        maxLines = 1,
                        softWrap = false,
                    )
                }
            }
        }

        Spacer(Modifier.height(14.dp))

        // Twinkling living-planet globe lights toggle (mirrors Desktop `set-globe-twinkle`)
        QzyriumToggleRow(
            title = tr("Мерцание огней на глобусе", "Twinkling globe lights"),
            description = tr(
                "Плавное мерцание огней на 3D-глобусе при подключении. Отключите, чтобы вернуть оригинальное статичное свечение.",
                "Animate subtle twinkling lights on the 3D globe while connected. Disable to restore the original static glow.",
            ),
            checked = settings.globeTwinkle,
            onToggle = { onSetGlobeTwinkle(!settings.globeTwinkle) },
        )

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
                    val selected = settings.appIcon.equals(style.id, ignoreCase = true)
                    var tileFocused by remember { mutableStateOf(false) }
                    val tileShape = RoundedCornerShape(12.dp)
                    Column(
                        modifier = Modifier
                            .width(if (isTv) 100.dp else 88.dp)
                            .dpadFocusableSurface(
                                focused = tileFocused,
                                shape = tileShape,
                                backgroundColor = if (selected) c.primarySoft else tonalWellBg(c),
                                focusedBackgroundColor = mixColor(c.primary, 0.16f, tonalWellBg(c)),
                                borderColor = if (selected) c.primary else cardBorderColor(c),
                                focusedBorderColor = c.primary,
                                borderWidth = if (selected) 1.8.dp else 1.dp,
                                focusedBorderWidth = 1.8.dp,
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
                                        color = cardBorderColor(c),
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

@Composable
internal fun PasteThemeJsonDialog(
    pasteThemeJson: String,
    onPasteThemeJsonChange: (String) -> Unit,
    onImportThemeJson: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var pasteThemeError by remember { mutableStateOf<String?>(null) }
    val emptyThemeErr = tr("Вставьте JSON темы", "Paste theme JSON first")
    QzyriumModalDialog(
        title = tr("Импорт кастомной темы (JSON)", "Import Custom Theme (JSON)"),
        onDismiss = onDismiss,
        primaryActionLabel = tr("Импортировать", "Import"),
        onPrimaryAction = {
            if (pasteThemeJson.isBlank()) {
                pasteThemeError = emptyThemeErr
            } else {
                onImportThemeJson(pasteThemeJson)
                onPasteThemeJsonChange("")
                pasteThemeError = null
                onDismiss()
            }
        },
    ) {
        DesktopTextField(
            value = pasteThemeJson,
            onValueChange = {
                onPasteThemeJsonChange(it)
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
