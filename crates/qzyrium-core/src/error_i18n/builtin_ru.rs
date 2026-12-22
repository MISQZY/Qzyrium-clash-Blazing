use super::interpolate_args;

pub(super) fn ru_builtin_template(ns: &str, key: &str) -> Option<&'static str> {
    match (ns, key) {
        // --- app.json ---
        ("app", "coreStartupFailed") => Some("Не удалось запустить ядро"),
        ("app", "errAutoStartAdminRequired") => Some(
            "Для регистрации автозапуска с правами администратора требуются права администратора.",
        ),
        ("app", "errAutoStartRemoveAdminRequired") => Some(
            "Для удаления существующей задачи автозапуска требуются права администратора.",
        ),
        ("app", "errAutoStartTaskFailed") => {
            Some("Не удалось создать задачу автозапуска с правами администратора: {detail}")
        }
        ("app", "errHomeNotSet") => Some("Переменная окружения HOME не задана."),
        ("app", "errTunRequiresAdmin") => {
            Some("Для работы режима TUN требуются права администратора.")
        }
        ("app", "errTunServiceOrAdminRequired") => Some(
            "Для режима TUN требуется служба Qzyrium TUN Service или права администратора Windows.",
        ),
        ("app", "errTunInitFailed") => Some("Не удалось инициализировать сетевой интерфейс TUN."),
        ("app", "errPortInUse") => Some("Указанный порт уже используется другим приложением."),
        ("app", "errConfigValidationFailed") => Some("Ошибка проверки конфигурации ядра."),
        ("app", "errCoreBinaryNotFound") => Some("Исполняемый файл ядра не найден: {path}"),
        ("app", "errCoreNotRunning") => Some("Ядро VPN не запущено."),
        ("app", "errCoreExitedDuringStartup") => {
            Some("Процесс ядра неожиданно завершился во время запуска.")
        }
        ("app", "errCoreControllerTimeout") => {
            Some("Превышено время ожидания запуска API контроллера ядра.")
        }
        ("app", "errAppShuttingDown") => Some("Приложение завершает работу."),
        ("app", "errInvalidCoreVersion") => Some("Некорректный или неподдерживаемый файл ядра."),
        ("app", "errCoreInstallUnavailable") => Some("Установка ядра недоступна."),
        ("app", "errInvalidPacScript") => {
            Some("Пользовательский PAC-скрипт должен определять функцию FindProxyForURL(url, host).")
        }
        ("app", "errTunServiceInstallAdmin") => {
            Some("Для установки службы Qzyrium TUN Service требуются права администратора.")
        }
        ("app", "errTunServiceNoResponse") => {
            Some("Служба Qzyrium TUN Service установлена, но не отвечает по каналу IPC.")
        }
        ("app", "errTunServiceStartFailed") => {
            Some("Служба Qzyrium TUN Service установлена, но не удалось её запустить: {detail}")
        }
        ("app", "errTunServiceInstallTimeout") => {
            Some("Превышено время ожидания установщика службы Qzyrium TUN Service.")
        }
        ("app", "errTunServiceSetupFailed") => {
            Some("Ошибка установки службы Qzyrium TUN Service (код выхода {code}).")
        }
        ("app", "errAdminRestartWindowsOnly") => {
            Some("Перезапуск от имени администратора поддерживается только в Windows.")
        }
        ("app", "errUacNoProcess") => {
            Some("Windows не вернула дескриптор запущенного процесса с правами администратора.")
        }
        ("app", "errPathNotFound") => Some("Путь не существует: {path}"),
        ("app", "errUpdaterHttpsOnly") => {
            Some("Загрузка установщика приложения разрешена только по HTTPS.")
        }
        ("app", "errUpdaterUntrustedHost") => {
            Some("Недоверенный источник установщика приложения: {host}")
        }

        // --- rules.json ---
        ("rules", "errPayloadRequired") => Some("Укажите значение правила."),
        ("rules", "errPayloadControlChars") => {
            Some("Значение правила не может содержать переносы строк или управляющие символы.")
        }
        ("rules", "errExpectedIpOrCidrSuffix") => {
            Some("Ожидается корректный IP-адрес или CIDR-суффикс (например, 8.8.8.8/24).")
        }
        ("rules", "errExpectedCidr") => Some("Ожидается CIDR-нотация (например, 192.168.1.0/24)."),
        ("rules", "errInvalidCidrPrefix") => Some("Некорректная длина префикса CIDR."),
        ("rules", "errExpectedIpv6Cidr") => {
            Some("Ожидается IPv6 CIDR (например, 2620:0:2d0:200::7/32).")
        }
        ("rules", "errExpectedValidCidr") => {
            Some("Ожидается корректный IPv4/IPv6 CIDR (например, 192.168.1.0/24).")
        }
        ("rules", "errExpectedAsn") => Some("Ожидается числовой ASN (например, 13335)."),
        ("rules", "errExpectedNetwork") => Some("Ожидается «tcp» или «udp»."),
        ("rules", "errExpectedCountryCode") => Some("Ожидается код страны (например, RU, US, CN)."),
        ("rules", "errLogicalParens") => Some(
            "Логические правила должны быть в скобках, например ((DOMAIN,example.com),(NETWORK,UDP)).",
        ),
        ("rules", "errLogicalEmpty") => {
            Some("Логическое правило должно содержать хотя бы одно условие.")
        }
        ("rules", "errLogicalNotCount") => Some("Правило NOT должно содержать ровно 1 условие."),
        ("rules", "errLogicalMinCount") => {
            Some("Правило {ruleType} должно содержать не менее 2 условий.")
        }
        ("rules", "errInvalidHostname") => Some(
            "Введите домен без протокола, слэшей, запятых и пробелов (например, example.com).",
        ),
        ("rules", "errInvalidDomainKeyword") => {
            Some("Ключевое слово домена не может содержать пробелы или запятые.")
        }
        ("rules", "errRegexComma") => Some("Регулярное выражение не может содержать запятые."),
        ("rules", "errInvalidRegex") => Some("Некорректное регулярное выражение: {detail}"),
        ("rules", "errPayloadComma") => Some("Значение правила не может содержать запятые."),
        ("rules", "errExpectedRange") => Some("Ожидается число или диапазон ({range})."),
        ("rules", "errInvalidRangeStart") => Some("Некорректное начало диапазона: {value}"),
        ("rules", "errInvalidRangeEnd") => Some("Некорректный конец диапазона: {value}"),
        ("rules", "errRangeOutOfBounds") => Some("Диапазон должен быть в пределах {range}."),
        ("rules", "errInvalidNumber") => Some("Некорректное число: {value}"),
        ("rules", "errValueOutOfBounds") => Some("Значение должно быть в пределах {range}."),
        ("rules", "errInvalidYaml") => Some("Некорректный YAML: {detail}"),
        ("rules", "errYamlMissingRules") => Some("YAML должен содержать список «rules:»."),
        ("rules", "errProxyRequired") => Some("Укажите целевую группу или узел."),
        ("rules", "errProxyInvalidChars") => {
            Some("Имя цели не может содержать запятые или управляющие символы.")
        }
        ("rules", "errUnsupportedRuleType") => Some("Неподдерживаемый тип правила: {ruleType}"),
        ("rules", "errLogicalClauseFormat") => {
            Some("Условие логического правила должно иметь вид (ТИП,ЗНАЧЕНИЕ).")
        }
        ("rules", "errLogicalNestingTooDeep") => {
            Some("Слишком глубокая вложенность логического правила.")
        }
        ("rules", "errUnsupportedRuleParam") => Some("Неподдерживаемый параметр правила: {param}"),

        // --- profiles.json ---
        ("profiles", "errProfileNotFound") => Some("Профиль не найден."),
        ("profiles", "errOnlyRemoteUpdatable") => {
            Some("Обновлять по ссылке можно только удалённые профили.")
        }
        ("profiles", "errProfileAlreadyUpdating") => Some("Этот профиль уже обновляется."),
        ("profiles", "errSubscriptionChanged") => Some("Подписка изменилась во время обновления."),
        ("profiles", "errProxyPortUnavailable") => {
            Some("Запрошено обновление через прокси, но локальный порт прокси недоступен.")
        }
        ("profiles", "errTooManyRedirects") => {
            Some("Слишком много перенаправлений при загрузке подписки.")
        }
        ("profiles", "errInsecureRedirect") => {
            Some("Отклонено небезопасное перенаправление с HTTPS на HTTP.")
        }
        ("profiles", "errSubscriptionTooLarge") => {
            Some("Размер ответа подписки превышает лимит 15 МБ.")
        }
        ("profiles", "errUrlMissingHost") => Some("В URL отсутствует имя хоста."),
        ("profiles", "errUrlLocalhostBlocked") => Some("Ссылки на localhost заблокированы."),
        ("profiles", "errUrlPrivateIpBlocked") => {
            Some("Ссылки на локальные и приватные IP-адреса заблокированы.")
        }
        ("profiles", "errNoSupportedConfig") => {
            Some("Не найдено поддерживаемых прокси-ссылок или конфигурации Clash.")
        }
        ("profiles", "errInvalidProfileYaml") => {
            Some("YAML профиля должен быть непустым словарём.")
        }
        ("profiles", "errDuplicateProfileId") => Some("Дублирующийся идентификатор профиля."),
        ("profiles", "errEmptyUrl") => Some("URL не может быть пустым."),

        // --- networksettings.json ---
        ("networksettings", "noInstallerForPlatform") => {
            Some("Для этой платформы не найден установочный файл версии v{version}.")
        }
        ("networksettings", "settingsRollbackError") => {
            Some("{error}. Ошибка отката настроек: {rollback}")
        }
        ("networksettings", "routingRollbackError") => {
            Some("{error}. Ошибка отката маршрутизации: {rollback}")
        }
        ("networksettings", "profileRollbackError") => {
            Some("{error}. Ошибка отката профиля: {rollback}")
        }
        ("networksettings", "coreRollbackError") => Some("{error}. Ошибка отката ядра: {rollback}"),
        ("networksettings", "errTooManyServiceTargets") => {
            Some("Слишком много сервисов для проверки (максимум {max}).")
        }
        ("networksettings", "errInvalidServiceId") => {
            Some("Некорректный или дублирующийся идентификатор сервиса: {id}")
        }
        ("networksettings", "errInvalidServiceName") => {
            Some("Название сервиса должно содержать от 1 до 80 символов.")
        }
        ("networksettings", "errServiceUrlTooLong") => {
            Some("URL сервиса слишком длинный (максимум 2048 символов): {name}")
        }
        ("networksettings", "errServiceUrlHttps") => {
            Some("URL сервиса должен использовать HTTPS без учётных данных и фрагментов: {url}")
        }
        ("networksettings", "errDuplicateServiceUrl") => {
            Some("Такой URL сервиса уже добавлен: {url}")
        }
        ("networksettings", "errInvalidServiceKind") => {
            Some("Некорректный тип проверки «{kind}» для сервиса {name}.")
        }
        ("networksettings", "errInvalidServiceStatus") => {
            Some("Некорректный ожидаемый HTTP-код «{code}» для сервиса {name}.")
        }
        ("networksettings", "errBackupTooLarge") => {
            Some("Файл резервной копии превышает лимит 100 МБ.")
        }
        ("networksettings", "errBackupNoActiveProfile") => {
            Some("Невозможно создать резервную копию без активного профиля.")
        }
        ("networksettings", "errBackupUnsupportedFormat") => {
            Some("Неподдерживаемый формат или версия резервной копии.")
        }
        ("networksettings", "errBackupMissingActiveProfile") => {
            Some("В резервной копии отсутствует активный профиль.")
        }
        ("networksettings", "errBackupPasswordRequired") => {
            Some("Эта резервная копия зашифрована. Введите пароль выше перед восстановлением.")
        }
        ("networksettings", "errBackupWrongPassword") => {
            Some("Неверный пароль резервной копии или файл повреждён.")
        }
        ("networksettings", "errBackupUnsupportedEncryptedFormat") => {
            Some("Неподдерживаемый формат или версия зашифрованной резервной копии.")
        }
        ("networksettings", "errBackupUnsupportedCipher") => {
            Some("Неподдерживаемый алгоритм шифрования или KDF в резервной копии.")
        }
        ("networksettings", "errBackupInvalidIterations") => {
            Some("Некорректное число итераций PBKDF2 в зашифрованной резервной копии.")
        }
        ("networksettings", "errBackupInvalidSalt") => {
            Some("Некорректная длина соли в зашифрованной резервной копии.")
        }
        ("networksettings", "errBackupInvalidNonce") => {
            Some("Некорректная длина nonce в зашифрованной резервной копии.")
        }
        ("networksettings", "errThemeDuplicateId") => {
            Some("Резервная копия содержит дублирующийся идентификатор темы.")
        }
        ("networksettings", "errThemeTooLarge") => Some("Файл темы превышает лимит 256 КБ."),
        ("networksettings", "errThemeInvalidName") => {
            Some("Название темы должно содержать от 1 до 80 символов.")
        }
        ("networksettings", "errThemeIdConflict") => {
            Some("Идентификатор темы конфликтует со встроенной темой.")
        }
        ("networksettings", "errThemeInvalidBase") => {
            Some("Базовая тема должна быть «dark» или «light».")
        }
        ("networksettings", "errThemeInvalidTokens") => {
            Some("Набор темы должен содержать от 1 до 200 цветовых токенов.")
        }
        ("networksettings", "errLocalizationTooLarge") => {
            Some("Файл локализации превышает лимит 2 МБ.")
        }
        ("networksettings", "errLocalizationInvalidName") => {
            Some("Название локализации должно содержать от 1 до 80 символов.")
        }
        ("networksettings", "errLocalizationInvalidBase") => {
            Some("Базовый язык должен быть «en» или «ru».")
        }
        ("networksettings", "errLocalizationInvalidLocale") => {
            Some("Код локали должен содержать от 1 до 32 символов.")
        }
        ("networksettings", "errBackgroundTooLarge") => {
            Some("Изображение фона превышает лимит 10 МБ.")
        }
        ("networksettings", "errBackgroundUnsupportedFormat") => Some(
            "Неподдерживаемый формат изображения фона (поддерживаются только PNG, JPEG и WebP).",
        ),
        ("networksettings", "errBackgroundNotFile") => {
            Some("Выбранный путь фона не является обычным файлом.")
        }
        ("networksettings", "errMirrorHttps") => Some(
            "Зеркало загрузки ядра должно быть публичным https:// URL без учётных данных и параметров.",
        ),
        ("networksettings", "errCoreCustomRepo") => {
            Some("Некорректный GitHub-репозиторий ядра (ожидается формат owner/repo).")
        }
        ("networksettings", "errCoreCustomPrefix") => {
            Some("Некорректный префикс файла релиза ядра.")
        }
        ("networksettings", "errCoreCustomTag") => Some("Некорректный тег релиза ядра."),
        ("networksettings", "errCoreLocalChannel") => {
            Some("Локальный канал использует импортированный файл, а не релизы GitHub.")
        }
        ("networksettings", "errCoreInvalidBinary") => {
            Some("Выбранный файл не является совместимым исполняемым файлом ядра Mihomo.")
        }
        ("networksettings", "errCoreNotFile") => {
            Some("Выбранный путь к ядру не является обычным файлом.")
        }
        ("networksettings", "errCoreBinaryTooLarge") => {
            Some("Недопустимый размер бинарного файла ядра (максимум 200 МБ).")
        }
        ("networksettings", "coreChannelNotInstalled") => Some(
            "Ядро для этого источника ещё не установлено — нажмите «Проверить обновления» или «Импортировать»",
        ),
        ("networksettings", "errServiceExeMissing") => Some(
            "Служба Qzyrium TUN установлена, но файл qzyrium-service.exe не найден для синхронизации ядра.",
        ),
        ("networksettings", "errServiceDidNotStart") => {
            Some("Бинарник службы TUN обновлён, но служба не перешла в состояние RUNNING.")
        }
        ("networksettings", "errUacCancelled") => Some(
            "Запрос прав администратора (UAC) был отменён или не удалось запустить установщик службы TUN.",
        ),
        ("networksettings", "errDelayUrlScheme") => {
            Some("URL проверки задержки должен начинаться с http:// или https://.")
        }
        ("networksettings", "errControllerSecretLen") => {
            Some("Секрет контроллера должен содержать от 1 до 256 символов.")
        }
        ("networksettings", "errControllerSecretChars") => {
            Some("Секрет контроллера содержит недопустимые управляющие символы.")
        }
        ("networksettings", "errSysProxyHostInvalid") => {
            Some("Адрес системного прокси содержит недопустимые символы.")
        }
        _ => None,
    }
}

pub(super) fn translate_ru_builtin(
    ns: &'static str,
    key: &'static str,
    args: &[(&'static str, &str)],
) -> String {
    match ru_builtin_template(ns, key) {
        Some(tpl) if args.is_empty() => tpl.to_string(),
        Some(tpl) => interpolate_args(tpl, args),
        None => key.to_string(),
    }
}

