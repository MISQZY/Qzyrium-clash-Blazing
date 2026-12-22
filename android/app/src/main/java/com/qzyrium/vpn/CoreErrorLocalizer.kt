package com.qzyrium.vpn

/**
 * EN -> RU localization mappings for native core, repository, backup, theme,
 * background image, updater, and VPN lifecycle error messages.
 */
internal object CoreErrorLocalizer {
    private val HTTP_STATUS_REGEX = Regex("^HTTP \\d{3}$")

    fun localize(raw: String, isRu: Boolean): String {
        if (NativeCore.isLoaded) {
            val localized = NativeCore.safeLocalizeCoreError(raw, if (isRu) "ru" else "en")
            if (localized != null && localized != raw) return localized
        }
        if (!isRu) return raw
        val trimmed = raw.trim()
        return when {
            trimmed == "Payload is required" || trimmed == "Payload cannot be empty" ->
                "Укажите значение правила"
            trimmed == "Payload cannot contain newlines or control characters" ->
                "Значение не может содержать переносы строк или управляющие символы"
            trimmed.startsWith("Expected valid IP or CIDR suffix") ->
                "Ожидается корректный IP или CIDR (например, 8.8.8.8/24)"
            trimmed.startsWith("Expected numeric ASN") ->
                "Ожидается числовой ASN (например, 13335)"
            trimmed == "Expected 'tcp' or 'udp'" ->
                "Ожидается «tcp» или «udp»"
            trimmed.startsWith("Expected country code") ->
                "Ожидается код страны (например, RU, US, CN)"
            trimmed == "Logical rule nesting is too deep" ->
                "Слишком глубокая вложенность логического правила"
            trimmed == "Logical rule clause must be formatted as (TYPE,PAYLOAD)" ->
                "Условие логического правила должно быть в формате (TYPE,PAYLOAD)"
            trimmed.startsWith("Logical rules must be wrapped in parentheses") ->
                "Логические правила должны быть заключены в скобки, например ((DOMAIN,example.com),(NETWORK,UDP))"
            trimmed == "Logical rule must contain at least one clause" ->
                "Логическое правило должно содержать хотя бы одно условие"
            trimmed == "NOT rule expects exactly 1 clause" ->
                "Правило NOT требует ровно 1 условие"
            trimmed.endsWith("rule expects at least 2 clauses") -> {
                val rt = trimmed.substringBefore(" rule expects").trim()
                "Правило $rt требует не менее 2 условий"
            }
            trimmed.startsWith("Enter a hostname without protocol") ->
                "Введите домен без протокола, слэшей, запятых и пробелов (например, example.com)"
            trimmed == "Domain keyword cannot contain spaces or commas" ->
                "Ключевое слово домена не может содержать пробелы или запятые"
            trimmed == "Regex payload cannot contain commas" ->
                "Регулярное выражение не может содержать запятые"
            trimmed.startsWith("Invalid regular expression:") ->
                "Некорректное регулярное выражение: ${trimmed.substringAfter(':').trim()}"
            trimmed == "Rule payload cannot contain commas" ->
                "Значение правила не может содержать запятые"
            trimmed.startsWith("Expected CIDR notation") ->
                "Ожидается формат CIDR (например, 192.168.1.0/24)"
            trimmed == "Invalid CIDR prefix length" ->
                "Некорректная длина префикса CIDR"
            trimmed.startsWith("Expected IPv6 CIDR") ->
                "Ожидается IPv6 CIDR (например, 2620:0:2d0:200::7/32)"
            trimmed.startsWith("Expected valid IPv4/IPv6 CIDR") ->
                "Ожидается корректный IPv4/IPv6 CIDR (например, 192.168.1.0/24)"
            trimmed.startsWith("Expected integer or range") ->
                "Ожидается число или диапазон ${trimmed.substringAfter("range").trim()}"
            trimmed.startsWith("Invalid range start:") ->
                "Некорректное начало диапазона: ${trimmed.substringAfter(':').trim()}"
            trimmed.startsWith("Invalid range end:") ->
                "Некорректный конец диапазона: ${trimmed.substringAfter(':').trim()}"
            trimmed.startsWith("Range must be within") ->
                "Диапазон должен быть в пределах ${trimmed.substringAfter("within").trim()}"
            trimmed.startsWith("Invalid number:") ->
                "Некорректное число: ${trimmed.substringAfter(':').trim()}"
            trimmed.startsWith("Value must be within") ->
                "Значение должно быть в пределах ${trimmed.substringAfter("within").trim()}"
            trimmed.startsWith("Invalid YAML: '") &&
                trimmed.endsWith("' object entries must contain a string 'rule' field") -> {
                val field = trimmed
                    .removePrefix("Invalid YAML: '")
                    .removeSuffix("' object entries must contain a string 'rule' field")
                "Некорректный YAML: объекты в '$field' должны содержать строковое поле 'rule'"
            }
            trimmed.startsWith("Invalid YAML: '") &&
                trimmed.endsWith("' entries must be strings or rule objects") -> {
                val field = trimmed
                    .removePrefix("Invalid YAML: '")
                    .removeSuffix("' entries must be strings or rule objects")
                "Некорректный YAML: элементы '$field' должны быть строками или объектами правил"
            }
            trimmed.startsWith("Invalid YAML: '") && trimmed.endsWith("' must be a sequence") -> {
                val field = trimmed
                    .removePrefix("Invalid YAML: '")
                    .removeSuffix("' must be a sequence")
                "Некорректный YAML: '$field' должен быть списком"
            }
            trimmed.startsWith("Invalid YAML:") ->
                "Некорректный YAML: ${trimmed.substringAfter(':').trim()}"
            trimmed == "YAML must contain a 'rules:' sequence" ->
                "YAML должен содержать список 'rules:'"
            trimmed == "Invalid port range" ->
                "Некорректный диапазон портов"
            trimmed.startsWith("Invalid mixed-port or controller-port") ->
                "Некорректный mixed-port или controller-port (допустимо 1–65535)"
            trimmed.startsWith("Invalid settings JSON:") ->
                "Некорректный JSON настроек: ${trimmed.substringAfter(':').trim()}"
            trimmed.startsWith("Invalid settings:") ->
                "Некорректные настройки: ${trimmed.substringAfter(':').trim()}"
            trimmed.startsWith("Invalid customRules JSON:") ->
                "Некорректный JSON пользовательских правил: ${trimmed.substringAfter(':').trim()}"
            trimmed.startsWith("Invalid baseRules JSON:") ->
                "Некорректный JSON базовых правил: ${trimmed.substringAfter(':').trim()}"
            trimmed.startsWith("Invalid visualRules JSON:") ->
                "Некорректный JSON визуальных правил: ${trimmed.substringAfter(':').trim()}"
            trimmed.startsWith("Unsupported rule type:") ->
                "Неподдерживаемый тип правила: ${trimmed.substringAfter(':').trim()}"
            trimmed.startsWith("Unknown rule type:") ->
                "Неизвестный тип правила: ${trimmed.substringAfter(':').trim()}"
            trimmed == "Rule type is required" ->
                "Укажите тип правила"
            trimmed == "Proxy target is required" ->
                "Укажите целевой прокси или группу"
            trimmed == "Proxy target cannot contain commas or control characters" ->
                "Целевой прокси не может содержать запятые или управляющие символы"
            trimmed == "Additional rule parameter contains invalid characters" ->
                "Дополнительный параметр правила содержит недопустимые символы"
            trimmed.startsWith("Rule type ") && trimmed.endsWith(" does not support no-resolve") -> {
                val rt = trimmed
                    .removePrefix("Rule type ")
                    .removeSuffix(" does not support no-resolve")
                    .trim()
                "Тип правила $rt не поддерживает параметр no-resolve"
            }
            trimmed.startsWith("Rule type ") && trimmed.endsWith(" does not support src") -> {
                val rt = trimmed
                    .removePrefix("Rule type ")
                    .removeSuffix(" does not support src")
                    .trim()
                "Тип правила $rt не поддерживает параметр src"
            }
            trimmed.startsWith("Unsupported rule parameter:") ->
                "Неподдерживаемый параметр правила: ${trimmed.substringAfter(':').trim()}"
            trimmed.startsWith("SUB-RULE payload must be wrapped") ->
                "Значение SUB-RULE должно быть в скобках, например (NETWORK,tcp)"
            trimmed.startsWith("Invalid SUB-RULE inner rule:") ->
                "Некорректное внутреннее правило SUB-RULE: ${trimmed.substringAfter(':').trim()}"
            trimmed.startsWith("Invalid logical clause:") ->
                "Некорректное условие в логическом правиле: ${trimmed.substringAfter(':').trim()}"
            trimmed == "Profile YAML is empty" ->
                "YAML профиля пуст"
            trimmed == "Invalid profile YAML" ->
                "Некорректный YAML профиля"
            trimmed.startsWith("Invalid profile YAML:") ->
                "Некорректный YAML профиля: ${trimmed.substringAfter(':').trim()}"
            trimmed == "Profile YAML must be a mapping" ->
                "YAML профиля должен быть словарём"
            trimmed.startsWith("Port collision: mixed-port and controller-port cannot both be ") -> {
                val port = trimmed.substringAfter("cannot both be ").trim()
                "Конфликт портов: mixed-port и controller-port не могут оба использовать порт $port"
            }
            trimmed.startsWith("Port collision:") ->
                "Конфликт портов: ${trimmed.substringAfter(':').trim()}"
            trimmed == "Serialization failed" ->
                "Ошибка сериализации"
            trimmed.startsWith("Update check timed out") ->
                "Превышено время ожидания проверки обновлений"
            trimmed == "Update check thread panicked" ->
                "Внутренняя ошибка при проверке обновлений"
            trimmed.startsWith("Unsupported update target:") ->
                "Неподдерживаемая платформа обновления: ${trimmed.substringAfter(':').trim()}"
            trimmed == "Validation failed" ->
                "Ошибка проверки правила"
            trimmed.startsWith("Theme JSON exceeds") ->
                "Размер JSON темы превышает лимит 256 КБ"
            trimmed.startsWith("Invalid theme JSON:") ->
                "Некорректный JSON темы: ${trimmed.substringAfter(':').trim()}"
            trimmed == "Invalid theme JSON" ->
                "Некорректный JSON темы"
            trimmed.startsWith("Unsafe identifier:") ->
                "Недопустимый идентификатор: ${trimmed.substringAfter(':').trim()}"
            trimmed == "Theme name must be 1-80 characters" ->
                "Название темы должно содержать от 1 до 80 символов"
            trimmed == "Theme ID conflicts with a built-in theme" ||
                trimmed == "Theme ID conflicts with built-in theme" ->
                "ID темы конфликтует со встроенной темой"
            trimmed == "Theme base must be 'dark' or 'light'" ->
                "Базовая тема должна быть «dark» или «light»"
            trimmed == "Theme pack must contain between 1 and 200 color tokens" ->
                "Тема должна содержать от 1 до 200 цветовых токенов"
            trimmed.startsWith("Invalid theme token key:") ->
                "Недопустимый ключ токена темы: ${trimmed.substringAfter(':').trim()}"
            trimmed.startsWith("Unsafe or invalid CSS value for token ") -> {
                val tok = trimmed.removePrefix("Unsafe or invalid CSS value for token ").trim()
                "Небезопасное или некорректное CSS-значение для токена $tok"
            }
            trimmed == "Theme pack must contain 'colors' or 'tokens' object" ->
                "JSON темы должен содержать объект 'colors' или 'tokens'"
            trimmed.startsWith("Invalid theme id:") ->
                "Недопустимый ID темы: ${trimmed.substringAfter(':').trim()}"
            trimmed.startsWith("Invalid value for token ") -> {
                val tok = trimmed.removePrefix("Invalid value for token ").trim()
                "Некорректное значение для токена $tok"
            }
            trimmed.startsWith("Invalid identifier:") ->
                "Недопустимый идентификатор: ${trimmed.substringAfter(':').trim()}"

            // BackgroundImageManager errors
            trimmed == "Image exceeds 15 MiB size limit" ->
                "Размер изображения превышает лимит 15 МБ"
            trimmed.startsWith("SVG and HTML files are not supported") ->
                "Файлы SVG и HTML не поддерживаются в качестве фона"
            trimmed.startsWith("Image dimensions exceed") ->
                "Разрешение изображения превышает допустимый лимит"
            trimmed == "Unable to open selected image" ->
                "Не удалось открыть выбранное изображение"
            trimmed == "Unable to decode image" ->
                "Не удалось декодировать изображение"
            trimmed == "Unsupported or corrupt image format" ->
                "Неподдерживаемый или повреждённый формат изображения"
            trimmed == "Failed to encode background image" ->
                "Не удалось сохранить фоновое изображение"

            // AppRepository backup / profile / subscription errors
            trimmed == "Backup file exceeds 100 MiB limit" ||
                trimmed.contains("exceeds 100 MiB size limit") ->
                "Размер резервной копии превышает лимит 100 МБ"
            trimmed == "Backup file exceeds 20 MiB limit" ->
                "Размер резервной копии превышает лимит 20 МБ"
            trimmed == "Backup encryption password must not be empty" ->
                "Пароль шифрования резервной копии не может быть пустым"
            trimmed == "Encrypted backup requires a password" ->
                "Эта резервная копия зашифрована. Введите пароль перед восстановлением."
            trimmed == "Incorrect backup password or corrupted encrypted backup" ->
                "Неверный пароль резервной копии или файл повреждён."
            trimmed == "Invalid encrypted Qzyrium backup format" ||
                trimmed.startsWith("Invalid encrypted Qzyrium backup format") ->
                "Некорректный формат зашифрованной резервной копии Qzyrium"
            trimmed == "Unsupported encrypted backup format or version" ->
                "Неподдерживаемый формат или версия зашифрованной резервной копии"
            trimmed == "Unsupported encrypted backup cipher or KDF" ->
                "Неподдерживаемый алгоритм шифрования или KDF в резервной копии"
            trimmed.startsWith("Invalid PBKDF2 iteration count") ->
                "Некорректное число итераций PBKDF2 в зашифрованной резервной копии"
            trimmed.startsWith("Invalid salt length") ||
                trimmed.startsWith("Invalid base64 salt") ->
                "Некорректная длина соли в зашифрованной резервной копии"
            trimmed.startsWith("Invalid nonce length") ||
                trimmed.startsWith("Invalid base64 nonce") ->
                "Некорректная длина nonce в зашифрованной резервной копии"
            trimmed.startsWith("Invalid base64 ciphertext") ->
                "Повреждённые зашифрованные данные в резервной копии"
            trimmed.startsWith("Decrypted backup is not valid UTF-8") ->
                "Расшифрованная резервная копия содержит некорректные данные UTF-8"
            trimmed == "Failed to encrypt backup payload" ->
                "Не удалось зашифровать резервную копию"
            trimmed == "Invalid Qzyrium backup format" ->
                "Некорректный формат резервной копии Qzyrium"
            trimmed == "No active profile configured" || trimmed == "No active profile selected" ->
                "Активный профиль не выбран"
            trimmed == "Only https:// subscription URLs are supported" ||
                trimmed == "Subscription URL must start with https://" ||
                trimmed == "Subscription URL must use https://" ->
                "Поддерживаются только ссылки подписки https://"
            trimmed.startsWith("Subscription blocked by security policy:") -> {
                val reason = localize(trimmed.substringAfter(':').trim(), true)
                "Подписка заблокирована политикой безопасности: $reason"
            }
            trimmed == "Subscription blocked by security policy" ->
                "Подписка заблокирована политикой безопасности"
            trimmed == "Invalid subscription URL" ->
                "Некорректный URL подписки"
            trimmed == "Subscription URL must not contain embedded credentials" ->
                "URL подписки не должен содержать логин или пароль"
            trimmed.startsWith("Blocked subscription host:") ->
                "Хост подписки заблокирован политикой безопасности: ${trimmed.substringAfter(':').trim()}"
            trimmed == "Blocked HTTPS to HTTP redirect downgrade" ->
                "Заблокирован небезопасный редирект с HTTPS на HTTP"
            trimmed == "Subscription exceeds 15 MiB limit" ->
                "Размер подписки превышает лимит 15 МБ"
            trimmed == "Converted profile is empty" ->
                "Преобразованный профиль пуст"
            trimmed == "Configuration content is empty" ->
                "Содержимое конфигурации пусто"
            trimmed == "YAML content cannot be empty" ->
                "YAML-содержимое не может быть пустым"
            trimmed.startsWith("HTTP ") && trimmed.endsWith(" while downloading subscription") -> {
                val code = trimmed.removePrefix("HTTP ").removeSuffix(" while downloading subscription").trim()
                "Ошибка HTTP $code при загрузке подписки"
            }
            trimmed == "Failed reading subscription body" ->
                "Не удалось прочитать ответ подписки"

            // QzyriumVpnService / Core lifecycle / Config build errors
            trimmed == "Failed to establish Android TUN interface" ->
                "Не удалось создать интерфейс Android TUN"
            trimmed.startsWith("TUN bridge (libhev-socks5-tunnel.so) failed to start") ->
                "Не удалось запустить TUN-мост (libhev-socks5-tunnel.so). Переключитесь в режим Прокси в Настройках или переустановите приложение."
            trimmed.startsWith("Failed to enter foreground service state") ->
                "Не удалось запустить фоновый сервис VPN"
            trimmed.startsWith("VPN core exited unexpectedly (code ") ||
                trimmed.startsWith("Mihomo core exited unexpectedly (code ") -> {
                val code = trimmed.substringAfter("(code ").substringBefore(")").trim()
                "Ядро VPN неожиданно завершило работу (код $code)"
            }
            trimmed.startsWith("VPN core exited during startup") ||
                trimmed.startsWith("Mihomo core exited during startup") ->
                "Ядро VPN завершило работу при запуске. Подробности смотрите в Логах."
            trimmed == "Core failed to start" ->
                "Не удалось запустить ядро VPN"
            trimmed.startsWith("VPN core executable (libmihomo.so) not found") ||
                trimmed.startsWith("Mihomo executable (libmihomo.so) not found") ->
                "Исполняемый файл ядра VPN (libmihomo.so) не найден или недоступен для запуска"
            trimmed.startsWith("Failed to build VPN configuration from profile YAML") ||
                trimmed.startsWith("Failed to build Mihomo configuration from profile YAML") ->
                "Не удалось собрать конфигурацию VPN из YAML профиля. Проверьте синтаксис профиля и пользовательские правила."
            trimmed == "Flow/JSON root YAML mappings are not supported in fallback config builder" ->
                "Корневые JSON/flow-объекты YAML не поддерживаются в резервном сборщике конфигурации"
            trimmed == "Session controller secret is empty" ->
                "Секрет контроллера сессии пуст"
            trimmed == "Native core library not loaded" ->
                "Нативная библиотека ядра не загружена"
            trimmed == "Empty update check response" ->
                "Пустой ответ при проверке обновлений"
            trimmed == "Update check failed" ->
                "Не удалось проверить обновления"

            // ViewModelUpdaterExt errors
            trimmed == "SHA-256 mismatch" ->
                "Контрольная сумма SHA-256 не совпадает"
            trimmed == "Missing or invalid SHA-256 checksum" ->
                "Отсутствует или некорректна контрольная сумма SHA-256"
            trimmed == "APK exceeds 250 MiB size limit" ->
                "Размер APK превышает лимит 250 МБ"
            trimmed == "Untrusted installer download host" ->
                "Недоверенный источник загрузки установщика"
            trimmed.startsWith("Blocked update redirect to untrusted host:") ->
                "Заблокирован редирект обновления на недоверенный хост: ${trimmed.substringAfter(':').trim()}"
            trimmed == "Empty installer body" ->
                "Пустой файл установщика"

            // GeoDatabaseUpdater / SafeImageLoader / FileIoUtils errors
            trimmed == "Only https:// URLs are allowed" || trimmed == "Only https scheme is allowed" ->
                "Разрешены только URL со схемой https://"
            trimmed == "Malformed URL" ->
                "Некорректный URL"
            trimmed == "URL must not contain embedded credentials" ->
                "URL не должен содержать логин или пароль"
            trimmed.startsWith("Blocked host:") ->
                "Хост заблокирован политикой безопасности: ${trimmed.substringAfter(':').trim()}"
            trimmed.startsWith("Blocked resolved address for ") ->
                "IP-адрес хоста ${trimmed.removePrefix("Blocked resolved address for ").trim()} заблокирован политикой безопасности"
            trimmed == "Blocked by DNS SSRF policy" ->
                "Заблокировано политикой защиты DNS (SSRF)"
            trimmed == "DNS lookup failed" ->
                "Ошибка разрешения DNS"
            trimmed.startsWith("Empty DNS response for ") ->
                "Пустой ответ DNS для ${trimmed.removePrefix("Empty DNS response for ").trim()}"
            trimmed == "Too many redirects" ->
                "Слишком много перенаправлений"
            trimmed == "Missing redirect location" || trimmed == "Missing redirect target" ->
                "Отсутствует адрес перенаправления"
            trimmed == "Invalid redirect URL" ->
                "Некорректный URL перенаправления"
            trimmed == "Empty response body" ->
                "Пустое тело ответа"
            trimmed == "Response exceeds size limit" ||
                (trimmed.startsWith("Response exceeds ") && (trimmed.endsWith(" byte limit") || trimmed.endsWith(" MiB limit"))) ->
                "Размер ответа превышает допустимый лимит"
            trimmed.startsWith("Downloaded geodata file is too small") ||
                trimmed.startsWith("Downloaded file is unexpectedly small") ->
                "Загруженный файл геоданных слишком мал или повреждён"
            trimmed.startsWith("Downloaded file exceeds ") && trimmed.endsWith(" MiB limit") ->
                "Загруженный файл превышает допустимый лимит размера"
            trimmed == "Blocked or invalid base URL" ->
                "Базовый URL заблокирован или некорректен"
            trimmed == "Mirror must use https://" ->
                "Зеркало должно использовать https://"
            trimmed == "Blocked or invalid mirror URL" || trimmed == "Blocked mirror URL" ->
                "URL зеркала заблокирован или некорректен"
            trimmed == "Blocked or invalid mirrored URL" ->
                "Итоговый URL зеркала заблокирован или некорректен"
            trimmed == "Network error" ->
                "Сетевая ошибка"
            trimmed.startsWith("Failed to create temporary file for ") ->
                "Не удалось создать временный файл для ${trimmed.removePrefix("Failed to create temporary file for ").trim()}"
            trimmed.startsWith("Failed to save ") ->
                "Не удалось сохранить ${trimmed.removePrefix("Failed to save ").trim()}"
            trimmed.startsWith("Failed to atomically replace ") ->
                "Не удалось сохранить файл ${trimmed.removePrefix("Failed to atomically replace ").trim()}"
            HTTP_STATUS_REGEX.matches(trimmed) ->
                "Ошибка $trimmed"
            else -> raw
        }
    }
}
