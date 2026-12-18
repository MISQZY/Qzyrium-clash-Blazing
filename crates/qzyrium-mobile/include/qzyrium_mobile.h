#ifndef QZYRIUM_MOBILE_H
#define QZYRIUM_MOBILE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

char *qzyrium_convert_subscription(const char *raw);
char *qzyrium_build_config(const char *profile_yaml, uint16_t mixed_port, uint16_t controller_port);
char *qzyrium_build_config_with_settings(
    const char *profile_yaml,
    const char *settings_json,
    const char *custom_rules_json
);
char *qzyrium_build_config_with_settings_result(
    const char *profile_yaml,
    const char *settings_json,
    const char *custom_rules_json
);
char *qzyrium_parse_offline_proxies(
    const char *profile_yaml,
    const char *run_dir,
    const char *selected_json
);
char *qzyrium_parse_clash_deep_link(const char *uri);
char *qzyrium_validate_rule(const char *rule_type, const char *payload);
char *qzyrium_resolve_effective_rules(
    const char *base_rules_json,
    const char *custom_rules_json
);
char *qzyrium_resolve_effective_rules_checked(
    const char *base_rules_json,
    const char *custom_rules_json
);
char *qzyrium_parse_base_rules_from_yaml(const char *profile_yaml);
char *qzyrium_merge_rule_overrides(
    const char *base_rules_json,
    const char *custom_rules_json
);
char *qzyrium_to_custom_rules(const char *visual_rules_json);
char *qzyrium_serialize_rules_to_yaml(const char *visual_rules_json);
char *qzyrium_parse_yaml_to_visual_rules(
    const char *yaml_text,
    const char *base_rules_json
);
char *qzyrium_collect_proxy_groups_from_yaml(const char *profile_yaml);
char *qzyrium_core_version(void);
char *qzyrium_check_app_update(const char *target, const char *current_version);
void qzyrium_free_string(char *s);

#ifdef __cplusplus
}
#endif

#endif /* QZYRIUM_MOBILE_H */
