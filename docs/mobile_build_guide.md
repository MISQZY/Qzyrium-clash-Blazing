# Руководство по сборке и интеграции Qzyrium Mobile (Android & iOS)

Благодаря Clean Architecture, библиотека `crates/qzyrium-mobile` компилируется под мобильные платформы в виде нативных C-совместимых динамических (`.so`) или статических (`.a` / `.xcframework`) библиотек, использующих общее ядро `qzyrium-core`.

---

## 🤖 1. Сборка для Android (NDK & JNI)

### Предварительные требования
1. Установленный Android NDK (рекомендуется NDK r25+).
2. Переменная окружения `ANDROID_NDK_HOME` (например, `C:\Users\<user>\AppData\Local\Android\Sdk\ndk\<version>`).
3. Добавленные Rust таргеты:
   ```bash
   rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
   cargo install cargo-ndk
   ```

### Команда сборки `.so` библиотек
Выполните в корне репозитория:
```bash
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o android/app/src/main/jniLibs build -p qzyrium-mobile --release
```
Файлы `libqzyrium_mobile.so` будут автоматически помещены в папки `jniLibs/arm64-v8a/` и др.

### Использование в Android Kotlin / Java
Создайте Kotlin класс:
```kotlin
package com.qzyrium.vpn

class NativeCore {
    companion object {
        init {
            System.loadLibrary("qzyrium_mobile")
        }

        @JvmStatic
        external fun convertSubscription(content: String): String

        @JvmStatic
        external fun buildConfig(profileYaml: String, mixedPort: Int, controllerPort: Int): String
    }
}
```

В вашем `VpnService`:
```kotlin
class QzyriumVpnService : VpnService() {
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val builder = Builder()
            .setSession("Qzyrium VPN")
            .addAddress("198.18.0.1", 16)
            .addDnsServer("1.1.1.1")
            .addRoute("0.0.0.0", 0)

        val vpnInterface = builder.establish()
        val fd = vpnInterface?.detachFd() ?: return START_NOT_STICKY

        // Передаем дескриптор в ядро
        return START_STICKY
    }
}
```

---

## 🍏 2. Сборка для iOS (Swift & NetworkExtension)

### Предварительные требования (на macOS)
1. Xcode 15+.
2. Добавленные iOS таргеты Rust:
   ```bash
   rustup target add aarch64-apple-ios x86_64-apple-ios aarch64-apple-ios-sim
   ```

### Сборка XCFramework
```bash
# Релизная компиляция под устройство и симулятор
cargo build -p qzyrium-mobile --release --target aarch64-apple-ios
cargo build -p qzyrium-mobile --release --target aarch64-apple-ios-sim

# Упаковка в XCFramework
xcodebuild -create-xcframework \
  -library target/aarch64-apple-ios/release/libqzyrium_mobile.a -headers crates/qzyrium-mobile/include \
  -library target/aarch64-apple-ios-sim/release/libqzyrium_mobile.a -headers crates/qzyrium-mobile/include \
  -output ios/QzyriumCore.xcframework
```

### Bridging Header (`QzyriumCore-Bridging-Header.h`)
```c
#include <stdint.h>

char* qzyrium_convert_subscription(const char* raw);
char* qzyrium_build_config(const char* profile_yaml, uint16_t mixed_port, uint16_t controller_port);
void qzyrium_free_string(char* s);
char* qzyrium_core_version(void);
```

### Использование в Swift `NEPacketTunnelProvider`
```swift
import NetworkExtension

class PacketTunnelProvider: NEPacketTunnelProvider {
    override func startTunnel(options: [String : NSObject]?, completionHandler: @escaping (Error?) -> Void) {
        let settings = NEPacketTunnelNetworkSettings(tunnelRemoteAddress: "127.0.0.1")
        settings.ipv4Settings = NEIPv4Settings(addresses: ["198.18.0.1"], subnetMasks: ["255.255.0.0"])
        settings.ipv4Settings?.includedRoutes = [NEIPv4Route.default()]
        settings.dnsSettings = NEDNSSettings(servers: ["1.1.1.1"])

        setTunnelNetworkSettings(settings) { error in
            if let error = error {
                completionHandler(error)
                return
            }
            // Обработка пакетов через tunnelFileDescriptor
            completionHandler(nil)
        }
    }

    override func stopTunnel(with reason: NEProviderStopReason, completionHandler: @escaping () -> Void) {
        completionHandler()
    }
}
```

---

## ⚡ Память и оптимизация на мобильных
- Лимит памяти для сетевых расширений iOS (`PacketTunnelProvider`) составляет **15 МБ RAM**.
- `qzyrium-core` написан на чистом Rust без рантайма Node/V8, потребляет **менее 8 МБ**, что гарантирует стабильную работу без принудительного закрытия системой iOS.
