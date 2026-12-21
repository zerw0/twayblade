//! Data for the notifications popover (#99): the latest message of the rooms it
//! lists, and marking those rooms read. Never format previews for logging.
use crate::auth::Account;
use crate::rooms::RoomError;
use matrix_sdk::ruma::{OwnedEventId, RoomId, events::room::message::MessageType};
use matrix_sdk_ui::timeline::{
    LatestEventValue, MsgLikeKind, RoomExt, TimelineDetails, TimelineItemContent,
};

/// What the latest message is; the frontend words the non-text kinds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewBody {
    Text(String),
    Image,
    Video,
    Audio,
    /// The attachment's file name, one bounded line; empty when it has none.
    File(String),
    Location,
    Sticker,
    Poll,
    Encrypted,
    Deleted,
    /// A reaction newer than the latest message (#154). `target` is a one-line
    /// excerpt of the text it reacted to, when it can be read.
    Reaction {
        key: String,
        target: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomPreview {
    pub room: String,
    pub sender: String,
    pub sender_name: String,
    pub own: bool,
    pub body: PreviewBody,
    pub timestamp_ms: u64,
}

/// Longest preview text kept; the popover shows one or two lines.
const PREVIEW_CHARS: usize = 160;

fn text(body: &str) -> PreviewBody {
    PreviewBody::Text(one_line(body))
}

/// The first non-empty line, trimmed and bounded.
fn one_line(body: &str) -> String {
    body.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .chars()
        .take(PREVIEW_CHARS)
        .collect()
}

/// Maps an SDK timeline item to a preview, or None for content the popover
/// does not summarise (state changes, call events and the like).
pub(crate) fn preview_body(content: &TimelineItemContent) -> Option<PreviewBody> {
    let message = match content {
        TimelineItemContent::MsgLike(message) => message,
        _ => return None,
    };
    Some(match &message.kind {
        MsgLikeKind::Message(message) => match message.msgtype() {
            MessageType::Image(_) => PreviewBody::Image,
            MessageType::Video(_) => PreviewBody::Video,
            MessageType::Audio(_) => PreviewBody::Audio,
            MessageType::File(file) => PreviewBody::File(one_line(file.filename())),
            MessageType::Location(_) => PreviewBody::Location,
            _ => text(message.body()),
        },
        MsgLikeKind::Sticker(_) => PreviewBody::Sticker,
        MsgLikeKind::Poll(_) => PreviewBody::Poll,
        MsgLikeKind::UnableToDecrypt(_) => PreviewBody::Encrypted,
        MsgLikeKind::Redacted => PreviewBody::Deleted,
        MsgLikeKind::LiveLocation(_) => PreviewBody::Location,
        MsgLikeKind::Other(_) => return None,
    })
}

/// Reactions waiting to be turned into previews; older ones are dropped.
const REACTION_QUEUE: usize = 64;

/// One-line excerpt of the text a reaction points at, if it is a text-like
/// message this device can read.
async fn reaction_target(
    room: &matrix_sdk::Room,
    target: &matrix_sdk::ruma::EventId,
) -> Option<String> {
    use matrix_sdk::ruma::events::{
        AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
    };
    let event = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        room.load_or_fetch_event(target, None),
    )
    .await
    .ok()?
    .ok()?;
    let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
        SyncMessageLikeEvent::Original(message),
    )) = event.raw().deserialize().ok()?
    else {
        return None;
    };
    let text = match &message.content.msgtype {
        MessageType::Text(_) | MessageType::Notice(_) | MessageType::Emote(_) => {
            one_line(message.content.body())
        }
        MessageType::File(file) => one_line(file.filename()),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

fn room(account: &Account, id: &str) -> Option<matrix_sdk::Room> {
    RoomId::parse(id)
        .ok()
        .and_then(|id| account.client.get_room(&id))
}

impl Account {
    /// The latest message of each listed room the SDK has one for. The first
    /// call for a room starts tracking it, so its preview may only appear on
    /// a later call.
    pub async fn room_previews(&self, rooms: &[String]) -> Vec<RoomPreview> {
        let mut previews = Vec::new();
        let Some(latest) = self.client.latest_events().await else {
            return previews;
        };
        for id in rooms {
            let Some(room) = room(self, id) else {
                continue;
            };
            let _ = latest.listen_to_room(room.room_id()).await;
            let LatestEventValue::Remote {
                timestamp,
                sender,
                is_own,
                profile,
                content,
            } = room.latest_event().await
            else {
                continue;
            };
            let Some(body) = preview_body(&content) else {
                continue;
            };
            let sender_name = match profile {
                TimelineDetails::Ready(profile) => profile.display_name,
                _ => None,
            }
            .unwrap_or_else(|| sender.to_string());
            previews.push(RoomPreview {
                room: id.clone(),
                sender: sender.to_string(),
                sender_name,
                own: is_own,
                body,
                timestamp_ms: u64::from(timestamp.0),
            });
        }
        previews
    }

    /// Reactions arriving through sync, as previews of their room (#154).
    /// The SDK's latest event never counts reactions, so callers lay these
    /// over `room_previews` when they are newer. Reactions in encrypted rooms
    /// arrive decrypted; ones this device cannot decrypt are not seen.
    pub fn reaction_previews(
        &self,
    ) -> impl futures_util::Stream<Item = RoomPreview> + Send + 'static + use<> {
        use matrix_sdk::ruma::events::reaction::OriginalSyncReactionEvent;
        let client = self.client.clone();
        // Registered now, not on first poll, so nothing synced in between is missed.
        let (sender, mut queue) = tokio::sync::mpsc::channel(REACTION_QUEUE);
        let handler = client.add_event_handler(
            move |event: OriginalSyncReactionEvent, room: matrix_sdk::Room| {
                let sender = sender.clone();
                async move {
                    // A full queue drops the reaction; a later one replaces it anyway.
                    let _ = sender.try_send((room, event));
                }
            },
        );
        let guard = client.event_handler_drop_guard(handler);
        async_stream::stream! {
            let _guard = guard;
            let own = client.user_id().map(ToOwned::to_owned);
            while let Some((room, event)) = queue.recv().await {
                let relation = &event.content.relates_to;
                let sender_name = room
                    .get_member_no_sync(&event.sender)
                    .await
                    .ok()
                    .flatten()
                    .and_then(|member| member.display_name().map(ToOwned::to_owned))
                    .unwrap_or_else(|| event.sender.to_string());
                yield RoomPreview {
                    room: room.room_id().to_string(),
                    sender: event.sender.to_string(),
                    sender_name,
                    own: own.as_deref() == Some(&*event.sender),
                    body: PreviewBody::Reaction {
                        key: relation.key.chars().take(PREVIEW_CHARS).collect(),
                        target: reaction_target(&room, &relation.event_id).await,
                    },
                    timestamp_ms: u64::from(event.origin_server_ts.0),
                };
            }
        }
    }

    /// Marks every listed room read up to its latest event (read marker and
    /// public receipt, unthreaded, so thread unread clears too) and drops a
    /// manual unread mark. Goes on past a failing room; Err if any failed.
    pub async fn mark_rooms_read(&self, rooms: &[String]) -> Result<(), RoomError> {
        let mut failed = false;
        for id in rooms {
            let Some(room) = room(self, id) else {
                failed = true;
                continue;
            };
            let Some(event) = latest_event_id(&room).await else {
                failed = true;
                continue;
            };
            let receipts = matrix_sdk::room::Receipts::new()
                .fully_read_marker(event.clone())
                .public_read_receipt(event);
            if room.send_multiple_receipts(receipts).await.is_err() {
                failed = true;
                continue;
            }
            if room.is_marked_unread() && room.set_unread_flag(false).await.is_err() {
                failed = true;
            }
        }
        if failed {
            Err(RoomError::Receipt)
        } else {
            Ok(())
        }
    }
}

/// The room's latest event: the SDK's latest-event value, else one event
/// fetched from the server.
async fn latest_event_id(room: &matrix_sdk::Room) -> Option<OwnedEventId> {
    if let matrix_sdk::latest_events::LatestEventValue::Remote(event) = (**room).latest_event()
        && let Some(id) = event.event_id()
    {
        return Some(id.to_owned());
    }
    let mut options = matrix_sdk::room::MessagesOptions::backward();
    options.limit = 1u32.into();
    room.messages(options)
        .await
        .ok()?
        .chunk
        .into_iter()
        .find_map(|event| event.event_id().map(ToOwned::to_owned))
}

#[cfg(test)]
mod tests {
    use super::{PREVIEW_CHARS, PreviewBody, one_line, text};

    #[test]
    fn previews_keep_one_bounded_line() {
        assert_eq!(
            text("\n  first line  \nsecond"),
            PreviewBody::Text("first line".into())
        );
        assert_eq!(text(""), PreviewBody::Text(String::new()));
        let long = "é".repeat(PREVIEW_CHARS + 20);
        let PreviewBody::Text(kept) = text(&long) else {
            unreachable!()
        };
        assert_eq!(kept.chars().count(), PREVIEW_CHARS);
        // File names use the same bound, so a crafted name stays one line.
        assert_eq!(one_line("report.pdf\nsecond"), "report.pdf");
    }
}
