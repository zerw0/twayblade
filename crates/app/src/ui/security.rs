//! Security UI wording and interactions. Secrets never enter backend snapshots.
use crate::theme::scaled_px as px;
use crate::{
    app::MatrixApp,
    backend::{SecurityAction, SecurityOutcome},
};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{
    input::{Input, InputState},
    *,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use twayblade_core::security::{VerificationPhase, VerificationView};

impl MatrixApp {
    pub(crate) fn perform_security(
        &mut self,
        action: SecurityAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        if self.preview {
            match action {
                SecurityAction::Confirm => {
                    if let Some(flow) = &mut self.snapshot.security.verification {
                        flow.phase = VerificationPhase::Confirmed;
                    }
                }
                SecurityAction::Cancel(_) => {
                    if let Some(flow) = &mut self.snapshot.security.verification {
                        flow.phase = VerificationPhase::Cancelled;
                    }
                }
                // Sample data: walk the other-device flow without a server.
                SecurityAction::VerifySelf => {
                    self.snapshot.security.verification = Some(VerificationView {
                        flow: "sample".into(),
                        device: self.snapshot.user_id.clone(),
                        incoming: false,
                        phase: VerificationPhase::Waiting,
                    });
                }
                _ => {}
            }
            cx.notify();
            return;
        }
        self.busy = true;
        self.status.clear();
        let expected = self.snapshot.account_instance;
        self.job(
            window,
            cx,
            move |backend| backend.security_action(expected, action),
            move |this, result, _, cx| {
                if this.snapshot.account_instance != expected {
                    return;
                }
                this.busy = false;
                match result {
                    Ok(SecurityOutcome::BrowserUrl(url)) => {
                        cx.open_url(&url);
                        this.security_device = None;
                        this.status = "Complete device sign-out in your browser, then refresh the device list.".into();
                    }
                    Ok(SecurityOutcome::Done) => {
                        this.security_restore = false;
                        this.security_device = None;
                        this.security_reset_confirmation = false;
                    }
                    Ok(SecurityOutcome::RecoveryKey(key)) => {
                        this.security_key = Some(key);
                        this.security_key_copied = false;
                        this.security_reset_confirmation = false;
                        this.security_open = true;
                    }
                    Err(error) => this.status = error.to_string(),
                }
                cx.notify();
            },
        );
    }

    fn take_security_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> zeroize::Zeroizing<String> {
        let value = zeroize::Zeroizing::new(self.security_input.read(cx).value().to_string());
        // Replace the entity as well as clearing its visible value/undo lifetime.
        self.security_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.security_input = cx.new(|cx| InputState::new(window, cx).masked(true));
        value
    }

    pub(crate) fn show_security_notice(&self) -> bool {
        let security = &self.snapshot.security;
        let incoming = security
            .verification
            .as_ref()
            .is_some_and(|flow| flow.incoming && flow.phase == VerificationPhase::Requested);
        // An incoming request is never hidden by an earlier dismissal.
        security.ready
            && (incoming
                || (!self.security_notice_dismissed
                    && (!security.verified || !security.recovery_enabled)))
    }

    /// A quiet one-line strip under the toolbar, like Mail's account notices.
    pub(crate) fn security_notice(&self, cx: &mut Context<Self>) -> AnyElement {
        let security = &self.snapshot.security;
        let incoming = security
            .verification
            .as_ref()
            .is_some_and(|flow| flow.incoming && flow.phase == VerificationPhase::Requested);
        let text = if incoming {
            "Another device wants to verify with you."
        } else if !security.verified {
            "Verify this device to read your encrypted history."
        } else {
            "Set up secure backup to keep access to encrypted messages."
        };
        h_flex()
            .h(px(32.))
            .flex_none()
            .pl(px(14.))
            .pr(px(6.))
            .gap(px(8.))
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().secondary.opacity(0.5))
            .text_size(px(12.))
            .child(
                Icon::new(gpui_kit::assets::IconName::ShieldCheck)
                    .xsmall()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(div().flex_1().min_w_0().truncate().child(text))
            .child(
                Button::new("review-security")
                    .xsmall()
                    .label(if incoming {
                        "Review…"
                    } else if !security.verified {
                        "Verify…"
                    } else {
                        "Set Up…"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.security_open = true;
                        cx.notify();
                    })),
            )
            .when(!incoming, |strip| {
                strip.child(
                    Button::new("dismiss-security-notice")
                        .ghost()
                        .xsmall()
                        .icon(gpui_kit::assets::IconName::X)
                        .accessibility_label("Dismiss")
                        .tooltip("Dismiss until next launch")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.security_notice_dismissed = true;
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }

    pub(crate) fn security_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let security = &self.snapshot.security;
        let muted = cx.theme().muted_foreground;
        let mut body = v_flex()
            .id("security-content")
            .w_full()
            .items_start()
            .gap(px(12.));
        if self.preview {
            body = body.child(
                div()
                    .text_color(muted)
                    .child("Sample data · Offline security preview"),
            );
        }
        if let Some(key) = &self.security_key {
            body = body.child(div().font_weight(FontWeight::SEMIBOLD).child("Save your recovery key"))
                .child(div().text_color(muted).child("This key is shown once. Keep it somewhere safe; anyone with it can recover your encrypted conversations."))
                .child(div().id("recovery-key").p(px(16.)).rounded(px(8.)).bg(cx.theme().secondary).child(key.as_str().to_owned()))
                .child(Button::new("copy-recovery-key").label("Copy recovery key").on_click(cx.listener(|this, _, _, cx| {
                    if let Some(key) = &this.security_key { cx.write_to_clipboard(ClipboardItem::new_string(key.as_str().to_owned())); this.security_key_copied = true; cx.notify(); }
                })))
                .child(Button::new("confirm-recovery-key").primary().label("I saved my recovery key").on_click(cx.listener(|this, _, _, cx| {
                    if let Some(key) = &this.security_key
                        && cx.read_from_clipboard().and_then(|item| item.text()).is_some_and(|text| text == key.as_str()) { cx.write_to_clipboard(ClipboardItem::new_string(String::new())); }
                    this.security_key = None; this.security_key_copied = false; cx.notify();
                })));
        } else if self.security_restore {
            body = body.child(self.recovery_entry(cx));
        } else if let Some(id) = &self.security_device {
            if security.oauth_management {
                let id = id.clone();
                body = body
                    .child(div().child("Your server manages device sign-out in the browser."))
                    .child(
                        Button::new("browser-device-signout")
                            .label("Continue in browser")
                            .disabled(self.busy || self.preview)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.perform_security(
                                    SecurityAction::SignOutBrowser(id.clone()),
                                    window,
                                    cx,
                                )
                            })),
                    )
                    .child(
                        Button::new("cancel-device-signout")
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.security_device = None;
                                cx.notify();
                            })),
                    );
                return div()
                    .id("security-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .flex()
                    .justify_center()
                    .child(body)
                    .into_any_element();
            }
            let id = id.clone();
            body = body
                .child(div().child("Sign out this other device?"))
                .child(
                    div()
                        .text_color(muted)
                        .child("Enter your account password to confirm."),
                )
                .child(
                    div().w_full().child(
                        Input::new(&self.security_input)
                            .aria_label("Account password")
                            .disabled(self.busy),
                    ),
                )
                .child(
                    Button::new("confirm-device-signout")
                        .label("Sign out device")
                        .disabled(self.busy || self.preview)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let password = this.take_security_input(window, cx);
                            this.perform_security(
                                SecurityAction::SignOut(id.clone(), password),
                                window,
                                cx,
                            );
                        })),
                )
                .child(
                    Button::new("cancel-device-signout")
                        .label("Cancel")
                        .disabled(self.busy)
                        .on_click(cx.listener(|this, _, window, cx| {
                            drop(this.take_security_input(window, cx));
                            this.security_device = None;
                            cx.notify();
                        })),
                );
        } else {
            if !security.ready {
                body = body.child(div().child(if security.failed {
                    "Security information could not be loaded. Check your connection."
                } else {
                    "Checking encryption and backup…"
                }));
            }
            // A flow in progress replaces the choices; a finished one stays
            // as confirmation, and a cancelled one returns to the choices.
            let flow = security
                .verification
                .as_ref()
                .filter(|flow| flow.phase != VerificationPhase::Cancelled);
            let flow_active = flow.is_some_and(|flow| flow.phase != VerificationPhase::Done);
            if let Some(flow) = flow {
                body = body.child(self.verification_view(flow, cx));
            }
            if security.ready {
                if security.verified {
                    body = body.child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("This device is verified"),
                    );
                } else if !flow_active {
                    body = body.child(self.verification_choices(cx));
                }
                if (!security.has_identity || security.verified) && !security.backup_exists {
                    body = body.child(
                        Button::new("setup-secure-backup")
                            .primary()
                            .label("Set up secure backup")
                            .disabled(self.busy || self.preview)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.perform_security(SecurityAction::Setup, window, cx)
                            })),
                    );
                }
                if security.verified && security.backup_exists {
                    body = body.child(
                        Button::new("enter-recovery-key")
                            .icon(gpui_kit::assets::IconName::KeyRound)
                            .label("Enter recovery key or passphrase")
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.security_restore = true;
                                cx.notify();
                            })),
                    );
                }
                if security.recovery_enabled {
                    if self.security_reset_confirmation {
                        body = body.child(div().text_color(muted).child("Reset recovery? Your previous recovery key will stop working. Save the new key before leaving this screen."))
                            .child(Button::new("confirm-reset-recovery").label("Reset recovery key").disabled(self.busy || self.preview).on_click(cx.listener(|this, _, window, cx| this.perform_security(SecurityAction::Reset, window, cx))))
                            .child(Button::new("cancel-reset-recovery").label("Cancel").on_click(cx.listener(|this, _, _, cx| { this.security_reset_confirmation = false; cx.notify(); })));
                    } else {
                        body = body.child(
                            Button::new("change-recovery")
                                .icon(gpui_kit::assets::IconName::KeyRound)
                                .label("Change or reset recovery")
                                .disabled(self.busy)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.security_reset_confirmation = true;
                                    cx.notify();
                                })),
                        );
                    }
                }
            }
        }
        if self.busy {
            body = body.child(div().text_color(muted).child("Working securely…"));
        }
        if !self.status.is_empty() {
            body = body.child(div().text_color(muted).child(self.status.clone()));
        }
        body.into_any_element()
    }

    /// The Devices settings section: this account's sessions. Signing one out
    /// reuses the confirmation flow in `security_view`.
    pub(crate) fn devices_view(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.security_device.is_some() {
            return self.security_view(cx);
        }
        let security = &self.snapshot.security;
        let muted = cx.theme().muted_foreground;
        let mut body = v_flex()
            .id("devices-content")
            .w_full()
            .items_start()
            .gap(px(12.));
        if self.preview {
            body = body.child(
                div()
                    .text_color(muted)
                    .child("Sample data · Offline devices preview"),
            );
        }
        body = body.child(
            div()
                .pt(px(8.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Your devices"),
        );
        body = body.child(
            Button::new("refresh-devices")
                .icon(gpui_kit::assets::IconName::RefreshCw)
                .label("Refresh devices")
                .disabled(self.busy || self.preview)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.perform_security(SecurityAction::Refresh, window, cx)
                })),
        );
        for device in &security.devices {
            let id = device.id.clone();
            let mut row = h_flex().w_full().gap(px(12.)).child(
                v_flex()
                    .flex_1()
                    .child(device.name.clone().unwrap_or_else(|| device.id.clone()))
                    .child(div().text_color(muted).child(format!(
                        "{}{}",
                        if device.current {
                            "This device · "
                        } else {
                            ""
                        },
                        if device.verified && security.verified {
                            "Verified"
                        } else if device.current {
                            "Not verified"
                        } else if !security.verified {
                            // Trust in other sessions comes from this one's;
                            // until it is verified, their status is unknown.
                            "Unknown until this device is verified"
                        } else {
                            "Not verified"
                        }
                    ))),
            );
            if !device.current && (security.password_devices || security.oauth_management) {
                row = row.child(
                    Button::new(SharedString::from(format!("sign-out-device-{id}")))
                        .small()
                        .label("Sign out")
                        .disabled(self.busy || self.preview)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.security_device = Some(id.clone());
                            cx.notify();
                        })),
                );
            }
            body = body.child(row);
        }
        if self.busy {
            body = body.child(div().text_color(muted).child("Working securely…"));
        }
        if !self.status.is_empty() {
            body = body.child(div().text_color(muted).child(self.status.clone()));
        }
        body.into_any_element()
    }

    /// Whether a flow verifies this account (its other devices) rather than
    /// another person.
    fn is_self_flow(&self, flow: &VerificationView) -> bool {
        flow.device == self.snapshot.user_id
    }

    /// The two ways to verify this device, as one tappable list: no device
    /// picking, the request goes to every other signed-in device.
    fn verification_choices(&self, cx: &mut Context<Self>) -> AnyElement {
        let security = &self.snapshot.security;
        let muted = cx.theme().muted_foreground;
        // Only signed sessions receive the request; see `request_self_verification`.
        let others = security
            .devices
            .iter()
            .any(|device| !device.current && device.signed);
        let cancelled = security
            .verification
            .as_ref()
            .is_some_and(|flow| flow.phase == VerificationPhase::Cancelled);
        let mut choices: Vec<AnyElement> = Vec::new();
        if others && security.has_identity {
            choices.push(self.choice_row(
                "verify-other-device",
                gpui_kit::assets::IconName::MonitorSmartphone,
                "Use another device",
                "Approve on a phone or computer where you’re already signed in.",
                cx.listener(|this, _, window, cx| {
                    this.perform_security(SecurityAction::VerifySelf, window, cx)
                }),
                cx,
            ));
        }
        if security.backup_exists {
            choices.push(self.choice_row(
                "verify-recovery-key",
                gpui_kit::assets::IconName::KeyRound,
                "Use recovery key",
                "Enter the recovery key or passphrase you saved.",
                cx.listener(|this, _, window, cx| {
                    this.security_restore = true;
                    this.security_input
                        .read(cx)
                        .focus_handle(cx)
                        .focus(window, cx);
                    cx.notify();
                }),
                cx,
            ));
        }
        let mut list = v_flex()
            .id("verification-choices")
            .w_full()
            .rounded(px(8.))
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().secondary.opacity(0.35));
        for (ix, choice) in choices.into_iter().enumerate() {
            list = list.child(
                div()
                    .when(ix > 0, |row| {
                        row.border_t_1().border_color(cx.theme().border)
                    })
                    .child(choice),
            );
        }
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Verify this device"),
            )
            .child(div().text_color(muted).child(if cancelled {
                "Verification didn’t finish. Choose a way to try again."
            } else {
                "Confirm it’s you so this device can read your encrypted messages."
            }))
            .child(list)
            .into_any_element()
    }

    fn choice_row(
        &self,
        id: &'static str,
        icon: gpui_kit::assets::IconName,
        title: &'static str,
        detail: &'static str,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        Button::new(id)
            .ghost()
            .w_full()
            .h_auto()
            .py(px(10.))
            .px(px(12.))
            .accessibility_label(format!("{title}. {detail}"))
            .disabled(self.busy)
            .on_click(on_click)
            .child(
                h_flex()
                    .w_full()
                    .gap(px(12.))
                    .child(Icon::new(icon).text_color(muted))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .items_start()
                            .gap(px(2.))
                            .child(div().text_color(cx.theme().foreground).child(title))
                            .child(div().text_size(px(12.)).text_color(muted).child(detail)),
                    )
                    .child(
                        Icon::new(gpui_kit::assets::IconName::ChevronRight)
                            .xsmall()
                            .text_color(muted),
                    ),
            )
            .into_any_element()
    }

    /// Recovery key entry; Return submits.
    fn recovery_entry(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let submit = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if this.busy || this.preview || this.security_input.read(cx).value().trim().is_empty() {
                return;
            }
            let key = this.take_security_input(window, cx);
            this.perform_security(SecurityAction::Recover(key), window, cx);
        };
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Enter your recovery key"),
            )
            .child(div().text_color(muted).child(
                "Use the key or passphrase you saved when you set up secure backup. This verifies the device and restores your message history.",
            ))
            .child(
                div()
                    .w_full()
                    .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" {
                            submit(this, window, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .child(
                        Input::new(&self.security_input)
                            .aria_label("Recovery key or passphrase")
                            .disabled(self.busy),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("cancel-recovery")
                            .label("Back")
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                drop(this.take_security_input(window, cx));
                                this.security_restore = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("restore-recovery")
                            .primary()
                            .label("Verify")
                            .disabled(self.busy || self.preview)
                            .on_click(cx.listener(move |this, _, window, cx| submit(this, window, cx))),
                    ),
            )
            .into_any_element()
    }

    fn verification_view(&self, flow: &VerificationView, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let own = self.is_self_flow(flow);
        let (title, detail): (String, String) = match &flow.phase {
            VerificationPhase::Requested => (
                if own {
                    "Verification request from your other device".into()
                } else {
                    format!("{} wants to verify with you", flow.device)
                },
                "Accept to compare emojis on both screens.".into(),
            ),
            VerificationPhase::Waiting if own => (
                "Check your other device".into(),
                "Accept the request on any device where you’re signed in. The emojis will appear here."
                    .into(),
            ),
            VerificationPhase::Waiting => (
                format!("Waiting for {}", flow.device),
                "They need to accept the request in their app.".into(),
            ),
            VerificationPhase::Emojis(_) => (
                "Do the emojis match?".into(),
                "Compare them with the other screen, in the same order.".into(),
            ),
            VerificationPhase::Confirmed => (
                "Almost done".into(),
                "Confirm on the other device as well.".into(),
            ),
            VerificationPhase::Done => (
                if own { "Device verified".into() } else { "Verified".into() },
                if own {
                    "Encrypted messages appear as keys arrive.".into()
                } else {
                    "Messages from them are now trusted.".into()
                },
            ),
            VerificationPhase::Cancelled => (
                "Verification cancelled".into(),
                "You can start again.".into(),
            ),
        };
        let (icon, tint) = match flow.phase {
            VerificationPhase::Done => {
                (gpui_kit::assets::IconName::CircleCheck, cx.theme().success)
            }
            VerificationPhase::Waiting | VerificationPhase::Confirmed => {
                (gpui_kit::assets::IconName::MonitorSmartphone, muted)
            }
            _ => (gpui_kit::assets::IconName::ShieldCheck, muted),
        };
        let mut body = v_flex()
            .id("verification-flow")
            .w_full()
            .gap(px(12.))
            .p(px(16.))
            .rounded(px(8.))
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().secondary.opacity(0.35))
            .child(
                h_flex()
                    .items_start()
                    .gap(px(10.))
                    .child(Icon::new(icon).text_color(tint))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                            .child(div().text_color(muted).child(detail)),
                    ),
            );
        if let VerificationPhase::Emojis(emojis) = &flow.phase {
            body = body.child(
                h_flex()
                    .id("verification-emojis")
                    .w_full()
                    .justify_between()
                    .py(px(4.))
                    .children(emojis.iter().map(|(symbol, name)| {
                        v_flex()
                            .flex_1()
                            .items_center()
                            .gap(px(4.))
                            .child(div().text_size(px(30.)).child(symbol.clone()))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(muted)
                                    .child(name.clone()),
                            )
                    })),
            );
        }
        let mut actions = h_flex().w_full().justify_end().gap(px(8.));
        match &flow.phase {
            VerificationPhase::Requested => {
                actions = actions
                    .child(
                        Button::new("cancel-verification")
                            .label("Decline")
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.perform_security(SecurityAction::Cancel(false), window, cx)
                            })),
                    )
                    .child(
                        Button::new("accept-verification")
                            .primary()
                            .label("Accept")
                            .disabled(self.busy || self.preview)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.perform_security(SecurityAction::Accept, window, cx)
                            })),
                    );
            }
            VerificationPhase::Emojis(_) => {
                actions = actions
                    .child(
                        Button::new("mismatch-verification")
                            .label("They Don’t Match")
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.perform_security(SecurityAction::Cancel(true), window, cx)
                            })),
                    )
                    .child(
                        Button::new("confirm-verification")
                            .primary()
                            .label("They Match")
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.perform_security(SecurityAction::Confirm, window, cx)
                            })),
                    );
            }
            VerificationPhase::Waiting | VerificationPhase::Confirmed => {
                if own && self.snapshot.security.backup_exists && !self.snapshot.security.verified {
                    actions = actions.child(
                        Button::new("verification-use-recovery")
                            .ghost()
                            .label("Use Recovery Key Instead")
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.perform_security(SecurityAction::Cancel(false), window, cx);
                                this.security_restore = true;
                                cx.notify();
                            })),
                    );
                }
                actions = actions.child(
                    Button::new("cancel-verification")
                        .label("Cancel")
                        .disabled(self.busy)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.perform_security(SecurityAction::Cancel(false), window, cx)
                        })),
                );
            }
            VerificationPhase::Done | VerificationPhase::Cancelled => {}
        }
        body.child(actions).into_any_element()
    }
}
