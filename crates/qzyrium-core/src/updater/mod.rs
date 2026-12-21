mod app;
mod core_binary;
mod geo;
mod http;
mod types;
mod whats_new;

pub use app::{
    check_app_update_isolated_with_options, check_app_update_with_options,
    check_app_update_with_proxy, download_app_installer_with_progress,
};
#[cfg(feature = "backup-zip")]
pub use core_binary::download_and_install_core_for_source_with_proxy;
pub use core_binary::{
    check_core_release_for_source_with_proxy, is_valid_asset_prefix, is_valid_github_repo,
    is_valid_release_tag, normalize_core_channel, resolve_core_source,
    resolve_core_source_from_settings, CoreSourceSpec, DEFAULT_MIHOMO_REPO, PRIZRAK_CORE_REPO,
};
pub use geo::{
    download_geo_file, download_geo_file_with_proxy, download_geo_file_with_proxy_detailed,
    GeoDownloadOutcome, DEFAULT_GEO_COUNTRY_URL, DEFAULT_GEO_GEOIP_URL, DEFAULT_GEO_GEOSITE_URL,
};
pub use http::{apply_mirror, try_apply_mirror};
pub use types::{AppReleaseTarget, AppUpdateStatus};
pub use whats_new::{fetch_whats_new_releases, fetch_whats_new_releases_since};

#[cfg(test)]
mod whats_new_tests {
    use super::app::{parse_atom_releases, parse_expanded_assets};
    use super::types::{
        parse_sha256sums_entry, select_latest_release_for_target, stable_release_for_target,
        AppReleaseTarget, GithubRelease,
    };
    use super::whats_new::commit_notes;

    fn make_release(tag: &str, draft: bool, prerelease: bool) -> GithubRelease {
        GithubRelease {
            tag_name: tag.into(),
            draft,
            prerelease,
            html_url: None,
            body: None,
            assets: Vec::new(),
        }
    }

    #[test]
    fn only_stable_published_tags_qualify_per_platform() {
        let mut r = make_release("v0.1.0", false, false);
        assert!(stable_release_for_target(&r, AppReleaseTarget::Desktop));
        assert!(!stable_release_for_target(&r, AppReleaseTarget::Android));
        r.draft = true;
        assert!(!stable_release_for_target(&r, AppReleaseTarget::Desktop));
        r.draft = false;
        r.prerelease = true;
        assert!(!stable_release_for_target(&r, AppReleaseTarget::Desktop));
        r.prerelease = false;

        for tag in [
            "v0.1.1-alpha",
            "desktop-v0.1.1-rc1",
            "nightly",
            "0.1",
            "v1.2.3.4",
            "android-v0.7.0",
            "ios-v0.1.0",
        ] {
            r.tag_name = tag.into();
            assert!(
                !stable_release_for_target(&r, AppReleaseTarget::Desktop),
                "unexpected desktop match for {tag}"
            );
        }

        for tag in ["desktop-v0.2.0", "v0.1.0"] {
            r.tag_name = tag.into();
            assert!(stable_release_for_target(&r, AppReleaseTarget::Desktop));
        }

        r.tag_name = "android-v0.7.0".into();
        assert!(stable_release_for_target(&r, AppReleaseTarget::Android));
        assert!(!stable_release_for_target(&r, AppReleaseTarget::Desktop));
        assert!(!stable_release_for_target(&r, AppReleaseTarget::Ios));

        r.tag_name = "ios-v1.0.0".into();
        assert!(stable_release_for_target(&r, AppReleaseTarget::Ios));
        assert!(!stable_release_for_target(&r, AppReleaseTarget::Android));
    }

    #[test]
    fn release_selection_isolates_platforms() {
        let releases = vec![
            make_release("android-v0.8.0", false, false),
            make_release("desktop-v0.2.0", false, false),
            make_release("v0.1.0", false, false),
            make_release("android-v0.7.0", false, false),
            make_release("desktop-v0.3.0-beta.1", false, true),
        ];

        let (desktop_rel, desktop_ver) =
            select_latest_release_for_target(&releases, AppReleaseTarget::Desktop).unwrap();
        assert_eq!(desktop_rel.tag_name, "desktop-v0.2.0");
        assert_eq!(desktop_ver, "0.2.0");

        let (android_rel, android_ver) =
            select_latest_release_for_target(&releases, AppReleaseTarget::Android).unwrap();
        assert_eq!(android_rel.tag_name, "android-v0.8.0");
        assert_eq!(android_ver, "0.8.0");

        assert!(select_latest_release_for_target(&releases, AppReleaseTarget::Ios).is_none());
    }

    #[test]
    fn subjects_match_classic_with_newest_first() {
        let messages = [
            "first\nbody",
            "Merge branch main",
            "chore(release): bump version to 1.2.3",
            "chore: bump to 1.2.4",
            "Release Qzyrium-clash Blazing 0.1.0",
            " ",
            " last\r\nnotes",
        ]
        .map(String::from);
        assert_eq!(commit_notes(messages.to_vec(), true), ["last", "first"]);
        assert_eq!(commit_notes(messages.to_vec(), false), ["first", "last"]);
    }

    #[test]
    fn atom_and_expanded_assets_fallback_parses_all_platforms() {
        let atom = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <entry>
    <link rel="alternate" type="text/html" href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases/tag/desktop-v0.3.0-beta.1"/>
  </entry>
  <entry>
    <link rel="alternate" type="text/html" href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases/tag/desktop-v0.2.1"/>
  </entry>
  <entry>
    <link rel="alternate" type="text/html" href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases/tag/android-v0.2.0"/>
  </entry>
  <entry>
    <link rel="alternate" type="text/html" href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases/tag/ios-v1.0.0"/>
  </entry>
  <entry>
    <link rel="alternate" type="text/html" href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases/tag/v0.1.0"/>
  </entry>
</feed>"#;
        let releases = parse_atom_releases(atom, "MISQZY/Qzyrium-clash-Blazing");
        let (d_rel, d_ver) =
            select_latest_release_for_target(&releases, AppReleaseTarget::Desktop).unwrap();
        assert_eq!(d_rel.tag_name, "desktop-v0.2.1");
        assert_eq!(d_ver, "0.2.1");
        let (a_rel, a_ver) =
            select_latest_release_for_target(&releases, AppReleaseTarget::Android).unwrap();
        assert_eq!(a_rel.tag_name, "android-v0.2.0");
        assert_eq!(a_ver, "0.2.0");
        let (i_rel, i_ver) =
            select_latest_release_for_target(&releases, AppReleaseTarget::Ios).unwrap();
        assert_eq!(i_rel.tag_name, "ios-v1.0.0");
        assert_eq!(i_ver, "1.0.0");

        let html = r#"
          <a href="/MISQZY/Qzyrium-clash-Blazing/releases/download/desktop-v0.2.1/Qzyrium-clash-Blazing_0.2.1_x64.exe">portable</a>
          <a href="/MISQZY/Qzyrium-clash-Blazing/releases/download/desktop-v0.2.1/Qzyrium-clash-Blazing_0.2.1_x64_setup.exe">setup</a>
          <a href="/MISQZY/Qzyrium-clash-Blazing/releases/download/desktop-v0.2.1/SHA256SUMS-windows">sums</a>
        "#;
        let assets =
            parse_expanded_assets(html, "MISQZY/Qzyrium-clash-Blazing", "desktop-v0.2.1");
        assert_eq!(assets.len(), 3);
        #[cfg(windows)]
        {
            let setup = AppReleaseTarget::Desktop
                .pick_installer_asset_with_options(&assets, false, &[])
                .unwrap();
            assert_eq!(
                setup["name"].as_str(),
                Some("Qzyrium-clash-Blazing_0.2.1_x64_setup.exe")
            );
            let portable = AppReleaseTarget::Desktop
                .pick_installer_asset_with_options(&assets, true, &[])
                .unwrap();
            assert_eq!(
                portable["name"].as_str(),
                Some("Qzyrium-clash-Blazing_0.2.1_x64.exe")
            );
        }

        let android_assets = vec![
            serde_json::json!({"name": "Qzyrium-clash-Blazing_0.2.0_android_arm64-v8a.apk"}),
            serde_json::json!({"name": "Qzyrium-clash-Blazing_0.2.0_android_universal.apk"}),
            serde_json::json!({"name": "Qzyrium-clash-Blazing_0.2.0_android_x86_64.apk"}),
        ];
        assert_eq!(
            AppReleaseTarget::Android
                .pick_installer_asset_with_options(&android_assets, false, &[])
                .unwrap()["name"],
            "Qzyrium-clash-Blazing_0.2.0_android_universal.apk"
        );
        assert_eq!(
            AppReleaseTarget::Android
                .pick_installer_asset_with_options(&android_assets, false, &["x86_64"])
                .unwrap()["name"],
            "Qzyrium-clash-Blazing_0.2.0_android_x86_64.apk"
        );
        let legacy_android_assets = vec![serde_json::json!(
            {"name": "Qzyrium-clash-0.1.0-android-tv-universal.apk"}
        )];
        assert_eq!(
            AppReleaseTarget::Android
                .pick_installer_asset_with_options(&legacy_android_assets, false, &[])
                .unwrap()["name"],
            "Qzyrium-clash-0.1.0-android-tv-universal.apk"
        );

        let sums = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  Qzyrium-clash-Blazing_0.2.1_x64_setup.exe\n";
        assert_eq!(
            parse_sha256sums_entry(sums, "Qzyrium-clash-Blazing_0.2.1_x64_setup.exe").as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
    }
}
