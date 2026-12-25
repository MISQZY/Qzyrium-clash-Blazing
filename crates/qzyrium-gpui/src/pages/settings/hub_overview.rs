use super::{format_core_channel_label, SettingsPageView};
use crate::components::form::settings_input;
use crate::components::toolbar::{outline_btn, toolbar_btn};
use crate::components::tour::{render_tour_mascot, MascotPose};
use crate::components::{
    app_tooltip, badge_pill, card_frame, lucide_icon, spinning_icon, stable_label, surface_card,
    tour_target_probe, BadgeTone,
};
use crate::i18n::ActiveI18n;
use crate::state::{normalized_core_channel, NavTab, ToastKind};
use crate::theme::{mix_hsla, ActiveQzyriumPalette};
use gpui::{
    div, img, prelude::FluentBuilder as _, px, Context, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled,
};
use gpui_component::StyledExt;

impl SettingsPageView {
    // 4. SettingsOverview: Full-width horizontal Tour Mascot Card
    pub(super) fn render_tour_mascot_card(
        &self,
        tour_open: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let st_tour = self.state.clone();

        surface_card(&p, 16.0, 14.0)
            .relative()
            .w_full()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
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
                toolbar_btn(
                    &p,
                    "overview-restart-tour",
                    None,
                    cx.t("app", "tourRestart"),
                )
                .font_medium()
                .text_color(p.foreground)
                .on_click(move |_, _, cx| {
                    st_tour.update(cx, |s, cx| {
                        s.set_tab(NavTab::Dashboard, cx);
                        s.tour_step = 0;
                        s.tour_open = true;
                        cx.notify();
                    });
                }),
            )
    }

    // 50/50 2-Column App Version & Mihomo Core Version Grid (matching Electron)
    pub(super) fn render_version_cards(
        &self,
        window_active: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let (
            core_ver,
            core_channel,
            app_checking,
            app_downloading,
            app_dl_progress,
            app_upd_ver,
            app_upd_ready,
            app_ver,
        ) = {
            let s = self.state.read(cx);
            (
                s.core_version.clone(),
                normalized_core_channel(&s.settings),
                s.app_checking_update,
                s.app_downloading_update,
                s.app_update_progress,
                s.app_update_version.clone(),
                s.has_ready_app_update(),
                s.services.app_version.clone(),
            )
        };
        let st_wnew = self.state.clone();
        let st_upd_app = self.state.clone();
        let st_core_nav = self.state.clone();

        div()
            .flex_shrink_0()
            .w_full()
            .flex()
            .flex_wrap()
            .flex_row()
            .gap(px(12.0))
            // App Version Card (28px brand/druse.png + inline 26x26 sparkles + outline Check for updates on right — exact SettingsOverview.tsx)
            .child(
                card_frame(&p)
                    .flex_1()
                    .min_w(px(280.0))
                    .p(px(16.0))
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
                                badge_pill(&p, "Blaze", BadgeTone::Primary, false).font_medium(),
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
                                    .font_family(crate::theme::mono_font(cx))
                                    .text_color(p.muted_foreground)
                                    .child(format!("v{app_ver}")),
                            )
                            .child(
                                div()
                                    .id("overview-whats-new")
                                    .size(px(28.0))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .tooltip(app_tooltip(cx.t("app", "whatsNewTitle")))
                                    .hover(move |st| st.bg(p.primary.opacity(0.14)))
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
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(div().text_size(px(11.0)).text_color(p.success).child(
                                    cx.t_args(
                                        "networksettings",
                                        "updateAvailable",
                                        &[("version", &v)],
                                    ),
                                ))
                                .child(
                                    div()
                                        .id("overview-dl-app-upd")
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(8.0))
                                        .bg(p.primary)
                                        .text_size(px(11.0))
                                        .font_medium()
                                        .text_color(p.primary_foreground)
                                        .when(app_downloading, |el| {
                                            el.opacity(0.55).cursor_default()
                                        })
                                        .when(!app_downloading, |el| {
                                            let hover_bg = p.primary.opacity(0.88);
                                            el.cursor_pointer()
                                                .hover(move |st| st.bg(hover_bg))
                                                .on_click(move |_, _, cx| {
                                                    st_dl.update(cx, |s, cx| {
                                                        s.download_and_launch_app_update(cx)
                                                    });
                                                })
                                        })
                                        .child(stable_label(
                                            if app_downloading {
                                                match app_dl_progress {
                                                    Some(pct) => {
                                                        let base = cx.t(
                                                            "networksettings",
                                                            "updateDownloading",
                                                        );
                                                        let base =
                                                            base.trim_end_matches(['…', '.', ' ']);
                                                        format!("{} {}%", base, pct)
                                                    }
                                                    None => {
                                                        cx.t("networksettings", "updateDownloading")
                                                    }
                                                }
                                            } else if app_upd_ready {
                                                cx.t("networksettings", "restartToUpdate")
                                            } else {
                                                cx.t("networksettings", "downloadUpdate")
                                            },
                                            [
                                                cx.t("networksettings", "downloadUpdate"),
                                                {
                                                    let base = cx
                                                        .t("networksettings", "updateDownloading");
                                                    let base =
                                                        base.trim_end_matches(['…', '.', ' ']);
                                                    format!("{} 100%", base)
                                                },
                                                cx.t("networksettings", "restartToUpdate"),
                                            ],
                                        )),
                                ),
                        )
                    })
                    .child(
                        outline_btn(&p, "overview-check-upd", 30.0)
                            .mt_auto()
                            .justify_center()
                            .on_click(move |_, _, cx| {
                                st_upd_app.update(cx, |s, cx| s.check_for_app_updates(true, cx));
                            })
                            .child(spinning_icon(
                                "app-update-spin",
                                "refresh-cw",
                                app_checking,
                                px(14.0),
                                p.muted_foreground,
                                window_active,
                            ))
                            .child(stable_label(
                                if app_checking {
                                    cx.t("networksettings", "checkingForUpdates")
                                } else {
                                    cx.t("networksettings", "checkForUpdates")
                                },
                                [
                                    cx.t("networksettings", "checkForUpdates"),
                                    cx.t("networksettings", "checkingForUpdates"),
                                ],
                            )),
                    ),
            )
            // Mihomo Core Version Card
            .child(
                card_frame(&p)
                    .flex_1()
                    .min_w(px(280.0))
                    .p(px(16.0))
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
                                    .min_w(px(0.0))
                                    .truncate()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("networksettings", "mihomoCoreVersion")),
                            )
                            .child({
                                let is_alpha = core_channel == "alpha";
                                let tone = if is_alpha {
                                    BadgeTone::Custom(mix_hsla(p.warning, 0.16, p.card), p.warning)
                                } else {
                                    BadgeTone::MutedSubtle
                                };
                                badge_pill(
                                    &p,
                                    format_core_channel_label(&core_channel, cx),
                                    tone,
                                    false,
                                )
                            }),
                    )
                    .child({
                        let core_running =
                            self.state.read(cx).core_status == crate::state::CoreState::Running;
                        let not_installed = core_ver == "not installed";
                        if not_installed {
                            let msg = if core_running {
                                cx.t("networksettings", "coreChannelNotInstalledRunning")
                            } else {
                                cx.t("networksettings", "coreChannelNotInstalled")
                            };
                            let tip = msg.clone();
                            div()
                                .id("overview-core-warn")
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(10.0))
                                .bg(mix_hsla(p.warning, 0.14, p.card))
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .tooltip(app_tooltip(tip))
                                .child(div().flex_shrink_0().child(lucide_icon(
                                    "triangle-alert",
                                    px(13.0),
                                    p.warning,
                                )))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_size(px(11.0))
                                        .font_medium()
                                        .text_color(p.warning)
                                        .truncate()
                                        .child(msg),
                                )
                                .into_any_element()
                        } else {
                            let display_ver = if core_ver.is_empty() {
                                cx.t("profiles", "notProvided")
                            } else {
                                core_ver
                            };
                            div()
                                .text_size(px(11.5))
                                .font_family(crate::theme::mono_font(cx))
                                .text_color(p.muted_foreground)
                                .truncate()
                                .child(display_ver)
                                .into_any_element()
                        }
                    })
                    .child(
                        outline_btn(&p, "overview-open-core", 30.0)
                            .mt_auto()
                            .justify_center()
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
        let pw_exp = self.backup_password_input.clone();
        let pw_imp = self.backup_password_input.clone();

        surface_card(&p, 16.0, 12.0)
            .child(
                div()
                    .text_sm()
                    .font_semibold()
                    .text_color(p.foreground)
                    .child(cx.t("networksettings", "applicationFiles")),
            )
            .child({
                let render_dir_btn = |key: &'static str,
                                      path: std::path::PathBuf,
                                      cx: &mut Context<Self>| {
                    let st_open = self.state.clone();
                    toolbar_btn(
                        &p,
                        SharedString::from(format!("open-dir-{}", key)),
                        Some("folder-open"),
                        cx.t("networksettings", key),
                    )
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .justify_center()
                    .on_click(move |_, _, cx| {
                        let _ = std::fs::create_dir_all(&path);
                        if let Err(e) = st_open.read(cx).services.hooks.open_path(path.clone()) {
                            st_open.update(cx, |s, cx| {
                                s.push_toast(e.to_string(), ToastKind::Error, cx)
                            });
                        }
                    })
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
                            .child(render_dir_btn(
                                "profilesFolder",
                                data_dir.join("profiles"),
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .gap(px(8.0))
                            .child(render_dir_btn(
                                "appLogsFolder",
                                data_dir.join("logs").join("app"),
                                cx,
                            ))
                            .child(render_dir_btn(
                                "connectionLogsFolder",
                                data_dir.join("logs").join("connections"),
                                cx,
                            )),
                    )
            })
            .child(
                div()
                    .pt(px(2.0))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(lucide_icon("lock", px(14.0), p.muted_foreground))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(settings_input(&self.backup_password_input).mask_toggle()),
                    ),
            )
            .child(
                div()
                    .pt(px(2.0))
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(
                        toolbar_btn(
                            &p,
                            "btn-export-backup",
                            Some("download"),
                            cx.t("networksettings", "exportBackup"),
                        )
                        .flex_1()
                        .min_w(px(176.0))
                        .justify_center()
                        .font_medium()
                        .text_color(p.foreground)
                        .on_click(move |_, window, cx| {
                            let pw = pw_exp.read(cx).value().to_string();
                            let pw_opt = (!pw.is_empty()).then_some(pw);
                            pw_exp.update(cx, |i, cx| i.set_value("", window, cx));
                            st_exp_bak
                                .update(cx, |s, cx| s.export_backup_with_password(pw_opt, cx));
                        }),
                    )
                    .child(
                        toolbar_btn(
                            &p,
                            "btn-import-backup",
                            Some("upload"),
                            cx.t("networksettings", "importBackup"),
                        )
                        .flex_1()
                        .min_w(px(176.0))
                        .justify_center()
                        .text_color(p.foreground)
                        .on_click(move |_, window, cx| {
                            let pw = pw_imp.read(cx).value().to_string();
                            let pw_opt = (!pw.is_empty()).then_some(pw);
                            pw_imp.update(cx, |i, cx| i.set_value("", window, cx));
                            st_imp_bak.update(cx, |s, cx| {
                                s.import_backup_with_password(pw_opt, appearance, cx)
                            });
                        }),
                    )
                    .child(
                        toolbar_btn(
                            &p,
                            "btn-export-diag",
                            Some("bug"),
                            cx.t("networksettings", "exportDiagnostics"),
                        )
                        .flex_1()
                        .min_w(px(176.0))
                        .justify_center()
                        .text_color(p.foreground)
                        .on_click(move |_, _, cx| {
                            st_diag.update(cx, |s, cx| s.export_diagnostics(cx));
                        }),
                    ),
            )
    }
}
