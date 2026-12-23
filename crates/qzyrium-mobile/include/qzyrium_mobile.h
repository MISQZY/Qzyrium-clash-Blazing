#ifndef QZYRIUM_MOBILE_H
#define QZYRIUM_MOBILE_H

#include <stdbool.h>
#include <stddef.h>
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
char *qzyrium_validate_custom_theme(const char *raw_json);
char *qzyrium_sample_theme_template(void);
char *qzyrium_parse_subscription_metadata(
    const char *headers_json,
    const char *yaml_content
);
char *qzyrium_service_check_presets(void);
char *qzyrium_classify_service_check(
    const char *target_json,
    uint16_t status_code,
    const char *body,
    const char *final_url,
    const char *region_hint
);
char *qzyrium_resolve_globe_locations(
    const char *profile_yaml,
    const char *run_dir,
    const char *groups_json,
    const char *nodes_json,
    const char *connections_json,
    const char *origin_json,
    const char *fallback_country,
    const char *mode,
    bool core_running
);
char *qzyrium_parse_mihomo_log_line(const char *raw);
char *qzyrium_core_version(void);
char *qzyrium_check_app_update(const char *target, const char *current_version);
char *qzyrium_check_app_update_ex(
    const char *target,
    const char *current_version,
    const char *preferred_abis_csv,
    const char *fallback_proxy
);
char *qzyrium_encrypt_backup_json(const char *plaintext_json, const char *password);
char *qzyrium_decrypt_backup_json(const char *raw_json, const char *password);
char *qzyrium_validate_external_url(const char *url, bool allow_http);
bool qzyrium_is_blocked_ip(const char *ip);
char *qzyrium_download_geo_file(
    const char *file_name,
    const char *dest_dir,
    const char *mirror_prefix,
    const char *fallback_proxy
);
char *qzyrium_normalize_mobile_backup_json(const char *raw_json);
char *qzyrium_run_service_checks(
    uint16_t mixed_port,
    const char *node_name,
    const char *targets_json
);
char *qzyrium_localize_core_error(const char *raw, const char *locale);
char *qzyrium_resolve_theme_palette(
    const char *preference,
    bool is_system_dark,
    const char *custom_pack_json
);
char *qzyrium_fetch_direct_origin(void);
char *qzyrium_fetch_subscription(
    const char *url,
    const char *user_agent,
    const char *hwid_salt,
    const char *proxy_url
);
char *qzyrium_convert_subscription_with_options(
    const char *input,
    bool include_auto_group,
    uint64_t auto_interval_secs,
    size_t auto_max_candidates
);
char *qzyrium_fetch_subscription_with_options(
    const char *url,
    const char *user_agent,
    const char *hwid_salt,
    const char *proxy_url,
    bool include_auto_group,
    uint64_t auto_interval_secs,
    size_t auto_max_candidates
);
char *qzyrium_fetch_profile_logo(const char *url, const char *cache_dir);
char *qzyrium_download_and_sanitize_background(
    const char *url,
    const char *cache_dir,
    const char *fallback_proxy
);
char *qzyrium_sanitize_settings_json(const char *raw_json);
void qzyrium_free_string(char *s);

#ifdef __cplusplus
}
#endif

#endif /* QZYRIUM_MOBILE_H */
