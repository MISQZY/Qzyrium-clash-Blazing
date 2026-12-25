use crate::i18n::I18n;

/// Returns true when a raw error string indicates missing Administrator/elevation privileges.
pub fn is_admin_required_error(raw: &str) -> bool {
    qzyrium_core::error_i18n::is_admin_required_error(raw)
}

/// Translate known backend, validation, and desktop-hook error messages into the active locale.
/// Already-localized strings or unknown technical messages pass through unchanged.
pub fn localize_error_message(raw: &str, i18n: &I18n) -> String {
    qzyrium_core::error_i18n::localize_with(raw, |ns, key, args| {
        if args.is_empty() {
            i18n.t(ns, key)
        } else {
            i18n.t_args(ns, key, args)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localizes_autostart_and_core_errors_in_russian() {
        let ru = I18n::new("ru");
        assert_eq!(
            localize_error_message(
                "Administrator privileges are required to register an elevated startup task",
                &ru
            ),
            "Для регистрации автозапуска с правами администратора требуются права администратора."
        );
        assert_eq!(
            localize_error_message(
                "Failed to create elevated startup task: ОШИБКА: Отказано в доступе.",
                &ru
            ),
            "Не удалось создать задачу автозапуска с правами администратора: ОШИБКА: Отказано в доступе."
        );
        assert_eq!(
            localize_error_message(
                "Configured port is already in use by another application: bind: 7890",
                &ru
            ),
            "Указанный порт уже используется другим приложением: bind: 7890"
        );
        assert_eq!(
            localize_error_message("Payload is required", &ru),
            "Укажите значение правила."
        );
        assert_eq!(
            localize_error_message("Expected integer or range (0-65535)", &ru),
            "Ожидается число или диапазон (0-65535)."
        );
        assert_eq!(
            localize_error_message("Invalid expected HTTP status code 'abc' for Google", &ru),
            "Некорректный ожидаемый HTTP-код «abc» для сервиса Google."
        );
        // Already localized Russian toast passes through untouched
        assert_eq!(
            localize_error_message("Изменения сохранены.", &ru),
            "Изменения сохранены."
        );
    }
}
