<div align="center">
  <h3>
    <a href="README.md">EN</a> |
    <a href="README-RU.md">RU</a>
  </h3>
</div>

<div align="center">
  <a href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases">
    <img src="resources/icon.png" alt="Qzyrium-clash Blazing" width="170">
  </a>
</div>

<div align="center">
  <a href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"><img src="https://img.shields.io/badge/Windows-x64-0078D4?style=for-the-badge" alt="Windows x64"></a>
  <a href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"><img src="https://img.shields.io/badge/macOS-x64%20%7C%20arm64-24292F?style=for-the-badge" alt="macOS x64/arm64"></a>
  <a href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"><img src="https://img.shields.io/badge/Linux-x64-E95420?style=for-the-badge" alt="Linux x64"></a>
  <a href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"><img src="https://img.shields.io/badge/Android-7.0%2B-3DDC84?style=for-the-badge" alt="Android 7.0+"></a>
  <a href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"><img src="https://img.shields.io/badge/Android_TV-Leanback-1A73E8?style=for-the-badge" alt="Android TV"></a>
  <a href="#-android-android-tv--ios"><img src="https://img.shields.io/badge/iOS-FFI%20%2F%20Swift_(WIP)-555555?style=for-the-badge" alt="iOS FFI/Swift"></a>

  <h1>Qzyrium-clash Blazing – Нативный клиент Mihomo под вашим контролем!</h1>

  <a href="https://github.com/zed-industries/zed"><img src="https://img.shields.io/badge/Rust_%2B_GPUI-Native_UI-10B981?style=for-the-badge" alt="Rust + GPUI"></a>
  <a href="https://developer.android.com/compose"><img src="https://img.shields.io/badge/Kotlin_%2B_Compose-Material_3-7F52FF?style=for-the-badge" alt="Kotlin + Compose"></a>
  <a href="https://github.com/MetaCubeX/mihomo"><img src="https://img.shields.io/badge/Mihomo-Clash.Meta-2563EB?style=for-the-badge" alt="Mihomo (Clash.Meta)"></a>
  <a href="https://github.com/legiz-ru/Prizrak-Core"><img src="https://img.shields.io/badge/Prizrak--Core-Supported-8B5CF6?style=for-the-badge" alt="Prizrak-Core"></a>
  <a href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"><img src="https://img.shields.io/badge/%D0%A0%D0%B5%D0%BB%D0%B8%D0%B7%D1%8B-%D0%A1%D0%BA%D0%B0%D1%87%D0%B0%D1%82%D1%8C-059669?style=for-the-badge" alt="Релизы"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0-1E88E5?style=for-the-badge" alt="GPL-3.0 License"></a>
</div>

## Что такое Qzyrium-clash Blazing?

**Qzyrium-clash Blazing** – это кроссплатформенный нативный клиент для **Mihomo (Clash.Meta)**, построенный вокруг единого общего ядра на Rust (`qzyrium-core`). На десктопе работает интерфейс с аппаратным GPU-ускорением на **Rust + GPUI** без Electron и WebView; на мобильных устройствах – единый адаптивный APK на **Kotlin + Jetpack Compose** для смартфонов, планшетов и Android TV (а также мост iOS Swift `NetworkExtension` в разработке).

Это нативный преемник Electron-версии [Qzyrium-clash Classic](https://github.com/MISQZY/Qzyrium-clash) – удобные настройки по умолчанию для быстрого старта и глубокий контроль над маршрутизацией, правилами, TUN, DNS, темами и ядрами для продвинутых пользователей.

### Почему Qzyrium-clash Blazing вместо Electron / WebView клиентов?

| Возможность | Qzyrium-clash Blazing | Типичный Electron / WebView клиент |
|---|:---:|:---:|
| Нативный GPU-ускоренный UI на Rust + GPUI (без Chromium / WebView) | ✅ | ❌ (встроенный браузерный движок) |
| Единое общее ядро (`qzyrium-core`) для Desktop, Android, Android TV и iOS FFI | ✅ | ❌ (разные кодовые базы) |
| Привилегированная служба Windows TUN (`QzyriumTunService`) – TUN без запуска UI от администратора | ✅ | ⚠️ (часто нужен UI с правами админа) |
| Двойной non-root TUN-движок на Android: прямой Mihomo TUN FD (`mixed`/`system`/`gvisor`) + авто-fallback на `hev-socks5-tunnel` | ✅ | ❌ |
| Один адаптивный APK для смартфонов, планшетов и Android TV (Leanback D-Pad + Wi-Fi Web Import) | ✅ | ❌ (отдельный или только телефонный UI) |
| Интерактивный 3D-глобус с многохоповыми маршрутами и OKLCH-цветами под тему | ✅ | ❌ |
| Визуальный редактор правил (34 типа правил Mihomo, неразрушающие переопределения, инспектор `.mrs`, живой matcher) | ✅ | ⚠️ (только сырой YAML) |
| Встроенный Service Check / Geo-Unlock (Netflix, YouTube Premium, ChatGPT, Gemini, Claude, TikTok и др.) | ✅ | ❌ |
| Переключаемые каналы ядер (Mihomo Stable/Alpha, Prizrak-Core, свой GitHub-репо, локальный бинарник) с проверкой SHA-256 | ✅ | ⚠️ (одно фиксированное ядро) |
| Кроссплатформенные шифрованные бэкапы **AES-256-GCM** + PBKDF2-HMAC-SHA256 (600 000 итераций) | ✅ | ❌ |
| Отказоустойчивый журнал восстановления System Proxy и PAC (WinINet / `networksetup` / GNOME и KDE) | ✅ | ⚠️ (может оставлять сломанный прокси) |
| Открытый исходный код (**GPL-3.0**) и отсутствие Google Play Services на Android | ✅ | ⚠️ |

### Бенчмарки: Classic vs Blazing

<div align="center">
  <img src=".github/assets/benchmark-ru.png" alt="Сравнение производительности Qzyrium-clash Classic и Blazing" width="100%">
</div>

### Поддерживаемые платформы

| Платформа | Требования | Распространение |
|---|---|---|
| **Windows** | Windows 10/11 x64 | Пользовательский NSIS-установщик + portable `.exe` (содержат Mihomo, geodata и `qzyrium-service`) |
| **macOS** | x64 / arm64 | Образ диска `.dmg` (`Qzyrium - Clash (Blaze).app`, ad-hoc подпись) |
| **Linux** *(экспериментально)* | x64 (X11 / Wayland) | `AppImage`, `.deb`, `.rpm`, `.tar.gz` |
| **Android и Android TV** | Android 7.0+ (API 24) | Подписанные APK под ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`) и `universal` (подпись v2 + v3) |
| **iOS** *(WIP)* | macOS + Xcode 15+ | `QzyriumCore.xcframework` + Swift `NetworkExtension` мост |

---

## 🏗️ Архитектура

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/architecture-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset=".github/assets/architecture-light.svg">
    <img src=".github/assets/architecture-light.svg" alt="Архитектура Qzyrium-clash Blazing" width="100%">
  </picture>
</div>

### Крейты и модули рабочего пространства

| Модуль | Назначение |
| :--- | :--- |
| **[`crates/qzyrium-core`](crates/qzyrium-core/Cargo.toml)** | Платформонезависимое Rust-ядро (`no-default-features` совместимо): синтез конфигов (`ActiveConfigBuilder`), конвертер подписок и URI, `ProfileManager`, визуальный редактор правил и инспектор `.mrs`, `MihomoApiClient`, GeoIP/глобус, `ServiceCheck`, движок OKLCH-тем, шифрованные бэкапы, диагностика и обновляторы с проверкой SHA-256 |
| **[`crates/qzyrium-service`](crates/qzyrium-service/Cargo.toml)** | Привилегированная служба Windows TUN (`QzyriumTunService`), запускающая Mihomo по Named Pipe IPC с проверкой ACL по SID владельца, ревизии и SHA-256 бинарника |
| **[`crates/qzyrium-gpui`](crates/qzyrium-gpui/Cargo.toml)** | Нативный GPU-ускоренный интерфейс GPUI (`gpui-pre` + `gpui-component`), интерактивный 3D-глобус, светлая/тёмная/пользовательские OKLCH-темы, локализация `en`/`ru` + пользовательские пакеты, YAML/Diff-редакторы, тур по интерфейсу и What's New |
| **[`crates/qzyrium-desktop`](crates/qzyrium-desktop/Cargo.toml)** | Десктопный хост: супервизор Mihomo и Windows Job Objects, отказоустойчивый System Proxy и локальный PAC HTTP-сервер, передача прав UAC, защита от повторного запуска, глубокие ссылки, глобальные хоткеи, автозапуск, системный трей + компактное GPUI-окно трея, логгер и portable-обновлятор |
| **[`crates/qzyrium-mobile`](crates/qzyrium-mobile/Cargo.toml)** | Нативный FFI и JNI-мост (`cdylib`, `staticlib`, `rlib`), открывающий `qzyrium-core` с защитой от паник (профиль `mobile-release`) для Android (`libqzyrium_mobile.so`) и iOS (`QzyriumCore.xcframework`) |
| **[`android/`](android/app/build.gradle.kts)** | Адаптивное приложение Kotlin + Jetpack Compose (Material 3) для смартфонов, планшетов и Android TV (Leanback D-Pad): `QzyriumVpnService`, прямой Mihomo TUN FD / `hev-socks5-tunnel`, QR-сканер CameraX + ZXing и веб-импорт для ТВ по Wi-Fi |
| **`ios/`** | Swift `NetworkExtension` мост (`PacketTunnelProvider.swift`, `QzyriumNativeBridge.swift`), использующий `QzyriumCore.xcframework` |

---

## 🌐 Нативный интерфейс GPUI и 3D-глобус

- **Полноценные разделы десктопа**: **Главная (Dashboard)**, **Группы прокси**, **Профили** (YAML-редактор, просмотр Diff, редактор правил, QR-диалоги), **Соединения** (живой поиск, группировка, иконки процессов, быстрые правила), **Правила** (визуальный редактор, живой matcher, диалог разделения), **Журнал** (инкрементальная фильтрация без блокировки UI), **Конфигурация профиля** (DNS, Sniffer, Ресурсы) и **Центр настроек** (Общие, Сеть, System Proxy, TUN, Mihomo, Хоткеи, Пакеты тем и локализаций).
- **Интерактивный 3D-глобус**: отображение материков и живых многохоповых дуг маршрутов через `country.mmdb`, нормализация OKLCH-цветов маршрутов под тему и живой график трафика по наведению на дашборде.
- **Компактное окно в трее**: быстрый GPUI-попап с индикаторами статуса, компактными переключателями, сменой режима маршрутизации, выбором профиля/ноды и быстрыми действиями.
- **OKLCH-темы и свои фоны**: автоматическая проверка контрастности WCAG во всех встроенных и пользовательских JSON-темах, а также безопасная загрузка и кадрирование фоновых изображений.
- **Локализация и знакомство**: встроенные английский и русский языки с поддержкой пользовательских JSON-пакетов локализации, интерактивный тур первого запуска и окно What's New.

## 🔗 Протоколы, подписки и глубокие ссылки

`qzyrium-core` разбирает YAML-профили Clash/Mihomo, удалённые подписки (с метаданными трафика и срока действия, заголовками HWID и обновлением через прокси), QR-коды, ручной импорт URI и отдельные ссылки **12 семейств протоколов**:

| Протокол | Схема(ы) URI | Особенности |
|---|---|---|
| **VLESS** | `vless://` | Reality, XTLS Vision, TLS, WS, gRPC, HTTPUpgrade, XHTTP |
| **VMess** | `vmess://` | Стандартный base64 JSON с параметрами TLS и транспорта |
| **Trojan** | `trojan://` | TLS, SNI, ALPN, WebSocket и gRPC |
| **Shadowsocks** | `ss://` | Форматы SIP002 и классический base64 |
| **ShadowsocksR** | `ssr://` | Base64 SSR с полями обфускации и протокола |
| **Hysteria 2** | `hysteria2://`, `hy2://` | Поддержка port hopping (`mport` / диапазоны портов) |
| **Hysteria 1** | `hysteria://` | Авторизация, лимиты полосы, ALPN и TLS |
| **TUIC** | `tuic://` | UUID/пароль, контроль перегрузки и ALPN |
| **WireGuard** | `wireguard://`, `wg://` | Ключи, адреса, MTU, пиры и reserved-байты |
| **Snell** | `snell://` | PSK, версия и параметры обфускации |
| **SOCKS5** | `socks://`, `socks5://`, `socks5h://` | Опциональная авторизация логин/пароль |
| **HTTP / HTTPS** | `http://`, `https://` | Опциональный TLS и базовая авторизация |

**Зарегистрированные схемы глубоких ссылок** (на десктопе для текущего пользователя):
`clash://` · `clash-meta://` · `clashmeta://` · `qzyrium://` · `mihomo://`

## ⚙️ Привилегированный TUN, System Proxy и каналы ядер

- **Служба Windows TUN (`QzyriumTunService`)**: запускает Mihomo в режиме TUN как фоновую службу Windows, позволяя оставлять интерфейс без прав администратора. Взаимодействие идёт по Named Pipe IPC (`\\.\pipe\QzyriumTunServiceV1`) с ACL по SID владельца, проверкой ревизии и SHA-256 исполняемого файла Mihomo.
- **Отказоустойчивый System Proxy и PAC**: управление системным прокси и локальным PAC HTTP-сервером на **Windows** (WinINet), **macOS** (`networksetup`) и **Linux** (GNOME `gsettings` / KDE `kwriteconfig`). Журнал восстановления с привязкой к PID гарантирует возврат исходных настроек без перезаписи изменений других программ или пользователя.
- **Переключаемые каналы ядер**: выбор между **Mihomo Stable** (`MetaCubeX/mihomo`), **Mihomo Alpha**, **Prizrak-Core** (`legiz-ru/Prizrak-Core`), произвольным **GitHub-репозиторием** (`owner/repo`) или **локальным** файлом. Загрузка предпочитает совместимые универсальные сборки и проверяет SHA-256 по контрольным суммам релизов или [`scripts/resources.lock.json`](scripts/resources.lock.json).

## 📱 Android, Android TV и iOS

### Android и Android TV (`android/`)
- **Один адаптивный APK для всех экранов**:
  - **Смартфоны**: нижняя навигация, вертикальная панель дашборда, 1-колоночный список прокси.
  - **Планшеты**: боковая `NavigationRail`, 2-колоночный дашборд и сетка прокси.
  - **Android TV / Google TV**: поддержка Leanback и ТВ-баннер, боковая панель под D-Pad с безопасными отступами overscan, 3-колоночная сетка серверов и встроенный **TV Wi-Fi Web Import** для отправки подписок/URI прямо из браузера телефона.
- **Двойной non-root TUN-движок**:
  - **По умолчанию – прямой Mihomo TUN FD**: официальный Android Mihomo, собранный с тегами `with_gvisor,cmfa`, с выбором стека `gvisor` *(по умолчанию)*, `mixed` или `system` и верификацией активации TUN через контроллер.
  - **Автоматический fallback**: прозрачный переход на **`hev-socks5-tunnel`**, если прямой TUN не удалось поднять.
- **Оптимизация энергопотребления**: явное отслеживание режима Doze, энергосберегающая конфигурация Mihomo для мобильных (отключён QUIC sniffing, снижены записи bbolt, настроен Go GC), склейка перезагрузок, ограничение параллельных задержек и защита от лишних пробуждений тайла/обновлятора в простое.
- **Повседневные инструменты**: раздельное туннелирование по приложениям (**Split Tunneling**), плитка быстрых настроек, виджет на рабочий стол, автозапуск при загрузке, открытый QR-сканер **CameraX + ZXing** (без Google Play Services) и **7 выбираемых иконок приложения** (`Тёмная`, `Светлая`, `Моно тёмная`, `Моно светлая`, `Сапфир`, `Аметист`, `Рубин`).

### iOS (`ios/`)
- Статическая библиотека Rust, упаковываемая в `QzyriumCore.xcframework` (arm64 устройство + arm64/x86_64 симулятор) скриптом [`scripts/build-ios.sh`](scripts/build-ios.sh), для Swift `PacketTunnelProvider` / `QzyriumNativeBridge` *(в разработке)*.

## 🔐 Шифрованные бэкапы и безопасность

- **Кроссплатформенные шифрованные бэкапы**: экспорт и импорт профилей, настроек, пользовательских правил и переопределений между Desktop и Android с аутентифицированным шифрованием **AES-256-GCM** и **PBKDF2-HMAC-SHA256** (600 000 итераций, случайные соль 16 байт и nonce 12 байт) на базе `ring`.
- **Целостность и защита**: атомарная запись с восстановлением хранилища, валидация и очистка скачанных фоновых изображений, загрузка ядер и geodata только по HTTPS с проверкой SHA-256 (закреплены в [`scripts/resources.lock.json`](scripts/resources.lock.json)) и SSRF-фильтрация URL пользовательских зеркал.

---

## 🛠️ Сборка и тестирование

### Desktop (Windows, Linux, macOS)

Требуется стабильный Rust, Python 3.11+ и `curl` на хосте x64 (на macOS – x64 или arm64).
- **Windows**: MSVC C++ Build Tools + Windows SDK.
- **Linux**: пакеты из шага *Linux desktop dependencies* в [`.github/workflows/ci.yml`](.github/workflows/ci.yml).
- **macOS**: Xcode Command Line Tools.

```bash
# Подготовка и SHA-256 проверка Mihomo и geodata (country.mmdb, geoip.dat, geosite.dat)
python scripts/release.py prepare

# Запуск тестов workspace (включая живой тест жизненного цикла Mihomo)
cargo test --locked --workspace

# Сборка релизного бинарника десктопа
cargo build --release --locked -p qzyrium-desktop --bin qzyrium-vpn

# На Windows также соберите привилегированную службу TUN:
cargo build --release --locked -p qzyrium-service --bin qzyrium-service
```

### Android и Android TV

Требуются JDK 17+, Android SDK (API 35), Android NDK, `cargo-ndk`, Go 1.26 (для `--build-mihomo-cmfa`) и Rust-таргеты (`aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`):

```bash
python scripts/build-android.py --release --test --lint --fetch-deps --build-mihomo-cmfa --abis arm64-v8a armeabi-v7a x86_64
```

### iOS (`QzyriumCore.xcframework`)

Требуется macOS с Xcode 15+ и установленными Rust-таргетами для iOS:

```bash
./scripts/build-ios.sh
```

---

## 🙏 Благодарности

Qzyrium-clash Blazing построен на этих проектах с открытым кодом:

- 🚀 **[Mihomo (Clash.Meta)](https://github.com/MetaCubeX/mihomo)** – ядро проксирования, маршрутизации, DNS и TUN
- 👻 **[Prizrak-Core](https://github.com/legiz-ru/Prizrak-Core)** – дополнительный канал ядра от сообщества
- ⚡ **[GPUI](https://github.com/zed-industries/zed)** и **gpui-component** – нативный GPU-ускоренный UI на Rust
- 📱 **[Jetpack Compose](https://developer.android.com/compose)**, **CameraX** и **[ZXing](https://github.com/zxing/zxing)** – адаптивный UI для Android и Android TV с QR-сканером без Play Services
- 🚇 **[hev-socks5-tunnel](https://github.com/heiher/hev-socks5-tunnel)** – резервный non-root TUN-движок для Android
- 🔐 **[ring](https://github.com/briansmith/ring)**, **[tokio](https://tokio.rs/)** и **maxminddb** – криптография, асинхронный рантайм и поиск GeoIP
- 🌱 **[Qzyrium-clash Classic](https://github.com/MISQZY/Qzyrium-clash)** – предшественник на Electron

И спасибо всем, кто тестирует сборки, присылает баг-репорты и помогает улучшать проект ⭐

Распространяется по лицензии [GNU General Public License v3.0 (GPL-3.0-only)](LICENSE).
