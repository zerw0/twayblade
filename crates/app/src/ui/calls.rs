//! Native call views: the header call buttons, the call stage above the
//! timeline, the in-another-room strip, the incoming-call card and device
//! notices. Call state comes from the backend snapshot; video from bounded
//! latest-frame handles, each drawn by its own small view so only it repaints.
use super::call_layout::{self as layout, CONTROLS_IDLE, CallFocus};
use super::*;
use crate::shortcuts::{ShortcutAction as Action, hint};
use std::sync::Arc;
use twayblade_core::calls::{
    CallError, CallEvent, CallKind, CallPhase, CallState, CallVideoTrack, DeviceKind, EndReason,
    IncomingCall, LatestFrame, Participant, ScreenShare, VideoSource,
    ringing::{CallIntent, NotifyType},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CallShortcut {
    Mute,
    Camera,
    Screen,
    Leave,
    Answer,
    Decline,
}

/// Height kept free under the tiles in full screen for the floating controls.
const CONTROLS_ROOM: f32 = 84.;
/// The status and controls row under the tiles.
const BAR_HEIGHT: f32 = 52.;
/// More than this many people share one "+N" tile.
const MAX_TILES: usize = 8;
/// Every call tile's corner radius.
const TILE_RADIUS: f32 = 10.;

/// One video track's latest frame.
/// Cameras fill their tile; shared screens fit inside it uncropped.
pub(crate) struct VideoTile {
    frame: LatestFrame,
    image: Option<(i64, Arc<RenderImage>)>,
    /// Fit inside the tile (screens) instead of filling it (cameras).
    contain: bool,
    /// The tile's width over height, set by whoever lays the tile out.
    pub(crate) aspect: std::rc::Rc<std::cell::Cell<Option<f32>>>,
}
impl VideoTile {
    pub(crate) fn new(frame: LatestFrame, contain: bool, cx: &mut Context<Self>) -> Self {
        cx.on_release(|this: &mut Self, cx| {
            if let Some((_, image)) = this.image.take() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        Self {
            frame,
            image: None,
            contain,
            aspect: Default::default(),
        }
    }
}
/// How a camera picture sits in its tile. GPUI clips children to a plain
/// rectangle, so a picture overflowing the tile (`Cover`) would show square
/// corners past the rounded edge. A picture of the tile's shape (16:9 tiles,
/// 16:9 cameras) is stretched the imperceptible rest of the way to fill it
/// exactly; any other shape (a portrait phone) is letterboxed. Either way the
/// picture is drawn with the tile's rounded corners, with no per-frame copy.
pub(crate) fn camera_fit(frame_w: u32, frame_h: u32, tile_aspect: Option<f32>) -> ObjectFit {
    let frame = frame_w as f32 / frame_h.max(1) as f32;
    match tile_aspect {
        Some(tile) if tile > 0. && (frame / tile - 1.).abs() <= 0.03 => ObjectFit::Fill,
        _ => ObjectFit::Contain,
    }
}
impl Render for VideoTile {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let latest = self.frame.latest();
        if let Some(frame) = &latest
            && self
                .image
                .as_ref()
                .is_none_or(|(at, _)| *at != frame.timestamp_us)
            // Frames are BGRA, which is what GPUI uploads.
            && let Some(buffer) =
                image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra.clone())
        {
            let next = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
            if let Some((_, old)) = self.image.replace((frame.timestamp_us, next)) {
                let _ = window.drop_image(old);
            }
        }
        let fit = if self.contain {
            ObjectFit::Contain
        } else {
            latest.as_ref().map_or(ObjectFit::Contain, |frame| {
                camera_fit(frame.width, frame.height, self.aspect.get())
            })
        };
        // Look for the next frame on every display refresh while shown.
        window.request_animation_frame();
        // Pinned to the tile's edges: a size_full image under an auto-height
        // parent takes its natural aspect, so a shared screen ran past the
        // tile's bottom and was cut off instead of fitting inside it.
        div()
            .relative()
            .size_full()
            .children(self.image.as_ref().map(|(_, image)| {
                img(image.clone())
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(px(TILE_RADIUS))
                    .object_fit(fit)
            }))
    }
}

/// A chooser still uploaded for GPUI, keyed by its source and frame.
pub(crate) struct ScreenStill {
    selection: twayblade_core::calls::ScreenSelection,
    frame: Arc<[u8]>,
    image: Arc<RenderImage>,
}

fn live(call: &CallState) -> bool {
    !matches!(call.phase, CallPhase::Ended(_))
}

/// User wording for call failures; core returns only typed errors.
pub(crate) fn call_error_text(error: CallError) -> &'static str {
    match error {
        // Where the OS has no picker, Share opens our own chooser first, so this is
        // only a fallback if a share starts without a choice.
        CallError::ScreenCapture(twayblade_core::calls::ScreenError::SelectionRequired) => {
            "Choose a screen or window before sharing."
        }
        CallError::ScreenCapture(_) => "Screen sharing couldn't start or was stopped.",
        CallError::NoFoci | CallError::UnsupportedServer => "Your server doesn't support calls.",
        CallError::MediaE2eeRequired => "The call couldn't be encrypted end to end.",
        CallError::KeyRejected => "Encryption keys couldn't be exchanged.",
        CallError::TransportFailed => "The connection was lost.",
        CallError::MembershipForbidden => "You don't have permission to call in this room.",
        // Windows enforces its privacy switches when the device opens, so a
        // blocked microphone or camera looks unavailable rather than denied.
        CallError::DeviceUnavailable if cfg!(target_os = "windows") => {
            "Your microphone or camera isn't available. Check that it's connected and that desktop apps may use it in Settings › Privacy & security."
        }
        CallError::DeviceUnavailable => "Your microphone or camera isn't available.",
        CallError::InvalidVolume => "The playback volume is invalid.",
        CallError::ScreenUnavailable => "Screen sharing couldn't start.",
        // Only macOS asks for a per-app grant; elsewhere this is a fallback.
        CallError::PermissionDenied if cfg!(target_os = "macos") => {
            "Twayblade can't use your microphone or camera. Allow it in System Settings › Privacy & Security."
        }
        CallError::PermissionDenied if cfg!(target_os = "windows") => {
            "Twayblade can't use your microphone or camera. Allow desktop apps to use them in Settings › Privacy & security."
        }
        CallError::PermissionDenied => {
            "Twayblade can't use your microphone or camera. Check your system's privacy settings."
        }
        CallError::PermissionRestricted => {
            "Microphone and camera access is restricted on this computer."
        }
        CallError::AlreadyActive => "You're already in a call.",
        CallError::InvalidRoom => "You can't call in this room.",
        CallError::UnencryptedRoom => "Calls need an encrypted room.",
        CallError::ReconnectTimeout => "Couldn't reconnect, so the call ended.",
        CallError::SessionClosed | CallError::StaleRequest | CallError::ControlUnavailable => {
            "The call has ended."
        }
    }
}

fn device_word(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Input => "microphone",
        DeviceKind::Output => "speaker",
        DeviceKind::Camera => "camera",
    }
}

/// Whether you muted this person for yourself.
fn playback_muted(participant: &Participant) -> bool {
    participant.playback.muted
}

/// Your playback volume for this person, as a whole percent.
fn volume_percent(participant: &Participant) -> i32 {
    (participant.playback.volume() * 100.).round() as i32
}

fn duration_text(started_ms: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default();
    let secs = now.saturating_sub(started_ms) / 1000;
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

/// What the call stage shows large.
enum Main<'a> {
    Grid,
    /// A person; true when the follow-the-speaker mode picked them.
    Person(&'a Participant, bool),
    /// Someone's shared screen; true when it was focused (nobody else shown).
    Screen(&'a CallVideoTrack, bool),
}

impl MatrixApp {
    fn person_name(&self, participant: &Participant) -> String {
        if self.is_local(participant) {
            "you".into()
        } else {
            participant
                .display_name
                .clone()
                .unwrap_or_else(|| participant.user_id.clone())
        }
    }

    pub(crate) fn live_call(&self) -> Option<&CallState> {
        self.snapshot.call.as_ref().filter(|call| live(call))
    }

    fn room_name(&self, id: &str) -> String {
        self.snapshot
            .rooms
            .iter()
            .find(|room| room.id == id)
            .map(|room| room.name.clone())
            .unwrap_or_else(|| "this room".into())
    }

    fn call_result(&mut self, result: Result<(), CallError>, cx: &mut Context<Self>) {
        if let Err(error) = result {
            self.status = call_error_text(error).into();
        }
        cx.notify();
    }

    /// Full screen for the call: the call fills the whole window, in the macOS
    /// full-screen space (or the platform's equivalent). Only while a call is live.
    pub(crate) fn toggle_call_full_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.live_call().is_none() {
            return;
        }
        if self.call_full_screen || window.is_fullscreen() {
            self.call_full_screen = false;
            self.call_full_screen_entered = false;
            if window.is_fullscreen() {
                window.toggle_fullscreen();
            }
        } else {
            self.call_full_screen = true;
            self.call_full_screen_entered = false;
            self.call_controls.activity(std::time::Instant::now(), true);
            window.toggle_fullscreen();
        }
        cx.notify();
    }

    /// Whether the call is filling the window right now.
    pub(crate) fn call_fills_window(&self) -> bool {
        self.call_full_screen && self.live_call().is_some()
    }

    fn fresh_call(&mut self) {
        self.call_end_dismissed = false;
        self.call_focus = None;
        self.call_follow.reset();
        self.call_follow_timer = None;
        self.screen_picker = None;
        self.call_volume.clear();
        self.call_menu = None;
        self.call_event_seen = 0;
        self.status.clear();
    }

    pub(crate) fn begin_call(&mut self, room: String, video: bool, cx: &mut Context<Self>) {
        self.fresh_call();
        let result = self.start_call(room, video);
        self.call_result(result, cx);
    }

    fn join_room_call(&mut self, room: String, cx: &mut Context<Self>) {
        self.fresh_call();
        let result = self.join_call(room);
        self.call_result(result, cx);
    }

    fn answer(&mut self, room: String, video: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.fresh_call();
        if self.navigation.selected_room.as_deref() != Some(&room) {
            self.select_room(room.clone(), window, cx);
        }
        let result = self.accept_call(room, video);
        self.call_result(result, cx);
    }

    /// Keeps one video view per shown track, the speaker-follow pick, the
    /// volume sliders and a 1 s clock while in a call.
    pub(crate) fn sync_call_views(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.call_stage_size.set(window.viewport_size());
        let tracks: Vec<(String, VideoSource)> = self
            .live_call()
            .map(|call| {
                call.video_tracks
                    .iter()
                    .map(|t| (t.id.clone(), t.source))
                    .collect()
            })
            .unwrap_or_default();
        self.call_tiles
            .retain(|id, _| tracks.iter().any(|(track, _)| track == id));
        for (id, source) in tracks {
            let Some(frame) = self.call_video_handle(&id) else {
                continue;
            };
            // A track consumed again under the same id (a resubscription after
            // a reconnect) has a new frame slot; the old one is retired and
            // would leave the tile empty for the rest of the call.
            let current = self
                .call_tiles
                .get(&id)
                .is_some_and(|tile| tile.read(cx).frame.same(&frame));
            if !current {
                let contain = source == VideoSource::Screen;
                let tile = cx.new(|cx| VideoTile::new(frame, contain, cx));
                self.call_tiles.insert(id, tile);
            }
        }
        if self
            .call_screen_focus
            .as_ref()
            .is_some_and(|id| !self.call_tiles.contains_key(id))
        {
            self.call_screen_focus = None;
        }
        // A focus on someone who left, or a screen that stopped, is released.
        let gone = match &self.call_focus {
            Some(CallFocus::Screen(id)) => !self.call_tiles.contains_key(id),
            Some(CallFocus::Person(user, device)) => !self.live_call().is_some_and(|call| {
                call.participants
                    .iter()
                    .any(|p| &p.user_id == user && &p.device_id == device)
            }),
            None => false,
        };
        if gone {
            self.call_focus = None;
        }
        if self.screen_picker.is_some()
            && !self
                .live_call()
                .is_some_and(|call| call.local.screen == ScreenShare::Off)
        {
            self.screen_picker = None;
        }
        self.sync_full_screen(window);
        self.sync_speaker_follow(cx);
        self.sync_volume_sliders(cx);
        if self.live_call().is_none() {
            self.call_clock = None;
        } else if self.call_clock.is_none() {
            self.call_clock = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    /// The call fills the window only while the window really is full screen
    /// and the call is live; it follows the window out of full screen.
    fn sync_full_screen(&mut self, window: &mut Window) {
        if !self.call_full_screen {
            return;
        }
        if self.live_call().is_none() {
            self.call_full_screen = false;
            self.call_full_screen_entered = false;
            if window.is_fullscreen() {
                window.toggle_fullscreen();
            }
        } else if window.is_fullscreen() {
            self.call_full_screen_entered = true;
        } else if self.call_full_screen_entered {
            self.call_full_screen = false;
            self.call_full_screen_entered = false;
        }
    }

    /// Feeds voice activity to the debouncer and wakes the view when the pick
    /// may change.
    fn sync_speaker_follow(&mut self, cx: &mut Context<Self>) {
        if !self.preferences.calls.follow_speaker || self.live_call().is_none() {
            self.call_follow.reset();
            self.call_follow_timer = None;
            return;
        }
        let now = std::time::Instant::now();
        let people: Vec<(String, bool)> = self
            .live_call()
            .map(|call| {
                call.participants
                    .iter()
                    .filter(|p| !self.is_local(p))
                    .map(|p| {
                        (
                            p.id.clone(),
                            p.speaking == Some(true) && p.muted != Some(true),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let flags: Vec<(&str, bool)> = people.iter().map(|(id, on)| (id.as_str(), *on)).collect();
        self.call_follow.update(now, &flags);
        if self.call_follow_timer.is_none()
            && let Some(at) = self.call_follow.next_deadline(now)
        {
            self.call_follow_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(at.saturating_duration_since(std::time::Instant::now()))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.call_follow_timer = None;
                    cx.notify();
                });
            }));
        }
    }

    /// One 0–200% slider per other participant, kept for the call.
    fn sync_volume_sliders(&mut self, cx: &mut Context<Self>) {
        use gpui_kit::component::slider::{SliderEvent, SliderState};
        let remote: Vec<(String, f32)> = self
            .live_call()
            .map(|call| {
                call.participants
                    .iter()
                    .filter(|p| !self.is_local(p))
                    .map(|p| (p.id.clone(), p.playback.volume()))
                    .collect()
            })
            .unwrap_or_default();
        self.call_volume
            .retain(|id, _| remote.iter().any(|(person, _)| person == id));
        for (id, volume) in remote {
            if self.call_volume.contains_key(&id) {
                continue;
            }
            let state = cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max(200.)
                    .step(5.)
                    .default_value(volume * 100.)
            });
            let target = id.clone();
            let subscription = cx.subscribe(
                &state,
                move |this: &mut Self, _, event: &SliderEvent, _| match event {
                    SliderEvent::Change(value) => this.send_volume(&target, value.end(), false),
                    SliderEvent::Release(value) => this.send_volume(&target, value.end(), true),
                },
            );
            self.call_volume.insert(id, (state, subscription));
        }
    }

    /// Sends a playback volume (percent). While dragging, sends are spaced out so
    /// the bounded control queue never fills; the release always sends.
    pub(crate) fn send_volume(&mut self, id: &str, percent: f32, force: bool) {
        let now = std::time::Instant::now();
        if !force
            && self
                .call_volume_sent
                .is_some_and(|at| now.duration_since(at) < std::time::Duration::from_millis(60))
        {
            return;
        }
        self.call_volume_sent = Some(now);
        let _ = self.set_participant_volume(id.to_owned(), percent / 100.);
    }

    /// Start/join buttons for the conversation header.
    pub(crate) fn call_buttons(
        &self,
        room_id: &str,
        encrypted: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let current = self.live_call();
        let summary = self
            .snapshot
            .call
            .as_ref()
            .is_some_and(|call| call.room_id == room_id && !self.call_end_dismissed);
        if summary || current.is_some_and(|call| call.room_id == room_id) {
            return None;
        }
        let busy = current.is_some();
        let voice_channel = self.is_voice_channel(room_id);
        let joined = self
            .snapshot
            .room_calls
            .get(room_id)
            .map_or(0, |call| call.participants.len());
        if (joined > 0 || voice_channel) && !busy {
            let room = room_id.to_owned();
            let label = if voice_channel {
                format!("Join voice · {joined}")
            } else {
                format!("Join call · {joined}")
            };
            return Some(
                Button::new("call-join")
                    .disabled(!encrypted || self.preview)
                    .primary()
                    .h(px(24.))
                    .px(px(8.))
                    .accessibility_label(label.clone())
                    .tooltip(if joined == 1 {
                        "1 person is in the call".to_owned()
                    } else {
                        format!("{joined} people are in the call")
                    })
                    .child(
                        h_flex()
                            .gap(px(5.))
                            .text_size(px(12.))
                            .child(Icon::new(IconName::Phone).size(px(13.)))
                            .child(label),
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.join_room_call(room.clone(), cx)),
                    )
                    .into_any_element(),
            );
        }
        let why = if !encrypted {
            Some("Calls need an encrypted room")
        } else if busy {
            Some("Leave your current call first")
        } else {
            None
        };
        let button = |id: &'static str, icon: IconName, label: &'static str, video: bool| {
            let room = room_id.to_owned();
            Button::new(id)
                .ghost()
                .size(px(28.))
                .icon(Icon::new(icon).size(px(15.)))
                .accessibility_label(label)
                .tooltip(why.unwrap_or(label))
                .disabled(why.is_some() || self.preview)
                .on_click(
                    cx.listener(move |this, _, _, cx| this.begin_call(room.clone(), video, cx)),
                )
        };
        Some(
            h_flex()
                .gap(px(2.))
                .child(button(
                    "call-voice",
                    IconName::Phone,
                    "Start voice call",
                    false,
                ))
                .child(button(
                    "call-video",
                    IconName::Video,
                    "Start video call",
                    true,
                ))
                .into_any_element(),
        )
    }

    /// The call in the shown room, or a strip pointing at a call elsewhere.
    pub(crate) fn call_banner(&self, room_id: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let call = self.snapshot.call.as_ref()?;
        if call.room_id == room_id {
            return (live(call) || !self.call_end_dismissed).then(|| self.call_stage(call, cx));
        }
        live(call).then(|| self.call_elsewhere(call, cx))
    }

    fn call_elsewhere(&self, call: &CallState, cx: &mut Context<Self>) -> AnyElement {
        let palette = theme::palette(cx);
        let room = call.room_id.clone();
        let label = match call.phase {
            CallPhase::Reconnecting => "Reconnecting to the call in",
            _ => "In a call in",
        };
        h_flex()
            .id("call-elsewhere")
            .role(Role::Status)
            .aria_label(format!("{label} {}", self.room_name(&call.room_id)))
            .h(px(32.))
            .flex_none()
            .px(px(16.))
            .gap(px(8.))
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().secondary)
            .text_size(px(12.))
            .child(
                Icon::new(IconName::Phone)
                    .size(px(13.))
                    .text_color(palette.online),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(div().text_color(cx.theme().muted_foreground).child(label))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.room_name(&call.room_id)),
                    ),
            )
            .child(
                Button::new("call-return")
                    .ghost()
                    .h(px(22.))
                    .px(px(8.))
                    .label("Return")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_room(room.clone(), window, cx)
                    })),
            )
            .child(
                Button::new("call-leave-elsewhere")
                    .danger()
                    .h(px(22.))
                    .px(px(8.))
                    .label("Leave")
                    .on_click(cx.listener(|this, _, _, cx| {
                        let result = this.leave_call();
                        this.call_result(result, cx)
                    })),
            )
            .into_any_element()
    }

    /// Title and detail line for the stage's status.
    fn call_status(&self, call: &CallState) -> (String, Option<String>) {
        let others = call
            .participants
            .iter()
            .filter(|p| !self.is_local(p))
            .count();
        match call.phase {
            CallPhase::Starting | CallPhase::Joining => ("Connecting…".into(), None),
            CallPhase::Ringing { .. } => (
                if call.kind == CallKind::Direct {
                    format!("Calling {}…", self.room_name(&call.room_id))
                } else {
                    "Waiting for others to join…".into()
                },
                None,
            ),
            CallPhase::Reconnecting => (
                "Reconnecting…".into(),
                Some("Your connection dropped. The call continues when it's back.".into()),
            ),
            CallPhase::Connected => {
                let started = self
                    .snapshot
                    .room_calls
                    .get(&call.room_id)
                    .and_then(|active| active.started_ms);
                let people = match others {
                    0 => "Only you".to_owned(),
                    1 if call.kind == CallKind::Direct => self.room_name(&call.room_id),
                    n => format!("{} people", n + 1),
                };
                (
                    started.map_or_else(|| "In call".into(), duration_text),
                    Some(people),
                )
            }
            CallPhase::Ended(reason) => (
                match reason {
                    EndReason::Left | EndReason::Logout => "Call ended",
                    EndReason::Declined => "Call declined",
                    EndReason::RingExpired => "No answer",
                    EndReason::RoomLeft => "You left the room",
                    EndReason::Failed => "Call failed",
                }
                .into(),
                call.error.map(|error| call_error_text(error).to_owned()),
            ),
        }
    }

    /// Our own participant: our user, with no remote media peer.
    fn is_local(&self, participant: &Participant) -> bool {
        participant.user_id == self.snapshot.user_id && participant.speaking.is_none()
    }

    fn call_tile(
        &self,
        participant: &Participant,
        call: &CallState,
        (width, height): (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let local = self.is_local(participant);
        let name = if local {
            "You".to_owned()
        } else {
            participant
                .display_name
                .clone()
                .unwrap_or_else(|| participant.user_id.clone())
        };
        let video = call
            .video_tracks
            .iter()
            .find(|track| {
                track.local == local
                    && track.source == VideoSource::Camera
                    && track.user_id == participant.user_id
                    && track.device_id == participant.device_id
            })
            .and_then(|track| self.call_tiles.get(&track.id))
            .filter(|_| participant.video != Some(false))
            .cloned();
        if let Some(view) = &video {
            view.read(cx).aspect.set(Some(width / height.max(1.)));
        }
        let muted = participant.muted == Some(true);
        let speaking = participant.speaking == Some(true) && !muted;
        let voice = theme::palette(cx).online;
        let has_video = video.is_some();
        let avatar = self
            .snapshot
            .members
            .iter()
            .find(|m| m.user_id == participant.user_id)
            .and_then(|m| m.avatar.clone());
        let label = h_flex()
            .absolute()
            .bottom(px(6.))
            .left(px(6.))
            .max_w(px(width - 12.))
            .gap(px(4.))
            .px(px(6.))
            .py(px(2.))
            .rounded(px(5.))
            .bg(gpui_kit::black().opacity(0.55))
            .text_color(gpui_kit::white())
            .text_size(px(11.))
            .when(muted, |label| {
                label.child(Icon::new(IconName::MicOff).size(px(11.)))
            })
            .when(participant.screen, |label| {
                label.child(Icon::new(IconName::ScreenShare).size(px(11.)))
            })
            .child(div().truncate().child(name.clone()))
            .when(!local && playback_muted(participant), |label| {
                label.child(Icon::new(IconName::VolumeOff).size(px(11.)))
            })
            .when(
                !local && !playback_muted(participant) && volume_percent(participant) != 100,
                |label| label.child(format!("{}%", volume_percent(participant))),
            );
        let key = CallFocus::Person(participant.user_id.clone(), participant.device_id.clone());
        let focused = self.call_focus.as_ref() == Some(&key);
        let ended_call = !live(call);
        let focus_label = if focused {
            format!("Show everyone, leave focus on {name}")
        } else {
            format!("Focus on {name}")
        };
        // The tile's controls appear with the pointer, as in FaceTime and
        // Meet, and each one on keyboard focus; they stay while the tile is
        // focused or its menu is open.
        let tile_group = SharedString::from(format!(
            "call-tile-group-{}-{}",
            participant.user_id, participant.device_id
        ));
        let menu_open = self.call_menu.as_deref() == Some(participant.id.as_str());
        let hide = (!focused && !menu_open).then(|| tile_group.clone());
        let focus_button = Button::new(SharedString::from(format!(
            "call-focus-{}-{}",
            participant.user_id, participant.device_id
        )))
        .ghost()
        .size(px(22.))
        .rounded(px(5.))
        .bg(gpui_kit::black().opacity(0.55))
        .text_color(gpui_kit::white())
        .icon(
            Icon::new(if focused {
                IconName::Minimize
            } else {
                IconName::Maximize
            })
            .size(px(12.)),
        )
        .accessibility_label(focus_label)
        .map(|button| reveal_on_hover(button, hide.clone()))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.call_focus = if this.call_focus.as_ref() == Some(&key) {
                None
            } else {
                Some(key.clone())
            };
            cx.notify();
        }));
        let tile_buttons = h_flex()
            .absolute()
            .top(px(6.))
            .right(px(6.))
            .gap(px(4.))
            .when(!local, |row| {
                row.child(self.tile_menu(participant, &name, hide.clone(), cx))
            })
            .child(focus_button);
        let playback = participant.playback;
        let heard_less = !local && (playback.muted || (playback.volume() - 1.0).abs() > 0.004);
        let mut spoken = name.clone();
        for (on, word) in [
            (speaking, "speaking"),
            (muted, "muted"),
            (video.is_some(), "camera on"),
            (participant.screen, "sharing screen"),
            (participant.media_blocked, "not encrypted, so not shown"),
        ] {
            if on {
                spoken.push_str(", ");
                spoken.push_str(word);
            }
        }
        if heard_less {
            if playback.muted {
                spoken.push_str(", muted for you");
            } else {
                spoken.push_str(&format!(
                    ", volume {}% for you",
                    volume_percent(participant)
                ));
            }
        }
        div()
            .id(SharedString::from(format!(
                "call-tile-{}-{}",
                participant.user_id, participant.device_id
            )))
            .role(Role::Group)
            .aria_label(spoken)
            .test_support()
            .group(tile_group)
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .rounded(px(10.))
            .overflow_hidden()
            .bg(if video.is_some() {
                gpui_kit::black()
            } else {
                cx.theme().secondary
            })
            .map(|tile| match video {
                Some(view) => tile.child(view),
                None => tile.child(
                    v_flex()
                        .size_full()
                        .items_center()
                        .justify_center()
                        // In a small tile the name label would cover the
                        // avatar; centre it in the space above the label.
                        .when(height < layout::SMALL_TILE, |area| {
                            area.pb(px(layout::LABEL_ROOM))
                        })
                        .child(
                            div()
                                .relative()
                                .child(self.avatar_image(
                                    avatar.as_deref(),
                                    &participant.user_id,
                                    &name,
                                    layout::tile_avatar(width, height),
                                    layout::tile_avatar(width, height) / 2.,
                                    cx,
                                ))
                                // Without video, the avatar glows as well.
                                .child(motion::fade_toggle(
                                    div()
                                        .absolute()
                                        .top(px(-4.))
                                        .left(px(-4.))
                                        .right(px(-4.))
                                        .bottom(px(-4.))
                                        .rounded_full()
                                        .border_2()
                                        .border_color(voice)
                                        .shadow(vec![aura(voice, 14., 0.55, false)]),
                                    SharedString::from(format!(
                                        "call-avatar-aura-{}-{speaking}",
                                        participant.id
                                    )),
                                    speaking,
                                    self.snapshot.reduce_motion,
                                )),
                        ),
                ),
            })
            .when(participant.media_blocked, |tile| {
                tile.child(
                    v_flex()
                        .absolute()
                        .inset_0()
                        .items_center()
                        .justify_center()
                        .bg(gpui_kit::black().opacity(0.6))
                        .text_color(gpui_kit::white())
                        .text_size(px(11.))
                        .child("Not encrypted, so not shown"),
                )
            })
            // Voice activity: a green ring with a soft glow inside the tile,
            // fading in and out as they talk.
            .child(motion::fade_toggle(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(10.))
                    .border_2()
                    .border_color(voice)
                    // Without video the avatar carries the glow.
                    .when(has_video, |ring| {
                        ring.shadow(vec![aura(voice, 18., 0.35, true)])
                    }),
                SharedString::from(format!("call-aura-{}-{speaking}", participant.id)),
                speaking,
                self.snapshot.reduce_motion,
            ))
            .child(label)
            .when(!ended_call, |tile| tile.child(tile_buttons))
            .into_any_element()
    }

    /// The tile's "more" menu: mute this person for yourself and set how loud
    /// they are. Local playback only; nobody else hears a change.
    fn tile_menu(
        &self,
        participant: &Participant,
        name: &str,
        hide: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use gpui_kit::component::{popover::Popover, slider::Slider};
        let id = participant.id.clone();
        let slider = self.call_volume.get(&id).map(|(state, _)| state.clone());
        let weak = cx.entity().downgrade();
        let open = self.call_menu.as_deref() == Some(id.as_str());
        let muted = playback_muted(participant);
        let name = name.to_owned();
        let trigger = Button::new(SharedString::from(format!("call-more-{id}")))
            .ghost()
            .size(px(22.))
            .rounded(px(5.))
            .bg(gpui_kit::black().opacity(0.55))
            .text_color(gpui_kit::white())
            .icon(Icon::new(IconName::Ellipsis).size(px(12.)))
            .accessibility_label(format!("Volume and mute for {name}"))
            .map(|button| reveal_on_hover(button, hide));
        let (change_weak, change_id) = (weak.clone(), id.clone());
        Popover::new(SharedString::from(format!("call-menu-{id}")))
            .anchor(Anchor::TopRight)
            .open(open)
            .on_open_change(move |open, _, cx| {
                let (id, open) = (change_id.clone(), *open);
                let _ = change_weak.update(cx, |this, cx| {
                    this.call_menu = open.then_some(id);
                    this.poke_controls(true, cx);
                    cx.notify();
                });
            })
            .trigger(trigger)
            .content(move |_, _, cx| {
                let percent = slider
                    .as_ref()
                    .map_or(100, |state| state.read(cx).value().end().round() as i32);
                let (mute_weak, mute_id) = (weak.clone(), id.clone());
                let (reset_weak, reset_id, reset_slider) =
                    (weak.clone(), id.clone(), slider.clone());
                v_flex()
                    .w(px(232.))
                    .p(px(10.))
                    .gap(px(10.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.clone()),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .text_size(px(12.))
                            .child("Mute for me")
                            .child(
                                switch::Switch::new(SharedString::from(format!(
                                    "call-mute-for-me-{id}"
                                )))
                                .accessibility_label(format!("Mute {name} for me"))
                                .checked(muted)
                                .on_click(
                                    move |checked: &bool, _, cx| {
                                        let (id, checked) = (mute_id.clone(), *checked);
                                        let _ = mute_weak.update(cx, |this, cx| {
                                            let result =
                                                this.set_participant_muted_locally(id, checked);
                                            this.call_result(result, cx)
                                        });
                                    },
                                ),
                            ),
                    )
                    .children(slider.as_ref().map(|state| {
                        h_flex()
                            .gap(px(8.))
                            .child(Icon::new(IconName::Volume2).size(px(14.)))
                            .child(
                                Slider::new(state)
                                    .horizontal()
                                    .accessibility_label(format!("Volume for {name}"))
                                    .flex_1(),
                            )
                            .child(
                                div()
                                    .w(px(38.))
                                    .text_right()
                                    .text_size(px(12.))
                                    .child(format!("{percent}%")),
                            )
                    }))
                    .child(
                        Button::new(SharedString::from(format!("call-volume-reset-{id}")))
                            .outline()
                            .h(px(24.))
                            .label("Reset to 100%")
                            .on_click(move |_, window, cx| {
                                if let Some(state) = &reset_slider {
                                    state.update(cx, |state, cx| state.set_value(100., window, cx));
                                }
                                let id = reset_id.clone();
                                let _ = reset_weak.update(cx, |this, cx| {
                                    this.send_volume(&id, 100., true);
                                    cx.notify();
                                });
                            }),
                    )
            })
            .into_any_element()
    }

    fn track_owner(&self, call: &CallState, track: &CallVideoTrack) -> String {
        call.participants
            .iter()
            .find(|p| p.user_id == track.user_id && p.device_id == track.device_id)
            .and_then(|p| p.display_name.clone())
            .unwrap_or_else(|| track.user_id.clone())
    }

    /// The remote screen to show large: the focused one, the one picked from the
    /// switcher, or the first. None when nobody else shares.
    fn shown_screen<'a>(&self, call: &'a CallState) -> Option<&'a CallVideoTrack> {
        let screens = || {
            call.video_tracks.iter().filter(|t| {
                t.source == VideoSource::Screen && !t.local && self.call_tiles.contains_key(&t.id)
            })
        };
        let wanted = match &self.call_focus {
            Some(CallFocus::Screen(id)) => Some(id),
            _ => self.call_screen_focus.as_ref(),
        };
        wanted
            .and_then(|id| screens().find(|t| &t.id == id))
            .or_else(|| screens().next())
    }

    /// Someone else's shared screen, large. With several, the shown one can be
    /// switched; the focus button hides everyone else.
    fn screen_presentation(
        &self,
        call: &CallState,
        shown: &CallVideoTrack,
        height: f32,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let screens: Vec<&CallVideoTrack> = call
            .video_tracks
            .iter()
            .filter(|t| {
                t.source == VideoSource::Screen && !t.local && self.call_tiles.contains_key(&t.id)
            })
            .collect();
        let view = self.call_tiles.get(&shown.id)?.clone();
        let owner = self.track_owner(call, shown);
        let switcher = (screens.len() > 1).then(|| {
            h_flex()
                .absolute()
                .top(px(8.))
                .right(px(40.))
                .gap(px(4.))
                .children(screens.iter().map(|track| {
                    let id = track.id.clone();
                    Button::new(SharedString::from(format!("call-screen-{}", track.id)))
                        .outline()
                        .h(px(22.))
                        .px(px(8.))
                        .text_size(px(11.))
                        .label(self.track_owner(call, track))
                        .selected(track.id == shown.id)
                        .accessibility_label(format!(
                            "Show {}'s screen",
                            self.track_owner(call, track)
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.call_screen_focus = Some(id.clone());
                            if matches!(this.call_focus, Some(CallFocus::Screen(_))) {
                                this.call_focus = Some(CallFocus::Screen(id.clone()));
                            }
                            cx.notify();
                        }))
                }))
        });
        let id = shown.id.clone();
        let focus_button = Button::new("call-screen-focus")
            .ghost()
            .size(px(22.))
            .rounded(px(5.))
            .bg(gpui_kit::black().opacity(0.55))
            .text_color(gpui_kit::white())
            .icon(
                Icon::new(if focused {
                    IconName::Minimize
                } else {
                    IconName::Maximize
                })
                .size(px(12.)),
            )
            .accessibility_label(if focused {
                format!("Show everyone, leave focus on {owner}'s screen")
            } else {
                format!("Focus on {owner}'s screen")
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                let key = CallFocus::Screen(id.clone());
                this.call_focus = if this.call_focus.as_ref() == Some(&key) {
                    None
                } else {
                    Some(key)
                };
                cx.notify();
            }));
        Some(
            div()
                .id("call-screen")
                .role(Role::Group)
                .aria_label(format!("{owner}'s screen"))
                .relative()
                .w_full()
                .min_w_0()
                .h(px(height))
                .rounded(px(10.))
                .overflow_hidden()
                .bg(gpui_kit::black())
                .child(view)
                .child(
                    h_flex()
                        .absolute()
                        .bottom(px(8.))
                        .left(px(8.))
                        .gap(px(5.))
                        .px(px(7.))
                        .py(px(3.))
                        .rounded(px(5.))
                        .bg(gpui_kit::black().opacity(0.55))
                        .text_color(gpui_kit::white())
                        .text_size(px(11.))
                        .child(Icon::new(IconName::ScreenShare).size(px(12.)))
                        .child(div().truncate().child(format!("{owner}'s screen"))),
                )
                .children(switcher)
                .child(
                    div()
                        .absolute()
                        .top(px(8.))
                        .right(px(8.))
                        .child(focus_button),
                )
                .into_any_element(),
        )
    }

    /// Your own shared screen as a tile, so you can see what others see.
    fn own_screen_tile(
        &self,
        call: &CallState,
        (width, height): (f32, f32),
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let track = call
            .video_tracks
            .iter()
            .find(|t| t.local && t.source == VideoSource::Screen)?;
        let view = self.call_tiles.get(&track.id)?.clone();
        Some(
            div()
                .id("call-tile-own-screen")
                .role(Role::Group)
                .aria_label("Your screen")
                .relative()
                .flex_none()
                .w(px(width))
                .h(px(height))
                .rounded(px(10.))
                .overflow_hidden()
                .bg(gpui_kit::black())
                .border_2()
                .border_color(cx.theme().border)
                .child(view)
                .child(
                    h_flex()
                        .absolute()
                        .bottom(px(6.))
                        .left(px(6.))
                        .gap(px(4.))
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(5.))
                        .bg(gpui_kit::black().opacity(0.55))
                        .text_color(gpui_kit::white())
                        .text_size(px(11.))
                        .child(Icon::new(IconName::ScreenShare).size(px(11.)))
                        .child("Your screen"),
                )
                .into_any_element(),
        )
    }

    /// The person being rung in a direct call, before they answer.
    fn callee_tile(
        &self,
        call: &CallState,
        (width, height): (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let room = self
            .snapshot
            .rooms
            .iter()
            .find(|room| room.id == call.room_id);
        let name = self.room_name(&call.room_id);
        let seed = room
            .and_then(|room| room.partner.clone())
            .unwrap_or_else(|| call.room_id.clone());
        let avatar = room.and_then(|room| room.avatar.clone());
        v_flex()
            .id("call-tile-callee")
            .role(Role::Group)
            .aria_label(format!("{name}, ringing"))
            .flex_none()
            .w(px(width))
            .h(px(height))
            .rounded(px(10.))
            .border_2()
            .border_dashed()
            .border_color(cx.theme().border)
            .items_center()
            .justify_center()
            .gap(px(6.))
            .child(div().opacity(0.6).child(self.avatar_image(
                avatar.as_deref(),
                &seed,
                &name,
                layout::tile_avatar(width, height),
                layout::tile_avatar(width, height) / 2.,
                cx,
            )))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(cx.theme().muted_foreground)
                    .child("Ringing…"),
            )
            .into_any_element()
    }

    fn call_stage(&self, call: &CallState, cx: &mut Context<Self>) -> AnyElement {
        let voice_channel = self.is_voice_channel(&call.room_id);
        let palette = theme::palette(cx);
        let muted_fg = cx.theme().muted_foreground;
        let (title, mut detail) = self.call_status(call);
        let ended = !live(call);
        if !ended {
            match call.local.screen {
                ScreenShare::Choosing => {
                    detail = Some("Choose a window or screen to share".into());
                }
                ScreenShare::Live => {
                    detail = Some(match detail {
                        Some(people) => format!("Sharing your screen · {people}"),
                        None => "Sharing your screen".into(),
                    });
                }
                ScreenShare::Off => {}
            }
        }
        let full = !ended && self.call_fills_window();
        // Layout is in design points, so divide window pixels by the UI scale
        // (the Settings size and the base scale both apply to every `px`).
        let scale = theme::ui_scale();
        let view = self.call_stage_size.get();
        let (view_w, view_h) = (
            f32::from(view.width) / scale,
            f32::from(view.height) / scale,
        );
        // Inline, the call sits above the chat at a height you can drag.
        let stage_h = layout::clamp_stage_height(
            self.preferences
                .calls
                .stage_height
                .map(f32::from)
                .unwrap_or_else(|| layout::default_stage_height(view_h)),
            view_h,
        );
        // The tile area as laid out last frame; before the first layout, an
        // estimate from the window.
        let measured = self.call_area_size.get();
        let (area_w, area_h) = if measured.width > px(0.) && measured.height > px(0.) {
            (
                f32::from(measured.width) / scale,
                f32::from(measured.height) / scale,
            )
        } else if full {
            (view_w, view_h - CONTROLS_ROOM)
        } else {
            // Rail, room list and gutters sit beside the conversation.
            ((view_w - 360.).max(360.), stage_h - BAR_HEIGHT)
        };
        // Tiles keep a margin inside the area.
        let (fit_w, fit_h) = ((area_w - 24.).max(120.), (area_h - 20.).max(80.));
        // You first, then everyone else in membership order; with follow on,
        // the speaker leads the others.
        let following = self.preferences.calls.follow_speaker;
        let mut people: Vec<&Participant> = call.participants.iter().collect();
        people.sort_by_key(|p| {
            (
                !self.is_local(p),
                !(following && self.call_follow.picked() == Some(p.id.as_str())),
            )
        });
        let screen_track = if ended { None } else { self.shown_screen(call) };
        let find = |user: &str, device: &str| {
            people
                .iter()
                .copied()
                .find(|p| p.user_id == user && p.device_id == device)
        };
        // What is large: a person you focused, the screen someone shares, the
        // person being followed, or the grid. Your own choice is never overridden.
        let main = if ended {
            Main::Grid
        } else if let Some(CallFocus::Person(user, device)) = &self.call_focus
            && let Some(person) = find(user, device)
        {
            Main::Person(person, false)
        } else if let Some(track) = screen_track {
            Main::Screen(
                track,
                matches!(&self.call_focus, Some(CallFocus::Screen(id)) if id == &track.id),
            )
        } else if following
            && let Some(person) = self
                .call_follow
                .picked()
                .and_then(|id| people.iter().copied().find(|p| p.id == id))
        {
            Main::Person(person, true)
        } else {
            Main::Grid
        };
        let ringing_direct =
            matches!(call.phase, CallPhase::Ringing { .. }) && call.kind == CallKind::Direct;
        let reconnecting_dim = call.phase == CallPhase::Reconnecting;
        let own_screen = call
            .video_tracks
            .iter()
            .any(|t| t.local && t.source == VideoSource::Screen) as usize;
        // Everyone else beside or under the spotlight; the rail scrolls once
        // it holds more than fits.
        let strip = |cx: &mut Context<Self>,
                     skip: Option<&Participant>,
                     spot: layout::Spotlight| {
            let shown: Vec<&Participant> = people
                .iter()
                .copied()
                .filter(|p| {
                    skip.is_none_or(|s| (&p.user_id, &p.device_id) != (&s.user_id, &s.device_id))
                })
                .collect();
            let size = spot.strip;
            let count = (shown.len() + own_screen) as f32;
            let tiles = shown
                .into_iter()
                .map(|p| self.call_tile(p, call, size, cx))
                .collect::<Vec<_>>();
            let own = self.own_screen_tile(call, size, cx);
            match spot.rail {
                layout::Rail::Side => {
                    let fits = count * (size.1 + layout::GAP) - layout::GAP <= fit_h;
                    div()
                        .id("call-strip")
                        .flex_none()
                        .w(px(size.0))
                        .h_full()
                        .overflow_y_scroll()
                        .child(
                            v_flex()
                                .gap(px(layout::GAP))
                                .when(fits, |col| col.h_full().justify_center())
                                .children(tiles)
                                .children(own),
                        )
                        .into_any_element()
                }
                layout::Rail::Bottom => {
                    let fits = count * (size.0 + layout::GAP) - layout::GAP <= fit_w;
                    div()
                        .id("call-strip")
                        .flex_none()
                        .w_full()
                        .overflow_x_scroll()
                        .child(
                            h_flex()
                                .gap(px(layout::GAP))
                                .when(fits, |row| row.w_full().justify_center())
                                .when(!fits, |row| row.flex_none())
                                .children(tiles)
                                .children(own),
                        )
                        .into_any_element()
                }
            }
        };
        // The spotlight with its rail beside or under it.
        let arrange = |main: AnyElement, rail: Option<AnyElement>, spot: layout::Spotlight| {
            let main = div()
                .flex()
                .items_center()
                .justify_center()
                .w(px(spot.main_area.0))
                .h(px(spot.main_area.1))
                .child(main);
            match spot.rail {
                layout::Rail::Side => h_flex()
                    .size_full()
                    .justify_center()
                    .gap(px(layout::GAP))
                    .child(main)
                    .children(rail),
                layout::Rail::Bottom => v_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .gap(px(layout::GAP))
                    .child(main)
                    .children(rail),
            }
            .when(reconnecting_dim, |stage| stage.opacity(0.5))
            .into_any_element()
        };
        // Announced to screen readers through the status line.
        let mode = match &main {
            Main::Person(person, true) => Some(format!(
                "Following the speaker, showing {}",
                self.person_name(person)
            )),
            Main::Person(person, false) => Some(format!("Focused on {}", self.person_name(person))),
            Main::Screen(track, _) => Some(format!(
                "Showing {}'s screen",
                self.track_owner(call, track)
            )),
            Main::Grid if following && !ended => Some("Following the speaker".to_owned()),
            Main::Grid => None,
        };
        let others_than = |focus: Option<&Participant>| {
            people
                .iter()
                .filter(|p| {
                    focus.is_none_or(|s| (&p.user_id, &p.device_id) != (&s.user_id, &s.device_id))
                })
                .count()
                + own_screen
        };
        let tiles: Option<AnyElement> = match &main {
            _ if ended || people.is_empty() => None,
            Main::Person(focus, _) => {
                let spot = layout::spotlight(others_than(Some(focus)), fit_w, fit_h);
                let rail = (spot.strip.1 > 0.).then(|| strip(cx, Some(focus), spot));
                Some(arrange(
                    self.call_tile(focus, call, spot.main, cx),
                    rail,
                    spot,
                ))
            }
            Main::Screen(track, focused) => {
                let others = if *focused { 0 } else { others_than(None) };
                let spot = layout::spotlight(others, fit_w, fit_h);
                self.screen_presentation(call, track, spot.main_area.1, *focused, cx)
                    .map(|screen| {
                        let rail = (spot.strip.1 > 0.).then(|| strip(cx, None, spot));
                        arrange(screen, rail, spot)
                    })
            }
            // One other person: they fill the stage and you sit in a corner.
            Main::Grid
                if people.len() == 2
                    && own_screen == 0
                    && !ringing_direct
                    && people.iter().any(|p| self.is_local(p)) =>
            {
                let (you, them): (Vec<&Participant>, Vec<&Participant>) =
                    people.iter().copied().partition(|p| self.is_local(p));
                let size = layout::fit_grid(1, fit_w, fit_h);
                let pip = layout::picture_in_picture(size.0, size.1);
                Some(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(reconnecting_dim, |stage| stage.opacity(0.5))
                        .child(
                            div()
                                .relative()
                                .w(px(size.0))
                                .h(px(size.1))
                                .child(self.call_tile(them[0], call, size, cx))
                                .child(
                                    div()
                                        .id("call-picture-in-picture")
                                        .absolute()
                                        .right(px(12.))
                                        .bottom(px(12.))
                                        .rounded(px(10.))
                                        .shadow_lg()
                                        .child(self.call_tile(you[0], call, pip, cx)),
                                ),
                        )
                        .into_any_element(),
                )
            }
            Main::Grid => {
                let overflow = people.len().saturating_sub(MAX_TILES);
                let shown = if overflow > 0 {
                    MAX_TILES - 1
                } else {
                    people.len()
                };
                let count = shown + own_screen + ringing_direct as usize + (overflow > 0) as usize;
                let size = layout::fit_grid(count, fit_w, fit_h);
                Some(
                    h_flex()
                        .size_full()
                        .flex_wrap()
                        .justify_center()
                        .content_center()
                        .items_center()
                        .gap(px(layout::GAP))
                        .when(reconnecting_dim, |row| row.opacity(0.5))
                        .children(
                            people
                                .iter()
                                .take(shown)
                                .map(|p| self.call_tile(p, call, size, cx))
                                .collect::<Vec<_>>(),
                        )
                        .children(self.own_screen_tile(call, size, cx))
                        .when(ringing_direct, |row| {
                            row.child(self.callee_tile(call, size, cx))
                        })
                        .when(overflow > 0, |row| {
                            row.child(
                                v_flex()
                                    .id("call-tile-more")
                                    .role(Role::Group)
                                    .aria_label(format!("{} more people", overflow + 1))
                                    .flex_none()
                                    .w(px(size.0))
                                    .h(px(size.1))
                                    .rounded(px(10.))
                                    .bg(cx.theme().secondary)
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(muted_fg)
                                    .child(format!("+{}", overflow + 1)),
                            )
                        })
                        .into_any_element(),
                )
            }
        };
        // The tiles fill this area; it measures itself so the next layout
        // fits it exactly.
        let area = tiles.map(|tiles| {
            let cell = self.call_area_size.clone();
            div()
                .id("call-area")
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .px(px(12.))
                .py(px(10.))
                .child(
                    canvas(
                        move |bounds, window, _| {
                            if cell.get() != bounds.size {
                                cell.set(bounds.size);
                                window.refresh();
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .child(tiles)
        });
        let notice = (!ended)
            .then(|| {
                call.events
                    .iter()
                    .rev()
                    .find(|(serial, _)| *serial > self.call_event_seen)
            })
            .flatten()
            .map(|(serial, event)| {
                let name = |id: &str| {
                    call.devices
                        .inputs
                        .iter()
                        .chain(&call.devices.outputs)
                        .chain(&call.devices.cameras)
                        .find(|d| d.id == id)
                        .map(|d| d.name.clone())
                        .unwrap_or_else(|| "the system default".into())
                };
                let text = match event {
                    CallEvent::DeviceFallback {
                        kind, to: Some(to), ..
                    } => format!(
                        "Your {} was disconnected. Now using {}.",
                        device_word(*kind),
                        name(to)
                    ),
                    CallEvent::DeviceFallback { kind, to: None, .. } => match kind {
                        DeviceKind::Input => {
                            "Your microphone was disconnected, so you're muted.".into()
                        }
                        DeviceKind::Output => "Your speaker was disconnected.".into(),
                        DeviceKind::Camera => {
                            "Your camera was disconnected, so it's turned off.".into()
                        }
                    },
                    CallEvent::PermissionRevoked { kind, .. } => match kind {
                        DeviceKind::Input => {
                            "Microphone access was turned off, so you're muted.".into()
                        }
                        DeviceKind::Camera => {
                            "Camera access was turned off, so your camera is off.".into()
                        }
                        DeviceKind::Output => "Speaker access was turned off.".into(),
                    },
                    CallEvent::ControlFailed(error) => call_error_text(*error).into(),
                };
                let serial = *serial;
                h_flex()
                    .id("call-notice")
                    .role(Role::Alert)
                    .aria_label(text.clone())
                    .mx(px(16.))
                    .mt(px(10.))
                    .px(px(10.))
                    .py(px(6.))
                    .gap(px(8.))
                    .rounded(px(7.))
                    .bg(palette.warning_background)
                    .text_size(px(12.))
                    .child(
                        Icon::new(IconName::TriangleAlert)
                            .size(px(13.))
                            .text_color(palette.warning),
                    )
                    .child(div().flex_1().min_w_0().child(text))
                    .child(
                        Button::new("call-notice-close")
                            .ghost()
                            .size(px(20.))
                            .icon(Icon::new(IconName::Close).size(px(12.)))
                            .accessibility_label("Dismiss")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.call_event_seen = serial;
                                cx.notify();
                            })),
                    )
            });
        let reconnecting = call.phase == CallPhase::Reconnecting;
        let picker = (!ended)
            .then(|| self.screen_picker_view(call, cx))
            .flatten();
        let status = v_flex()
            .id("call-status")
            .role(Role::Status)
            .aria_label({
                let mut spoken = match &detail {
                    Some(detail) => format!("{title}, {detail}"),
                    None => title.clone(),
                };
                if let Some(mode) = &mode {
                    spoken.push_str(". ");
                    spoken.push_str(mode);
                }
                if full {
                    spoken.push_str(". Full screen");
                }
                spoken
            })
            .flex_1()
            .min_w_0()
            .child(
                h_flex()
                    .gap(px(6.))
                    .child(
                        Icon::new(if ended {
                            IconName::PhoneOff
                        } else if reconnecting {
                            IconName::WifiOff
                        } else {
                            IconName::Phone
                        })
                        .size(px(14.))
                        .text_color(if ended {
                            muted_fg
                        } else if reconnecting {
                            palette.warning
                        } else {
                            palette.online
                        }),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    ),
            )
            .children(detail.map(|detail| {
                div()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(muted_fg)
                    .child(detail)
            }));
        let controls = if ended {
            let room = call.room_id.clone();
            let again = !matches!(
                call.phase,
                CallPhase::Ended(EndReason::RoomLeft | EndReason::Logout)
            );
            let video = call.local.video;
            // Others still in the call: rejoin it rather than ring again.
            let rejoin = self
                .snapshot
                .room_calls
                .get(&call.room_id)
                .is_some_and(|active| !active.participants.is_empty());
            h_flex()
                .gap(px(6.))
                .when(again, |row| {
                    row.child(
                        Button::new("call-again")
                            .outline()
                            .h(px(28.))
                            .px(px(10.))
                            .label(if rejoin { "Rejoin" } else { "Call Again" })
                            .disabled(self.live_call().is_some())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if rejoin {
                                    this.join_room_call(room.clone(), cx)
                                } else {
                                    this.begin_call(room.clone(), video, cx)
                                }
                            })),
                    )
                })
                .child(
                    Button::new("call-close")
                        .ghost()
                        .size(px(28.))
                        .icon(Icon::new(IconName::Close).size(px(14.)))
                        .accessibility_label("Close")
                        .tooltip("Close")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.call_end_dismissed = true;
                            cx.notify();
                        })),
                )
        } else {
            let muted = call.local.muted;
            let camera = call.local.video;
            let screen = call.local.screen;
            let connecting = matches!(call.phase, CallPhase::Starting);
            h_flex()
                .gap(px(6.))
                .child(
                    Button::new("call-mute")
                        .outline()
                        .size(px(32.))
                        .rounded(px(16.))
                        .icon(
                            Icon::new(if muted {
                                IconName::MicOff
                            } else {
                                IconName::Mic
                            })
                            .size(px(15.)),
                        )
                        .selected(muted)
                        .disabled(connecting)
                        .accessibility_label(if muted { "Unmute" } else { "Mute" })
                        .tooltip(hint(
                            if muted { "Unmute" } else { "Mute" },
                            Action::ToggleMute,
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let result = this.set_muted(!muted);
                            this.call_result(result, cx)
                        })),
                )
                .when(!voice_channel, |view| {
                    view.child(
                        Button::new("call-camera")
                            .outline()
                            .size(px(32.))
                            .rounded(px(16.))
                            .icon(
                                Icon::new(if camera {
                                    IconName::Video
                                } else {
                                    IconName::VideoOff
                                })
                                .size(px(15.)),
                            )
                            .selected(!camera)
                            .disabled(connecting)
                            .accessibility_label(if camera {
                                "Turn camera off"
                            } else {
                                "Turn camera on"
                            })
                            .tooltip(hint(
                                if camera {
                                    "Turn Camera Off"
                                } else {
                                    "Turn Camera On"
                                },
                                Action::ToggleCamera,
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let result = this.set_video(!camera);
                                this.call_result(result, cx)
                            })),
                    )
                })
                .when(!voice_channel, |view| {
                    view.child(
                        Button::new("call-screen-share")
                            .outline()
                            .size(px(32.))
                            .rounded(px(16.))
                            .icon(
                                Icon::new(if screen == ScreenShare::Off {
                                    IconName::ScreenShare
                                } else {
                                    IconName::ScreenShareOff
                                })
                                .size(px(15.)),
                            )
                            .selected(screen != ScreenShare::Off || self.screen_picker.is_some())
                            .disabled(connecting)
                            .accessibility_label(match screen {
                                ScreenShare::Off => "Share screen",
                                ScreenShare::Choosing => "Cancel screen sharing",
                                ScreenShare::Live => "Stop sharing screen",
                            })
                            .tooltip(hint(
                                match screen {
                                    ScreenShare::Off => "Share Screen",
                                    ScreenShare::Choosing => "Cancel Sharing",
                                    ScreenShare::Live => "Stop Sharing",
                                },
                                Action::ToggleScreenShare,
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let result = this.toggle_screen(screen == ScreenShare::Off, cx);
                                this.call_result(result, cx)
                            })),
                    )
                })
                .child(self.call_settings_menu(call, full, cx))
                .child(
                    Button::new("call-leave")
                        .danger()
                        .h(px(32.))
                        .px(px(12.))
                        .rounded(px(16.))
                        .accessibility_label(if ringing_direct {
                            "Cancel call"
                        } else {
                            "Leave call"
                        })
                        .tooltip(hint(
                            if ringing_direct {
                                "Cancel Call"
                            } else {
                                "Leave Call"
                            },
                            Action::LeaveCall,
                        ))
                        .child(
                            h_flex()
                                .gap(px(5.))
                                .child(Icon::new(IconName::PhoneOff).size(px(14.)))
                                .child(if ringing_direct { "Cancel" } else { "Leave" }),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let result = this.leave_call();
                            this.call_result(result, cx)
                        })),
                )
        };
        let bar = h_flex()
            .flex_none()
            .h(px(BAR_HEIGHT))
            .px(px(16.))
            .gap(px(12.))
            .child(status)
            .child(controls);
        // Choosers and notices float over the top of the tiles, so they never
        // push the tiles or the controls out of the stage.
        let overlay = |picker: Option<AnyElement>, notice| {
            v_flex()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .items_center()
                .child(
                    v_flex()
                        .w_full()
                        .max_w(px(560.))
                        .children(picker)
                        .children(notice),
                )
        };
        if full {
            // The call fills the window; the bar floats and fades after a pause.
            let pinned = self.call_controls_pinned || self.call_menu.is_some();
            let visible = self
                .call_controls
                .visible(std::time::Instant::now(), pinned);
            let floating = div()
                .absolute()
                .bottom(px(20.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    bar.id("call-controls")
                        .rounded(px(26.))
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().popover)
                        .shadow_lg()
                        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                            this.call_controls_pinned = *hovered;
                            this.poke_controls(true, cx);
                        })),
                );
            return div()
                .id("call-stage")
                .role(Role::Region)
                .aria_label("Call, full screen")
                .relative()
                .size_full()
                .bg(cx.theme().background)
                .overflow_hidden()
                .on_mouse_move(
                    cx.listener(|this, _: &MouseMoveEvent, _, cx| this.poke_controls(false, cx)),
                )
                .on_key_down(
                    cx.listener(|this, _: &KeyDownEvent, _, cx| this.poke_controls(false, cx)),
                )
                .child(
                    v_flex()
                        .size_full()
                        .pt(px(6.))
                        .pb(px(CONTROLS_ROOM))
                        .children(area),
                )
                .child(overlay(picker, notice))
                .child(motion::fade_toggle(
                    floating,
                    SharedString::from(format!("call-controls-{visible}")),
                    visible,
                    self.snapshot.reduce_motion,
                ))
                .into_any_element();
        }
        let stage = match area {
            // Tiles: a fixed, draggable height with the controls under them.
            Some(area) => v_flex()
                .h(px(stage_h))
                .relative()
                .child(area)
                .child(overlay(picker, notice))
                .child(bar)
                .child(self.stage_divider(stage_h, view_h, cx)),
            // Ended or still connecting: only the status and controls.
            None => v_flex().children(picker).children(notice).child(bar),
        };
        motion::rise(
            stage
                .id("call-stage")
                .role(Role::Region)
                .aria_label("Call")
                .flex_none()
                .border_b_1()
                .border_color(cx.theme().border),
            "call-stage-motion",
            self.snapshot.reduce_motion,
        )
    }

    /// The handle between the call and the chat. Drag it to give the call
    /// more or less room; double-click to return to the default height.
    fn stage_divider(&self, stage_h: f32, view_h: f32, cx: &mut Context<Self>) -> AnyElement {
        let resize = self.call_resize.clone();
        let dragging = resize.get().is_some();
        let view = cx.entity().downgrade();
        div()
            .id("call-stage-divider")
            .role(Role::Splitter)
            .aria_label("Resize the call")
            .test_support()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(-4.))
            .h(px(8.))
            .cursor(CursorStyle::ResizeUpDown)
            .flex()
            .items_center()
            .group("call-stage-divider")
            .child(
                div()
                    .w_full()
                    .h(px(2.))
                    .when(dragging, |line| line.bg(cx.theme().primary))
                    .group_hover("call-stage-divider", |line| {
                        line.bg(cx.theme().primary.opacity(0.6))
                    }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if event.click_count >= 2 {
                        this.call_resize.set(None);
                        this.preferences.calls.stage_height = None;
                        this.save_preferences(window, cx);
                    } else {
                        this.call_resize
                            .set(Some((f32::from(event.position.y), stage_h)));
                    }
                    cx.notify();
                }),
            )
            // While dragging, follow the pointer anywhere in the window.
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        if resize.get().is_none() {
                            return;
                        }
                        let moved = view.clone();
                        let moving = resize.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            let Some((start_y, start_h)) = moving.get() else {
                                return;
                            };
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            let delta = (f32::from(event.position.y) - start_y) / theme::ui_scale();
                            let height = layout::clamp_stage_height(start_h + delta, view_h);
                            let _ = moved.update(cx, |this, cx| {
                                this.preferences.calls.stage_height = Some(height as u16);
                                cx.notify();
                            });
                        });
                        let ended = view.clone();
                        let ending = resize.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble || ending.get().is_none() {
                                return;
                            }
                            ending.set(None);
                            let _ = ended.update(cx, |this, cx| {
                                this.save_preferences(window, cx);
                                cx.notify();
                            });
                        });
                    },
                )
                .absolute()
                .size_0(),
            )
            .into_any_element()
    }

    /// Whether sharing needs our own chooser: the OS has no picker of its own
    /// (macOS and Wayland do; X11 and Windows don't).
    fn needs_source_picker(&self) -> bool {
        self.live_call()
            .and_then(|call| call.screen_backend)
            .is_some_and(|backend| !backend.uses_system_picker())
    }

    /// Starts or stops sharing. Where the OS can't ask which screen or window,
    /// starting opens the chooser instead; clicking again closes it.
    pub(crate) fn toggle_screen(
        &mut self,
        start: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), CallError> {
        use twayblade_core::calls::SourceKind;
        if start && self.needs_source_picker() {
            if self.screen_picker.is_some() {
                self.screen_picker = None;
            } else {
                self.screen_picker = Some(SourceKind::Screen);
                if !self.preview {
                    self.request_screen_sources(SourceKind::Screen)?;
                }
            }
            cx.notify();
            return Ok(());
        }
        self.screen_picker = None;
        self.set_screen_share(start)
    }

    /// Releases stills whose source is gone or changed, or whose tab is not shown.
    fn prune_screen_stills(&self, call: &CallState, cx: &mut Context<Self>) {
        let shown = self.screen_picker;
        let mut stills = self.screen_stills.borrow_mut();
        let mut kept = Vec::with_capacity(stills.len());
        for still in stills.drain(..) {
            let listed = shown == Some(still.selection.kind)
                && call.screen_sources.iter().any(|source| {
                    source.selection == still.selection
                        && source
                            .thumbnail
                            .as_ref()
                            .is_some_and(|t| Arc::ptr_eq(&t.bgra, &still.frame))
                });
            if listed {
                kept.push(still);
            } else {
                cx.drop_image(still.image, None);
            }
        }
        *stills = kept;
    }

    /// The GPU image for a source's still, uploaded once per frame.
    fn screen_still(
        &self,
        source: &twayblade_core::calls::ScreenSource,
    ) -> Option<Arc<RenderImage>> {
        let thumbnail = source.thumbnail.as_ref()?;
        let mut stills = self.screen_stills.borrow_mut();
        if let Some(still) = stills.iter().find(|still| {
            still.selection == source.selection && Arc::ptr_eq(&still.frame, &thumbnail.bgra)
        }) {
            return Some(still.image.clone());
        }
        // Stills are BGRA, which is what GPUI uploads.
        let buffer =
            image::RgbaImage::from_raw(thumbnail.width, thumbnail.height, thumbnail.bgra.to_vec())?;
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        stills.push(ScreenStill {
            selection: source.selection,
            frame: thumbnail.bgra.clone(),
            image: image.clone(),
        });
        Some(image)
    }

    /// The screen and window chooser, above the call controls.
    fn screen_picker_view(&self, call: &CallState, cx: &mut Context<Self>) -> Option<AnyElement> {
        use twayblade_core::calls::SourceKind;
        self.prune_screen_stills(call, cx);
        let kind = self.screen_picker?;
        let muted_fg = cx.theme().muted_foreground;
        let sources: Vec<_> = call
            .screen_sources
            .iter()
            .filter(|source| source.selection.kind == kind)
            .collect();
        let tab = |tab: SourceKind, label: &'static str, id: &'static str| {
            Button::new(id)
                .ghost()
                .xsmall()
                .flex_1()
                .h(px(22.))
                .rounded(px(5.))
                .label(label)
                .selected(kind == tab)
                .when(kind == tab, |button| {
                    button.bg(theme::palette(cx).pill).shadow_xs()
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.screen_picker = Some(tab);
                    if !this.preview {
                        let result = this.request_screen_sources(tab);
                        this.call_result(result, cx);
                    }
                    cx.notify();
                }))
        };
        let noun = match kind {
            SourceKind::Screen => "screens",
            SourceKind::Window => "windows",
        };
        let rows = sources.iter().enumerate().map(|(index, source)| {
            let selection = source.selection;
            let title = source.title.clone().filter(|t| !t.trim().is_empty());
            let name = title.unwrap_or_else(|| match kind {
                SourceKind::Screen => format!("Screen {}", index + 1),
                SourceKind::Window => format!("Window {}", index + 1),
            });
            // A 16:10 frame for the still (or the icon when there is none),
            // so rows line up whatever the source's shape.
            let still = self.screen_still(source);
            let preview = div()
                .flex_none()
                .w(px(64.))
                .h(px(40.))
                .rounded(px(4.))
                .overflow_hidden()
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().secondary)
                .flex()
                .items_center()
                .justify_center()
                .map(|frame| match still {
                    Some(image) => {
                        frame.child(img(image).size_full().object_fit(ObjectFit::Contain))
                    }
                    None => frame.child(
                        Icon::new(match kind {
                            SourceKind::Screen => IconName::Monitor,
                            SourceKind::Window => IconName::AppWindow,
                        })
                        .size(px(14.))
                        .text_color(muted_fg),
                    ),
                });
            Button::new(SharedString::from(format!("share-source-{index}")))
                .ghost()
                .h(px(48.))
                .w_full()
                .justify_start()
                .px(px(6.))
                .accessibility_label(format!("Share {name}"))
                .child(
                    h_flex()
                        .gap(px(10.))
                        .w_full()
                        .child(preview)
                        .child(div().flex_1().min_w_0().truncate().text_left().child(name)),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.screen_picker = None;
                    let result = this.share_screen_source(selection);
                    this.call_result(result, cx);
                }))
        });
        Some(motion::rise(
            v_flex()
                .id("screen-picker")
                .role(Role::Group)
                .aria_label("Choose what to share")
                .mx(px(16.))
                .mt(px(10.))
                .p(px(10.))
                .gap(px(8.))
                .rounded(px(9.))
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().popover)
                .child(
                    h_flex()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Choose what to share"),
                        )
                        .child(
                            Button::new("screen-picker-refresh")
                                .ghost()
                                .size(px(22.))
                                .icon(Icon::new(IconName::RefreshCw).size(px(12.)))
                                .accessibility_label(format!("Refresh {noun}"))
                                .tooltip(format!("Refresh {noun}"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !this.preview
                                        && let Some(kind) = this.screen_picker
                                    {
                                        let result = this.request_screen_sources(kind);
                                        this.call_result(result, cx);
                                    }
                                })),
                        )
                        .child(
                            Button::new("screen-picker-cancel")
                                .ghost()
                                .size(px(22.))
                                .icon(Icon::new(IconName::Close).size(px(12.)))
                                .accessibility_label("Cancel sharing")
                                .tooltip("Cancel")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.screen_picker = None;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    h_flex()
                        .p(px(2.))
                        .gap(px(2.))
                        .rounded(px(7.))
                        .bg(cx.theme().secondary)
                        .child(tab(SourceKind::Screen, "Screens", "screen-picker-screens"))
                        .child(tab(SourceKind::Window, "Windows", "screen-picker-windows")),
                )
                .child(
                    v_flex()
                        .id("screen-picker-list")
                        .max_h(px(220.))
                        .overflow_y_scroll()
                        .children(rows)
                        .when(sources.is_empty(), |list| {
                            list.child(
                                div()
                                    .py(px(8.))
                                    .px(px(8.))
                                    .text_size(px(12.))
                                    .text_color(muted_fg)
                                    .child(format!("No {noun} found.")),
                            )
                        }),
                ),
            "screen-picker-motion",
            self.snapshot.reduce_motion,
        ))
    }

    /// Shows the full-screen controls and restarts their hide timer. `force`
    /// restarts it even for a tiny move (used when the pointer leaves the bar
    /// or a menu closes).
    pub(crate) fn poke_controls(&mut self, force: bool, cx: &mut Context<Self>) {
        if !self.call_fills_window() {
            return;
        }
        let now = std::time::Instant::now();
        let pinned = self.call_controls_pinned || self.call_menu.is_some();
        let was_visible = self.call_controls.visible(now, pinned);
        if self.call_controls.activity(now, force) {
            self.call_controls_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(CONTROLS_IDLE + std::time::Duration::from_millis(50))
                    .await;
                let _ = this.update(cx, |_, cx| cx.notify());
            }));
        }
        if !was_visible || force {
            cx.notify();
        }
    }

    /// The call alone, filling the window. Used while the call is full screen.
    pub(crate) fn call_full_screen_view(&self, cx: &mut Context<Self>) -> AnyElement {
        match self.live_call() {
            Some(call) => self.call_stage(call, cx),
            None => div().size_full().into_any_element(),
        }
    }

    /// Turns "follow the speaker" on or off and saves the choice.
    pub(crate) fn toggle_follow_speaker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on = !self.preferences.calls.follow_speaker;
        self.preferences.calls.follow_speaker = on;
        if !on {
            self.call_follow.reset();
        }
        self.save_preferences(window, cx);
        cx.notify();
    }

    /// The one menu for everything that isn't mute, camera, share or leave:
    /// following the speaker, full screen and the devices.
    fn call_settings_menu(
        &self,
        call: &CallState,
        full: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use gpui_kit::component::menu::DropdownMenu;
        let devices = call.devices.clone();
        let local = call.local.clone();
        let following = self.preferences.calls.follow_speaker;
        // Following only means something with two or more other people.
        let can_follow = call
            .participants
            .iter()
            .filter(|p| !self.is_local(p))
            .count()
            >= 2;
        let weak = cx.entity().downgrade();
        Button::new("call-settings")
            .outline()
            .size(px(32.))
            .rounded(px(16.))
            .icon(Icon::new(IconName::Settings).size(px(15.)))
            .accessibility_label("Call settings")
            .tooltip("Call Settings")
            .dropdown_menu_with_anchor(Anchor::BottomRight, move |mut menu, window, cx| {
                if can_follow {
                    let weak = weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new("Follow the Speaker")
                            .checked(following)
                            .on_click(move |_, window, cx| {
                                let _ = weak
                                    .update(cx, |this, cx| this.toggle_follow_speaker(window, cx));
                            }),
                    );
                }
                {
                    let weak = weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(if full {
                            "Exit Full Screen"
                        } else {
                            "Full Screen"
                        })
                        .icon(if full {
                            IconName::Minimize
                        } else {
                            IconName::Maximize
                        })
                        .on_click(move |_, window, cx| {
                            let _ = weak
                                .update(cx, |this, cx| this.toggle_call_full_screen(window, cx));
                        }),
                    );
                }
                let sections: [(
                    &str,
                    &Vec<twayblade_core::calls::CallDevice>,
                    &Option<String>,
                    DeviceKind,
                ); 3] = [
                    (
                        "Microphone",
                        &devices.inputs,
                        &local.input_device,
                        DeviceKind::Input,
                    ),
                    (
                        "Speaker",
                        &devices.outputs,
                        &local.output_device,
                        DeviceKind::Output,
                    ),
                    (
                        "Camera",
                        &devices.cameras,
                        &local.camera,
                        DeviceKind::Camera,
                    ),
                ];
                menu = menu.separator();
                for (title, list, selected, kind) in sections {
                    if list.is_empty() {
                        continue;
                    }
                    let list = list.clone();
                    let selected = selected.clone();
                    let weak = weak.clone();
                    menu = menu.submenu_with_icon(
                        Some(Icon::new(match kind {
                            DeviceKind::Input => IconName::Mic,
                            DeviceKind::Output => IconName::Volume2,
                            DeviceKind::Camera => IconName::Video,
                        })),
                        title,
                        window,
                        cx,
                        move |mut menu, _, _| {
                            for device in &list {
                                let weak = weak.clone();
                                let id = device.id.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(device.name.clone())
                                        .checked(selected.as_deref() == Some(&device.id))
                                        .on_click(move |_, _, cx| {
                                            let _ = weak.update(cx, |this, cx| {
                                                let result = match kind {
                                                    DeviceKind::Input => {
                                                        this.select_input(id.clone())
                                                    }
                                                    DeviceKind::Output => {
                                                        this.select_output(id.clone())
                                                    }
                                                    DeviceKind::Camera => {
                                                        this.select_camera(id.clone())
                                                    }
                                                };
                                                this.call_result(result, cx)
                                            });
                                        }),
                                );
                            }
                            menu
                        },
                    );
                }
                menu
            })
            .into_any_element()
    }

    /// Incoming calls the card can show: not for the room you're already in a call in.
    fn shown_incoming(&self) -> impl Iterator<Item = &IncomingCall> {
        let busy_room = self.live_call().map(|call| call.room_id.as_str());
        self.snapshot
            .incoming_calls
            .iter()
            .filter(move |call| busy_room != Some(call.room_id.as_str()))
    }

    /// Rings while the card shows a ringing call, unless you're already in a
    /// call, the room is muted or notification sound is off.
    pub(crate) fn sync_ringtone(&mut self) {
        let ring = !self.preview
            && self.preferences.notifications.sound
            && self.live_call().is_none()
            && self.shown_incoming().any(|call| {
                call.ringing
                    && call.notify_type == NotifyType::Ring
                    && self.snapshot.notifications.room_mode(&call.room_id)
                        != twayblade_core::notifications::RoomMode::Mute
            });
        if !ring {
            self.ringtone = None;
        } else if self.ringtone.is_none() {
            self.ringtone = twayblade_platform::ringtone::start();
        }
    }

    /// Keyboard shortcuts act on the current call or the call on the card.
    pub(crate) fn call_shortcut(
        &mut self,
        shortcut: CallShortcut,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if self.preview {
            return;
        }
        let incoming = self
            .shown_incoming()
            .next()
            .map(|call| (call.room_id.clone(), call.notify_type == NotifyType::Ring));
        let current = self.live_call().map(|call| {
            (
                call.local.muted,
                call.local.video,
                call.local.screen,
                matches!(call.phase, CallPhase::Starting),
            )
        });
        let result = match (shortcut, current, incoming) {
            (CallShortcut::Answer, None, Some((room, _))) => {
                if let Some(window) = window {
                    self.answer(room, false, window, cx);
                }
                return;
            }
            (CallShortcut::Decline, _, Some((room, true))) => self.decline_call(room),
            (CallShortcut::Decline, _, Some((room, false))) => self.dismiss_incoming(room),
            (_, Some((_, _, _, true)), _) => return,
            (CallShortcut::Mute, Some((muted, ..)), _) => self.set_muted(!muted),
            (CallShortcut::Camera, Some((_, video, ..)), _) => self.set_video(!video),
            (CallShortcut::Screen, Some((_, _, screen, _)), _) => {
                self.toggle_screen(screen == ScreenShare::Off, cx)
            }
            (CallShortcut::Leave, Some(_), _) => self.leave_call(),
            _ => return,
        };
        self.call_result(result, cx);
    }

    /// A card for the newest incoming call, over the window's top-right corner.
    pub(crate) fn incoming_call_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut calls = self.shown_incoming();
        let call: &IncomingCall = calls.next()?;
        let more = calls.count();
        let direct = self
            .snapshot
            .rooms
            .iter()
            .find(|room| room.id == call.room_id)
            .is_some_and(|room| room.direct);
        let room_avatar = self
            .snapshot
            .rooms
            .iter()
            .find(|room| room.id == call.room_id)
            .and_then(|room| room.avatar.clone());
        let video = call.kind == CallIntent::Video;
        let ring = call.notify_type == NotifyType::Ring;
        let (title, detail) = if direct {
            (
                call.caller_name.clone(),
                if video {
                    "Incoming video call"
                } else {
                    "Incoming call"
                }
                .to_owned(),
            )
        } else {
            (
                call.room_name.clone(),
                format!(
                    "{} started {}",
                    call.caller_name,
                    if video { "a video call" } else { "a call" }
                ),
            )
        };
        let room = call.room_id.clone();
        let actions = if ring {
            let (decline, audio, with_video) = (room.clone(), room.clone(), room.clone());
            h_flex()
                .gap(px(6.))
                .child(
                    Button::new("incoming-decline")
                        .danger()
                        .flex_1()
                        .h(px(28.))
                        .tooltip(hint("Decline", Action::DeclineCall))
                        .child(
                            h_flex()
                                .gap(px(5.))
                                .child(Icon::new(IconName::PhoneOff).size(px(13.)))
                                .child("Decline"),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let result = this.decline_call(decline.clone());
                            this.call_result(result, cx)
                        })),
                )
                .child(
                    Button::new("incoming-accept")
                        .success()
                        .flex_1()
                        .h(px(28.))
                        .tooltip(hint("Answer with audio", Action::AnswerCall))
                        .child(
                            h_flex()
                                .gap(px(5.))
                                .child(Icon::new(IconName::Phone).size(px(13.)))
                                .child(if video { "Audio" } else { "Accept" }),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.answer(audio.clone(), false, window, cx)
                        })),
                )
                .when(video, |row| {
                    row.child(
                        Button::new("incoming-video")
                            .success()
                            .flex_1()
                            .h(px(28.))
                            .child(
                                h_flex()
                                    .gap(px(5.))
                                    .child(Icon::new(IconName::Video).size(px(13.)))
                                    .child("Video"),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.answer(with_video.clone(), true, window, cx)
                            })),
                    )
                })
        } else {
            let (dismiss, join) = (room.clone(), room.clone());
            h_flex()
                .gap(px(6.))
                .child(
                    Button::new("incoming-dismiss")
                        .outline()
                        .flex_1()
                        .h(px(28.))
                        .label("Dismiss")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let result = this.dismiss_incoming(dismiss.clone());
                            this.call_result(result, cx)
                        })),
                )
                .child(
                    Button::new("incoming-join")
                        .primary()
                        .flex_1()
                        .h(px(28.))
                        .label("Join")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.answer(join.clone(), false, window, cx)
                        })),
                )
        };
        Some(
            div()
                .absolute()
                .top(px(12.))
                .right(px(12.))
                .child(motion::rise(
                    v_flex()
                        .id("incoming-call")
                        .role(Role::Alert)
                        .aria_label(format!("{title}, {detail}"))
                        .occlude()
                        .w(px(300.))
                        .p(px(12.))
                        .gap(px(10.))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().popover)
                        .shadow_lg()
                        .child(
                            h_flex()
                                .gap(px(10.))
                                .child(self.avatar_image(
                                    if direct { room_avatar.as_deref() } else { None },
                                    if direct {
                                        &call.caller_user
                                    } else {
                                        &call.room_id
                                    },
                                    &title,
                                    36.,
                                    if direct { 18. } else { 8. },
                                    cx,
                                ))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(title),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(12.))
                                                .text_color(cx.theme().muted_foreground)
                                                .child(detail),
                                        ),
                                ),
                        )
                        .child(actions)
                        .when(more > 0, |card| {
                            card.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(if more == 1 {
                                        "1 more incoming call".to_owned()
                                    } else {
                                        format!("{more} more incoming calls")
                                    }),
                            )
                        }),
                    SharedString::from(format!("incoming-{}", call.event_id)),
                    self.snapshot.reduce_motion,
                ))
                .into_any_element(),
        )
    }
}

impl MatrixApp {
    /// Sample call states for
    /// `--preview-call[-group|-ringing|-ended|-reconnecting|-screen|-sharing]` and
    /// `--preview-incoming`. Never shown with a live account.
    pub(crate) fn preview_call(&mut self, flag: &str) {
        use twayblade_core::calls::{ActiveCall, CallDevice, CallDevices, LocalCallState};
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or_default();
        let person =
            |user: &str, name: Option<&str>, speaking: Option<bool>, muted: bool| Participant {
                user_id: user.into(),
                device_id: "PREVIEW".into(),
                display_name: name.map(Into::into),
                // Preview participants use default playback state.
                id: format!("{user}:PREVIEW"),
                playback: Default::default(),
                speaking,
                muted: Some(muted),
                video: Some(false),
                connection_quality: None,
                media_blocked: false,
                screen: false,
            };
        if flag == "--preview-incoming" {
            let call = |room: &str, room_name: &str, user: &str, name: &str, video, ring, at| {
                IncomingCall {
                    room_id: room.into(),
                    room_name: room_name.into(),
                    caller_user: user.into(),
                    caller_device: Some("PREVIEW".into()),
                    caller_name: name.into(),
                    kind: if video {
                        CallIntent::Video
                    } else {
                        CallIntent::Audio
                    },
                    notify_type: if ring {
                        NotifyType::Ring
                    } else {
                        NotifyType::Notification
                    },
                    event_id: format!("$preview-{room}"),
                    since: now - at,
                    expires: now + 60_000,
                    verified: true,
                    ringing: ring,
                }
            };
            self.snapshot.incoming_calls = vec![
                call(
                    "alex",
                    "Alex",
                    "@alex:preview.invalid",
                    "Alex",
                    true,
                    true,
                    0,
                ),
                call(
                    "critique",
                    "Critique",
                    "@sam:preview.invalid",
                    "Sam",
                    false,
                    false,
                    5_000,
                ),
            ];
            return;
        }
        let group = matches!(
            flag,
            "--preview-call-group" | "--preview-call-video" | "--preview-call-fullscreen"
        );
        let direct = flag == "--preview-call-ringing";
        let room = if direct { "alex" } else { "general" };
        let sharing = flag == "--preview-call-sharing";
        let mut you = person(&self.snapshot.user_id.clone(), Some("You"), None, false);
        you.screen = sharing;
        let mut participants = vec![you];
        if !direct {
            let mut alex = person("@alex:preview.invalid", Some("Alex"), Some(true), false);
            alex.screen = flag == "--preview-call-screen";
            participants.push(alex);
            participants.push(person(
                "@sam:preview.invalid",
                Some("Sam"),
                Some(false),
                true,
            ));
            // A one-to-one call: Alex only.
            if flag == "--preview-call-direct" {
                participants.pop();
            }
            if group {
                for (user, name) in [
                    ("@kai:preview.invalid", "Kai"),
                    ("@mira:preview.invalid", "Mira"),
                ] {
                    participants.push(person(user, Some(name), Some(false), false));
                }
            }
        }
        // Cameras on for the video and full-screen previews.
        let cameras_on = matches!(
            flag,
            "--preview-call-video" | "--preview-call-fullscreen" | "--preview-call-direct"
        );
        if cameras_on {
            for p in &mut participants {
                p.video = Some(true);
            }
        }
        if flag == "--preview-call-volume" {
            for p in &mut participants {
                match p.user_id.as_str() {
                    "@alex:preview.invalid" => {
                        let _ = p.playback.set_volume(0.6);
                    }
                    "@sam:preview.invalid" => p.playback.muted = true,
                    _ => {}
                }
            }
            // Show the menu open, as a capture of the volume controls.
            self.call_menu = Some("@alex:preview.invalid:PREVIEW".into());
        }
        if flag == "--preview-call-fullscreen" {
            self.call_full_screen = true;
        }
        if flag == "--preview-call-picker" {
            self.screen_picker = Some(twayblade_core::calls::SourceKind::Screen);
        }
        let device = |id: &str, name: &str| CallDevice {
            id: id.into(),
            name: name.into(),
        };
        let phase = match flag {
            "--preview-call-ringing" => CallPhase::Ringing {
                since: now,
                expires: now + 90_000,
            },
            "--preview-call-ended" => CallPhase::Ended(EndReason::Failed),
            "--preview-call-reconnecting" => CallPhase::Reconnecting,
            _ => CallPhase::Connected,
        };
        let events = if flag == "--preview-call" {
            vec![(
                1,
                CallEvent::DeviceFallback {
                    kind: DeviceKind::Input,
                    from: "usb".into(),
                    to: Some("builtin".into()),
                },
            )]
        } else {
            Vec::new()
        };
        let mut video_tracks = Vec::new();
        let shared = match flag {
            "--preview-call-screen" => {
                Some(("preview-screen-alex", "@alex:preview.invalid", false))
            }
            "--preview-call-sharing" => {
                Some(("local:screen:preview", self.snapshot.user_id.as_str(), true))
            }
            _ => None,
        };
        if let Some((id, user, local)) = shared {
            video_tracks.push(CallVideoTrack {
                id: id.into(),
                user_id: user.into(),
                device_id: "PREVIEW".into(),
                local,
                source: VideoSource::Screen,
            });
            if let Some(frame) = preview_screen(1600, 1000) {
                self.preview_frames
                    .insert(id.into(), LatestFrame::fixed(frame));
            }
        }
        if cameras_on {
            for (index, p) in participants.iter().enumerate() {
                let local = p.user_id == self.snapshot.user_id;
                let id = format!("preview-camera-{index}");
                video_tracks.push(CallVideoTrack {
                    id: id.clone(),
                    user_id: p.user_id.clone(),
                    device_id: p.device_id.clone(),
                    local,
                    source: VideoSource::Camera,
                });
                if let Some(frame) = preview_camera(1280, 720, index as u32) {
                    self.preview_frames.insert(id, LatestFrame::fixed(frame));
                }
            }
        }
        self.snapshot.call = Some(CallState {
            ticket: None,
            screen_backend: (flag == "--preview-call-picker")
                .then_some(twayblade_core::calls::ScreenBackend::X11),
            screen_sources: if flag == "--preview-call-picker" {
                use twayblade_core::calls::{ScreenSelection, ScreenSource, SourceKind};
                // Generated stills; the last window has none, as when a
                // source gives no frame in time.
                let full = preview_screen(1600, 1000);
                let still = |width: u32, height: u32| {
                    let full = full.as_ref()?;
                    let mut bgra = Vec::with_capacity((width * height * 4) as usize);
                    for y in 0..height {
                        for x in 0..width {
                            let at = ((y * full.height / height) * full.width
                                + x * full.width / width)
                                as usize
                                * 4;
                            bgra.extend_from_slice(&full.bgra[at..at + 4]);
                        }
                    }
                    Some(twayblade_core::calls::Thumbnail {
                        width,
                        height,
                        bgra: bgra.into(),
                    })
                };
                [
                    (
                        SourceKind::Screen,
                        1,
                        Some("DP-1 · 2560 × 1440"),
                        still(192, 108),
                    ),
                    (
                        SourceKind::Screen,
                        2,
                        Some("HDMI-1 · 1920 × 1080"),
                        still(192, 108),
                    ),
                    (
                        SourceKind::Window,
                        3,
                        Some("Design review · Firefox"),
                        still(192, 120),
                    ),
                    (SourceKind::Window, 4, Some("Terminal"), None),
                ]
                .map(|(kind, id, title, thumbnail)| ScreenSource {
                    selection: ScreenSelection { kind, id },
                    title: title.map(Into::into),
                    thumbnail,
                })
                .to_vec()
            } else {
                Vec::new()
            },
            events,
            local: LocalCallState {
                muted: false,
                video: false,
                input_device: Some("builtin".into()),
                output_device: Some("speakers".into()),
                camera: None,
                screen: if sharing {
                    ScreenShare::Live
                } else {
                    ScreenShare::Off
                },
            },
            devices: CallDevices {
                inputs: vec![device("builtin", "MacBook Pro Microphone")],
                outputs: vec![device("speakers", "MacBook Pro Speakers")],
                cameras: vec![device("facetime", "FaceTime HD Camera")],
            },
            video_tracks: video_tracks.clone(),
            room_id: room.into(),
            kind: if direct {
                CallKind::Direct
            } else {
                CallKind::Group
            },
            phase,
            participants: participants.clone(),
            muted: Some(false),
            video: Some(false),
            screen_sharing: Some(sharing),
            error: (flag == "--preview-call-ended").then_some(CallError::ReconnectTimeout),
        });
        self.snapshot.room_calls.insert(
            room.into(),
            ActiveCall {
                participants,
                started_ms: Some(now - 754_000),
                expires_ms: None,
            },
        );
        // A call in another room shows the join button there.
        if flag == "--preview-call" {
            self.snapshot.room_calls.insert(
                "research".into(),
                ActiveCall {
                    participants: vec![person("@sam:preview.invalid", Some("Sam"), None, false)],
                    started_ms: Some(now),
                    expires_ms: None,
                },
            );
        }
        self.navigation.selected_room = Some(room.into());
        self.snapshot.selected_room = room.into();
    }
}

/// A generated stand-in for a camera: a soft gradient with a head and
/// shoulders silhouette. Preview captures only.
fn preview_camera(width: u32, height: u32, seed: u32) -> Option<twayblade_core::calls::VideoFrame> {
    let tints = [
        (70u32, 110u32, 150u32),
        (120, 90, 140),
        (90, 130, 110),
        (150, 110, 90),
    ];
    let (tr, tg, tb) = tints[seed as usize % tints.len()];
    let mut bgra = vec![0u8; width as usize * height as usize * 4];
    let (cx, cy) = (width as f32 / 2., height as f32 * 0.42);
    for y in 0..height {
        for x in 0..width {
            let fade = 0.55 + 0.45 * (y as f32 / height as f32);
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let head = (dx * dx + dy * dy).sqrt() < height as f32 * 0.17;
            let (sx, sy) = (
                dx / (width as f32 * 0.24),
                (y as f32 - height as f32 * 0.98) / (height as f32 * 0.42),
            );
            let body = sx * sx + sy * sy < 1.;
            let (r, g, b) = if head || body {
                (225u32, 205u32, 190u32)
            } else {
                (
                    (tr as f32 * fade) as u32,
                    (tg as f32 * fade) as u32,
                    (tb as f32 * fade) as u32,
                )
            };
            let at = (y as usize * width as usize + x as usize) * 4;
            bgra[at..at + 4].copy_from_slice(&[b as u8, g as u8, r as u8, 255]);
        }
    }
    twayblade_core::calls::VideoFrame::new(width, height, 0, 0, bgra).ok()
}

/// A generated stand-in for a shared window: title bar, sidebar, text lines
/// and one accent block. Preview captures only.
fn preview_screen(width: u32, height: u32) -> Option<twayblade_core::calls::VideoFrame> {
    let mut bgra = vec![0u8; width as usize * height as usize * 4];
    let lines = |y: u32| y % 34 < 12;
    for y in 0..height {
        for x in 0..width {
            let (r, g, b) = if y < 52 {
                (222, 222, 226)
            } else if x < 340 {
                if (90..440).contains(&y) && lines(y - 90) && (32..280).contains(&x) {
                    (172, 172, 180)
                } else {
                    (236, 236, 240)
                }
            } else if (120..420).contains(&y) && (420..1100).contains(&x) {
                (64, 120, 230)
            } else if (480..940).contains(&y)
                && lines(y - 480)
                && x >= 420
                && x < width - 180 - (y % 7) * 60
            {
                (190, 190, 196)
            } else {
                (250, 250, 252)
            };
            let at = (y as usize * width as usize + x as usize) * 4;
            bgra[at..at + 4].copy_from_slice(&[b, g, r, 255]);
        }
    }
    twayblade_core::calls::VideoFrame::new(width, height, 0, 0, bgra).ok()
}

/// Hide a call-tile control until the pointer is over its tile (`group`) or
/// the control has keyboard focus; `None` leaves it shown.
fn reveal_on_hover(button: Button, group: Option<SharedString>) -> Button {
    match group {
        Some(group) => button
            .opacity(0.)
            .group_hover(group, |style| style.opacity(1.))
            .focus_visible(|style| style.opacity(1.)),
        None => button,
    }
}

/// The glow around someone who is talking: `inset` keeps it inside a tile,
/// where neighbouring tiles and scrolling rails can't clip it.
fn aura(color: Hsla, blur: f32, strength: f32, inset: bool) -> BoxShadow {
    BoxShadow {
        color: color.opacity(strength),
        offset: point(px(0.), px(0.)),
        blur_radius: px(blur),
        spread_radius: px(if inset { 1. } else { 2. }),
        inset,
    }
}

#[cfg(test)]
mod fit_tests {
    use super::camera_fit;
    use gpui_kit::ObjectFit;

    #[test]
    fn cameras_fill_tiles_of_their_shape_and_letterbox_otherwise() {
        // 16:9 camera, 16:9 tile: fills exactly, rounded, nothing copied.
        assert!(matches!(
            camera_fit(1280, 720, Some(16. / 9.)),
            ObjectFit::Fill
        ));
        // Within a few percent (640x360 into a 1.75 tile) still fills.
        assert!(matches!(camera_fit(640, 360, Some(1.75)), ObjectFit::Fill));
        // A portrait phone in a wide tile is letterboxed, not stretched.
        assert!(matches!(
            camera_fit(720, 1280, Some(16. / 9.)),
            ObjectFit::Contain
        ));
        // Before the tile has been laid out.
        assert!(matches!(camera_fit(1280, 720, None), ObjectFit::Contain));
    }
}
