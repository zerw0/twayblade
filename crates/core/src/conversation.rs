//! SDK timeline projection and send queue; never log event content.

use crate::{
    auth::Account,
    room_state::{Member, MembersState, room_members},
};
use futures_util::{Stream, StreamExt};
use matrix_sdk::ruma::{RoomId, UserId, events::room::message::MessageType};
use matrix_sdk_ui::timeline::{
    EventSendState, EventTimelineItem, MsgLikeContent, Profile, ReactionsByKeyBySender, RoomExt,
    Timeline, TimelineDetails, TimelineEventShieldState, TimelineEventShieldStateCode,
    TimelineFocus, TimelineItem, TimelineItemContent, TimelineReadReceiptTracking,
    VirtualTimelineItem,
};
use std::sync::Arc;

mod open;
mod previews;
pub use previews::{PreviewSize, TimelinePreview};
mod editing;
pub use editing::EditError;
mod attachments;
mod polls;
mod unread;
mod viewer;
pub use attachments::{AttachmentDraft, AttachmentError, opens_as_program, sanitize_filename};
pub use polls::{MAX_ANSWERS, MIN_ANSWERS, Poll, PollAnswer, PollDraft};
pub use viewer::{ImageError, ViewerImage, decode_viewer_image};
pub(crate) use viewer::{decode_gallery_thumbnail, decode_viewer_bytes};

/// What a timeline row represents. The frontend owns the wording.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MessageKind {
    #[default]
    Text,
    Emote,
    Notice,
    Image,
    File,
    Undecryptable,
    Redacted,
    /// Someone joined, left, was invited, … (`MessageRow::membership`).
    Membership,
    /// A poll (`MessageRow::poll`).
    Poll,
    /// An `m.sticker`; its picture loads like an image preview.
    Sticker,
    /// A voice message (`MessageRow::voice`).
    Voice,
}

/// A membership change in the timeline; the frontend words it (#104).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MembershipKind {
    Joined,
    Left,
    Invited,
    InvitationAccepted,
    InvitationRejected,
    InvitationRevoked,
    Kicked,
    Banned,
    KickedAndBanned,
    Unbanned,
    Knocked,
    KnockAccepted,
    KnockRetracted,
    KnockDenied,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Membership {
    pub kind: MembershipKind,
    /// The member it happened to; the row's sender is who did it.
    pub target: String,
    pub target_name: String,
}

/// The SDK's change, or None for no-ops and unknown changes, which stay hidden.
pub(crate) fn membership_kind(
    change: matrix_sdk_ui::timeline::MembershipChange,
) -> Option<MembershipKind> {
    use matrix_sdk_ui::timeline::MembershipChange as Change;
    Some(match change {
        Change::Joined => MembershipKind::Joined,
        Change::Left => MembershipKind::Left,
        Change::Invited => MembershipKind::Invited,
        Change::InvitationAccepted => MembershipKind::InvitationAccepted,
        Change::InvitationRejected => MembershipKind::InvitationRejected,
        Change::InvitationRevoked => MembershipKind::InvitationRevoked,
        Change::Kicked => MembershipKind::Kicked,
        Change::Banned => MembershipKind::Banned,
        Change::KickedAndBanned => MembershipKind::KickedAndBanned,
        Change::Unbanned => MembershipKind::Unbanned,
        Change::Knocked => MembershipKind::Knocked,
        Change::KnockAccepted => MembershipKind::KnockAccepted,
        Change::KnockRetracted => MembershipKind::KnockRetracted,
        Change::KnockDenied => MembershipKind::KnockDenied,
        Change::None | Change::Error | Change::NotImplemented => return None,
    })
}

/// Something the SDK can't vouch for about a message in an encrypted room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrustWarning {
    /// Readable by the servers involved, although the room is encrypted.
    NotEncrypted,
    /// The sender was verified and their cryptographic identity has changed.
    IdentityChanged,
    /// The keys belong to someone other than the claimed sender.
    SenderMismatch,
    /// Sent from a device its owner hasn't verified.
    UnverifiedDevice,
    /// Sent from a device that is unknown or was deleted.
    UnknownDevice,
    /// The key came from an indirect source, such as key backup. Common and
    /// usually harmless.
    Unconfirmed,
}

/// People the user never verified are not reported (the SDK's lax policy), so
/// every value is worth showing.
fn trust_warning(state: TimelineEventShieldState) -> Option<TrustWarning> {
    use TimelineEventShieldStateCode as Code;
    let code = match state {
        TimelineEventShieldState::Red { code } | TimelineEventShieldState::Grey { code } => code,
        TimelineEventShieldState::None => return None,
    };
    match code {
        Code::SentInClear => Some(TrustWarning::NotEncrypted),
        Code::VerificationViolation => Some(TrustWarning::IdentityChanged),
        Code::MismatchedSender => Some(TrustWarning::SenderMismatch),
        Code::UnsignedDevice => Some(TrustWarning::UnverifiedDevice),
        Code::UnknownDevice => Some(TrustWarning::UnknownDevice),
        Code::AuthenticityNotGuaranteed => Some(TrustWarning::Unconfirmed),
        Code::UnverifiedIdentity => None,
    }
}

/// State events are never encrypted and a deleted message has nothing left to
/// vouch for, so neither is reported.
fn event_trust(event: &EventTimelineItem, kind: MessageKind) -> Option<TrustWarning> {
    if matches!(kind, MessageKind::Membership | MessageKind::Redacted) {
        return None;
    }
    trust_warning(event.get_shield(false))
}

#[derive(Clone, Default)]
pub struct MessageRow {
    pub id: String,
    pub sender: String,
    pub display_name: String,
    /// Sender's `mxc://` avatar in this room, once the SDK has the profile.
    pub sender_avatar: Option<String>,
    pub timestamp_ms: i64,
    /// Plain text; never log this or reply excerpts.
    pub body: String,
    pub rich: Option<Arc<crate::rich_text::RichText>>,
    pub kind: MessageKind,
    pub edited: bool,
    /// SDK edit capability, restricted to sent text/notice/emote events.
    pub editable: bool,
    /// Our own sent message of any kind, which Delete may redact.
    pub deletable: bool,
    pub delivery: DeliveryState,
    pub reply: Option<ReplyTarget>,
    /// Event ID of the message this one replies to, for jumping to it.
    pub reply_to: Option<String>,
    pub reactions: Vec<Reaction>,
    pub thread_replies: u32,
    pub thread_unread: u64,
    pub read_by: Vec<String>,
    pub attachment: Option<Attachment>,
    pub upload_percent: Option<u8>,
    pub can_retry: bool,
    pub event_id: Option<String>,
    pub new_messages: bool,
    /// Set for `MessageKind::Membership`.
    pub membership: Option<Membership>,
    /// Set for `MessageKind::Poll`.
    pub poll: Option<Poll>,
    /// Set for `MessageKind::Voice`.
    pub voice: Option<Voice>,
    /// Set when the message's encryption or sender can't be vouched for.
    pub trust: Option<TrustWarning>,
}

/// A voice message's length and loudness outline (MSC3245).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Voice {
    pub duration_ms: u64,
    /// 0–1 per point, oldest first; empty when the sender sent none.
    pub waveform: Vec<f32>,
}

/// Voice details of an `m.audio` message marked as a voice message.
fn voice_of(message: &MessageType) -> Option<Voice> {
    let MessageType::Audio(audio) = message else {
        return None;
    };
    audio.voice.as_ref()?;
    let details = audio.audio.as_ref();
    let duration_ms = details
        .map(|d| d.duration)
        .or_else(|| audio.info.as_ref().and_then(|i| i.duration))
        .map_or(0, |d| d.as_millis() as u64);
    let waveform = details
        .map(|d| {
            d.waveform
                .iter()
                .map(|amplitude| (u64::from(amplitude.get()) as f32 / 1024.).min(1.))
                .collect()
        })
        .unwrap_or_default();
    Some(Voice {
        duration_ms,
        waveform,
    })
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum DeliveryState {
    #[default]
    Remote,
    Queued,
    Failed,
    Sent,
}

#[derive(Clone)]
pub enum ReplyTarget {
    Ready { sender: String, excerpt: String },
    Pending,
    Unavailable,
}

#[derive(Clone)]
pub struct Reaction {
    pub key: String,
    pub count: usize,
    pub mine: bool,
    /// Distinct Matrix user IDs, sorted for stable snapshots. Resolve names
    /// from room members in the frontend; retain IDs when profiles are absent.
    pub senders: Vec<String>,
}

#[derive(Clone, Default)]
pub struct Attachment {
    pub preview_png: Option<Arc<Vec<u8>>>,
    /// Not downloaded because automatic download is off here (#174).
    pub download_needed: bool,
    pub filename: String,
    pub size: Option<u64>,
}

/// Time allowed for one attempt at opening a room's timeline.
pub(crate) const OPEN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// Pause before reopening: 1 s, doubling, at most 30 s.
fn open_retry_delay(attempt: u32) -> std::time::Duration {
    std::time::Duration::from_secs((1u64 << attempt.min(5)).min(30))
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum TimelineStatus {
    Loading,
    /// Opening the room timed out; another attempt is under way.
    Retrying,
    #[default]
    Ready,
    Unavailable,
    Failed,
    HistoryFailed,
}

#[derive(Debug, thiserror::Error)]
pub enum ConversationError {
    #[error("empty_message")]
    EmptyMessage,
    #[error("voice_channel_has_no_messages")]
    VoiceOnly,
    #[error("queue_failed")]
    Queue,
    #[error(transparent)]
    Formatting(#[from] crate::rich_text::FormattingError),
    #[error("pagination_failed")]
    Pagination,
    #[error("event_unavailable")]
    Unavailable,
    #[error("reaction_failed")]
    Reaction,
    #[error("retry_failed")]
    Retry,
    #[error("cancel_failed")]
    Cancel,
    #[error("receipt_failed")]
    Receipt,
    #[error("invalid_poll")]
    InvalidPoll,
}

#[derive(Clone)]
pub struct Conversation {
    timeline: Arc<Timeline>,
    read_updates: Option<tokio::sync::broadcast::Sender<(String, Option<String>)>>,
    root: Option<String>,
    /// The account's media cache switch (#174).
    media_cache: Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Clone)]
pub struct ConversationSnapshot {
    pub thread_root: Option<String>,
    pub unread: u64,
    pub generation: u64,
    pub account_instance: u128,
    pub room_id: String,
    pub conversation: Option<Conversation>,
    pub messages: Vec<MessageRow>,
    pub status: TimelineStatus,
    pub members: Vec<Member>,
    pub members_state: MembersState,
    pub typing: Vec<crate::room_state::TypingUser>,
    pub typing_others: usize,
}

impl Conversation {
    /// Sends `body`; picked `mentions` still in the text become links and
    /// `m.mentions`.
    pub async fn send(
        &self,
        body: String,
        mentions: &[crate::rich_text::Mention],
    ) -> Result<(), ConversationError> {
        self.ensure_text_channel()?;
        if body.trim().is_empty() {
            return Err(ConversationError::EmptyMessage);
        }
        self.timeline
            .send(crate::rich_text::compose_with_mentions(body, mentions)?.into())
            .await
            .map(|_| ())
            .map_err(|_| ConversationError::Queue)
    }

    /// Queues any message-like content on this timeline.
    pub(crate) async fn send_content(
        &self,
        content: matrix_sdk::ruma::events::AnyMessageLikeEventContent,
    ) -> Result<(), ConversationError> {
        self.timeline
            .send(content)
            .await
            .map(|_| ())
            .map_err(|_| ConversationError::Queue)
    }

    pub(crate) fn ensure_text_channel(&self) -> Result<(), ConversationError> {
        if crate::channels::ChannelKind::of(self.timeline.room())
            == crate::channels::ChannelKind::Voice
        {
            Err(ConversationError::VoiceOnly)
        } else {
            Ok(())
        }
    }

    /// Sends `body` as a reply quoting `in_reply_to`. The SDK adds the reply
    /// relation, the quoted sender's mention and, in a thread, the thread.
    pub async fn send_reply(
        &self,
        body: String,
        in_reply_to: &str,
        mentions: &[crate::rich_text::Mention],
    ) -> Result<(), ConversationError> {
        self.ensure_text_channel()?;
        if body.trim().is_empty() {
            return Err(ConversationError::EmptyMessage);
        }
        let event = matrix_sdk::ruma::OwnedEventId::try_from(in_reply_to)
            .map_err(|_| ConversationError::Queue)?;
        let composed = crate::rich_text::compose_with_mentions(body, mentions)?;
        let mut content =
            matrix_sdk::ruma::events::room::message::RoomMessageEventContentWithoutRelation::new(
                composed.msgtype,
            );
        // The SDK adds the quoted sender to these.
        content.mentions = composed.mentions;
        self.timeline
            .send_reply(content, event)
            .await
            .map(|_| ())
            .map_err(|_| ConversationError::Queue)
    }

    pub async fn older(&self) -> Result<bool, ConversationError> {
        self.timeline
            .paginate_backwards(30)
            .await
            .map_err(|_| ConversationError::Pagination)
    }

    pub async fn mark_read(&self, event_id: &str) -> Result<(), ConversationError> {
        let event_id = matrix_sdk::ruma::EventId::parse(event_id)
            .map_err(|_| ConversationError::Unavailable)?;
        if !self.timeline.is_threaded() {
            self.timeline
                .send_multiple_receipts(
                    matrix_sdk::room::Receipts::new().fully_read_marker(event_id.clone()),
                )
                .await
                .map_err(|_| ConversationError::Receipt)?;
        }
        // The SDK infers Main or the thread ID from this timeline's focus.
        // An unthreaded/fully-read marker here would clear closed-thread unread.
        self.timeline
            .send_single_receipt(
                matrix_sdk::ruma::api::client::receipt::create_receipt::v3::ReceiptType::Read,
                event_id,
            )
            .await
            .map(|_| ())
            .map_err(|_| ConversationError::Receipt)?;
        if let Some(updates) = &self.read_updates {
            let _ = updates.send((
                self.timeline.room().room_id().to_string(),
                self.root.clone(),
            ));
        }
        Ok(())
    }

    pub async fn unread(&self, root: &str) -> Result<u64, ConversationError> {
        let root =
            matrix_sdk::ruma::EventId::parse(root).map_err(|_| ConversationError::Unavailable)?;
        let room = self.timeline.room();
        let (cache, _guard) = room
            .client()
            .event_cache()
            .ok_or(ConversationError::Unavailable)?
            .thread(room.room_id(), &root)
            .await
            .map_err(|_| ConversationError::Unavailable)?;
        cache
            .num_unread_messages()
            .await
            .map_err(|_| ConversationError::Unavailable)
    }

    pub async fn toggle_reaction(&self, id: &str, key: &str) -> Result<(), ConversationError> {
        self.ensure_text_channel()?;
        let items = self.timeline.items().await;
        let event = items
            .iter()
            .find(|item| item.unique_id().0 == id)
            .and_then(|item| item.as_event())
            .ok_or(ConversationError::Unavailable)?;
        self.timeline
            .toggle_reaction(&event.identifier(), key)
            .await
            .map(|_| ())
            .map_err(|_| ConversationError::Reaction)
    }

    async fn failed_handle(
        &self,
        id: &str,
    ) -> Result<matrix_sdk::send_queue::SendHandle, ConversationError> {
        let items = self.timeline.items().await;
        let event = items
            .iter()
            .find(|item| item.unique_id().0 == id)
            .and_then(|item| item.as_event())
            .ok_or(ConversationError::Unavailable)?;
        if !matches!(
            event.send_state(),
            Some(EventSendState::SendingFailed { .. })
        ) {
            return Err(ConversationError::Unavailable);
        }
        event
            .local_echo_send_handle()
            .ok_or(ConversationError::Unavailable)
    }

    pub async fn retry(&self, id: &str) -> Result<(), ConversationError> {
        self.ensure_text_channel()?;
        self.failed_handle(id)
            .await?
            .unwedge()
            .await
            .map_err(|_| ConversationError::Retry)?;
        // Recoverable errors disable this room's SDK queue; retry must resume it.
        self.timeline.room().send_queue().set_enabled(true);
        Ok(())
    }

    pub async fn cancel(&self, id: &str) -> Result<(), ConversationError> {
        match self.failed_handle(id).await?.abort().await {
            Ok(true) => Ok(()),
            Ok(false) => Err(ConversationError::Unavailable),
            Err(_) => Err(ConversationError::Cancel),
        }
    }
}

fn sender_name(profile: &TimelineDetails<Profile>, sender: &UserId) -> String {
    match profile {
        TimelineDetails::Ready(profile) => profile.display_name.as_ref().map(|name| {
            if profile.display_name_ambiguous {
                format!("{name} ({sender})")
            } else {
                name.clone()
            }
        }),
        _ => None,
    }
    .unwrap_or_else(|| sender.to_string())
}

fn plain_excerpt(body: &str) -> String {
    let mut chars = body
        .split_whitespace()
        .enumerate()
        .flat_map(|(ix, word)| (ix > 0).then_some(' ').into_iter().chain(word.chars()));
    let mut excerpt: String = chars.by_ref().take(120).collect();
    if chars.next().is_some() {
        excerpt.push('…');
    }
    excerpt
}

fn attachment(filename: &str, size: Option<matrix_sdk::ruma::UInt>) -> Option<Attachment> {
    Some(Attachment {
        preview_png: None,
        download_needed: false,
        // Shown as it will be saved: no paths, reserved names or characters
        // that reorder the text to disguise the file's type.
        filename: sanitize_filename(filename),
        size: size.map(u64::from),
    })
}

fn message_content(msgtype: &MessageType) -> (MessageKind, String, Option<Attachment>) {
    match msgtype {
        MessageType::Emote(message) => (MessageKind::Emote, message.body.clone(), None),
        MessageType::Notice(message) => (MessageKind::Notice, message.body.clone(), None),
        // An image's body is its caption, when it has one besides the filename.
        MessageType::Image(message) => (
            MessageKind::Image,
            message.caption().unwrap_or_default().to_owned(),
            attachment(
                message.filename(),
                message.info.as_ref().and_then(|i| i.size),
            ),
        ),
        MessageType::File(message) => (
            MessageKind::File,
            String::new(),
            attachment(
                message.filename(),
                message.info.as_ref().and_then(|i| i.size),
            ),
        ),
        // Until inline playback exists (post-1.0), audio and video are files to save,
        // not text: their `body` is only a filename or caption.
        MessageType::Audio(message) => (
            MessageKind::File,
            String::new(),
            attachment(
                message.filename(),
                message.info.as_ref().and_then(|i| i.size),
            ),
        ),
        MessageType::Video(message) => (
            MessageKind::File,
            String::new(),
            attachment(
                message.filename(),
                message.info.as_ref().and_then(|i| i.size),
            ),
        ),
        _ => (MessageKind::Text, msgtype.body().to_owned(), None),
    }
}

fn reply_target(content: &MsgLikeContent) -> Option<ReplyTarget> {
    content
        .in_reply_to
        .as_ref()
        .map(|reply| match &reply.event {
            TimelineDetails::Ready(event) => ReplyTarget::Ready {
                sender: sender_name(&event.sender_profile, &event.sender),
                excerpt: event
                    .content
                    .as_message()
                    .map(|message| plain_excerpt(message.body()))
                    .unwrap_or_default(),
            },
            TimelineDetails::Error(_) => ReplyTarget::Unavailable,
            _ => ReplyTarget::Pending,
        })
}

fn reactions(reactions: &ReactionsByKeyBySender, own_user: &UserId) -> Vec<Reaction> {
    reactions
        .iter()
        .filter(|(_, senders)| !senders.is_empty())
        .map(|(key, senders)| Reaction {
            key: key.clone(),
            count: senders.len(),
            mine: senders.contains_key(own_user),
            senders: {
                let mut users: Vec<_> = senders.keys().map(ToString::to_string).collect();
                users.sort_unstable();
                users
            },
        })
        .collect()
}

fn thread_reply_count(content: &MsgLikeContent) -> u32 {
    content
        .thread_summary
        .as_ref()
        .map_or(0, |summary| summary.num_replies)
}

fn delivery(state: Option<&EventSendState>) -> DeliveryState {
    match state {
        Some(EventSendState::NotSentYet { .. }) => DeliveryState::Queued,
        Some(EventSendState::SendingFailed { .. }) => DeliveryState::Failed,
        Some(EventSendState::Sent { .. }) => DeliveryState::Sent,
        None => DeliveryState::Remote,
    }
}

fn rows<'a>(
    items: impl Iterator<Item = &'a Arc<TimelineItem>>,
    own_user: &UserId,
) -> Vec<MessageRow> {
    let mut after_marker = false;
    items
        .filter_map(|item| {
            if matches!(item.as_virtual(), Some(VirtualTimelineItem::ReadMarker)) {
                after_marker = true;
                return None;
            }
            let event = item.as_event()?;
            let content = event.content();
            let mut membership = None;
            let mut poll = None;
            let voice = content
                .as_message()
                .and_then(|message| voice_of(message.msgtype()));
            let (kind, body, attachment) = if let Some(message) = content.as_message() {
                let (kind, body, attachment) = message_content(message.msgtype());
                if voice.is_some() {
                    (MessageKind::Voice, body, attachment)
                } else {
                    (kind, body, attachment)
                }
            } else if content.is_unable_to_decrypt() {
                (MessageKind::Undecryptable, String::new(), None)
            } else if content.is_redacted() {
                (MessageKind::Redacted, String::new(), None)
            } else if let TimelineItemContent::MembershipChange(change) = content {
                let kind = change.change().and_then(membership_kind)?;
                membership = Some(Membership {
                    kind,
                    target: change.user_id().to_string(),
                    target_name: change
                        .display_name()
                        .unwrap_or_else(|| change.user_id().to_string()),
                });
                (MessageKind::Membership, String::new(), None)
            } else if let TimelineItemContent::MsgLike(MsgLikeContent {
                kind: matrix_sdk_ui::timeline::MsgLikeKind::Sticker(sticker),
                ..
            }) = content
            {
                let body = sticker.content().body.clone();
                let size = sticker.content().info.size;
                (MessageKind::Sticker, body.clone(), attachment(&body, size))
            } else if let TimelineItemContent::MsgLike(MsgLikeContent {
                kind: matrix_sdk_ui::timeline::MsgLikeKind::Poll(state),
                ..
            }) = content
            {
                let projected = polls::project(state, event.sender(), own_user);
                let question = projected.question.clone();
                poll = Some(projected);
                (MessageKind::Poll, question, None)
            } else {
                return None;
            };
            let msglike = match content {
                TimelineItemContent::MsgLike(content) => Some(content),
                _ => None,
            };
            Some(MessageRow {
                id: item.unique_id().0.clone(),
                event_id: event.event_id().map(ToString::to_string),
                new_messages: std::mem::take(&mut after_marker),
                sender: event.sender().to_string(),
                display_name: sender_name(event.sender_profile(), event.sender()),
                sender_avatar: match event.sender_profile() {
                    TimelineDetails::Ready(profile) => {
                        profile.avatar_url.as_ref().map(|url| url.to_string())
                    }
                    _ => None,
                },
                timestamp_ms: u64::from(event.timestamp().get()) as i64,
                body,
                rich: content
                    .as_message()
                    .and_then(|m| crate::rich_text::message(m.msgtype())),
                edited: content
                    .as_message()
                    .is_some_and(|message| message.is_edited()),
                editable: editing::editable(event),
                deletable: editing::deletable(event),
                kind,
                attachment,
                delivery: delivery(event.send_state()),
                reply: msglike.and_then(reply_target),
                reply_to: msglike
                    .and_then(|content| content.in_reply_to.as_ref())
                    .map(|reply| reply.event_id.to_string()),
                reactions: reactions(event.reactions(), own_user),
                thread_replies: msglike.map_or(0, thread_reply_count),
                thread_unread: 0,
                read_by: event
                    .read_receipts()
                    .keys()
                    .filter(|user| user.as_str() != own_user.as_str())
                    .map(ToString::to_string)
                    .collect(),
                upload_percent: match event.send_state() {
                    Some(EventSendState::NotSentYet {
                        progress: Some(progress),
                    }) => Some(
                        ((progress.progress.current.saturating_mul(100)
                            / progress.progress.total.max(1))
                        .min(100)) as u8,
                    ),
                    _ => None,
                },
                trust: event_trust(event, kind),
                can_retry: matches!(
                    event.send_state(),
                    Some(EventSendState::SendingFailed { .. })
                ) && event.local_echo_send_handle().is_some(),
                membership,
                poll,
                voice,
            })
        })
        .collect()
}

fn fetch_reply_details<'a>(
    timeline: &Arc<Timeline>,
    items: impl Iterator<Item = &'a Arc<TimelineItem>>,
    attempted: &mut std::collections::HashMap<String, u8>,
    tasks: &mut tokio::task::JoinSet<()>,
) {
    // A failed fetch (rate limit, flaky network) is retried; the SDK reports a
    // permanent miss, e.g. history from before you joined, as Error every time.
    const MAX_ATTEMPTS: u8 = 3;
    for item in items {
        if tasks.len() >= 4 {
            break;
        }
        let Some(event) = item.as_event() else {
            continue;
        };
        let TimelineItemContent::MsgLike(content) = event.content() else {
            continue;
        };
        if content.in_reply_to.as_ref().is_some_and(|reply| {
            matches!(
                reply.event,
                TimelineDetails::Unavailable | TimelineDetails::Error(_)
            )
        }) && let Some(id) = event.event_id()
            && {
                let count = attempted.entry(id.to_string()).or_insert(0);
                *count += 1;
                *count <= MAX_ATTEMPTS
            }
        {
            let timeline = timeline.clone();
            let id = id.to_owned();
            tasks.spawn(async move {
                let _ = timeline.fetch_details_for_event(&id).await;
            });
        }
    }
}

/// Recently opened rooms' live timelines, most recent first (#173). Going
/// back to one of them subscribes to the timeline already in memory, with
/// its loaded history, instead of building and paginating a new one.
pub(crate) struct RecentTimelines<T = Arc<Timeline>>(
    Arc<std::sync::Mutex<std::collections::VecDeque<(String, T)>>>,
);
impl<T> Clone for RecentTimelines<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<T> Default for RecentTimelines<T> {
    fn default() -> Self {
        Self(Default::default())
    }
}
impl<T: Clone> RecentTimelines<T> {
    /// Rooms kept open; older ones are dropped and rebuilt when reopened.
    pub(crate) const LIMIT: usize = 8;

    pub(crate) fn get(&self, room: &str) -> Option<T> {
        let mut list = self.0.lock().ok()?;
        let index = list.iter().position(|(id, _)| id == room)?;
        let entry = list.remove(index)?;
        let value = entry.1.clone();
        list.push_front(entry);
        Some(value)
    }

    pub(crate) fn insert(&self, room: String, value: T) {
        let Ok(mut list) = self.0.lock() else {
            return;
        };
        list.retain(|(id, _)| *id != room);
        list.push_front((room, value));
        list.truncate(Self::LIMIT);
    }
}

impl Account {
    pub fn select_room(&self, room: Option<&str>) {
        let id = room.and_then(|id| RoomId::parse(id).ok());
        self.selected_room.send_replace(id);
    }

    pub fn conversation_updates(
        &self,
        room_id: String,
        generation: u64,
    ) -> impl Stream<Item = ConversationSnapshot> + Send + 'static + use<> {
        self.focused_updates(room_id, generation, None, None)
    }

    pub fn thread_updates(
        &self,
        room_id: String,
        root: String,
        generation: u64,
    ) -> impl Stream<Item = ConversationSnapshot> + Send + 'static + use<> {
        self.focused_updates(room_id, generation, Some(root), None)
    }

    pub fn event_updates(
        &self,
        room_id: String,
        event: String,
        generation: u64,
    ) -> impl Stream<Item = ConversationSnapshot> + Send + 'static + use<> {
        self.focused_updates(room_id, generation, None, Some(event))
    }

    fn focused_updates(
        &self,
        room_id: String,
        generation: u64,
        root: Option<String>,
        target: Option<String>,
    ) -> impl Stream<Item = ConversationSnapshot> + Send + 'static + use<> {
        let account = self.clone();
        async_stream::stream! {
            let mut snapshot = ConversationSnapshot {
                thread_root: root.clone(), unread: 0,
                generation,
                account_instance: account.instance_id(), room_id: room_id.clone(),
                conversation: None, messages: Vec::new(), status: TimelineStatus::Loading,
                members: Vec::new(), members_state: MembersState::Loading, typing: Vec::new(), typing_others: 0,
            };
            let room = RoomId::parse(&room_id).ok().and_then(|id| account.client.get_room(&id));
            let Some(room) = room else {
                snapshot.status = TimelineStatus::Unavailable;
                yield snapshot; return;
            };
            let focus = if let Some(target) = &target {
                let Ok(target) = matrix_sdk::ruma::EventId::parse(target) else { snapshot.status = TimelineStatus::Unavailable; yield snapshot; return; };
                TimelineFocus::Event { target, num_context_events: 30, thread_mode: matrix_sdk_ui::timeline::TimelineEventFocusThreadMode::Automatic { hide_threaded_events: false } }
            } else { match root.as_deref() {
                Some(root) => match matrix_sdk::ruma::EventId::parse(root) {
                    Ok(thread_id) => TimelineFocus::Thread { thread_id },
                    Err(_) => { snapshot.status = TimelineStatus::Unavailable; yield snapshot; return; }
                },
                None => TimelineFocus::Live { hide_threaded_events: true },
            }};
            // Opening can wait on the network or the stores indefinitely. Bound
            // each attempt so a stuck one is replaced instead of loading forever.
            let mut attempt = 0u32;
            let live = root.is_none() && target.is_none();
            let cached = if live { account.recent_timelines.get(&room_id) } else { None };
            let reused = cached.is_some();
            let (timeline, mut items, updates) = if let Some(timeline) = cached {
                tracing::info!(name: "room_open_reused", generation);
                let (items, updates) = Box::pin(timeline.subscribe()).await;
                (timeline, items, updates)
            } else { loop {
                let span = tracing::info_span!("room_open", generation, attempt, elapsed_ms=tracing::field::Empty, cancelled=tracing::field::Empty);
                let opened = tokio::time::timeout(OPEN_TIMEOUT, open::step(span, async {
                    let timeline = Box::pin(open::timeline(&room, focus.clone())).await?;
                    let (items, updates) = open::step(tracing::info_span!("timeline_subscribe", elapsed_ms=tracing::field::Empty, cancelled=tracing::field::Empty), Box::pin(timeline.subscribe())).await;
                    Ok::<_, open::OpenError>((timeline, items, updates))
                })).await;
                match opened {
                    Ok(Ok(opened)) => break opened,
                    Ok(Err(open::OpenError::Failed)) => {
                        snapshot.status = TimelineStatus::Failed;
                        yield snapshot; return;
                    }
                    retry => {
                        let timed_out = retry.is_err();
                        let server_hint = match retry { Ok(Err(open::OpenError::Retry(hint))) => hint, _ => None };
                        let delay = open::retry_delay(attempt, server_hint);
                        tracing::warn!(name: "room_open_retry", timeout=timed_out, generation, attempt, retry_ms=delay.as_millis() as u64);
                        snapshot.status = TimelineStatus::Retrying;
                        yield snapshot.clone();
                        tokio::time::sleep(delay).await;
                        attempt = attempt.saturating_add(1);
                    }
                }
            }};
            if live && !reused {
                account.recent_timelines.insert(room_id.clone(), timeline.clone());
            }
            let conversation = Conversation {
                media_cache: account.media_cache.clone(),
                timeline: timeline.clone(),
                read_updates: Some(account.thread_read_updates.clone()), root: root.clone(),
            };
            let mut read_updates = account.thread_read_updates.subscribe();
            let handler = account.client.add_event_handler({
                let sender = account.thread_read_updates.clone();
                let own = account.client.user_id().expect("authenticated account").to_owned();
                let room_id = room_id.clone();
                move |event: matrix_sdk::ruma::events::receipt::SyncReceiptEvent, room: matrix_sdk::Room| {
                    let sender = sender.clone(); let own = own.clone(); let room_id = room_id.clone();
                    async move {
                        if room.room_id().as_str() != room_id { return; }
                        use matrix_sdk::ruma::events::receipt::{ReceiptType, ReceiptThread};
                        for receipts in event.content.values() {
                            for (kind, users) in receipts {
                                if !matches!(kind, ReceiptType::Read | ReceiptType::ReadPrivate) { continue; }
                                if let Some(receipt) = users.get(&own) {
                                    match &receipt.thread {
                                        ReceiptThread::Thread(root) => { let _ = sender.send((room_id.clone(), Some(root.to_string()))); }
                                        ReceiptThread::Unthreaded => { let _ = sender.send((room_id.clone(), None)); }
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                }
            });
            let _receipt_guard = account.client.event_handler_drop_guard(handler);
            let mut unread_cache = unread::UnreadCache::default();
            let mut unread_tasks = tokio::task::JoinSet::new();
            snapshot.conversation = Some(conversation.clone());
            snapshot.messages = rows(items.iter(), account.client.user_id().expect("authenticated account"));
            unread_cache.project(&mut snapshot.messages, root.as_deref());
            if let Some(root) = &root { snapshot.unread = unread_cache.value(root); }
            snapshot.status = TimelineStatus::Ready;
            tracing::info!(name: "first_snapshot", generation, success=true);
            yield snapshot.clone();
            let mut updates = Box::pin(updates);
            // Fetch an initial page without blocking consumption of timeline updates.
            // Pagination must keep running while the consumer is between snapshots.
            // Otherwise a concurrent `older()` can await its lock while this stream
            // is suspended at a yield. JoinSet also aborts it on selection/account drop.
            let mut initial_page = tokio::task::JoinSet::new();
            let initial_timeline = timeline.clone();
            // A reused timeline already holds its history.
            let mut initial_pending = target.is_none() && !reused;
            if initial_pending { initial_page.spawn(async move { initial_timeline.paginate_backwards(30).await }); }
            let (_typing_guard, mut typing) = room.subscribe_to_typing_notifications();
            let mut room_updates = room.subscribe_to_updates();
            let Some(event_cache) = account.client.event_cache() else {
                snapshot.status = TimelineStatus::Unavailable; yield snapshot; return;
            };
            let mut cache_updates = event_cache.subscribe_to_room_generic_updates();
            let mut member_load = Box::pin(room_members(room.clone()));
            let mut member_pending = true;
            let mut attempted = std::collections::HashMap::new();
            let mut detail_tasks = tokio::task::JoinSet::new();
            loop {
                fetch_reply_details(&timeline, items.iter(), &mut attempted, &mut detail_tasks);
                unread_cache.schedule(&conversation, &mut unread_tasks);
                tokio::select! {
                    result = unread_tasks.join_next(), if !unread_tasks.is_empty() => {
                        if let Some(Ok(result)) = result {
                            unread_cache.complete(result);
                            unread_cache.project(&mut snapshot.messages, root.as_deref());
                            if let Some(root) = &root { snapshot.unread = unread_cache.value(root); }
                            yield snapshot.clone();
                        }
                    }
                    change = read_updates.recv() => {
                        match change {
                            Ok((changed_room, changed_root)) if changed_room == room_id => unread_cache.invalidate(changed_root.as_deref()),
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => unread_cache.invalidate(None),
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                            _ => continue,
                        }
                        unread_cache.project(&mut snapshot.messages, root.as_deref());
                        if let Some(root) = &root { snapshot.unread = unread_cache.value(root); }
                        yield snapshot.clone();
                    }
                    change = cache_updates.recv() => {
                        if matches!(change, Err(tokio::sync::broadcast::error::RecvError::Closed)) { break; }
                        if let Ok(change) = change && change.room_id != room.room_id() { continue; }
                        snapshot.messages = rows(items.iter(), account.client.user_id().expect("authenticated account"));
            unread_cache.project(&mut snapshot.messages, root.as_deref());
                        if let Some(root) = &root { snapshot.unread = unread_cache.value(root); }
                        yield snapshot.clone();
                    }
                    result = initial_page.join_next(), if initial_pending => {
                        initial_pending = false;
                        snapshot.status = if matches!(result, Some(Ok(Ok(_)))) { TimelineStatus::Ready } else { TimelineStatus::HistoryFailed };
                        yield snapshot.clone();
                    }
                    result = &mut member_load, if member_pending => {
                        member_pending = false;
                        match result {
                            Ok(members) => {
                                snapshot.members = members; snapshot.members_state = MembersState::Ready;
                                for user in &mut snapshot.typing { if let Some(member)=snapshot.members.iter().find(|m|m.user_id==user.user_id) { user.name=member.display_name.clone(); user.avatar=member.avatar.clone(); } }
                            }
                            Err(_) => snapshot.members_state = MembersState::Failed,
                        }
                        yield snapshot.clone();
                    }
                    change = room_updates.recv() => {
                        if matches!(change, Err(tokio::sync::broadcast::error::RecvError::Closed)) { break; }
                        if !member_pending { member_load = Box::pin(room_members(room.clone())); member_pending = true; }
                    }
                    change = typing.recv() => {
                        match change {
                            Ok(ids) => { let ids = ids.into_iter().map(|id| id.to_string()).collect::<Vec<_>>(); (snapshot.typing,snapshot.typing_others)=crate::room_state::typing_users(&ids,&snapshot.members,&account.user_id()); },
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => { snapshot.typing.clear(); snapshot.typing_others=0; },
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        }
                        yield snapshot.clone();
                    }
                    _ = detail_tasks.join_next(), if !detail_tasks.is_empty() => {}
                    next = updates.next() => {
                        let Some(diffs) = next else { break; };
                        for diff in diffs { diff.apply(&mut items); }
                        snapshot.messages = rows(items.iter(), account.client.user_id().expect("authenticated account"));
            unread_cache.project(&mut snapshot.messages, root.as_deref());
            if let Some(root) = &root { snapshot.unread = unread_cache.value(root); }
                        yield snapshot.clone();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod recent_timeline_tests {
    use super::RecentTimelines;

    #[test]
    fn recent_timelines_keep_the_most_recent_rooms() {
        let recent = RecentTimelines::<u32>::default();
        for room in 0..RecentTimelines::<u32>::LIMIT as u32 {
            recent.insert(format!("room-{room}"), room);
        }
        // Reopening the oldest makes it the most recent, so the next new room
        // evicts the one after it instead.
        assert_eq!(recent.get("room-0"), Some(0));
        recent.insert("room-new".into(), 99);
        assert_eq!(recent.get("room-0"), Some(0));
        assert_eq!(recent.get("room-1"), None);
        assert_eq!(recent.get("room-new"), Some(99));
        // Inserting a room again replaces its timeline without duplicating it.
        recent.insert("room-new".into(), 100);
        assert_eq!(recent.get("room-new"), Some(100));
        assert_eq!(
            recent.0.lock().unwrap().len(),
            RecentTimelines::<u32>::LIMIT
        );
    }
}

#[cfg(test)]
mod open_retry_tests {
    #[test]
    fn retry_delay_doubles_and_caps() {
        let secs: Vec<_> = (0..8)
            .map(|a| super::open_retry_delay(a).as_secs())
            .collect();
        assert_eq!(secs, [1, 2, 4, 8, 16, 30, 30, 30]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use matrix_sdk::ruma::{MilliSecondsSinceUnixEpoch, event_id, user_id};
    use matrix_sdk_ui::timeline::{
        EmbeddedEvent, InReplyToDetails, ReactionInfo, ThreadSummary, TimelineEventItemId,
    };

    #[test]
    fn sdk_message_kinds_and_attachment_metadata_are_projected() {
        for (msgtype, expected) in [
            ("m.text", MessageKind::Text),
            ("m.emote", MessageKind::Emote),
            ("m.notice", MessageKind::Notice),
        ] {
            let content: MessageType =
                serde_json::from_value(serde_json::json!({"msgtype":msgtype,"body":"sample"}))
                    .expect("SDK fixture");
            let (kind, body, attachment) = message_content(&content);
            assert!(kind == expected && body == "sample" && attachment.is_none());
        }
        for (msgtype, expected) in [
            ("m.image", MessageKind::Image),
            ("m.file", MessageKind::File),
            ("m.audio", MessageKind::File),
            ("m.video", MessageKind::File),
        ] {
            let content: MessageType = serde_json::from_value(serde_json::json!({
                "msgtype":msgtype,"body":"sample caption","filename":"sample.bin",
                "url":"mxc://example.invalid/sample", "info":{"size":2048}
            }))
            .expect("SDK attachment fixture");
            let (kind, body, attachment) = message_content(&content);
            // An image keeps its caption as text; other files are only files.
            let caption = if kind == MessageKind::Image {
                "sample caption"
            } else {
                ""
            };
            assert!(kind == expected && body == caption);
            let attachment = attachment.expect("attachment metadata");
            assert!(attachment.filename == "sample.bin" && attachment.size == Some(2048));
        }
    }

    #[test]
    fn reply_profile_and_unicode_plain_excerpt_are_bounded() {
        let text = format!("  sample\n{}", "🦀".repeat(150));
        let excerpt = plain_excerpt(&text);
        assert!(
            excerpt.chars().count() == 121 && excerpt.ends_with('…') && !excerpt.contains('\n')
        );
        let mut content = MsgLikeContent::redacted();
        content.in_reply_to = Some(InReplyToDetails {
            event_id: event_id!("$sample:example.invalid").to_owned(),
            event: TimelineDetails::Unavailable,
        });
        assert!(matches!(reply_target(&content), Some(ReplyTarget::Pending)));
        content.in_reply_to.as_mut().expect("reply").event =
            TimelineDetails::Ready(Box::new(EmbeddedEvent {
                content: TimelineItemContent::MsgLike(MsgLikeContent::redacted()),
                sender: user_id!("@alex:example.invalid").to_owned(),
                sender_profile: TimelineDetails::Ready(Profile {
                    display_name: Some("Alex".into()),
                    ..Default::default()
                }),
                timestamp: MilliSecondsSinceUnixEpoch::now(),
                identifier: TimelineEventItemId::EventId(
                    event_id!("$sample:example.invalid").to_owned(),
                ),
            }));
        assert!(
            matches!(reply_target(&content), Some(ReplyTarget::Ready { sender, excerpt }) if sender == "Alex" && excerpt.is_empty())
        );
        assert!(
            sender_name(
                &TimelineDetails::Unavailable,
                user_id!("@alex:example.invalid")
            ) == "@alex:example.invalid"
        );
    }

    #[test]
    fn trust_warnings_follow_the_sdk_and_skip_people_never_verified() {
        use super::{TrustWarning, trust_warning};
        use matrix_sdk_ui::timeline::{
            TimelineEventShieldState as State, TimelineEventShieldStateCode as Code,
        };
        assert_eq!(trust_warning(State::None), None);
        for (code, warning) in [
            (Code::SentInClear, Some(TrustWarning::NotEncrypted)),
            (
                Code::VerificationViolation,
                Some(TrustWarning::IdentityChanged),
            ),
            (Code::MismatchedSender, Some(TrustWarning::SenderMismatch)),
            (Code::UnsignedDevice, Some(TrustWarning::UnverifiedDevice)),
            (Code::UnknownDevice, Some(TrustWarning::UnknownDevice)),
            (Code::UnverifiedIdentity, None),
        ] {
            assert_eq!(trust_warning(State::Red { code }), warning);
        }
        assert_eq!(
            trust_warning(State::Grey {
                code: Code::AuthenticityNotGuaranteed
            }),
            Some(TrustWarning::Unconfirmed)
        );
    }

    #[test]
    fn sdk_reactions_count_distinct_senders_and_own_reaction_and_thread_count() {
        let mut content = MsgLikeContent::redacted();
        let mut by_key = ReactionsByKeyBySender::default();
        for sender in [
            user_id!("@me:example.invalid"),
            user_id!("@alex:example.invalid"),
        ] {
            by_key.entry("👍".into()).or_default().insert(
                sender.to_owned(),
                ReactionInfo {
                    timestamp: MilliSecondsSinceUnixEpoch::now(),
                    send_state: None,
                },
            );
        }
        let mapped = reactions(&by_key, user_id!("@me:example.invalid"));
        assert!(
            mapped.len() == 1 && mapped[0].key == "👍" && mapped[0].count == 2 && mapped[0].mine
        );
        assert!(!reactions(&by_key, user_id!("@else:example.invalid"))[0].mine);
        assert_eq!(
            mapped[0].senders,
            ["@alex:example.invalid", "@me:example.invalid"]
        );
        by_key
            .get_mut("👍")
            .unwrap()
            .shift_remove(user_id!("@alex:example.invalid"));
        let updated = reactions(&by_key, user_id!("@me:example.invalid"));
        assert_eq!(updated[0].senders, ["@me:example.invalid"]);
        assert_eq!(updated[0].count, updated[0].senders.len());
        by_key.get_mut("👍").unwrap().clear();
        assert!(reactions(&by_key, user_id!("@me:example.invalid")).is_empty());
        assert!(thread_reply_count(&content) == 0);
        content.thread_summary = Some(ThreadSummary {
            latest_event: TimelineDetails::Unavailable,
            num_replies: 7,
        });
        assert!(thread_reply_count(&content) == 7);
    }

    #[test]
    fn sdk_send_states_are_typed_without_exposing_sdk_errors() {
        assert!(delivery(None) == DeliveryState::Remote);
        assert!(
            delivery(Some(&EventSendState::NotSentYet { progress: None })) == DeliveryState::Queued
        );
        assert!(
            delivery(Some(&EventSendState::Sent {
                event_id: event_id!("$sample:example.invalid").to_owned()
            })) == DeliveryState::Sent
        );
        assert!(
            delivery(Some(&EventSendState::SendingFailed {
                error: Arc::new(matrix_sdk::Error::UnknownError(Box::new(
                    std::io::Error::other("sample failure")
                ))),
                is_recoverable: true,
            })) == DeliveryState::Failed
        );
    }
}
