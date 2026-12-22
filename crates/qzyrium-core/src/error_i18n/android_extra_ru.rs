use super::localize_core_error;

pub(super) fn try_localize_android_extra_ru(trimmed: &str) -> Option<String> {
    // Rules / YAML / settings / theme / JSON validation extras from Android CoreErrorLocalizer.kt
    match trimmed {
        "Payload cannot be empty" => return Some("Укажите значение правила".to_string()),
        "Invalid port range" => return Some("Некорректный диапазон портов".to_string()),
        "Rule type is required" => return Some("Укажите тип правила".to_string()),
        "Additional rule parameter contains invalid characters" => {
            return Some("Дополнительный параметр правила содержит недопустимые символы".to_string());
        }
        "Invalid profile YAML" => return Some("Некорректный YAML профиля".to_string()),
        "Serialization failed" => return Some("Ошибка сериализации".to_string()),
        "Update check thread panicked" => {
            return Some("Внутренняя ошибка при проверке обновлений".to_string());
        }
        "Validation failed" => return Some("Ошибка проверки правила".to_string()),
        "Invalid theme JSON" => return Some("Некорректный JSON темы".to_string()),
        "Theme ID conflicts with built-in theme" => {
            return Some("ID темы конфликтует со встроенной темой".to_string());
        }
        "Theme pack must contain 'colors' or 'tokens' object" => {
            return Some("JSON темы должен содержать объект 'colors' или 'tokens'".to_string());
        }
        // BackgroundImageManager extras
        "Image exceeds 15 MiB size limit" => {
            return Some("Размер изображения превышает лимит 15 МБ".to_string());
        }
        "Unable to open selected image" => {
            return Some("Не удалось открыть выбранное изображение".to_string());
        }
        "Unable to decode image" => return Some("Не удалось декодировать изображение".to_string()),
        "Unsupported or corrupt image format" => {
            return Some("Неподдерживаемый или повреждённый формат изображения".to_string());
        }
        "Failed to encode background image" => {
            return Some("Не удалось сохранить фоновое изображение".to_string());
        }
        // Backup / profile / subscription extras
        "Backup file exceeds 20 MiB limit" => {
            return Some("Файл резервной копии превышает лимит 20 МБ".to_string());
        }
        "Backup encryption password must not be empty" => {
            return Some("Пароль шифрования резервной копии не может быть пустым".to_string());
        }
        "Invalid encrypted Qzyrium backup format" => {
            return Some("Некорректный формат зашифрованной резервной копии Qzyrium".to_string());
        }
        "Failed to encrypt backup payload" => {
            return Some("Не удалось зашифровать резервную копию".to_string());
        }
        "Invalid Qzyrium backup format" => {
            return Some("Некорректный формат резервной копии Qzyrium".to_string());
        }
        "No active profile configured" | "No active profile selected" => {
            return Some("Активный профиль не выбран".to_string());
        }
        "Only https:// subscription URLs are supported"
        | "Subscription URL must start with https://"
        | "Subscription URL must use https://" => {
            return Some("Поддерживаются только ссылки подписки https://".to_string());
        }
        "Subscription blocked by security policy" => {
            return Some("Подписка заблокирована политикой безопасности".to_string());
        }
        "Invalid subscription URL" => return Some("Некорректный URL подписки".to_string()),
        "Subscription URL must not contain embedded credentials" => {
            return Some("URL подписки не должен содержать логин или пароль".to_string());
        }
        "Blocked HTTPS to HTTP redirect downgrade" => {
            return Some("Заблокирован небезопасный редирект с HTTPS на HTTP".to_string());
        }
        "Subscription exceeds 15 MiB limit" => {
            return Some("Размер подписки превышает лимит 15 МБ".to_string());
        }
        "Converted profile is empty" => return Some("Преобразованный профиль пуст".to_string()),
        "Configuration content is empty" => {
            return Some("Содержимое конфигурации пусто".to_string());
        }
        "YAML content cannot be empty" => {
            return Some("YAML-содержимое не может быть пустым".to_string());
        }
        "Failed reading subscription body" => {
            return Some("Не удалось прочитать ответ подписки".to_string());
        }
        // VPN service / core lifecycle extras
        "Failed to establish Android TUN interface" => {
            return Some("Не удалось создать интерфейс Android TUN".to_string());
        }
        "Core failed to start" => return Some("Не удалось запустить ядро VPN".to_string()),
        "Flow/JSON root YAML mappings are not supported in fallback config builder" => {
            return Some(
                "Корневые JSON/flow-объекты YAML не поддерживаются в резервном сборщике конфигурации"
                    .to_string(),
            );
        }
        "Session controller secret is empty" => {
            return Some("Секрет контроллера сессии пуст".to_string());
        }
        "Native core library not loaded" => {
            return Some("Нативная библиотека ядра не загружена".to_string());
        }
        "Empty update check response" => {
            return Some("Пустой ответ при проверке обновлений".to_string());
        }
        "Update check failed" => return Some("Не удалось проверить обновления".to_string()),
        // Updater extras
        "SHA-256 mismatch" => return Some("Контрольная сумма SHA-256 не совпадает".to_string()),
        "Missing or invalid SHA-256 checksum" => {
            return Some("Отсутствует или некорректна контрольная сумма SHA-256".to_string());
        }
        "APK exceeds 250 MiB size limit" => {
            return Some("Размер APK превышает лимит 250 МБ".to_string());
        }
        "Untrusted installer download host" => {
            return Some("Недоверенный источник загрузки установщика".to_string());
        }
        "Empty installer body" => return Some("Пустой файл установщика".to_string()),
        // Network / SSRF / GeoDatabaseUpdater extras
        "Only https:// URLs are allowed" | "Only https scheme is allowed" => {
            return Some("Разрешены только URL со схемой https://".to_string());
        }
        "Malformed URL" => return Some("Некорректный URL".to_string()),
        "URL must not contain embedded credentials" => {
            return Some("URL не должен содержать логин или пароль".to_string());
        }
        "Blocked by DNS SSRF policy" => {
            return Some("Заблокировано политикой защиты DNS (SSRF)".to_string());
        }
        "DNS lookup failed" => return Some("Ошибка разрешения DNS".to_string()),
        "Too many redirects" => return Some("Слишком много перенаправлений".to_string()),
        "Missing redirect location" | "Missing redirect target" => {
            return Some("Отсутствует адрес перенаправления".to_string());
        }
        "Invalid redirect URL" => return Some("Некорректный URL перенаправления".to_string()),
        "Empty response body" => return Some("Пустое тело ответа".to_string()),
        "Response exceeds size limit" => {
            return Some("Размер ответа превышает допустимый лимит".to_string());
        }
        "Blocked or invalid base URL" => {
            return Some("Базовый URL заблокирован или некорректен".to_string());
        }
        "Mirror must use https://" => {
            return Some("Зеркало должно использовать https://".to_string());
        }
        "Blocked or invalid mirror URL" | "Blocked mirror URL" => {
            return Some("URL зеркала заблокирован или некорректен".to_string());
        }
        "Blocked or invalid mirrored URL" => {
            return Some("Итоговый URL зеркала заблокирован или некорректен".to_string());
        }
        "Network error" => return Some("Сетевая ошибка".to_string()),
        _ => {}
    }

    if let Some(rest) = trimmed.strip_prefix("Invalid YAML: '") {
        if let Some(field) = rest.strip_suffix("' object entries must contain a string 'rule' field")
        {
            return Some(format!(
                "Некорректный YAML: объекты в '{field}' должны содержать строковое поле 'rule'"
            ));
        }
        if let Some(field) = rest.strip_suffix("' entries must be strings or rule objects") {
            return Some(format!(
                "Некорректный YAML: элементы '{field}' должны быть строками или объектами правил"
            ));
        }
        if let Some(field) = rest.strip_suffix("' must be a sequence") {
            return Some(format!(
                "Некорректный YAML: '{field}' должен быть списком"
            ));
        }
    }
    if trimmed.starts_with("Invalid mixed-port or controller-port") {
        return Some("Некорректный mixed-port или controller-port (допустимо 1–65535)".to_string());
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid settings JSON:") {
        return Some(format!("Некорректный JSON настроек: {}", detail.trim()));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid settings:") {
        return Some(format!("Некорректные настройки: {}", detail.trim()));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid customRules JSON:") {
        return Some(format!(
            "Некорректный JSON пользовательских правил: {}",
            detail.trim()
        ));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid baseRules JSON:") {
        return Some(format!(
            "Некорректный JSON базовых правил: {}",
            detail.trim()
        ));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid visualRules JSON:") {
        return Some(format!(
            "Некорректный JSON визуальных правил: {}",
            detail.trim()
        ));
    }
    if let Some(rt) = trimmed.strip_prefix("Unknown rule type:") {
        return Some(format!("Неизвестный тип правила: {}", rt.trim()));
    }
    if let Some(rest) = trimmed.strip_prefix("Rule type ") {
        if let Some(rt) = rest.strip_suffix(" does not support no-resolve") {
            return Some(format!(
                "Тип правила {} не поддерживает параметр no-resolve",
                rt.trim()
            ));
        }
        if let Some(rt) = rest.strip_suffix(" does not support src") {
            return Some(format!(
                "Тип правила {} не поддерживает параметр src",
                rt.trim()
            ));
        }
    }
    if trimmed.starts_with("SUB-RULE payload must be wrapped") {
        return Some("Значение SUB-RULE должно быть в скобках, например (NETWORK,tcp)".to_string());
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid SUB-RULE inner rule:") {
        return Some(format!(
            "Некорректное внутреннее правило SUB-RULE: {}",
            detail.trim()
        ));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid logical clause:") {
        return Some(format!(
            "Некорректное условие в логическом правиле: {}",
            detail.trim()
        ));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid profile YAML:") {
        return Some(format!("Некорректный YAML профиля: {}", detail.trim()));
    }
    if let Some(port) =
        trimmed.strip_prefix("Port collision: mixed-port and controller-port cannot both be ")
    {
        return Some(format!(
            "Конфликт портов: mixed-port и controller-port не могут оба использовать порт {}",
            port.trim()
        ));
    }
    if let Some(detail) = trimmed.strip_prefix("Port collision:") {
        return Some(format!("Конфликт портов: {}", detail.trim()));
    }
    if trimmed.starts_with("Update check timed out") {
        return Some("Превышено время ожидания проверки обновлений".to_string());
    }
    if let Some(target) = trimmed.strip_prefix("Unsupported update target:") {
        return Some(format!(
            "Неподдерживаемая платформа обновления: {}",
            target.trim()
        ));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid theme JSON:") {
        return Some(format!("Некорректный JSON темы: {}", detail.trim()));
    }
    if let Some(id) = trimmed.strip_prefix("Unsafe identifier:") {
        return Some(format!("Недопустимый идентификатор: {}", id.trim()));
    }
    if let Some(id) = trimmed.strip_prefix("Invalid identifier:") {
        return Some(format!("Недопустимый идентификатор: {}", id.trim()));
    }
    if let Some(id) = trimmed.strip_prefix("Invalid theme id:") {
        return Some(format!("Недопустимый ID темы: {}", id.trim()));
    }
    if let Some(k) = trimmed.strip_prefix("Invalid theme token key:") {
        return Some(format!("Недопустимый ключ токена темы: {}", k.trim()));
    }
    if let Some(tok) = trimmed.strip_prefix("Unsafe or invalid CSS value for token ") {
        return Some(format!(
            "Небезопасное или некорректное CSS-значение для токена {}",
            tok.trim()
        ));
    }
    if let Some(tok) = trimmed.strip_prefix("Invalid value for token ") {
        return Some(format!(
            "Некорректное значение для токена {}",
            tok.trim()
        ));
    }
    if trimmed.starts_with("SVG and HTML files are not supported") {
        return Some("Файлы SVG и HTML не поддерживаются в качестве фона".to_string());
    }
    if trimmed.starts_with("Image dimensions exceed") {
        return Some("Разрешение изображения превышает допустимый лимит".to_string());
    }
    if trimmed.contains("exceeds 100 MiB size limit") {
        return Some("Размер резервной копии превышает лимит 100 МБ".to_string());
    }
    if trimmed.starts_with("Invalid encrypted Qzyrium backup format") {
        return Some("Некорректный формат зашифрованной резервной копии Qzyrium".to_string());
    }
    if trimmed.starts_with("Invalid PBKDF2 iteration count") {
        return Some(
            "Некорректное число итераций PBKDF2 в зашифрованной резервной копии".to_string(),
        );
    }
    if trimmed.starts_with("Invalid salt length") || trimmed.starts_with("Invalid base64 salt") {
        return Some("Некорректная длина соли в зашифрованной резервной копии".to_string());
    }
    if trimmed.starts_with("Invalid nonce length") || trimmed.starts_with("Invalid base64 nonce") {
        return Some("Некорректная длина nonce в зашифрованной резервной копии".to_string());
    }
    if trimmed.starts_with("Invalid base64 ciphertext") {
        return Some("Повреждённые зашифрованные данные в резервной копии".to_string());
    }
    if trimmed.starts_with("Decrypted backup is not valid UTF-8") {
        return Some("Расшифрованная резервная копия содержит некорректные данные UTF-8".to_string());
    }
    if let Some(reason) = trimmed.strip_prefix("Subscription blocked by security policy:") {
        let localized = localize_core_error(reason.trim(), "ru");
        return Some(format!(
            "Подписка заблокирована политикой безопасности: {localized}"
        ));
    }
    if let Some(host) = trimmed.strip_prefix("Blocked subscription host:") {
        return Some(format!(
            "Хост подписки заблокирован политикой безопасности: {}",
            host.trim()
        ));
    }
    if let Some(code) = trimmed
        .strip_prefix("HTTP ")
        .and_then(|s| s.strip_suffix(" while downloading subscription"))
    {
        return Some(format!("Ошибка HTTP {} при загрузке подписки", code.trim()));
    }
    if trimmed.starts_with("TUN bridge (libhev-socks5-tunnel.so) failed to start") {
        return Some("Не удалось запустить TUN-мост (libhev-socks5-tunnel.so). Переключитесь в режим Прокси в Настройках или переустановите приложение.".to_string());
    }
    if trimmed.starts_with("Failed to enter foreground service state") {
        return Some("Не удалось запустить фоновый сервис VPN".to_string());
    }
    if trimmed.starts_with("VPN core exited unexpectedly (code ")
        || trimmed.starts_with("Mihomo core exited unexpectedly (code ")
    {
        if let Some(code) = trimmed
            .split_once("(code ")
            .map(|(_, rest)| rest.split(')').next().unwrap_or("").trim())
        {
            return Some(format!(
                "Ядро VPN неожиданно завершило работу (код {code})"
            ));
        }
    }
    if trimmed.starts_with("VPN core exited during startup")
        || trimmed.starts_with("Mihomo core exited during startup")
    {
        return Some(
            "Ядро VPN завершило работу при запуске. Подробности смотрите в Логах.".to_string(),
        );
    }
    if trimmed.starts_with("VPN core executable (libmihomo.so) not found")
        || trimmed.starts_with("Mihomo executable (libmihomo.so) not found")
    {
        return Some(
            "Исполняемый файл ядра VPN (libmihomo.so) не найден или недоступен для запуска"
                .to_string(),
        );
    }
    if trimmed.starts_with("Failed to build VPN configuration from profile YAML")
        || trimmed.starts_with("Failed to build Mihomo configuration from profile YAML")
    {
        return Some("Не удалось собрать конфигурацию VPN из YAML профиля. Проверьте синтаксис профиля и пользовательские правила.".to_string());
    }
    if let Some(host) = trimmed.strip_prefix("Blocked update redirect to untrusted host:") {
        return Some(format!(
            "Заблокирован редирект обновления на недоверенный хост: {}",
            host.trim()
        ));
    }
    if let Some(host) = trimmed.strip_prefix("Blocked host:") {
        return Some(format!(
            "Хост заблокирован политикой безопасности: {}",
            host.trim()
        ));
    }
    if let Some(host) = trimmed.strip_prefix("Blocked resolved address for ") {
        return Some(format!(
            "IP-адрес хоста {} заблокирован политикой безопасности",
            host.trim()
        ));
    }
    if let Some(host) = trimmed.strip_prefix("Empty DNS response for ") {
        return Some(format!("Пустой ответ DNS для {}", host.trim()));
    }
    if trimmed.starts_with("Response exceeds ")
        && (trimmed.ends_with(" byte limit") || trimmed.ends_with(" MiB limit"))
    {
        return Some("Размер ответа превышает допустимый лимит".to_string());
    }
    if trimmed.starts_with("Downloaded geodata file is too small")
        || trimmed.starts_with("Downloaded file is unexpectedly small")
    {
        return Some("Загруженный файл геоданных слишком мал или повреждён".to_string());
    }
    if trimmed.starts_with("Downloaded file exceeds ") && trimmed.ends_with(" MiB limit") {
        return Some("Загруженный файл превышает допустимый лимит размера".to_string());
    }
    if let Some(name) = trimmed.strip_prefix("Failed to create temporary file for ") {
        return Some(format!(
            "Не удалось создать временный файл для {}",
            name.trim()
        ));
    }
    if let Some(name) = trimmed.strip_prefix("Failed to save ") {
        return Some(format!("Не удалось сохранить {}", name.trim()));
    }
    if let Some(name) = trimmed.strip_prefix("Failed to atomically replace ") {
        return Some(format!("Не удалось сохранить файл {}", name.trim()));
    }
    if trimmed
        .strip_prefix("HTTP ")
        .is_some_and(|code| code.len() == 3 && code.bytes().all(|b| b.is_ascii_digit()))
    {
        return Some(format!("Ошибка {trimmed}"));
    }
    None
}

