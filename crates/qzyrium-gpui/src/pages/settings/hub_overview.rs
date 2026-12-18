use super::{SettingsPageView, update_icon};
use crate::components::tour::{MascotPose, render_tour_mascot};
use crate::components::{lucide_icon, tour_target_probe};
use crate::i18n::ActiveI18n;
use crate::state::{NavTab, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, img, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use serde_json::Value;

impl SettingsPageView {
    // 4. SettingsOverview: Full-width horizontal Tour Mascot Card
    pub(super) fn render_tour_mascot_card(
        &self,
        tour_open: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let st_tour = self.state.clone();

        div()
            .flex_shrink_0()
            .relative()
            .w_full()
            .p(px(16.0))
            .rounded(px(12.0))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(14.0))
            .child(tour_target_probe("restart-tour", tour_open))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .child(render_tour_mascot(
                        &p,
                        MascotPose::Smirk,
                        &cx.t("app", "tourMascotName"),
                        68.0,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("app", "tourSettingsTitle")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(cx.t("app", "tourSettingsDescription")),
                            ),
                    ),
            )
            .child(
                div()
                    .id("overview-restart-tour")
                    .flex_shrink_0()
                    .h(px(32.0))
                    .px(px(12.0))
                    .rounded(px(8.0))
                    .bg(p.card.opacity(0.88))
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .items_center()
                    .text_xs()
                    .font_medium()
                    .text_color(p.foreground)
                    .cursor_pointer()
                    .hover(move |st| st.bg(p.muted))
                    .on_click(move |_, _, cx| {
                        st_tour.update(cx, |s, cx| {
                            s.set_tab(NavTab::Dashboard, cx);
                            s.tour_step = 0;
                            s.tour_open = true;
                            cx.notify();
                        });
                    })
                    .child(cx.t("app", "tourRestart")),
            )
    }

    // 50/50 2-Column App Version & Mihomo Core Version Grid (matching Electron)
    pub(super) fn render_version_cards(
        &self,
        settings: &Value,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let (core_ver, app_checking, app_downloading, app_dl_progress, app_upd_ver, app_ver) = {
            let s = self.state.read(cx);
            (
                s.core_version.clone(),
                s.app_checking_update,
                s.app_downloading_update,
                s.app_update_progress,
                s.app_update_version.clone(),
                s.services.app_version.clone(),
            )
        };
        let core_channel = settings["kernel"]["channel"]
            .as_str()
            .unwrap_or("stable")
            .to_string();
        let st_wnew = self.state.clone();
        let st_upd_app = self.state.clone();
        let st_core_nav = self.state.clone();

        div()
            .flex_shrink_0()
            .w_full()
            .flex()
            .flex_row()
            .gap(px(12.0))
            // App Version Card (28px brand/druse.png + inline 26x26 sparkles + outline Check for updates on right — exact SettingsOverview.tsx)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .p(px(16.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .min_w(px(0.0))
                                    .child(img("brand/druse.png").size(px(20.0)).flex_shrink_0())
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .font_semibold()
                                            .text_color(p.foreground)
                                            .truncate()
                                            .child(cx.t("networksettings", "appVersionTitle")),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(p.primary.opacity(0.14))
                                    .text_size(px(10.0))
                                    .font_medium()
                                    .text_color(p.primary)
                                    .child("Blaze"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family("Consolas")
                                    .text_color(p.muted_foreground)
                                    .child(format!("v{app_ver}")),
                            )
                            .child(
                                div()
                                    .id("overview-whats-new")
                                    .size(px(26.0))
                                    .rounded(px(6.0))
                                    .bg(p.card.opacity(0.88))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        st_wnew.update(cx, |s, cx| s.open_whats_new(cx));
                                    })
                                    .child(lucide_icon("sparkles", px(13.0), p.primary)),
                            ),
                    )
                    .when_some(app_upd_ver, |c, v| {
                        let st_dl = self.state.clone();
                        c.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.success)
                                        .child(cx.t_args("networksettings", "updateAvailable", &[("version", &v)])),
                                )
                                .child(
                                    div()
                                        .id("overview-dl-app-upd")
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(5.0))
                                        .bg(p.primary)
                                        .text_size(px(11.0))
                                        .font_medium()
                                        .text_color(p.primary_foreground)
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            st_dl.update(cx, |s, cx| s.download_and_launch_app_update(cx));
                                        })
                                        .child(if app_downloading {
                                            match app_dl_progress {
                                                Some(pct) => format!("{} {}%", cx.t("networksettings", "updateDownloading"), pct),
                                                None => cx.t("networksettings", "updateDownloading"),
                                            }
                                        } else {
                                            cx.t("networksettings", "downloadUpdate")
                                        }),
                                ),
                        )
                    })
                    .child(
                        div()
                            .id("overview-check-upd")
                            .mt_auto()
                            .flex_shrink_0()
                            .h(px(30.0))
                            .px(px(10.0))
                            .rounded(px(7.0))
                            .bg(p.card.opacity(0.88))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(6.0))
                            .text_xs()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.muted))
                            .on_click(move |_, _, cx| {
                                st_upd_app.update(cx, |s, cx| s.check_for_app_updates(true, cx));
                            })
                            .child(update_icon("app-update-spin", app_checking, &p))
                            .child(if app_checking {
                                cx.t("networksettings", "checkingForUpdates")
                            } else {
                                cx.t("networksettings", "checkForUpdates")
                            }),
                    ),
            )
            // Mihomo Core Version Card
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .p(px(16.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("networksettings", "mihomoCoreVersion")),
                            )
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(p.muted)
                                    .text_size(px(10.0))
                                    .text_color(p.muted_foreground)
                                    .child(core_channel),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_family("Consolas")
                            .text_color(p.muted_foreground)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(if core_ver.is_empty() {
                                cx.t("profiles", "notProvided")
                            } else {
                                core_ver
                            }),
                    )
                    .child(
                        div()
                            .id("overview-open-core")
                            .mt_auto()
                            .flex_shrink_0()
                            .h(px(30.0))
                            .px(px(10.0))
                            .rounded(px(7.0))
                            .bg(p.card.opacity(0.88))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.muted))
                            .on_click(move |_, _, cx| {
                                st_core_nav.update(cx, |s, cx| s.set_tab(NavTab::Mihomo, cx));
                            })
                            .child(cx.t("networksettings", "coreSettings")),
                    ),
            )
    }

    // Unified Maintenance Card: 4-Column Equal Folder Grid + Backup/Restore + Diagnostics
    pub(super) fn render_maintenance_card(
        &self,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let data_dir = self.state.read(cx).services.data_dir.clone();
        let st_exp_bak = self.state.clone();
        let st_imp_bak = self.state.clone();
        let st_diag = self.state.clone();

        div()
            .flex_shrink_0()
            .p(px(16.0))
            .rounded(px(12.0))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .text_sm()
                    .font_semibold()
                    .text_color(p.foreground)
                    .child(cx.t("networksettings", "applicationFiles")),
            )
            .child({
                let render_dir_btn = |key: &'static str, path: std::path::PathBuf, cx: &mut Context<Self>| {
                    let st_open = self.state.clone();
                    let p_h = p.clone();
                    div()
                        .id(SharedString::from(format!("open-dir-{}", key)))
                        .flex_1()
                        .min_w(px(0.0))
                        .h(px(32.0))
                        .px(px(10.0))
                        .rounded(px(8.0))
                        .bg(p.card.opacity(0.88))
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.0))
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .cursor_pointer()
                        .hover(move |st| st.bg(p_h.muted).text_color(p_h.foreground))
                        .on_click(move |_, _, cx| {
                            let _ = std::fs::create_dir_all(&path);
                            if let Err(e) = st_open.read(cx).services.hooks.open_path(path.clone()) {
                                st_open.update(cx, |s, cx| s.push_toast(e.to_string(), ToastKind::Error, cx));
                            }
                        })
                        .child(lucide_icon("folder-open", px(13.0), p.muted_foreground))
                        .child(div().truncate().child(cx.t("networksettings", key)))
                };
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .gap(px(8.0))
                            .child(render_dir_btn("dataFolder", data_dir.clone(), cx))
                            .child(render_dir_btn("profilesFolder", data_dir.join("profiles"), cx)),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .gap(px(8.0))
                            .child(render_dir_btn("appLogsFolder", data_dir.join("logs").join("app"), cx))
                            .child(render_dir_btn("connectionLogsFolder", data_dir.join("logs").join("connections"), cx)),
                    )
            })
            .child(
                div()
                    .pt(px(2.0))
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("btn-export-backup")
                            .flex_1()
                            .min_w(px(185.0))
                            .h(px(32.0))
                            .px(px(12.0))
                            .rounded(px(8.0))
                            .bg(p.card.opacity(0.88))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(6.0))
                            .text_xs()
                            .font_medium()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.muted))
                            .on_click(move |_, _, cx| {
                                st_exp_bak.update(cx, |s, cx| s.export_backup(cx));
                            })
                            .child(lucide_icon("download", px(13.0), p.muted_foreground))
                            .child(div().truncate().child(cx.t("networksettings", "exportBackup"))),
                    )
                    .child(
                        div()
                            .id("btn-import-backup")
                            .flex_1()
                            .min_w(px(185.0))
                            .h(px(32.0))
                            .px(px(12.0))
                            .rounded(px(8.0))
                            .bg(p.card.opacity(0.88))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(6.0))
                            .text_xs()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.muted))
                            .on_click(move |_, _, cx| {
                                st_imp_bak.update(cx, |s, cx| s.import_backup(appearance, cx));
                            })
                            .child(lucide_icon("upload", px(13.0), p.muted_foreground))
                            .child(div().truncate().child(cx.t("networksettings", "importBackup"))),
                    )
                    .child(
                        div()
                            .id("btn-export-diag")
                            .flex_1()
                            .min_w(px(185.0))
                            .h(px(32.0))
                            .px(px(12.0))
                            .rounded(px(8.0))
                            .bg(p.card.opacity(0.88))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(6.0))
                            .text_xs()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.muted))
                            .on_click(move |_, _, cx| {
                                st_diag.update(cx, |s, cx| s.export_diagnostics(cx));
                            })
                            .child(lucide_icon("bug", px(13.0), p.muted_foreground))
                            .child(div().truncate().child(cx.t("networksettings", "exportDiagnostics"))),
                    ),
            )
    }
}
