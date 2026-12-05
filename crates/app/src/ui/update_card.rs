//! A card in the window's lower-left corner while a newer release is
//! available, so nobody has to open Settings to find out (#56). It offers
//! the next step in place (download, then open the installer) and hides for
//! that version when closed (kept in preferences, so across launches); the
//! title-bar notice and Settings › General
//! stay as the way back to it.
use super::*;
use crate::backend::UpdateDownload;

impl MatrixApp {
    pub(crate) fn update_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use twayblade_platform::updates::Phase;
        let updater = &self.snapshot.updater;
        let available = updater
            .available
            .as_ref()
            .filter(|_| updater.phase == Phase::Available)?;
        if self.preferences.notices.hidden_update.as_deref() == Some(available.version.as_str()) {
            return None;
        }
        let version = available.version.clone();
        let muted = cx.theme().muted_foreground;
        let in_call = self.live_call().is_some();
        let state = &self.snapshot.update_download;
        // What the card says and its main button, following the download.
        let (detail, progress, primary): (String, Option<f32>, Option<Button>) = match state {
            UpdateDownload::Downloading {
                received, total, ..
            } => {
                let fraction = *received as f32 / (*total).max(1) as f32;
                (
                    format!("Downloading… {}%", (fraction * 100.).round() as u32),
                    Some(fraction),
                    None,
                )
            }
            UpdateDownload::Ready { version: ready, .. } if *ready == version => (
                if in_call {
                    "Downloaded and checked. Leave the call to install it.".into()
                } else {
                    "Downloaded and checked. Quit Twayblade before you replace it.".into()
                },
                None,
                Some(
                    Button::new("update-card-open")
                        .primary()
                        .small()
                        .label("Open Installer")
                        .disabled(in_call || self.preview)
                        .on_click(cx.listener(|this, _, window, cx| this.open_update(window, cx))),
                ),
            ),
            UpdateDownload::Failed(_) => (
                "The download didn't finish. Try again, or see Settings for details.".into(),
                None,
                Some(
                    Button::new("update-card-download")
                        .primary()
                        .small()
                        .label("Try Again")
                        .disabled(self.preview)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.download_update(window, cx)),
                        ),
                ),
            ),
            // A package manager or an unsupported system: Settings explains how.
            _ if available.download.is_none() => (
                "See Settings for how to update on this computer.".into(),
                None,
                None,
            ),
            _ => (
                if available.prerelease {
                    "A test release is ready to download.".into()
                } else {
                    "A new version is ready to download.".into()
                },
                None,
                Some(
                    Button::new("update-card-download")
                        .primary()
                        .small()
                        .label("Download")
                        .disabled(self.preview)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.download_update(window, cx)),
                        ),
                ),
            ),
        };
        let title = format!("Twayblade {version} is available");
        let dismiss = version.clone();
        Some(
            div()
                .absolute()
                .left(px(12.))
                .bottom(px(12.))
                .child(motion::rise(
                    v_flex()
                        .id("update-card")
                        .role(Role::Dialog)
                        .aria_label(title.clone())
                        .test_support()
                        .w(px(272.))
                        .p(px(12.))
                        .gap(px(8.))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().popover)
                        .shadow_lg()
                        .occlude()
                        .child(
                            h_flex()
                                .items_start()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .flex_none()
                                        .size(px(28.))
                                        .rounded(px(8.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(cx.theme().primary.opacity(0.12))
                                        .child(
                                            Icon::new(IconName::Download)
                                                .size(px(15.))
                                                .text_color(cx.theme().primary),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(2.))
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(title),
                                        )
                                        .child(
                                            div()
                                                .id("update-card-detail")
                                                .role(Role::Status)
                                                .aria_label(detail.clone())
                                                .text_size(px(12.))
                                                .line_height(relative(1.35))
                                                .text_color(muted)
                                                .child(detail),
                                        ),
                                )
                                .child(
                                    Button::new("update-card-close")
                                        .ghost()
                                        .xsmall()
                                        .flex_none()
                                        .icon(IconName::Close)
                                        .accessibility_label("Hide until the next version")
                                        .tooltip("Hide Until the Next Version")
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.preferences.notices.hidden_update =
                                                Some(dismiss.clone());
                                            this.save_preferences(window, cx);
                                            cx.notify();
                                        })),
                                ),
                        )
                        .when_some(progress, |card, fraction| {
                            card.child(
                                div()
                                    .id("update-card-progress")
                                    .h(px(4.))
                                    .rounded_full()
                                    .bg(cx.theme().secondary)
                                    .child(
                                        div()
                                            .h_full()
                                            .rounded_full()
                                            .bg(cx.theme().primary)
                                            .w(relative(fraction.clamp(0., 1.))),
                                    ),
                            )
                        })
                        .child(
                            h_flex().pl(px(38.)).gap(px(6.)).children(primary).child(
                                Button::new("update-card-notes")
                                    .ghost()
                                    .small()
                                    .label("What's New")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_settings(
                                            crate::ui::settings::Section::General,
                                            cx,
                                        )
                                    })),
                            ),
                        ),
                    "update-card-motion",
                    self.snapshot.reduce_motion,
                ))
                .into_any_element(),
        )
    }
}
