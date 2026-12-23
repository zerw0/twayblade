//! OS credentials, notifications and appearance. No plaintext secret fallback.

use zeroize::Zeroizing;
#[cfg(target_os = "linux")]
mod accent;
pub mod diagnostics;
pub mod downloads;
pub mod media_devices;
mod motion;
pub mod network;
pub mod notifications;
pub mod ringtone;
pub mod updates;
pub use motion::{reduce_motion, reduce_motion_changes};

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
compile_error!("No credential backend is configured for this operating system");

const SERVICE: &str = if cfg!(debug_assertions) {
    "twayblade.development"
} else {
    "twayblade"
};
/// The service used before the rename to Twayblade; read once and migrated.
const LEGACY_SERVICE: &str = if cfg!(debug_assertions) {
    "matrix-client.development"
} else {
    "matrix-client"
};
const ACCOUNT: &str = "active-session-v1";

/// The application's folders (accounts, stores, preferences). Debug builds
/// use their own, as they use their own credential service: sharing the
/// account list let a development run treat the installed app's accounts as
/// missing, and an older branch's build reset the installed app's settings.
pub fn project_dirs() -> Option<directories::ProjectDirs> {
    let application = if cfg!(debug_assertions) {
        "Twayblade Development"
    } else {
        "Twayblade"
    };
    directories::ProjectDirs::from("", "Twayblade", application)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SecretStoreError {
    #[error("Secure credential storage is unavailable.")]
    Unavailable,
    /// The OS refused this app access to an existing credential: the user
    /// chose Deny on the macOS Keychain prompt (shown after an update of an
    /// ad-hoc signed build), or the keychain is locked. Retrying can succeed.
    #[error("Access to the stored credential was denied.")]
    Denied,
}

/// Maps a credential-store failure, separating a refused access from an
/// unavailable store.
fn failure(error: keyring::Error) -> SecretStoreError {
    #[cfg(target_os = "macos")]
    if let keyring::Error::PlatformFailure(inner) = &error
        && let Some(status) = inner.downcast_ref::<security_framework::base::Error>()
        && denied(status.code())
    {
        return SecretStoreError::Denied;
    }
    let _ = error;
    SecretStoreError::Unavailable
}

/// errSecAuthFailed (Deny on the access prompt), errSecUserCanceled and
/// errSecInteractionNotAllowed (locked keychain, no prompt possible).
#[cfg(target_os = "macos")]
fn denied(status: i32) -> bool {
    matches!(status, -25293 | -128 | -25308)
}

/// A named OS credential slot. Cloning this handle never reads credentials.
#[derive(Clone)]
pub struct SessionStore {
    service: String,
    /// The credential's account name inside the service: the original
    /// single-session slot, or one slot per saved account.
    account: String,
    /// Only the application's own slot migrates from the pre-rename service.
    legacy: Option<String>,
}

impl Default for SessionStore {
    fn default() -> Self {
        Self {
            service: SERVICE.into(),
            account: ACCOUNT.into(),
            legacy: Some(LEGACY_SERVICE.into()),
        }
    }
}

impl SessionStore {
    pub fn new(service: &str) -> Self {
        Self {
            service: service.into(),
            account: ACCOUNT.into(),
            legacy: None,
        }
    }

    /// The slot of one saved account, in the same service. `id` is a
    /// non-secret identifier (the account's store ID).
    pub fn slot(&self, id: &str) -> Self {
        Self {
            service: self.service.clone(),
            account: format!("session-{id}"),
            legacy: None,
        }
    }

    fn entry(&self) -> Result<keyring::Entry, SecretStoreError> {
        keyring::Entry::new(&self.service, &self.account).map_err(|_| SecretStoreError::Unavailable)
    }

    /// Synchronous SDK session callbacks must finish persisting rotated tokens
    /// before returning. Each write replaces the complete OS credential record.
    pub fn load_sync(&self) -> Result<Option<Zeroizing<String>>, SecretStoreError> {
        match self.entry()?.get_password() {
            Ok(value) => Ok(Some(Zeroizing::new(value))),
            Err(keyring::Error::NoEntry) => self.migrate_legacy(),
            Err(error) => Err(failure(error)),
        }
    }

    /// Moves a session saved under the pre-rename service into this slot: the
    /// new item is written first, and the old one removed only after that.
    fn migrate_legacy(&self) -> Result<Option<Zeroizing<String>>, SecretStoreError> {
        let Some(legacy) = &self.legacy else {
            return Ok(None);
        };
        let old =
            keyring::Entry::new(legacy, ACCOUNT).map_err(|_| SecretStoreError::Unavailable)?;
        let value = match old.get_password() {
            Ok(value) => Zeroizing::new(value),
            Err(keyring::Error::NoEntry) => return Ok(None),
            Err(error) => return Err(failure(error)),
        };
        self.save_sync(&value)?;
        let _ = old.delete_credential();
        Ok(Some(value))
    }

    pub fn save_sync(&self, value: &str) -> Result<(), SecretStoreError> {
        self.entry()?.set_password(value).map_err(failure)
    }

    pub fn delete_sync(&self) -> Result<(), SecretStoreError> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(failure(error)),
        }
    }

    pub async fn load(&self) -> Result<Option<Zeroizing<String>>, SecretStoreError> {
        let store = self.clone();
        tokio::task::spawn_blocking(move || store.load_sync())
            .await
            .map_err(|_| SecretStoreError::Unavailable)?
    }

    pub async fn save(&self, value: Zeroizing<String>) -> Result<(), SecretStoreError> {
        let store = self.clone();
        tokio::task::spawn_blocking(move || store.save_sync(&value))
            .await
            .map_err(|_| SecretStoreError::Unavailable)?
    }

    pub async fn delete(&self) -> Result<(), SecretStoreError> {
        let store = self.clone();
        tokio::task::spawn_blocking(move || store.delete_sync())
            .await
            .map_err(|_| SecretStoreError::Unavailable)?
    }
}

/// Read the OS accent without changing preferences. Call on a background worker;
/// Linux uses the local desktop portal and may be unavailable on bare desktops.
pub fn system_accent() -> Option<[f32; 3]> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSColor, NSColorSpace};
        let color =
            NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
        Some([
            color.redComponent() as f32,
            color.greenComponent() as f32,
            color.blueComponent() as f32,
        ])
    }
    #[cfg(target_os = "windows")]
    {
        use windows::UI::ViewManagement::{UIColorType, UISettings};
        let color = UISettings::new()
            .ok()?
            .GetColorValue(UIColorType::Accent)
            .ok()?;
        Some([
            f32::from(color.R) / 255.,
            f32::from(color.G) / 255.,
            f32::from(color.B) / 255.,
        ])
    }
    #[cfg(target_os = "linux")]
    {
        accent::read()
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn a_refused_keychain_access_is_told_apart() {
        use super::{SecretStoreError, failure};
        let status = |code: i32| {
            keyring::Error::PlatformFailure(Box::new(security_framework::base::Error::from_code(
                code,
            )))
        };
        // Deny on the prompt, cancel, locked keychain.
        for code in [-25293, -128, -25308] {
            assert_eq!(failure(status(code)), SecretStoreError::Denied);
        }
        assert_eq!(failure(status(-25291)), SecretStoreError::Unavailable);
        assert_eq!(
            failure(keyring::Error::NoStorageAccess(Box::new(
                security_framework::base::Error::from_code(-25294)
            ))),
            SecretStoreError::Unavailable
        );
    }

    #[test]
    fn native_system_accent_is_an_srgb_color() {
        let accent = super::system_accent().expect("AppKit control accent");
        assert!(
            accent
                .into_iter()
                .all(|value| value.is_finite() && (0.0..=1.0).contains(&value))
        );
    }
}

pub mod media_permissions;
