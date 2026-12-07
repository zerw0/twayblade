//! Read-only Matrix profiles. Display names are not user identities.
use std::time::Duration;

use matrix_sdk::ruma::{RoomId, UserId, api::client::profile::DisplayName};

use crate::auth::Account;

#[derive(Clone)]
pub struct UserProfile {
    pub user_id: String,
    pub display_name: String,
    pub room_name: Option<String>,
    pub room_display_name: Option<String>,
    pub server_profile_available: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("profile_invalid_user")]
    InvalidUser,
    #[error("profile_invalid_image")]
    InvalidImage,
    #[error("profile_unavailable")]
    Unavailable,
}

impl Account {
    pub async fn profile(
        &self,
        user_id: String,
        room_id: Option<String>,
    ) -> Result<UserProfile, ProfileError> {
        let user = UserId::parse(&user_id).map_err(|_| ProfileError::InvalidUser)?;
        let room = room_id
            .and_then(|id| RoomId::parse(id).ok())
            .and_then(|id| self.client.get_room(&id));
        let member = if let Some(room) = &room {
            room.get_member_no_sync(&user).await.ok().flatten()
        } else {
            None
        };
        let profile = tokio::time::timeout(
            Duration::from_secs(15),
            self.client.account().fetch_user_profile_of(&user),
        )
        .await
        .ok()
        .and_then(Result::ok);
        if profile.is_none() && member.is_none() {
            return Err(ProfileError::Unavailable);
        }
        let display_name = profile
            .as_ref()
            .and_then(|profile| profile.get_static::<DisplayName>().ok().flatten())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| user_id.clone());
        Ok(UserProfile {
            user_id,
            display_name,
            room_name: room.and_then(|room| room.name()),
            room_display_name: member.and_then(|member| member.display_name().map(str::to_owned)),
            server_profile_available: profile.is_some(),
        })
    }
}

/// Editable account fields are sent through the SDK and never persisted by the frontend.
#[derive(Clone)]
pub enum ProfileUpdate {
    DisplayName(String),
    /// A picture file, optionally cut to a square before upload.
    Avatar {
        path: std::path::PathBuf,
        crop: Option<AvatarCrop>,
    },
    RemoveAvatar,
}

/// A square region of the source picture, in source pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarCrop {
    pub x: u32,
    pub y: u32,
    pub size: u32,
}

/// A picture chosen for the account avatar, ready for a crop editor.
pub struct AvatarSource {
    /// Dimensions of the decoded source; crops are expressed in these pixels.
    pub width: u32,
    pub height: u32,
    /// The whole picture as PNG, no longer than `AVATAR_PREVIEW_PIXELS` per side.
    pub preview_png: Vec<u8>,
}

/// Longest side of the editor preview, sharp at a few hundred points on Retina.
pub const AVATAR_PREVIEW_PIXELS: u32 = 1024;
/// Longest side of the uploaded avatar. Clients rarely show avatars larger.
pub const AVATAR_UPLOAD_PIXELS: u32 = 512;
const AVATAR_FILE_BYTES: u64 = 8 * 1024 * 1024;
const AVATAR_SOURCE_PIXELS: u32 = 4096;

/// Reads and decodes an avatar picture with bounded file size, dimensions and
/// allocation. Blocking; call it off the UI thread.
fn decode_avatar(path: &std::path::Path) -> Result<image::DynamicImage, ProfileError> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| ProfileError::InvalidImage)?
        .take(AVATAR_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ProfileError::InvalidImage)?;
    if bytes.len() as u64 > AVATAR_FILE_BYTES {
        return Err(ProfileError::InvalidImage);
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|_| ProfileError::InvalidImage)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(AVATAR_SOURCE_PIXELS);
    limits.max_image_height = Some(AVATAR_SOURCE_PIXELS);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().map_err(|_| ProfileError::InvalidImage)?;
    if decoded.width() == 0 || decoded.height() == 0 {
        return Err(ProfileError::InvalidImage);
    }
    Ok(decoded)
}

fn encode_png(image: &image::DynamicImage) -> Result<Vec<u8>, ProfileError> {
    let mut output = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut output, image::ImageFormat::Png)
        .map_err(|_| ProfileError::InvalidImage)?;
    Ok(output.into_inner())
}

/// Shrinks `image` so neither side exceeds `limit`; never enlarges.
fn fit_within(image: image::DynamicImage, limit: u32) -> image::DynamicImage {
    if image.width() <= limit && image.height() <= limit {
        return image;
    }
    image.resize(limit, limit, image::imageops::FilterType::Lanczos3)
}

/// Cuts `crop` out of `image`, rejecting regions that leave the picture.
fn apply_crop(
    image: image::DynamicImage,
    crop: AvatarCrop,
) -> Result<image::DynamicImage, ProfileError> {
    let fits = |start: u32, extent: u32| {
        start
            .checked_add(crop.size)
            .is_some_and(|end| end <= extent)
    };
    if crop.size == 0 || !fits(crop.x, image.width()) || !fits(crop.y, image.height()) {
        return Err(ProfileError::InvalidImage);
    }
    Ok(image.crop_imm(crop.x, crop.y, crop.size, crop.size))
}

/// Loads a picture for the avatar crop editor. Blocking; call it off the UI thread.
pub fn load_avatar_source(path: &std::path::Path) -> Result<AvatarSource, ProfileError> {
    let decoded = decode_avatar(path)?;
    let (width, height) = (decoded.width(), decoded.height());
    let preview_png = encode_png(&fit_within(decoded, AVATAR_PREVIEW_PIXELS))?;
    Ok(AvatarSource {
        width,
        height,
        preview_png,
    })
}

/// The PNG uploaded for `path`: cropped when asked, then bounded in size.
fn avatar_upload(
    path: &std::path::Path,
    crop: Option<AvatarCrop>,
) -> Result<Vec<u8>, ProfileError> {
    let mut decoded = decode_avatar(path)?;
    if let Some(crop) = crop {
        decoded = apply_crop(decoded, crop)?;
    }
    encode_png(&fit_within(decoded, AVATAR_UPLOAD_PIXELS))
}

impl Account {
    pub async fn update_profile(&self, update: ProfileUpdate) -> Result<(), ProfileError> {
        let account = self.client.account();
        match update {
            ProfileUpdate::DisplayName(name) => {
                if name.chars().count() > 255 {
                    return Err(ProfileError::InvalidUser);
                }
                account
                    .set_display_name((!name.is_empty()).then_some(name.as_str()))
                    .await
                    .map_err(|_| ProfileError::Unavailable)?;
            }
            ProfileUpdate::Avatar { path, crop } => {
                let bytes = tokio::task::spawn_blocking(move || avatar_upload(&path, crop))
                    .await
                    .map_err(|_| ProfileError::InvalidImage)??;
                account
                    .upload_avatar(&mime::IMAGE_PNG, bytes)
                    .await
                    .map_err(|_| ProfileError::Unavailable)?;
            }
            ProfileUpdate::RemoveAvatar => account
                .set_avatar_url(None)
                .await
                .map_err(|_| ProfileError::Unavailable)?,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32) -> image::DynamicImage {
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(width, height, |x, y| {
            image::Rgba([x as u8, y as u8, 0, 255])
        }))
    }

    #[test]
    fn crop_takes_the_requested_square() {
        let cropped = apply_crop(
            picture(300, 200),
            AvatarCrop {
                x: 50,
                y: 10,
                size: 100,
            },
        )
        .expect("crop inside the picture");
        assert_eq!((cropped.width(), cropped.height()), (100, 100));
        let rgba = cropped.to_rgba8();
        assert_eq!(rgba.get_pixel(0, 0).0, [50, 10, 0, 255]);
    }

    #[test]
    fn crop_outside_the_picture_is_rejected() {
        for crop in [
            AvatarCrop {
                x: 0,
                y: 0,
                size: 0,
            },
            AvatarCrop {
                x: 201,
                y: 0,
                size: 100,
            },
            AvatarCrop {
                x: 0,
                y: 101,
                size: 100,
            },
            AvatarCrop {
                x: u32::MAX,
                y: 0,
                size: 2,
            },
        ] {
            assert!(apply_crop(picture(300, 200), crop).is_err(), "{crop:?}");
        }
    }

    #[test]
    fn uploads_and_previews_are_bounded_without_enlarging() {
        let large = fit_within(picture(2000, 1000), AVATAR_UPLOAD_PIXELS);
        assert_eq!((large.width(), large.height()), (512, 256));
        let small = fit_within(picture(64, 48), AVATAR_UPLOAD_PIXELS);
        assert_eq!((small.width(), small.height()), (64, 48));
    }

    #[test]
    fn source_reports_full_dimensions_and_a_bounded_preview() {
        let dir = std::env::temp_dir().join(format!("twayblade-avatar-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("wide.png");
        picture(1600, 800)
            .save_with_format(&path, image::ImageFormat::Png)
            .expect("write test picture");
        let source = load_avatar_source(&path).expect("load picture");
        assert_eq!((source.width, source.height), (1600, 800));
        let preview = image::load_from_memory(&source.preview_png).expect("preview png");
        assert_eq!((preview.width(), preview.height()), (1024, 512));
        let upload = avatar_upload(
            &path,
            Some(AvatarCrop {
                x: 400,
                y: 0,
                size: 800,
            }),
        )
        .expect("upload png");
        let upload = image::load_from_memory(&upload).expect("upload decodes");
        assert_eq!((upload.width(), upload.height()), (512, 512));
        std::fs::remove_dir_all(&dir).ok();
    }
}
