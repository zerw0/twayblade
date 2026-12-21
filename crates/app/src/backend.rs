//! Background application services for the GPUI frontend. No FFI dependency.

use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use twayblade_core::{
    auth::{self, Account, SessionState},
    conversation::Conversation,
};

use tokio::{runtime::Runtime, sync::watch, task::JoinHandle};
pub(super) use twayblade_core::conversation::{
    Attachment, DeliveryState, MessageKind, MessageRow as Message, Reaction, ReplyTarget,
    TrustWarning,
};
use twayblade_core::conversation::{ConversationError, TimelineStatus};
pub(super) use twayblade_core::room_state::{Member, MemberRole, MembersState};
use zeroize::Zeroizing;
pub(super) mod calls;
mod directory;
mod editing;
pub(super) mod history;
pub(super) use editing::Editing;
mod media;
mod previews;
use directory::{DirectoryState, PreviewState};
pub(super) use media::MediaState;
mod search;
pub(super) use search::SearchState;
mod background;
mod notifications;
mod presence;
pub(crate) use calls::MissedCall;
pub(super) use notifications::NotificationConfig;

use twayblade_core::{DiscoveryError, auth::AuthError, profile::ProfileError, rooms::SyncStatus};
pub(super) use twayblade_core::{
    profile::UserProfile as Profile, rooms::RoomSummary as Room, spaces::SpaceSummary as Space,
};

#[derive(Clone, Default)]
pub(super) struct Snapshot {
    pub(super) updater: twayblade_platform::updates::Snapshot,
    /// The installer download offered for direct-download installs (#56).
    pub(super) update_download: UpdateDownload,
    pub(super) editing: Option<Editing>,
    pub(super) edit_error: Option<String>,
    pub(super) edit_saving: bool,
    pub(super) call: Option<twayblade_core::calls::CallState>,
    pub(super) incoming_calls: Vec<twayblade_core::calls::IncomingCall>,
    /// Rings that ended unanswered this session, newest first (#99).
    pub(super) missed_calls: Vec<calls::MissedCall>,
    /// Latest-message previews for the rooms the notifications popover lists.
    pub(super) activity_previews:
        std::collections::HashMap<String, twayblade_core::activity::RoomPreview>,
    pub(super) room_calls: std::collections::HashMap<String, twayblade_core::calls::ActiveCall>,
    pub(super) preview_size: previews::PreviewSize,
    pub(super) revision: u64,
    pub(super) account_instance: u128,
    /// Every saved account, in the order added; `active` marks the open one.
    pub(super) accounts: Vec<AccountEntry>,
    pub(super) session_state: SessionState,
    pub(super) security: twayblade_core::security::SecuritySnapshot,
    pub(super) notifications: twayblade_core::notifications::RulesSnapshot,
    pub(super) notification_permission: twayblade_platform::notifications::Permission,
    pub(super) notification_failed: bool,
    pub(super) notification_click: Option<(u64, twayblade_platform::notifications::Activation)>,
    pub(super) user_id: String,
    pub(super) rooms: Vec<Room>,
    pub(super) unread_total: u64,
    pub(super) spaces: Vec<Space>,
    pub(super) invites: Vec<twayblade_core::space_actions::Invite>,
    pub(super) spaces_loaded: bool,
    pub(super) selected_room: String,
    pub(super) messages: Vec<Message>,
    pub(super) media: MediaState,
    pub(super) media_thumbnails: std::collections::HashMap<String, Arc<Vec<u8>>>,
    pub(super) media_thumbnail_order: std::collections::VecDeque<String>,
    pub(super) directory: DirectoryState,
    pub(super) room_preview: PreviewState,
    pub(super) search: SearchState,
    pub(super) focused_event: Option<String>,
    pub(super) presence_enabled: bool,
    pub(super) own_presence: Option<twayblade_core::presence::Presence>,
    pub(super) presence: std::collections::HashMap<String, twayblade_core::presence::Presence>,
    pub(super) thread: Option<ThreadSnapshot>,
    pub(super) timeline_ready: bool,
    pub(super) members: Vec<Member>,
    pub(super) members_state: MembersState,
    pub(super) typing: Vec<twayblade_core::room_state::TypingUser>,
    pub(super) typing_others: usize,
    pub(super) reduce_motion: bool,
    pub(super) sync_status: String,
    /// The homeserver can't be reached: shown as "no internet connection" while the
    /// saved conversations stay readable.
    pub(super) offline: bool,
    /// No network interface can reach beyond the link (Wi-Fi off, cable out).
    /// Seen within seconds, where sync takes until its long poll times out.
    pub(super) no_network: bool,
    pub(super) timeline_status: String,
    /// Main timeline state behind `timeline_status`, for the view's layout.
    pub(super) timeline_phase: TimelineStatus,
}

/// One saved account in the switcher. No credentials or SDK handles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct AccountEntry {
    pub(super) id: String,
    pub(super) user_id: String,
    pub(super) homeserver: String,
    pub(super) active: bool,
    /// The open client's `instance_id` once it has synced; notification
    /// clicks name accounts by it. 0 until known.
    pub(super) instance: u128,
    /// Unread messages outside muted rooms, and mentions (#97).
    pub(super) unread: u64,
    pub(super) mentions: u64,
}

/// The saved accounts, keeping the counts already known for each.
fn account_entries(active: Option<&str>, known: &[AccountEntry]) -> Vec<AccountEntry> {
    auth::saved_accounts()
        .unwrap_or_default()
        .into_iter()
        .map(|saved| {
            let previous = known.iter().find(|entry| entry.id == saved.id);
            AccountEntry {
                active: active == Some(saved.id.as_str()),
                instance: previous.map_or(0, |entry| entry.instance),
                unread: previous.map_or(0, |entry| entry.unread),
                mentions: previous.map_or(0, |entry| entry.mentions),
                id: saved.id,
                user_id: saved.user_id,
                homeserver: saved.homeserver,
            }
        })
        .collect()
}

#[derive(Clone)]
pub(super) struct ThreadSnapshot {
    pub room: String,
    pub root: String,
    pub request: u64,
    pub messages: Vec<Message>,
    pub status: TimelineStatus,
    pub ready: bool,
    pub unread: u64,
}

pub(super) enum ThreadAction {
    /// Text and the people picked from the mention list.
    Send(String, Vec<twayblade_core::rich_text::Mention>),
    /// One stacked attachment, sent as a reply in the thread.
    Attach(twayblade_core::conversation::AttachmentDraft),
    Older,
    Timeline(TimelineAction),
}

pub(super) struct LoginOptions {
    pub(super) homeserver: String,
    pub(super) password: bool,
    pub(super) browser: bool,
    pub(super) sso: bool,
    pub(super) providers: Vec<twayblade_core::IdentityProvider>,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ServiceError {
    #[error("{message}")]
    Operation { message: String },
}

fn failure(message: impl ToString) -> ServiceError {
    ServiceError::Operation {
        message: message.to_string(),
    }
}

#[derive(Default)]
struct State {
    history: history::ComposerHistory,
    previews: previews::Previews,
    edit_request: u64,
    edit_task: Option<JoinHandle<()>>,
    call_request: u64,
    call_video: twayblade_core::calls::VideoTracks,
    call_task: Option<JoinHandle<()>>,
    incoming_control: Option<tokio::sync::mpsc::Sender<twayblade_core::calls::IncomingAction>>,
    call_control: Option<tokio::sync::mpsc::Sender<calls::Control>>,
    account: Option<Account>,
    security: Option<twayblade_core::security::Security>,
    conversation: Option<Conversation>,
    epoch: u64,
    selection: u64,
    tasks: Vec<JoinHandle<()>>,
    timeline_task: Option<JoinHandle<()>>,
    media_task: Option<JoinHandle<()>>,
    media_request: u64,
    media_cancel: Option<watch::Sender<bool>>,
    discovery_task: Option<JoinHandle<()>>,
    discovery_request: u64,
    preview_task: Option<JoinHandle<()>>,
    preview_request: u64,
    membership_task: Option<JoinHandle<()>>,
    membership_request: u64,
    search_task: Option<JoinHandle<()>>,
    search_request: u64,
    presence_task: Option<JoinHandle<()>>,
    presence_request: u64,
    presence_visible: Vec<String>,
    thread_task: Option<JoinHandle<()>>,
    thread_conversation: Option<Conversation>,
    thread_request: u64,
    directory: Option<twayblade_core::space_actions::Directory>,
    directory_request: u64,
    leave_request: u64,
    leave_plan: Option<(String, Arc<twayblade_core::space_actions::LeavePlan>)>,
    typing_intent: Option<watch::Sender<Option<(String, bool)>>>,
    /// Rooms whose ring was declined or dismissed here, until it ends.
    handled_rings: std::collections::HashSet<String>,
    activity_task: Option<JoinHandle<()>>,
    /// The latest reaction seen per room this session (#154); shown in
    /// place of the latest message when newer.
    latest_reactions: std::collections::HashMap<String, twayblade_core::activity::RoomPreview>,
    /// Media kept on this device, in bytes (#174); `None` keeps it in memory.
    media_cache_limit: Option<u64>,
}

impl State {
    fn stop(&mut self) {
        self.history.clear();
        self.clear_previews();
        self.cancel_edit();
        self.cancel_call();
        self.incoming_control = None;
        self.cancel_discovery();
        self.cancel_media();
        self.cancel_search();
        self.cancel_presence();
        self.security = None;
        self.directory = None;
        self.leave_plan = None;
        for task in self.tasks.drain(..) {
            task.abort();
        }
        if let Some(task) = self.timeline_task.take() {
            task.abort();
        }
        if let Some(task) = self.thread_task.take() {
            task.abort();
        }
        self.thread_conversation = None;
        self.conversation = None;
        self.typing_intent = None;
        self.handled_rings.clear();
        if let Some(task) = self.activity_task.take() {
            task.abort();
        }
        self.latest_reactions.clear();
        self.epoch = self.epoch.wrapping_add(1);
        self.selection = self.selection.wrapping_add(1);
    }
}

enum BrowserLogin {
    OAuth(auth::OAuthLogin),
    Sso(auth::SsoLogin),
}
impl BrowserLogin {
    fn browser_url(&self) -> &str {
        match self {
            Self::OAuth(login) => login.browser_url(),
            Self::Sso(login) => login.browser_url(),
        }
    }
    async fn finish(self, cancel: watch::Receiver<bool>) -> Result<Account, AuthError> {
        match self {
            Self::OAuth(login) => login.finish(cancel).await,
            Self::Sso(login) => login.finish(cancel).await,
        }
    }
}

impl Snapshot {
    /// Account lifecycle resets retain only global application state.
    fn clear_account(&mut self, preview_size: previews::PreviewSize) {
        // The other saved accounts keep their counts across a switch.
        let mut accounts = std::mem::take(&mut self.accounts);
        for account in &mut accounts {
            account.active = false;
        }
        *self = Self {
            accounts,
            updater: self.updater.clone(),
            no_network: self.no_network,
            update_download: self.update_download.clone(),
            revision: self.revision,
            reduce_motion: self.reduce_motion,
            preview_size,
            ..Default::default()
        };
    }
}

pub(super) struct Backend {
    _instance: Option<auth::InstanceLock>,
    motion_task: JoinHandle<()>,
    update_task: JoinHandle<()>,
    network_task: JoinHandle<()>,
    metered_task: JoinHandle<()>,
    update_config: watch::Sender<twayblade_platform::updates::Preferences>,
    runtime: Runtime,
    state: Arc<Mutex<State>>,
    updates: watch::Sender<Snapshot>,
    notification_config: watch::Sender<NotificationConfig>,
    // Serialize lifecycle changes. GPUI invokes operations only on background workers.
    lifecycle: Mutex<()>,
    oauth: Mutex<Option<BrowserLogin>>,
    update_download: Mutex<Option<JoinHandle<()>>>,
    /// Saved accounts other than the open one, syncing in the background.
    inactive: background::Inactive,
}

pub(super) fn render_viewer_image(
    image: &mut twayblade_core::conversation::ViewerImage,
) -> Arc<gpui_kit::RenderImage> {
    let mut frames = std::mem::take(&mut image.frames);
    for frame in &mut frames {
        for pixel in frame.buffer_mut().pixels_mut() {
            pixel.0.swap(0, 2);
        }
    }
    Arc::new(gpui_kit::RenderImage::new(frames))
}

fn publish(sender: &watch::Sender<Snapshot>, update: impl FnOnce(&mut Snapshot)) {
    sender.send_modify(|snapshot| {
        update(snapshot);
        snapshot.reduce_motion = twayblade_platform::reduce_motion();
        snapshot.revision = snapshot.revision.wrapping_add(1);
    });
}

/// The direct-download installer, from the user's Download to Open Installer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum UpdateDownload {
    #[default]
    Idle,
    Downloading {
        version: String,
        received: u64,
        total: u64,
    },
    /// Size and SHA-256 matched the release.
    Ready {
        version: String,
        path: std::path::PathBuf,
    },
    Failed(twayblade_platform::updates::DownloadError),
}

fn publish_updater(
    sender: &watch::Sender<Snapshot>,
    updater: twayblade_platform::updates::Snapshot,
) {
    let changed = sender.borrow().updater != updater;
    if changed {
        publish(sender, |snapshot| snapshot.updater = updater);
    }
}

pub(super) enum SpaceAction {
    Directory(String),
    NextDirectory(String),
    Join(String, Vec<String>),
    JoinSpace(String),
    Invite(String, bool),
    PlanLeave(String),
    Leave(String, std::collections::HashSet<String>),
    Create(twayblade_core::space_actions::CreateRoom),
    CreateVoice(twayblade_core::space_actions::CreateRoom),
    CreateSpace(twayblade_core::space_actions::CreateSpace),
    CreateSubspace(twayblade_core::space_actions::CreateRoom),
    Dm(String),
    InviteMember(String, String),
    LeaveRoom(String),
}
pub(super) enum SpaceOutcome {
    Directory(twayblade_core::space_actions::DirectorySnapshot),
    Leave(Vec<twayblade_core::space_actions::LeaveCandidate>),
    Room(String),
    PartialRoom(String),
    Done,
}
fn space_failure(error: twayblade_core::space_actions::SpaceError) -> ServiceError {
    use twayblade_core::space_actions::SpaceError::*;
    failure(match error {
        InvalidId => "Enter a valid Matrix room or user ID and a room name when creating a room.",
        SpaceRequired => "Choose a space for this channel. Channels cannot be created in Home.",
        NotSpace => "This ID belongs to a room. Enter a space ID or alias.",
        Unavailable => "This space or invitation is no longer available. Refresh and try again.",
        Permission => "You do not have permission to add rooms to this space.",
        Hierarchy => "Rooms could not be loaded. The space may be private or inaccessible.",
        Join => {
            "Could not join. Restricted rooms require membership in an allowed space; private rooms require an invitation."
        }
        Leave => {
            "Some rooms could not be left. Your remaining memberships are preserved; review and retry."
        }
        Create => {
            "The conversation could not be created. Check your connection and server permissions."
        }
        ParentLink { .. } => {
            "The room was created, but its space links could not be completed. Do not create it again."
        }
        InviteDenied => "You do not have permission to invite people to this room.",
        InviteFailed => {
            "The invitation could not be sent. Check the Matrix ID and your connection."
        }
    })
}

pub(super) enum SecurityAction {
    Setup,
    Refresh,
    SignOutBrowser(String),
    Recover(Zeroizing<String>),
    Reset,
    /// Send a request to all of this account's other devices.
    VerifySelf,
    VerifyUser(String),
    Accept,
    Confirm,
    Cancel(bool),
    SignOut(String, Zeroizing<String>),
}
pub(super) enum SecurityOutcome {
    Done,
    RecoveryKey(Zeroizing<String>),
    BrowserUrl(String),
}

pub(super) enum TimelineAction {
    React {
        message: String,
        key: String,
    },
    /// Polls (#181): create one, vote, or end one this account started.
    SendPoll(twayblade_core::conversation::PollDraft),
    /// Stickers (#183).
    SendSticker(twayblade_core::stickers::Sticker),
    /// A recorded voice message (#184).
    SendVoice {
        ogg: Vec<u8>,
        duration: std::time::Duration,
        waveform: Vec<f32>,
    },
    Vote {
        message: String,
        answer: String,
    },
    EndPoll {
        message: String,
    },
    Retry {
        message: String,
    },
    Cancel {
        message: String,
    },
    Read {
        event_id: String,
    },
}

pub(super) const LOADING_STATUS: &str = "Loading messages…";

pub(super) fn timeline_status_text(status: TimelineStatus) -> &'static str {
    match status {
        TimelineStatus::Loading => LOADING_STATUS,
        TimelineStatus::Retrying => "Messages are taking longer to load. Trying again…",
        TimelineStatus::Ready => "",
        TimelineStatus::Unavailable => "This conversation is no longer available.",
        TimelineStatus::Failed => "Messages could not be loaded. Select the conversation to retry.",
        TimelineStatus::HistoryFailed => "Some history could not be loaded. Try Load Earlier.",
    }
}

fn auth_failure(error: AuthError) -> ServiceError {
    failure(match error {
        AuthError::OAuth => "Browser sign-in failed. Check your connection and try again.",
        AuthError::Callback => "The browser response was invalid. Start sign-in again.",
        AuthError::Cancelled => "Browser sign-in cancelled.",
        AuthError::Timeout => "Browser sign-in timed out after five minutes. Try again.",
        AuthError::Storage => {
            "Secure session storage could not be opened. Unlock your OS credential store and retry."
        }
        AuthError::Restore => {
            "The saved session could not be restored. It has been retained for recovery."
        }
        AuthError::Login => "Sign-in failed. Check your credentials, homeserver and connection.",
        AuthError::Logout => {
            "Sign-out could not be completed. The session has been retained; retry when connected."
        }
        AuthError::DuplicateAccount => {
            "This account is already saved here. Open it from the account menu, or with Try Again if it didn’t open."
        }
        AuthError::AlreadyRunning => "Twayblade is already running. Close the other window first.",
        AuthError::CredentialDenied => {
            if cfg!(target_os = "macos") {
                "Twayblade wasn’t allowed to open your saved session. Choose Try Again, then Always Allow when macOS asks."
            } else {
                "Your saved session couldn’t be opened because access was refused. Unlock your keyring and choose Try Again."
            }
        }
    })
}

fn discovery_failure(error: DiscoveryError) -> ServiceError {
    failure(match error {
        DiscoveryError::InvalidHomeserver => {
            "Enter a server name such as matrix.org, or an HTTPS homeserver URL."
        }
        DiscoveryError::InsecureHomeserver => {
            "This server does not offer a secure (HTTPS) connection."
        }
        DiscoveryError::Connection => {
            "Could not connect to this homeserver. Check its URL and network connection."
        }
    })
}

fn profile_failure(error: ProfileError) -> ServiceError {
    failure(match error {
        ProfileError::InvalidImage => "Choose an image up to 8 MB and 4096 pixels per side.",
        ProfileError::InvalidUser => "This user ID is not valid.",
        ProfileError::Unavailable => {
            "This profile could not be loaded. Check your connection and try again."
        }
    })
}

/// Offline from the first failed sync until it reconnects (the "Connecting" and
/// "Syncing" steps in between are still offline from the user's side).
fn next_offline(was_offline: bool, status: SyncStatus) -> bool {
    match status {
        SyncStatus::Offline => true,
        SyncStatus::Connected | SyncStatus::Failed | SyncStatus::Stopped => false,
        SyncStatus::Connecting | SyncStatus::Syncing => was_offline,
    }
}

fn sync_status_text(status: SyncStatus) -> &'static str {
    match status {
        SyncStatus::Connecting => "Connecting…",
        SyncStatus::Syncing => "Syncing conversations…",
        SyncStatus::Connected => "Connected",
        SyncStatus::Offline => "Offline · reconnecting…",
        SyncStatus::Failed => "Synchronization couldn't start · restart Twayblade",
        SyncStatus::Stopped => "Synchronization stopped",
    }
}

fn media_failure(error: twayblade_core::conversation::AttachmentError) -> ServiceError {
    use twayblade_core::conversation::AttachmentError::*;
    failure(&match error {
        Limit { maximum } => format!(
            "This file exceeds the server’s upload limit of {} MB.",
            maximum / 1_000_000
        ),
        File => "This file could not be read.".into(),
        Connection => "The server’s upload limit could not be checked. Try again.".into(),
        Upload => "The attachment could not be queued or cancelled.".into(),
        Download => "The attachment could not be saved.".into(),
        Unavailable => "This attachment is no longer available.".into(),
    })
}

fn conversation_failure(error: ConversationError) -> ServiceError {
    failure(match error {
        ConversationError::EmptyMessage => "Write a message first.",
        ConversationError::VoiceOnly => {
            "Voice channels are for talking and do not accept messages."
        }
        ConversationError::Formatting(_) => {
            "This message is too large to format. Shorten it and try again."
        }
        ConversationError::Queue => "Message could not be queued. Your draft has been kept.",
        ConversationError::Pagination => "Older messages could not be loaded. Try again.",
        ConversationError::Unavailable => "This message is no longer available for that action.",
        ConversationError::Reaction => "The reaction could not be updated. Try again.",
        ConversationError::Retry => "The message could not be retried. Try again.",
        ConversationError::Cancel => "The failed message could not be cancelled. Try again.",
        ConversationError::Receipt => "The read marker could not be updated.",
        ConversationError::InvalidPoll => {
            "Add a question and at least two answers. Ended polls take no more votes."
        }
    })
}

impl Backend {
    pub(super) fn new() -> Result<Arc<Self>, ServiceError> {
        let backend = Self::with_lock(Some(auth::lock_instance().map_err(auth_failure)?))?;
        let preferences = crate::preferences::Preferences::path()
            .and_then(|p| crate::preferences::Preferences::load(&p).ok())
            .unwrap_or_default();
        backend.apply_preview_size(preferences.chat.preview_size)?;
        // Unit/UI fixtures never contact the public release service.
        #[cfg(not(test))]
        backend.configure_updates(preferences.updates);
        Ok(backend)
    }

    pub(super) fn with_lock(
        instance: Option<auth::InstanceLock>,
    ) -> Result<Arc<Self>, ServiceError> {
        let runtime = Runtime::new().map_err(|_| failure("Background runtime could not start."))?;
        let (updates, _) = watch::channel(Snapshot {
            reduce_motion: twayblade_platform::reduce_motion(),
            ..Default::default()
        });
        let mut motion = twayblade_platform::reduce_motion_changes();
        let motion_updates = updates.clone();
        let motion_task = runtime.spawn(async move {
            while motion.changed().await.is_ok() {
                let reduced = *motion.borrow_and_update();
                let changed = motion_updates.borrow().reduce_motion != reduced;
                if changed {
                    publish(&motion_updates, |view| view.reduce_motion = reduced);
                }
            }
        });
        let (update_config, receive) = watch::channel(twayblade_platform::updates::Preferences {
            enabled: false,
            ..Default::default()
        });
        let update_snapshots = updates.clone();
        let update_task =
            runtime.spawn(twayblade_platform::updates::run(receive, move |updater| {
                publish_updater(&update_snapshots, updater);
            }));
        let network_snapshots = updates.clone();
        let network_task = runtime.spawn(twayblade_platform::network::run(move |available| {
            if network_snapshots.borrow().no_network == available {
                publish(&network_snapshots, |view| view.no_network = !available);
            }
        }));
        // Metered connections pause automatic image downloads (#174).
        let state = Arc::new(Mutex::new(State::default()));
        let metered_state = state.clone();
        let metered_updates = updates.clone();
        let metered_task =
            runtime.spawn(twayblade_platform::network::run_metered(move |metered| {
                let Ok(mut state) = metered_state.lock() else {
                    return;
                };
                state.previews.metered = metered;
                state.previews.invalidate_plan();
                previews::schedule(
                    &tokio::runtime::Handle::current(),
                    &metered_state,
                    &metered_updates,
                    &mut state,
                );
            }));
        Ok(Arc::new(Self {
            _instance: instance,
            network_task,
            metered_task,
            motion_task,
            update_task,
            update_config,
            runtime,
            updates,
            notification_config: watch::channel(NotificationConfig::default()).0,
            state,
            lifecycle: Mutex::new(()),
            oauth: Mutex::new(None),
            update_download: Mutex::new(None),
            inactive: Default::default(),
        }))
    }

    /// Keeps up to `limit` bytes of media on this device (#174), or none.
    pub(super) fn set_media_cache(&self, limit: Option<u64>) -> Result<(), ServiceError> {
        let account = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| failure("Session is unavailable."))?;
            state.media_cache_limit = limit;
            state.account.clone()
        };
        if let Some(account) = account {
            self.runtime
                .block_on(account.set_media_cache_limit(limit))
                .map_err(|_| failure("The media cache could not be changed."))?;
        }
        Ok(())
    }

    /// Bytes the media cache takes on disk, when known.
    pub(super) fn media_cache_size(&self) -> Option<u64> {
        let account = self.state.lock().ok()?.account.clone()?;
        self.runtime
            .block_on(account.media_cache_size())
            .ok()
            .flatten()
    }

    /// Removes all cached media of the open account.
    pub(super) fn clear_media_cache(&self) -> Result<(), ServiceError> {
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .ok_or_else(|| failure("No account is open."))?;
        self.runtime
            .block_on(account.clear_media_cache())
            .map_err(|_| failure("The media cache could not be cleared."))
    }

    /// Downloads the available release's installer for this machine and checks
    /// it against the release's checksum; a new request replaces an older one.
    pub(super) fn download_update(&self) -> Result<(), ServiceError> {
        use twayblade_platform::updates::download;
        let (version, target) = {
            let snapshot = self.updates.borrow();
            let available = snapshot
                .updater
                .available
                .as_ref()
                .ok_or_else(|| failure("No update is available."))?;
            let target = available
                .download
                .clone()
                .ok_or_else(|| failure("This release has no installer for this computer."))?;
            (available.version.clone(), target)
        };
        let directory =
            download::directory().ok_or_else(|| failure("No folder to save the update in."))?;
        let mut task = self
            .update_download
            .lock()
            .map_err(|_| failure("The update download is unavailable."))?;
        if let Some(previous) = task.take() {
            previous.abort();
        }
        let updates = self.updates.clone();
        let total = target.size;
        publish(&updates, |view| {
            view.update_download = UpdateDownload::Downloading {
                version: version.clone(),
                received: 0,
                total,
            }
        });
        *task = Some(self.runtime.spawn(async move {
            let mut shown = 0u64;
            let result = download::fetch(&target, &directory, |received| {
                // About once per percent.
                if received.saturating_sub(shown) >= (total / 100).max(1) || received == total {
                    shown = received;
                    publish(&updates, |view| {
                        if let UpdateDownload::Downloading { received: now, .. } =
                            &mut view.update_download
                        {
                            *now = received;
                        }
                    });
                }
            })
            .await;
            publish(&updates, |view| {
                view.update_download = match result {
                    Ok(path) => UpdateDownload::Ready { version, path },
                    Err(error) => UpdateDownload::Failed(error),
                }
            });
        }));
        Ok(())
    }

    /// Opens the verified installer. Not during a call: installing replaces the
    /// app the call runs in.
    pub(super) fn open_update(&self) -> Result<(), ServiceError> {
        let (in_call, path) = {
            let snapshot = self.updates.borrow();
            let in_call = snapshot.call.as_ref().is_some_and(|call| {
                !matches!(call.phase, twayblade_core::calls::CallPhase::Ended(_))
            });
            let path = match &snapshot.update_download {
                UpdateDownload::Ready { path, .. } => Some(path.clone()),
                _ => None,
            };
            (in_call, path)
        };
        if in_call {
            return Err(failure("Leave the call before installing the update."));
        }
        let path = path.ok_or_else(|| failure("Download the update first."))?;
        twayblade_platform::updates::download::open(&path)
            .map_err(|_| failure("The installer could not be opened."))
    }

    pub(super) fn configure_updates(&self, preferences: twayblade_platform::updates::Preferences) {
        self.update_config.send_if_modified(|current| {
            if *current == preferences {
                return false;
            }
            *current = preferences;
            true
        });
    }

    pub(super) fn discover(&self, homeserver: String) -> Result<LoginOptions, ServiceError> {
        let discovery = self
            .runtime
            .block_on(twayblade_core::discover_login(&homeserver))
            .map_err(discovery_failure)?;
        Ok(LoginOptions {
            homeserver: discovery.homeserver,
            password: discovery
                .legacy_flows
                .as_ref()
                .is_some_and(|flows| flows.iter().any(|flow| flow == "m.login.password")),
            browser: discovery.oauth_metadata_available,
            sso: discovery.sso,
            providers: discovery.identity_providers,
        })
    }

    pub(super) fn restore(&self) -> Result<bool, ServiceError> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        if let Some(account) = self
            .runtime
            .block_on(auth::restore())
            .map_err(auth_failure)?
        {
            self.connect(account)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// `add` signs in another account next to the saved ones; otherwise a
    /// signed-out session is resumed when there is one.
    pub(super) fn login(
        &self,
        homeserver: String,
        username: String,
        password: String,
        add: bool,
    ) -> Result<(), ServiceError> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        let password = Zeroizing::new(password);
        let recovery = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .filter(|_| !add)
            .filter(|account| *account.session_state().borrow() == SessionState::SoftLoggedOut);
        let account = self
            .runtime
            .block_on(async move {
                if let Some(account) = recovery {
                    account.reauthenticate_password(password).await
                } else {
                    auth::login_password(homeserver, username, password).await
                }
            })
            .map_err(auth_failure)?;
        self.connect(account)
    }

    pub(super) fn begin_oauth(
        &self,
        homeserver: String,
        sso: bool,
        provider: Option<String>,
        add: bool,
    ) -> Result<String, ServiceError> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        let recovery = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .filter(|_| !add)
            .filter(|account| *account.session_state().borrow() == SessionState::SoftLoggedOut);
        let pending = self
            .runtime
            .block_on(async move {
                match (sso, recovery) {
                    (true, Some(account)) => auth::SsoLogin::reauthenticate(account, provider)
                        .await
                        .map(BrowserLogin::Sso),
                    (false, Some(account)) => auth::OAuthLogin::reauthenticate(account)
                        .await
                        .map(BrowserLogin::OAuth),
                    (true, None) => auth::SsoLogin::begin(homeserver, provider)
                        .await
                        .map(BrowserLogin::Sso),
                    (false, None) => auth::OAuthLogin::begin(homeserver)
                        .await
                        .map(BrowserLogin::OAuth),
                }
            })
            .map_err(auth_failure)?;
        let url = pending.browser_url().to_owned();
        *self
            .oauth
            .lock()
            .map_err(|_| failure("Session is unavailable."))? = Some(pending);
        Ok(url)
    }

    pub(super) fn finish_oauth(&self, cancel: watch::Receiver<bool>) -> Result<(), ServiceError> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        let pending = self
            .oauth
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .take()
            .ok_or_else(|| failure("Start browser sign-in again."))?;
        let account = self
            .runtime
            .block_on(pending.finish(cancel))
            .map_err(auth_failure)?;
        self.connect(account)
    }

    pub(super) fn recovery_options(&self) -> Result<LoginOptions, ServiceError> {
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .ok_or_else(|| failure("No saved session."))?;
        if *account.session_state().borrow() != SessionState::SoftLoggedOut {
            return Err(failure("This session cannot be resumed."));
        }
        self.discover(account.homeserver())
    }

    pub(super) fn discard_revoked_session(&self) -> Result<(), ServiceError> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .ok_or_else(|| failure("No saved session."))?;
        let identity = account.notification_identity();
        self.runtime
            .block_on(account.discard_revoked_session())
            .map_err(auth_failure)?;
        twayblade_platform::notifications::clear_account_notifications(
            &identity,
            account.instance_id(),
        );
        let mut state = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        state.stop();
        state.account = None;
        publish(&self.updates, |snapshot| {
            snapshot.clear_account(state.previews.size);
        });
        drop(state);
        self.open_next_account()
    }

    /// Opens another saved account (from the account menu). Refused during a
    /// call, which belongs to the open account.
    pub(super) fn switch_account(&self, id: String) -> Result<(), ServiceError> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        {
            let state = self
                .state
                .lock()
                .map_err(|_| failure("Session is unavailable."))?;
            if state
                .account
                .as_ref()
                .is_some_and(|account| account.id() == id)
            {
                return Ok(());
            }
            let in_call = self.updates.borrow().call.as_ref().is_some_and(|call| {
                !matches!(call.phase, twayblade_core::calls::CallPhase::Ended(_))
            });
            if in_call || state.call_task.is_some() {
                return Err(failure("Leave the call before switching accounts."));
            }
        }
        // Stop the open account first so its sync, notifications and calls end
        // before the other store is opened.
        let previous = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| failure("Session is unavailable."))?;
            state.stop();
            state.account.take()
        };
        twayblade_platform::notifications::clear_launch_activation();
        // The background client becomes the open one; the previous one keeps
        // syncing in its place.
        let account = match self.take_inactive(&id) {
            Some(account) => Ok(account),
            None => self
                .runtime
                .block_on(auth::restore_account(&id))
                .map_err(auth_failure),
        };
        if let Some(previous) = previous {
            self.demote(previous);
        }
        match account {
            Ok(account) => self.connect(account),
            Err(error) => {
                // Fall back to an account that opens, so the window is never
                // left without one while others are saved.
                let _ = self.open_next_account();
                Err(error)
            }
        }
    }

    /// After a sign-out: open the first remaining saved account, if any.
    fn open_next_account(&self) -> Result<(), ServiceError> {
        let Some(next) = auth::saved_accounts()
            .map_err(auth_failure)?
            .into_iter()
            .next()
        else {
            publish(&self.updates, |snapshot| snapshot.accounts.clear());
            return Ok(());
        };
        let account = match self.take_inactive(&next.id) {
            Some(account) => account,
            None => self
                .runtime
                .block_on(auth::restore_account(&next.id))
                .map_err(auth_failure)?,
        };
        self.connect(account)
    }

    /// Loads latest-message previews for the rooms the notifications popover
    /// lists; a newer request replaces an unfinished one.
    pub(super) fn request_previews(&self, rooms: Vec<String>) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let Some(account) = state.account.clone() else {
            return;
        };
        let epoch = state.epoch;
        if let Some(task) = state.activity_task.take() {
            task.abort();
        }
        let shared = self.state.clone();
        let updates = self.updates.clone();
        state.activity_task = Some(self.runtime.spawn(async move {
            let mut previews = account.room_previews(&rooms).await;
            // The first request starts tracking rooms the SDK did not follow
            // yet; their latest event is ready a moment later, so ask once more.
            if previews.len() < rooms.len() {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                previews = account.room_previews(&rooms).await;
            }
            let Ok(state) = shared.lock() else {
                return;
            };
            if state.epoch != epoch {
                return;
            }
            let mut previews: std::collections::HashMap<_, _> = previews
                .into_iter()
                .map(|preview| (preview.room.clone(), preview))
                .collect();
            for room in &rooms {
                if let Some(reaction) = state.latest_reactions.get(room) {
                    overlay_reaction(&mut previews, reaction.clone());
                }
            }
            if updates.borrow().activity_previews != previews {
                publish(&updates, |view| view.activity_previews = previews);
            }
        }));
    }

    /// Keeps the latest reaction of each room and shows it in the room's
    /// preview when it is newer than the latest message (#154).
    fn observe_reactions(&self, state: &mut State, account: Account) {
        let epoch = state.epoch;
        let shared = self.state.clone();
        let updates = self.updates.clone();
        state.tasks.push(self.runtime.spawn(async move {
            let reactions = account.reaction_previews();
            futures_util::pin_mut!(reactions);
            while let Some(reaction) = reactions.next().await {
                let Ok(mut state) = shared.lock() else {
                    return;
                };
                if state.epoch != epoch {
                    return;
                }
                state
                    .latest_reactions
                    .insert(reaction.room.clone(), reaction.clone());
                // Only rooms whose previews were asked for are updated here.
                if !updates
                    .borrow()
                    .activity_previews
                    .contains_key(&reaction.room)
                {
                    continue;
                }
                let mut previews = updates.borrow().activity_previews.clone();
                overlay_reaction(&mut previews, reaction);
                if updates.borrow().activity_previews != previews {
                    publish(&updates, |view| view.activity_previews = previews);
                }
            }
        }));
    }

    /// Marks the listed rooms read and clears the missed calls (the
    /// popover's Mark All as Read).
    pub(super) fn mark_all_read(&self, rooms: Vec<String>) -> Result<(), ServiceError> {
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .ok_or_else(|| failure("No saved session."))?;
        let instance = account.instance_id();
        let result = self.runtime.block_on(account.mark_rooms_read(&rooms));
        publish(&self.updates, |view| {
            if view.account_instance == instance {
                view.missed_calls.clear();
            }
        });
        result.map_err(|_| failure("Some conversations could not be marked as read. Try again."))
    }

    /// Forgets the missed calls of `room` (it was opened), or all of them.
    pub(super) fn clear_missed_calls(&self, room: Option<&str>) {
        let present = self
            .updates
            .borrow()
            .missed_calls
            .iter()
            .any(|call| room.is_none_or(|room| call.room == room));
        if present {
            publish(&self.updates, |view| {
                view.missed_calls
                    .retain(|call| room.is_some_and(|room| call.room != room));
            });
        }
    }

    pub(super) fn security_action(
        &self,
        expected: u128,
        action: SecurityAction,
    ) -> Result<SecurityOutcome, ServiceError> {
        let security = {
            let state = self
                .state
                .lock()
                .map_err(|_| failure("Session is unavailable."))?;
            if state.account.as_ref().map(Account::instance_id) != Some(expected) {
                return Err(failure("The account changed."));
            }
            state
                .security
                .clone()
                .ok_or_else(|| failure("Security information is still loading."))?
        };
        let result = self.runtime.block_on(async {
            use SecurityAction::*;
            match action {
                Setup => return security.setup_backup().await.map(SecurityOutcome::RecoveryKey),
                Refresh => security.refresh().await?,
                SignOutBrowser(device) => return security.device_management_url(device).await.map(SecurityOutcome::BrowserUrl),
                Recover(key) => security.recover(key).await?,
                Reset => return security.reset_recovery().await.map(SecurityOutcome::RecoveryKey),
                VerifySelf => security.request_self_verification().await?,
                VerifyUser(user) => security.request_user_verification(user).await?,
                Accept => security.accept_verification().await?,
                Confirm => security.confirm_verification().await?,
                Cancel(mismatch) => security.cancel_verification(mismatch).await?,
                SignOut(device, password) => security.sign_out_device(device, password).await?,
            }
            Ok(SecurityOutcome::Done)
        }).map_err(|error| failure(match error {
            twayblade_core::security::SecurityError::Unavailable => "Security information could not be loaded. Check your connection.",
            twayblade_core::security::SecurityError::Setup => "Secure backup could not be set up. Verify this device before trying again.",
            twayblade_core::security::SecurityError::Recovery => "Recovery failed. Check your recovery key or passphrase and connection.",
            twayblade_core::security::SecurityError::Verification => "Verification could not be completed. Start again on both devices.",
            twayblade_core::security::SecurityError::NoSignedSession => "None of your other sessions can approve this one. Use your recovery key instead.",
            twayblade_core::security::SecurityError::DeviceAuthentication => "The device could not be signed out. Check your password or your server’s authentication requirements.",
        }))?;
        let state = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        if state.account.as_ref().map(Account::instance_id) != Some(expected) {
            return Err(failure("The account changed."));
        }
        Ok(result)
    }

    pub(super) fn snapshot(&self) -> Snapshot {
        self.updates.borrow().clone()
    }

    /// watch coalesces updates, so there is no unbounded event queue. Its
    /// receiver is executor-agnostic and can be awaited on the UI thread.
    pub(super) fn subscribe(&self) -> watch::Receiver<Snapshot> {
        self.updates.subscribe()
    }

    /// The revision of the newest published snapshot, without cloning it. The
    /// window compares it with what it has applied to notice a missed update.
    pub(super) fn revision(&self) -> u64 {
        self.updates.borrow().revision
    }

    pub(super) fn select_room(&self, room_id: String) -> Result<(), ServiceError> {
        self.select_room_focus(room_id, None)
    }
    pub(super) fn open_event(&self, room: String, event: String) -> Result<(), ServiceError> {
        self.select_room_focus(room, Some(event))
    }
    fn select_room_focus(
        &self,
        room_id: String,
        target: Option<String>,
    ) -> Result<(), ServiceError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        let account = state
            .account
            .clone()
            .ok_or_else(|| failure("Sign in first."))?;
        if let Some(task) = state.timeline_task.take() {
            task.abort();
        }
        if let Some(task) = state.thread_task.take() {
            task.abort();
        }
        state.clear_previews();
        state.cancel_media();
        state.cancel_presence();
        state.thread_conversation = None;
        state.cancel_edit();
        publish(&self.updates, |view| {
            view.editing = None;
            view.edit_error = None;
            view.edit_saving = false;
        });
        state.conversation = None;
        if let Some(typing) = &state.typing_intent {
            typing.send_replace(None);
        }
        state.selection = state.selection.wrapping_add(1);
        let selection = state.selection;
        let epoch = state.epoch;
        state.history.reset_cursors();
        account.select_room(Some(&room_id));
        publish(&self.updates, |snapshot| {
            snapshot.focused_event = None;
            snapshot.media = MediaState::default();
            snapshot.media_thumbnails.clear();
            snapshot.media_thumbnail_order.clear();
            snapshot.selected_room = room_id.clone();
            snapshot.messages.clear();
            snapshot.thread = None;
            snapshot.timeline_ready = false;
            snapshot.members.clear();
            snapshot.members_state = MembersState::Loading;
            snapshot.typing.clear();
            snapshot.typing_others = 0;
            snapshot.timeline_status = LOADING_STATUS.into();
            snapshot.timeline_phase = TimelineStatus::Loading;
        });
        let shared = self.state.clone();
        let updates = self.updates.clone();
        let runtime = self.runtime.handle().clone();
        state.timeline_task = Some(self.runtime.spawn(async move {
            let stream: std::pin::Pin<
                Box<
                    dyn futures_util::Stream<
                            Item = twayblade_core::conversation::ConversationSnapshot,
                        > + Send,
                >,
            > = match target.clone() {
                Some(event) => Box::pin(account.event_updates(room_id, event, selection)),
                None => Box::pin(account.conversation_updates(room_id, selection)),
            };
            tokio::pin!(stream);
            while let Some(snapshot) = stream.next().await {
                let Ok(mut state) = shared.lock() else {
                    return;
                };
                if state.epoch != epoch || state.selection != selection {
                    return;
                }
                state.conversation = snapshot.conversation;
                publish(&updates, |view| {
                    view.timeline_ready = state.conversation.is_some();
                    view.timeline_status = timeline_status_text(snapshot.status).into();
                    view.timeline_phase = snapshot.status;
                    view.focused_event = target
                        .as_ref()
                        .filter(|id| {
                            snapshot
                                .messages
                                .iter()
                                .any(|m| m.event_id.as_ref() == Some(id))
                        })
                        .cloned();
                    view.messages = snapshot.messages;
                    view.members = snapshot.members;
                    for member in &mut view.members {
                        member.presence = view.presence.get(&member.user_id).cloned();
                    }
                    view.members_state = snapshot.members_state;
                    view.typing = snapshot.typing;
                    view.typing_others = snapshot.typing_others;
                    state.previews.cache.project(view, state.previews.size);
                });
                previews::schedule(&runtime, &shared, &updates, &mut state);
            }
        }));
        drop(state);
        self.observe_presence(Vec::new())
    }

    pub(super) fn select_thread(
        &self,
        room: String,
        root: Option<String>,
        account_id: u128,
        request: u64,
    ) -> Result<(), ServiceError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| failure("Session unavailable."))?;
        let account = state
            .account
            .clone()
            .filter(|a| a.instance_id() == account_id)
            .ok_or_else(|| failure("Account changed."))?;
        if self.updates.borrow().selected_room != room || request < state.thread_request {
            return Err(failure("Conversation changed."));
        }
        state.clear_thread_previews();
        state.cancel_edit();
        publish(&self.updates, |view| {
            view.editing = None;
            view.edit_error = None;
            view.edit_saving = false;
        });
        state.thread_request = request;
        if let Some(task) = state.thread_task.take() {
            task.abort();
        }
        state.thread_conversation = None;
        publish(&self.updates, |view| view.thread = None);
        let Some(root) = root else {
            self.schedule_previews(&mut state);
            return Ok(());
        };
        let epoch = state.epoch;
        let selection = state.selection;
        let shared = self.state.clone();
        let updates = self.updates.clone();
        let runtime = self.runtime.handle().clone();
        state.thread_task = Some(self.runtime.spawn(async move {
            let stream = account.thread_updates(room.clone(), root.clone(), request);
            tokio::pin!(stream);
            while let Some(snapshot) = stream.next().await {
                let Ok(mut state) = shared.lock() else {
                    return;
                };
                if state.epoch != epoch
                    || state.selection != selection
                    || state.thread_request != request
                {
                    return;
                }
                state.thread_conversation = snapshot.conversation;
                publish(&updates, |view| {
                    view.thread = Some(ThreadSnapshot {
                        room: room.clone(),
                        root: root.clone(),
                        request,
                        messages: snapshot.messages,
                        status: snapshot.status,
                        ready: state.thread_conversation.is_some(),
                        unread: snapshot.unread,
                    });
                    state.previews.cache.project(view, state.previews.size);
                });
                previews::schedule(&runtime, &shared, &updates, &mut state);
            }
        }));
        Ok(())
    }

    pub(super) fn thread_action(
        &self,
        room: String,
        root: String,
        account: u128,
        request: u64,
        action: ThreadAction,
    ) -> Result<bool, ServiceError> {
        let (conversation, epoch) = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| failure("Session unavailable."))?;
            if state.account.as_ref().map(Account::instance_id) != Some(account)
                || state.thread_request != request
                || !self
                    .updates
                    .borrow()
                    .thread
                    .as_ref()
                    .is_some_and(|t| t.root == root && t.room == room)
            {
                return Err(failure("Thread changed."));
            }
            let conversation = state
                .thread_conversation
                .clone()
                .ok_or_else(|| failure("Thread is loading."))?;
            if matches!(&action, ThreadAction::Send(..)) {
                state.history.reset_cursor(&room);
            }
            (conversation, state.epoch)
        };
        // Through the thread's timeline, so the SDK adds the thread relation.
        if let ThreadAction::Attach(draft) = action {
            return self
                .runtime
                .block_on(conversation.send_attachment(draft))
                .map(|_| false)
                .map_err(media_failure);
        }
        self.runtime
            .block_on(async move {
                match action {
                    ThreadAction::Send(body, mentions) => {
                        conversation.send(body.clone(), &mentions).await?;
                        self.record_sent(epoch, &room, body);
                        Ok(false)
                    }
                    ThreadAction::Older => conversation.older().await,
                    // Sent above, outside the conversation error mapping.
                    ThreadAction::Attach(_) => Ok(false),
                    ThreadAction::Timeline(action) => match action {
                        TimelineAction::Read { event_id } => {
                            conversation.mark_read(&event_id).await
                        }
                        TimelineAction::React { message, key } => {
                            conversation.toggle_reaction(&message, &key).await
                        }
                        TimelineAction::Retry { message } => conversation.retry(&message).await,
                        TimelineAction::Cancel { message } => conversation.cancel(&message).await,
                        TimelineAction::SendPoll(draft) => conversation.send_poll(draft).await,
                        TimelineAction::Vote { message, answer } => {
                            conversation.vote_poll(&message, vec![answer]).await
                        }
                        TimelineAction::EndPoll { message } => {
                            conversation.end_poll(&message).await
                        }
                        TimelineAction::SendSticker(sticker) => conversation
                            .send_sticker(&sticker)
                            .await
                            .map_err(|_| twayblade_core::conversation::ConversationError::Queue),
                        TimelineAction::SendVoice {
                            ogg,
                            duration,
                            waveform,
                        } => conversation
                            .send_voice(ogg, duration, waveform)
                            .await
                            .map_err(|_| twayblade_core::conversation::ConversationError::Queue),
                    }
                    .map(|_| false),
                }
            })
            .map_err(conversation_failure)
    }

    /// The first page of a subspace's rooms, for expanding it on the space
    /// home. Independent of the open directory and its pagination.
    pub(super) fn space_children(
        &self,
        expected: u128,
        id: String,
    ) -> Result<twayblade_core::space_actions::DirectorySnapshot, ServiceError> {
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session unavailable."))?
            .account
            .clone()
            .filter(|a| a.instance_id() == expected)
            .ok_or_else(|| failure("Account changed."))?;
        self.runtime.block_on(async {
            let directory = account.directory(&id).await.map_err(space_failure)?;
            directory.next_page().await.map_err(space_failure)
        })
    }

    pub(super) fn space_action(
        &self,
        expected: u128,
        request: u64,
        action: SpaceAction,
    ) -> Result<SpaceOutcome, ServiceError> {
        let account = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| failure("Session unavailable."))?;
            match &action {
                SpaceAction::Directory(_) => {
                    if request < state.directory_request {
                        return Err(failure("Directory changed."));
                    }
                    state.directory_request = request;
                }
                SpaceAction::PlanLeave(_) => {
                    if request < state.leave_request {
                        return Err(failure("Leave selection changed."));
                    }
                    state.leave_request = request;
                }
                _ => {}
            }
            state
                .account
                .clone()
                .filter(|a| a.instance_id() == expected)
                .ok_or_else(|| failure("Account changed."))?
        };
        self.runtime.block_on(async {
            use SpaceAction::*;
            let result = match action {
                Directory(id) => {
                    let directory = account.directory(&id).await.map_err(space_failure)?;
                    let snapshot = directory.next_page().await.map_err(space_failure)?;
                    let mut state = self
                        .state
                        .lock()
                        .map_err(|_| failure("Session unavailable."))?;
                    if state.account.as_ref().map(Account::instance_id) != Some(expected) {
                        return Err(failure("Account changed."));
                    }
                    if state.directory_request != request {
                        return Err(failure("Directory changed."));
                    }
                    state.directory = Some(directory);
                    Ok(SpaceOutcome::Directory(snapshot))
                }
                NextDirectory(id) => {
                    let directory = self
                        .state
                        .lock()
                        .map_err(|_| failure("Session unavailable."))?
                        .directory
                        .clone()
                        .ok_or_else(|| failure("Open the directory again."))?;
                    let snapshot = directory.snapshot().await;
                    if snapshot.space != id {
                        return Err(failure("Directory changed."));
                    }
                    directory
                        .next_page()
                        .await
                        .map(SpaceOutcome::Directory)
                        .map_err(space_failure)
                }
                JoinSpace(id) => account
                    .join_space(&id)
                    .await
                    .map(SpaceOutcome::Room)
                    .map_err(space_failure),
                Join(id, via) => account
                    .join_room_or_space(&id, via)
                    .await
                    .map(SpaceOutcome::Room)
                    .map_err(space_failure),
                Invite(id, accept) => account
                    .respond_to_invite(&id, accept)
                    .await
                    .map(|_| SpaceOutcome::Done)
                    .map_err(space_failure),
                PlanLeave(id) => {
                    let plan = account.plan_leave_space(&id).await.map_err(space_failure)?;
                    let rooms = plan.rooms.clone();
                    let mut state = self
                        .state
                        .lock()
                        .map_err(|_| failure("Session unavailable."))?;
                    if state.account.as_ref().map(Account::instance_id) != Some(expected) {
                        return Err(failure("Account changed."));
                    }
                    if state.leave_request != request {
                        return Err(failure("Leave selection changed."));
                    }
                    state.leave_plan = Some((id, Arc::new(plan)));
                    Ok(SpaceOutcome::Leave(rooms))
                }
                Leave(id, selected) => {
                    let plan = self
                        .state
                        .lock()
                        .map_err(|_| failure("Session unavailable."))?
                        .leave_plan
                        .as_ref()
                        .filter(|(space, _)| space == &id)
                        .map(|(_, p)| p.clone())
                        .ok_or_else(|| failure("Review the leave selection again."))?;
                    plan.leave(selected)
                        .await
                        .map(|_| SpaceOutcome::Done)
                        .map_err(space_failure)
                }
                CreateSubspace(draft) => match account.create_subspace(draft).await {
                    Ok(_) => Ok(SpaceOutcome::Done),
                    Err(twayblade_core::space_actions::SpaceError::ParentLink { .. }) => Err(failure("The subspace was created, but linking it to its parent failed. Do not create it again; it remains available as a separate space.")),
                    Err(error) => Err(space_failure(error)),
                },
                action @ (Create(_) | CreateVoice(_)) => match match action {
                    Create(draft) => account.create_room(draft).await,
                    CreateVoice(draft) => account.create_voice_channel(draft).await,
                    _ => unreachable!(),
                } {
                    Ok(id) => Ok(SpaceOutcome::Room(id)),
                    Err(twayblade_core::space_actions::SpaceError::ParentLink { room }) => {
                        Ok(SpaceOutcome::PartialRoom(room))
                    }
                    Err(e) => Err(space_failure(e)),
                },
                CreateSpace(draft) => account
                    .create_space(draft)
                    .await
                    .map(SpaceOutcome::Room)
                    .map_err(space_failure),
                Dm(id) => account
                    .start_dm(&id)
                    .await
                    .map(SpaceOutcome::Room)
                    .map_err(space_failure),
                InviteMember(room, user) => account
                    .invite_user(&room, &user)
                    .await
                    .map(|_| SpaceOutcome::Done)
                    .map_err(space_failure),
                LeaveRoom(room) => account
                    .leave_room(&room)
                    .await
                    .map(|_| SpaceOutcome::Done)
                    .map_err(space_failure),
            };
            if self
                .state
                .lock()
                .map_err(|_| failure("Session unavailable."))?
                .account
                .as_ref()
                .map(Account::instance_id)
                != Some(expected)
            {
                return Err(failure("Account changed."));
            }
            result
        })
    }

    pub(super) fn update_profile(
        &self,
        expected: u128,
        update: twayblade_core::profile::ProfileUpdate,
    ) -> Result<Profile, ServiceError> {
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session unavailable."))?
            .account
            .clone()
            .filter(|a| a.instance_id() == expected)
            .ok_or_else(|| failure("Account changed."))?;
        self.runtime
            .block_on(account.update_profile(update))
            .map_err(profile_failure)?;
        self.profile(account.user_id().to_string(), None)
    }

    pub(super) fn member_action(
        &self,
        room: String,
        user: String,
        action: twayblade_core::room_state::MemberAction,
    ) -> Result<(), ServiceError> {
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .ok_or_else(|| failure("Sign in first."))?;
        self.runtime
            .block_on(account.member_action(&room, &user, action))
            .map_err(|_| failure("That action failed. You may not have permission in this room."))
    }

    pub(super) fn set_favourite(&self, room: String, favourite: bool) -> Result<(), ServiceError> {
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .ok_or_else(|| failure("Sign in first."))?;
        self.runtime
            .block_on(account.set_favourite(&room, favourite))
            .map_err(|_| failure("Favourite could not be changed. Try again."))
    }

    pub(super) fn set_archived(&self, room: String, archived: bool) -> Result<(), ServiceError> {
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .ok_or_else(|| failure("Sign in first."))?;
        self.runtime
            .block_on(account.set_archived(&room, archived))
            .map_err(|_| {
                failure(if archived {
                    "The conversation could not be archived. Try again."
                } else {
                    "The conversation could not be restored. Try again."
                })
            })
    }

    pub(super) fn set_unread(&self, room: String, unread: bool) -> Result<(), ServiceError> {
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .ok_or_else(|| failure("Sign in first."))?;
        self.runtime
            .block_on(account.set_unread(&room, unread))
            .map_err(|_| failure("The unread marker could not be changed. Try again."))
    }

    /// Square avatar PNG for `mxc` at `size` physical pixels. Bounded in core.
    pub(super) fn avatar(&self, mxc: String, size: u32) -> Result<Vec<u8>, ServiceError> {
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .ok_or_else(|| failure("Sign in first."))?;
        self.runtime
            .block_on(account.avatar_thumbnail(mxc, size))
            .map_err(|_| failure("Avatar unavailable."))
    }

    pub(super) fn sticker_picture(&self, mxc: String, size: u32) -> Result<Vec<u8>, ServiceError> {
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .ok_or_else(|| failure("Sign in first."))?;
        self.runtime
            .block_on(account.sticker_thumbnail(mxc, size))
            .map_err(|_| failure("Sticker unavailable."))
    }

    /// A voice message's audio as 48 kHz mono PCM (#184).
    pub(super) fn voice_audio(
        &self,
        room_id: String,
        expected_account: u128,
        message: String,
    ) -> Result<Vec<i16>, ServiceError> {
        let conversation = {
            let state = self
                .state
                .lock()
                .map_err(|_| failure("Session is unavailable."))?;
            if state.account.as_ref().map(Account::instance_id) != Some(expected_account)
                || self.updates.borrow().selected_room != room_id
            {
                return Err(failure("Conversation changed."));
            }
            state
                .conversation
                .clone()
                .ok_or_else(|| failure("Conversation is still loading."))?
        };
        let ogg = self
            .runtime
            .block_on(conversation.voice_audio(&message))
            .map_err(|_| failure("The voice message could not be downloaded."))?;
        twayblade_media::voice::decode_ogg(&ogg)
            .map_err(|_| failure("This voice message cannot be played."))
    }

    /// Sticker packs for the picker (#183), for the open room.
    pub(super) fn sticker_packs(
        &self,
        room: Option<String>,
    ) -> Result<Vec<twayblade_core::stickers::StickerPack>, ServiceError> {
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .ok_or_else(|| failure("Sign in first."))?;
        Ok(self
            .runtime
            .block_on(account.sticker_packs(room.as_deref())))
    }

    /// A homeserver link preview. Without an account there is nothing to show.
    pub(super) fn link_preview(
        &self,
        url: String,
    ) -> Result<
        twayblade_core::link_preview::LinkPreview,
        twayblade_core::link_preview::LinkPreviewError,
    > {
        use twayblade_core::link_preview::LinkPreviewError;
        let account = self
            .state
            .lock()
            .ok()
            .and_then(|state| state.account.clone())
            .ok_or(LinkPreviewError::Unavailable)?;
        self.runtime.block_on(account.link_preview(url))
    }

    pub(super) fn own_avatar_url(&self) -> Option<String> {
        let account = self.state.lock().ok()?.account.clone()?;
        self.runtime.block_on(account.own_avatar_url())
    }

    pub(super) fn profile(
        &self,
        user_id: String,
        room_id: Option<String>,
    ) -> Result<Profile, ServiceError> {
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .ok_or_else(|| failure("Sign in first."))?;
        let profile = self
            .runtime
            .block_on(account.profile(user_id, room_id))
            .map_err(profile_failure)?;
        let state = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        if state.account.as_ref().map(Account::instance_id) != Some(account.instance_id()) {
            return Err(failure("The account changed. Open the profile again."));
        }
        Ok(profile)
    }

    pub(super) fn clear_selection(&self) -> Result<(), ServiceError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        if let Some(task) = state.timeline_task.take() {
            task.abort();
        }
        state.selection = state.selection.wrapping_add(1);
        if let Some(task) = state.thread_task.take() {
            task.abort();
        }
        state.clear_previews();
        state.cancel_media();
        state.cancel_presence();
        state.thread_conversation = None;
        state.cancel_edit();
        publish(&self.updates, |view| {
            view.editing = None;
            view.edit_error = None;
            view.edit_saving = false;
        });
        state.conversation = None;
        if let Some(typing) = &state.typing_intent {
            typing.send_replace(None);
        }
        if let Some(account) = &state.account {
            account.select_room(None);
        }
        publish(&self.updates, |snapshot| {
            snapshot.focused_event = None;
            snapshot.media = MediaState::default();
            snapshot.media_thumbnails.clear();
            snapshot.media_thumbnail_order.clear();
            snapshot.selected_room.clear();
            snapshot.messages.clear();
            snapshot.thread = None;
            snapshot.timeline_ready = false;
            snapshot.members.clear();
            snapshot.members_state = MembersState::Loading;
            snapshot.typing.clear();
            snapshot.typing_others = 0;
            snapshot.timeline_status.clear();
            snapshot.timeline_phase = TimelineStatus::Ready;
        });
        drop(state);
        self.observe_presence(Vec::new())
    }

    pub(super) fn media_conversation(
        &self,
        room: &str,
        account: u128,
    ) -> Result<Conversation, ServiceError> {
        let state = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        if state.account.as_ref().map(Account::instance_id) != Some(account)
            || self.updates.borrow().selected_room != room
        {
            return Err(failure("Conversation changed."));
        }
        state
            .conversation
            .clone()
            .ok_or_else(|| failure("Conversation is still loading."))
    }
    pub(super) fn prepare_attachment(
        &self,
        room: String,
        account: u128,
        source: crate::ui::attachments::AttachmentSource,
    ) -> Result<twayblade_core::conversation::AttachmentDraft, ServiceError> {
        let conversation = self.media_conversation(&room, account)?;
        self.runtime
            .block_on(async {
                match source {
                    crate::ui::attachments::AttachmentSource::File(path) => {
                        conversation.prepare_file(path).await
                    }
                    crate::ui::attachments::AttachmentSource::Bytes(name, bytes) => {
                        conversation.prepare_bytes(name, bytes).await
                    }
                }
            })
            .map_err(media_failure)
    }
    pub(super) fn send_attachment(
        &self,
        room: String,
        account: u128,
        draft: twayblade_core::conversation::AttachmentDraft,
    ) -> Result<(), ServiceError> {
        let conversation = self.media_conversation(&room, account)?;
        self.runtime
            .block_on(conversation.send_attachment(draft))
            .map_err(media_failure)
    }
    pub(super) fn viewer_image(
        &self,
        room: String,
        account: u128,
        message: String,
        cancel: watch::Receiver<bool>,
    ) -> Result<
        (
            Arc<twayblade_core::conversation::ViewerImage>,
            Arc<gpui_kit::RenderImage>,
        ),
        twayblade_core::conversation::ImageError,
    > {
        use twayblade_core::conversation::ImageError;
        let gallery = {
            let state = self.state.lock().map_err(|_| ImageError::Unavailable)?;
            let view = self.updates.borrow();
            if state.account.as_ref().map(Account::instance_id) != Some(account)
                || view.selected_room != room
            {
                return Err(ImageError::Unavailable);
            }
            view.media
                .items
                .iter()
                .find(|i| i.event_id == message)
                .cloned()
                .zip(state.account.clone())
        };
        if let Some((item, account)) = gallery {
            let mut image = self
                .runtime
                .block_on(account.gallery_image(&item, cancel))?;
            let render = render_viewer_image(&mut image);
            return Ok((Arc::new(image), render));
        }
        let conversation = {
            let state = self.state.lock().map_err(|_| ImageError::Unavailable)?;
            let view = self.updates.borrow();
            if state.account.as_ref().map(Account::instance_id) != Some(account)
                || view.selected_room != room
            {
                return Err(ImageError::Unavailable);
            }
            if view
                .thread
                .as_ref()
                .is_some_and(|t| t.room == room && t.messages.iter().any(|m| m.id == message))
            {
                state.thread_conversation.clone()
            } else {
                state.conversation.clone()
            }
            .ok_or(ImageError::Unavailable)?
        };
        let mut image = self
            .runtime
            .block_on(conversation.viewer_image(&message, cancel))?;
        let render = render_viewer_image(&mut image);
        Ok((Arc::new(image), render))
    }

    pub(super) fn media_action(
        &self,
        room: String,
        account: u128,
        message: String,
        path: Option<std::path::PathBuf>,
    ) -> Result<(), ServiceError> {
        let main = self.media_conversation(&room, account)?;
        let conversation = {
            let state = self
                .state
                .lock()
                .map_err(|_| failure("Session unavailable."))?;
            if self
                .updates
                .borrow()
                .thread
                .as_ref()
                .is_some_and(|t| t.room == room && t.messages.iter().any(|m| m.id == message))
            {
                state
                    .thread_conversation
                    .clone()
                    .ok_or_else(|| failure("Thread changed."))?
            } else {
                main
            }
        };
        self.runtime
            .block_on(async {
                match path {
                    Some(path) => conversation.download_attachment(&message, &path).await,
                    None => conversation.cancel_attachment(&message).await,
                }
            })
            .map_err(media_failure)
    }

    /// Sends `body` to the open room, as a reply to `reply` when given.
    pub(super) fn send_text(
        &self,
        room_id: String,
        body: String,
        reply: Option<String>,
        mentions: Vec<twayblade_core::rich_text::Mention>,
    ) -> Result<(), ServiceError> {
        let (conversation, epoch) = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| failure("Session is unavailable."))?;
            if self.updates.borrow().selected_room != room_id {
                return Err(failure("Conversation changed. Your draft was kept."));
            }
            let conversation = state
                .conversation
                .clone()
                .ok_or_else(|| failure("Conversation is still loading."))?;
            state.history.reset_cursor(&room_id);
            (conversation, state.epoch)
        };
        self.runtime
            .block_on(async {
                match &reply {
                    Some(event) => {
                        conversation
                            .send_reply(body.clone(), event, &mentions)
                            .await
                    }
                    None => conversation.send(body.clone(), &mentions).await,
                }
            })
            .map_err(conversation_failure)?;
        self.record_sent(epoch, &room_id, body);
        Ok(())
    }

    pub(super) fn load_earlier(
        &self,
        room_id: String,
        account: u128,
    ) -> Result<bool, ServiceError> {
        let conversation = {
            let state = self
                .state
                .lock()
                .map_err(|_| failure("Session is unavailable."))?;
            if self.updates.borrow().selected_room != room_id
                || state.account.as_ref().map(Account::instance_id) != Some(account)
            {
                return Err(failure("Conversation changed."));
            }
            state
                .conversation
                .clone()
                .ok_or_else(|| failure("Conversation is still loading."))?
        };
        self.runtime
            .block_on(conversation.older())
            .map_err(conversation_failure)
    }

    pub(super) fn set_typing(&self, room_id: String, typing: bool) {
        if let Ok(state) = self.state.lock()
            && self.updates.borrow().selected_room == room_id
            && let Some(intent) = &state.typing_intent
        {
            intent.send_replace(Some((room_id, typing)));
        }
    }

    pub(super) fn timeline_action(
        &self,
        room_id: String,
        expected_account: u128,
        action: TimelineAction,
    ) -> Result<(), ServiceError> {
        let conversation = {
            let state = self
                .state
                .lock()
                .map_err(|_| failure("Session is unavailable."))?;
            if state.account.as_ref().map(Account::instance_id) != Some(expected_account)
                || self.updates.borrow().selected_room != room_id
            {
                return Err(failure("Conversation changed."));
            }
            state
                .conversation
                .clone()
                .ok_or_else(|| failure("Conversation is still loading."))?
        };
        self.runtime
            .block_on(async move {
                match action {
                    TimelineAction::React { message, key } => {
                        conversation.toggle_reaction(&message, &key).await
                    }
                    TimelineAction::Retry { message } => conversation.retry(&message).await,
                    TimelineAction::Cancel { message } => conversation.cancel(&message).await,
                    TimelineAction::Read { event_id } => conversation.mark_read(&event_id).await,
                    TimelineAction::SendPoll(draft) => conversation.send_poll(draft).await,
                    TimelineAction::Vote { message, answer } => {
                        conversation.vote_poll(&message, vec![answer]).await
                    }
                    TimelineAction::EndPoll { message } => conversation.end_poll(&message).await,
                    TimelineAction::SendSticker(sticker) => conversation
                        .send_sticker(&sticker)
                        .await
                        .map_err(|_| twayblade_core::conversation::ConversationError::Queue),
                    TimelineAction::SendVoice {
                        ogg,
                        duration,
                        waveform,
                    } => conversation
                        .send_voice(ogg, duration, waveform)
                        .await
                        .map_err(|_| twayblade_core::conversation::ConversationError::Queue),
                }
            })
            .map_err(conversation_failure)
    }

    pub(super) fn logout(&self) -> Result<(), ServiceError> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        let account = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| failure("Session is unavailable."))?;
            state.cancel_call();
            publish(&self.updates, |v| {
                v.incoming_calls.clear();
                v.room_calls.clear();
                if let Some(call) = &mut v.call {
                    call.phase = twayblade_core::calls::CallPhase::Ended(
                        twayblade_core::calls::EndReason::Logout,
                    );
                }
            });
            state.account.clone()
        };
        if let Some(account) = account {
            let identity = account.notification_identity();
            self.runtime
                .block_on(account.logout())
                .map_err(auth_failure)?;
            twayblade_platform::notifications::clear_account_notifications(
                &identity,
                account.instance_id(),
            );
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        state.stop();
        state.account = None;
        publish(&self.updates, |snapshot| {
            snapshot.clear_account(state.previews.size);
        });
        drop(state);
        self.open_next_account()
    }

    pub(super) fn stop(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.stop();
        }
    }
}

impl Backend {
    pub(super) fn notification_rule(
        &self,
        change: twayblade_core::notifications::RuleChange,
    ) -> Result<(), ServiceError> {
        let account = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?
            .account
            .clone()
            .ok_or_else(|| failure("Sign in to change notifications."))?;
        self.runtime.block_on(async {
            let rules = account
                .notification_rules()
                .await
                .map_err(|_| failure("Notification settings could not be loaded. Try again."))?;
            rules
                .change(change)
                .await
                .map_err(|_| failure("Notification settings could not be saved. Try again."))
        })
    }
    /// Opens `account` and then the other saved accounts in the background.
    fn connect(&self, account: Account) -> Result<(), ServiceError> {
        let result = self.connect_open(account);
        self.sync_inactive();
        result
    }

    fn connect_open(&self, account: Account) -> Result<(), ServiceError> {
        let _runtime = self.runtime.enter();
        let security = twayblade_core::security::Security::new(&account);
        let mut security_updates = security.subscribe();
        let mut state = self
            .state
            .lock()
            .map_err(|_| failure("Session is unavailable."))?;
        state.stop();
        state.account = Some(account.clone());
        state.security = Some(security);
        let limit = state.media_cache_limit;
        let cached = account.clone();
        state.tasks.push(self.runtime.spawn(async move {
            if cached.set_media_cache_limit(limit).await.is_err() {
                tracing::warn!(name: "media_cache_limit", applied = false);
            }
        }));
        let epoch = state.epoch;
        publish(&self.updates, |snapshot| {
            snapshot.clear_account(state.previews.size);
            snapshot.user_id = account.user_id();
            snapshot.account_instance = account.instance_id();
            snapshot.accounts = account_entries(Some(&account.id()), &snapshot.accounts);
            snapshot.sync_status = "Connecting…".into();
        });
        calls::observe(self, &mut state, account.clone());
        self.observe_reactions(&mut state, account.clone());
        state.tasks.push(self.runtime.spawn(notifications::run(
            account.clone(),
            epoch,
            self.state.clone(),
            self.updates.clone(),
            self.notification_config.subscribe(),
        )));
        let shared = self.state.clone();
        let updates = self.updates.clone();
        state.tasks.push(self.runtime.spawn(async move {
            while security_updates.changed().await.is_ok() {
                let snapshot = security_updates.borrow_and_update().clone();
                let Ok(state) = shared.lock() else {
                    return;
                };
                if state.epoch != epoch {
                    return;
                }
                publish(&updates, |view| view.security = snapshot);
            }
        }));
        let mut session_changes = account.session_state();
        let shared = self.state.clone();
        let updates = self.updates.clone();
        state.tasks.push(self.runtime.spawn(async move {
            loop {
                let session_state = *session_changes.borrow_and_update();
                if session_state != SessionState::Active {
                    if let Ok(mut state) = shared.lock() {
                        if state.epoch != epoch {
                            return;
                        }
                        state.stop();
                        publish(&updates, |view| {
                            view.editing = None;
                            view.edit_error = None;
                            view.edit_saving = false;
                            view.session_state = session_state;
                            view.timeline_ready = false;
                            view.sync_status.clear();
                        });
                    }
                    return;
                }
                if session_changes.changed().await.is_err() {
                    return;
                }
            }
        }));
        let (typing_tx, mut typing_rx) = watch::channel::<Option<(String, bool)>>(None);
        state.typing_intent = Some(typing_tx);
        let typing_account = account.clone();
        state.tasks.push(self.runtime.spawn(async move {
            let mut previous: Option<String> = None;
            while typing_rx.changed().await.is_ok() {
                let intent = typing_rx.borrow_and_update().clone();
                let next_room = intent.as_ref().map(|(room, _)| room.as_str());
                if previous.as_deref() != next_room
                    && let Some(room) = previous.take()
                {
                    let _ = typing_account.typing_notice(&room, false).await;
                }
                if let Some((room, active)) = intent {
                    let _ = typing_account.typing_notice(&room, active).await;
                    previous = Some(room);
                }
            }
        }));
        let rooms_account = account.clone();
        let shared = self.state.clone();
        let updates = self.updates.clone();
        state.tasks.push(self.runtime.spawn(async move {
            // The room stream ends when the SDK closes a channel or a sync
            // stops for good. If that happens while this login is still the
            // current, active one, a frozen list would keep saying "Connected":
            // log why and start the stream again after a growing pause.
            let mut failures = 0u32;
            let mut offline = false;
            loop {
                let stream = rooms_account.room_updates();
                tokio::pin!(stream);
                // Logged only when the room count or status changes.
                // status: 0 connecting, 1 syncing, 2 connected, 3 offline, 4 failed, 5 stopped.
                let mut last: Option<(usize, u64)> = None;
                while let Some(snapshot) = stream.next().await {
                    let Ok(state) = shared.lock() else {
                        return;
                    };
                    if state.epoch != epoch {
                        return;
                    }
                    let text = sync_status_text(snapshot.status);
                    offline = next_offline(offline, snapshot.status);
                    let code = match snapshot.status {
                        SyncStatus::Connecting => 0,
                        SyncStatus::Syncing => 1,
                        SyncStatus::Connected => 2,
                        SyncStatus::Offline => 3,
                        SyncStatus::Failed => 4,
                        SyncStatus::Stopped => 5,
                    };
                    if last != Some((snapshot.rooms.len(), code)) {
                        last = Some((snapshot.rooms.len(), code));
                        tracing::debug!(name: "rooms_snapshot", rooms = snapshot.rooms.len(), status = code);
                    }
                    let counts = background::totals(&snapshot.rooms);
                    let open = rooms_account.id();
                    let instance = rooms_account.instance_id();
                    publish(&updates, |view| {
                        background::set_counts(&mut view.accounts, &open, instance, counts);
                        view.sync_status = text.into();
                        view.offline = offline;
                        view.unread_total = snapshot
                            .rooms
                            .iter()
                            .fold(0u64, |sum, room| sum.saturating_add(room.unread));
                        view.rooms = snapshot.rooms;
                        for room in &mut view.rooms {
                            room.presence = room
                                .partner
                                .as_ref()
                                .and_then(|id| view.presence.get(id))
                                .cloned();
                        }
                        view.notifications = snapshot.notifications;
                        view.invites = snapshot.invites;
                    });
                }
                let current = shared.lock().is_ok_and(|state| state.epoch == epoch);
                let active = *rooms_account.session_state().borrow()
                    == twayblade_core::auth::SessionState::Active;
                tracing::warn!(name: "room_stream_task_end", epoch_current = current, session_active = active, failures);
                if !current || !active {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_secs(1u64 << failures.min(5))).await;
                failures = failures.saturating_add(1);
                tracing::info!(name: "room_stream_restart", failures);
            }
        }));
        let shared = self.state.clone();
        let updates = self.updates.clone();
        state.tasks.push(self.runtime.spawn(async move {
            let stream = account.space_updates();
            tokio::pin!(stream);
            while let Some(snapshot) = stream.next().await {
                let Ok(state) = shared.lock() else {
                    return;
                };
                if state.epoch != epoch {
                    return;
                }
                publish(&updates, |view| {
                    view.spaces_loaded = true;
                    view.spaces = snapshot.spaces;
                });
            }
        }));
        drop(state);
        self.observe_presence(Vec::new())
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.motion_task.abort();
        self.update_task.abort();
        self.network_task.abort();
        self.metered_task.abort();
        let state = match self.state.lock() {
            Ok(mut state) => {
                state.stop();
                std::mem::take(&mut *state)
            }
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        };
        // The fields drop the runtime before anything else, so release the
        // account (and its SDK stores) now, while the runtime is still up.
        release_in_runtime(&self.runtime, state);
        let inactive = self
            .inactive
            .try_lock()
            .map(|mut accounts| std::mem::take(&mut *accounts))
            .unwrap_or_default();
        release_in_runtime(&self.runtime, inactive);
    }
}

/// Drops `value` inside `runtime`. The SDK's SQLite stores close their
/// connections with `spawn_blocking`, which panics outside a Tokio runtime.
/// On macOS the app quits from an AppKit callback that can't unwind, so that
/// panic aborted the app on every quit.
fn release_in_runtime<T>(runtime: &Runtime, value: T) {
    let _context = runtime.enter();
    drop(value);
}

/// A reaction replaces a room's preview only when it is at least as new as
/// what the preview shows; an older one never hides a newer message.
fn overlay_reaction(
    previews: &mut std::collections::HashMap<String, twayblade_core::activity::RoomPreview>,
    reaction: twayblade_core::activity::RoomPreview,
) {
    let newer = previews
        .get(&reaction.room)
        .is_none_or(|shown| reaction.timestamp_ms >= shown.timestamp_ms);
    if newer {
        previews.insert(reaction.room.clone(), reaction);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_reaction_shows_only_when_it_is_newer_than_the_preview() {
        use twayblade_core::activity::{PreviewBody, RoomPreview};
        let preview = |at, body| RoomPreview {
            room: "!r".into(),
            sender: "@sam:example.org".into(),
            sender_name: "Sam".into(),
            own: false,
            body,
            timestamp_ms: at,
        };
        let reaction = |at| {
            preview(
                at,
                PreviewBody::Reaction {
                    key: "👍".into(),
                    target: None,
                },
            )
        };
        let mut previews = std::collections::HashMap::new();
        previews.insert("!r".to_owned(), preview(10, PreviewBody::Text("hi".into())));
        super::overlay_reaction(&mut previews, reaction(5));
        assert_eq!(previews["!r"].body, PreviewBody::Text("hi".into()));
        super::overlay_reaction(&mut previews, reaction(20));
        assert!(matches!(previews["!r"].body, PreviewBody::Reaction { .. }));
        // A room with no message preview yet takes the reaction.
        let mut empty = std::collections::HashMap::new();
        super::overlay_reaction(&mut empty, reaction(1));
        assert!(empty.contains_key("!r"));
    }

    #[test]
    fn offline_lasts_until_the_connection_is_back() {
        use super::{SyncStatus::*, next_offline};
        let mut offline = false;
        let mut seen = Vec::new();
        for status in [
            Syncing, Connected, Offline, Connecting, Syncing, Connected, Offline, Stopped,
        ] {
            offline = next_offline(offline, status);
            seen.push(offline);
        }
        assert_eq!(seen, [false, false, true, true, true, false, true, false]);
        // A start failure isn't "no internet".
        assert!(!next_offline(true, Failed));
    }
    #[test]
    fn unchanged_updater_state_does_not_publish_or_advance_the_revision() {
        let (sender, receiver) = tokio::sync::watch::channel(super::Snapshot::default());
        super::publish_updater(&sender, Default::default());
        assert_eq!(sender.borrow().revision, 0);
        assert!(!receiver.has_changed().unwrap());
        let checking = twayblade_platform::updates::Snapshot {
            phase: twayblade_platform::updates::Phase::Checking,
            ..Default::default()
        };
        super::publish_updater(&sender, checking.clone());
        assert_eq!(sender.borrow().revision, 1);
        super::publish_updater(&sender, checking);
        assert_eq!(sender.borrow().revision, 1);
    }
    #[test]
    fn account_reset_preserves_the_update_notice_but_clears_account_data() {
        let updater = twayblade_platform::updates::Snapshot {
            phase: twayblade_platform::updates::Phase::Available,
            checked_unix_seconds: Some(123),
            available: Some(twayblade_platform::updates::Available {
                version: "2.0.0".into(),
                prerelease: false,
                changelog: "Fixture release changes".into(),
                release_url: "https://github.com/zerw0/twayblade/releases/tag/v2.0.0".into(),
                upgrade_command: Some("brew upgrade --cask twayblade".into()),
                download: None,
            }),
            ..Default::default()
        };
        let mut snapshot = super::Snapshot {
            updater: updater.clone(),
            user_id: "@fixture:test".into(),
            account_instance: 42,
            revision: 17,
            ..Default::default()
        };
        snapshot.clear_account(Default::default());
        assert_eq!(snapshot.updater, updater);
        assert!(snapshot.user_id.is_empty());
        assert_eq!(snapshot.account_instance, 0);
        assert_eq!(snapshot.revision, 17);
    }
    #[test]
    fn update_config_is_global_and_stays_off_in_backend_fixtures() {
        let backend = super::Backend::with_lock(None).unwrap();
        backend.configure_updates(twayblade_platform::updates::Preferences {
            enabled: false,
            channel: twayblade_platform::updates::Channel::Prerelease,
        });
        assert!(!backend.update_config.borrow().enabled);
        assert_eq!(
            backend.update_config.borrow().channel,
            twayblade_platform::updates::Channel::Prerelease
        );
        assert!(backend.state.lock().unwrap().account.is_none());
    }
    use super::*;

    #[test]
    fn unauthenticated_commands_do_not_create_or_publish_account_state() {
        // No instance lock: unit tests must not touch the user data directory.
        let client = Backend::with_lock(None).unwrap();
        assert!(client.select_room("!room:example.org".into()).is_err());
        assert!(
            client
                .send_text("!room:example.org".into(), "test".into(), None, Vec::new())
                .is_err()
        );
        assert!(client.profile("@someone:example.org".into(), None).is_err());
        assert!(client.load_earlier("!room:example.org".into(), 0).is_err());
        let snapshot = client.snapshot();
        assert!(snapshot.user_id.is_empty());
        assert!(snapshot.selected_room.is_empty());
        assert!(snapshot.messages.is_empty());
        assert_eq!(snapshot.revision, 0);
    }

    /// Regression: quitting aborted because the SDK store was dropped after
    /// the runtime. Dropped outside a runtime, a client panics ("no reactor
    /// running") and aborts the whole process, so only the safe path is tested.
    #[test]
    fn sdk_stores_are_released_inside_the_runtime() {
        let store = std::env::temp_dir().join(format!("twayblade-release-{}", uuid_like_suffix()));
        let client = |runtime: &Runtime| -> matrix_sdk::Client {
            runtime
                .block_on(
                    matrix_sdk::Client::builder()
                        .homeserver_url("http://localhost:1")
                        .sqlite_store(&store, None)
                        .build(),
                )
                .unwrap()
        };
        let runtime = Runtime::new().unwrap();
        release_in_runtime(&runtime, client(&runtime));
        drop(runtime);
        let _ = std::fs::remove_dir_all(&store);
    }

    fn uuid_like_suffix() -> String {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        format!("{}-{nanos}", std::process::id())
    }
}
