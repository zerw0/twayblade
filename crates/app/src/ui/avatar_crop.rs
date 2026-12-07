//! The account avatar crop editor in Account settings: a chosen picture is
//! panned and zoomed behind a round frame, with live previews at the sizes
//! the app shows avatars, and only the framed square is uploaded.
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::base::TestSupportExt;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        slider::{Slider, SliderEvent, SliderState},
        *,
    },
    *,
};
use twayblade_core::profile::{AvatarCrop, ProfileUpdate};

use crate::app::MatrixApp;
use crate::theme::scaled_px as px;

/// The editing stage, and the round frame inside it.
const STAGE: f32 = 260.;
const FRAME: f32 = 200.;
/// Zooming stops when the frame covers this many source pixels.
const MIN_CROP_PIXELS: f32 = 96.;
const MAX_ZOOM: f32 = 8.;

/// A square crop of a `width` × `height` picture, in source pixels. At zoom 1
/// the square spans the picture's shorter side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CropGeometry {
    pub width: f32,
    pub height: f32,
    pub zoom: f32,
    /// Top-left corner of the square.
    pub x: f32,
    pub y: f32,
}

impl CropGeometry {
    /// Centred and zoomed out, as a picture first opens.
    pub fn new(width: u32, height: u32) -> Self {
        let (width, height) = (width.max(1) as f32, height.max(1) as f32);
        let side = width.min(height);
        Self {
            width,
            height,
            zoom: 1.,
            x: (width - side) / 2.,
            y: (height - side) / 2.,
        }
    }

    pub fn max_zoom(&self) -> f32 {
        (self.width.min(self.height) / MIN_CROP_PIXELS).clamp(1., MAX_ZOOM)
    }

    pub fn side(&self) -> f32 {
        self.width.min(self.height) / self.zoom
    }

    fn clamp(&mut self) {
        let side = self.side();
        self.x = self.x.clamp(0., self.width - side);
        self.y = self.y.clamp(0., self.height - side);
    }

    /// Zooms about the centre of the square.
    pub fn set_zoom(&mut self, zoom: f32) {
        let old = self.side();
        self.zoom = zoom.clamp(1., self.max_zoom());
        let delta = (old - self.side()) / 2.;
        self.x += delta;
        self.y += delta;
        self.clamp();
    }

    /// Moves the square by a distance in source pixels.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        self.x += dx;
        self.y += dy;
        self.clamp();
    }

    /// The whole-pixel crop sent for upload; always inside the picture.
    pub fn crop(&self) -> AvatarCrop {
        let (width, height) = (self.width as u32, self.height as u32);
        let size = (self.side().round() as u32).clamp(1, width.min(height));
        AvatarCrop {
            x: (self.x.round() as u32).min(width - size),
            y: (self.y.round() as u32).min(height - size),
            size,
        }
    }
}

pub(crate) struct AvatarCropEditor {
    pub account: u128,
    path: PathBuf,
    image: Arc<RenderImage>,
    pub geometry: CropGeometry,
    zoom: Entity<SliderState>,
    _zoom_changes: Subscription,
    /// Pointer position and square origin when a drag began.
    drag: Option<(Point<Pixels>, f32, f32)>,
    focus: FocusHandle,
}

/// A square window of `viewport` points onto `image` in which the crop square
/// fills a centred circle of `hole` points. Outside the circle, `mask` covers
/// the picture: translucent on the stage, the surface colour in previews.
fn crop_window(
    id: &'static str,
    image: &Arc<RenderImage>,
    geometry: &CropGeometry,
    viewport: f32,
    hole: f32,
    mask: Hsla,
) -> Stateful<Div> {
    let scale = hole / geometry.side();
    let inset = (viewport - hole) / 2.;
    // Wide enough that the ring's outer edge reaches the window's corners.
    let ring = viewport / 2.;
    let mut mask_ring = div()
        .absolute()
        .left(px(inset - ring))
        .top(px(inset - ring))
        .size(px(hole + 2. * ring))
        .rounded_full()
        .border_color(mask);
    let width: AbsoluteLength = px(ring).into();
    mask_ring.style().border_widths = EdgesRefinement {
        top: Some(width),
        right: Some(width),
        bottom: Some(width),
        left: Some(width),
    };
    div()
        .id(id)
        .relative()
        .flex_none()
        .size(px(viewport))
        .overflow_hidden()
        .child(
            img(image.clone())
                .absolute()
                .left(px(inset - geometry.x * scale))
                .top(px(inset - geometry.y * scale))
                .w(px(geometry.width * scale))
                .h(px(geometry.height * scale)),
        )
        .child(mask_ring)
}

impl MatrixApp {
    /// Asks for a picture and opens it in the crop editor.
    pub(crate) fn choose_avatar(&mut self, window: &Window, cx: &mut Context<Self>) {
        let account = self.snapshot.account_instance;
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose account avatar".into()),
        });
        cx.spawn_in(window, async move |view, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = view.update(cx, |this, cx| {
                this.avatar_crop_loading = true;
                this.settings_status.clear();
                cx.notify();
            });
            let source_path = path.clone();
            let source = cx
                .background_spawn(async move {
                    twayblade_core::profile::load_avatar_source(&source_path)
                })
                .await;
            let _ = view.update_in(cx, |this, window, cx| {
                this.avatar_crop_loading = false;
                if this.snapshot.account_instance != account {
                    return;
                }
                let image = source.ok().and_then(|source| {
                    Image::from_bytes(ImageFormat::Png, source.preview_png)
                        .to_image_data(cx.svg_renderer())
                        .ok()
                        .map(|image| (image, source.width, source.height))
                });
                match image {
                    Some((image, width, height)) => {
                        this.open_avatar_crop(account, path, image, width, height, window, cx)
                    }
                    None => {
                        this.settings_status =
                            "Choose a PNG, JPEG, WebP or GIF up to 8 MB and 4096 pixels per side."
                                .into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Offline previews: opens the editor on a local picture, zoomed in a little.
    pub(crate) fn preview_avatar_crop(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(source) = twayblade_core::profile::load_avatar_source(&path) else {
            return;
        };
        let Ok(image) = Image::from_bytes(ImageFormat::Png, source.preview_png)
            .to_image_data(cx.svg_renderer())
        else {
            return;
        };
        let account = self.snapshot.account_instance;
        self.open_avatar_crop(
            account,
            path,
            image,
            source.width,
            source.height,
            window,
            cx,
        );
        self.zoom_avatar_crop(1.4, window, cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn open_avatar_crop(
        &mut self,
        account: u128,
        path: PathBuf,
        image: Arc<RenderImage>,
        width: u32,
        height: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_avatar_crop(window, cx);
        let geometry = CropGeometry::new(width, height);
        let zoom = cx.new(|_| {
            SliderState::new()
                .min(1.)
                .max(geometry.max_zoom())
                .step(0.01)
                .default_value(1.)
        });
        let changes = cx.subscribe(&zoom, |this: &mut Self, _, event: &SliderEvent, cx| {
            let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
            if let Some(editor) = &mut this.avatar_crop {
                editor.geometry.set_zoom(value.end());
                cx.notify();
            }
        });
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.avatar_crop = Some(AvatarCropEditor {
            account,
            path,
            image,
            geometry,
            zoom,
            _zoom_changes: changes,
            drag: None,
            focus,
        });
    }

    /// Discards the editor and releases its picture.
    pub(crate) fn close_avatar_crop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.avatar_crop.take() {
            window.drop_image(editor.image).ok();
            cx.notify();
        }
    }

    fn save_avatar_crop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.avatar_crop else {
            return;
        };
        if editor.account != self.snapshot.account_instance {
            self.close_avatar_crop(window, cx);
            return;
        }
        let update = ProfileUpdate::Avatar {
            path: editor.path.clone(),
            crop: Some(editor.geometry.crop()),
        };
        self.close_avatar_crop(window, cx);
        self.edit_account(update, window, cx);
    }

    /// Zooms from a gesture or key and keeps the slider in step.
    fn zoom_avatar_crop(&mut self, zoom: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.avatar_crop else {
            return;
        };
        editor.geometry.set_zoom(zoom);
        let value = editor.geometry.zoom;
        editor
            .zoom
            .update(cx, |slider, cx| slider.set_value(value, window, cx));
        cx.notify();
    }

    /// Pans by a distance in stage points.
    fn pan_avatar_crop(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.avatar_crop {
            let per_point = editor.geometry.side() / FRAME;
            editor.geometry.pan(dx * per_point, dy * per_point);
            cx.notify();
        }
    }

    pub(crate) fn avatar_crop_view(&self, disabled: bool, cx: &mut Context<Self>) -> AnyElement {
        let editor = self.avatar_crop.as_ref().expect("avatar crop editor");
        let geometry = editor.geometry;
        let surface = cx.theme().background;
        let muted = cx.theme().muted_foreground;
        let stage = crop_window(
            "avatar-crop-stage",
            &editor.image,
            &geometry,
            STAGE,
            FRAME,
            hsla(0., 0., 0., 0.55),
        )
        .role(Role::Image)
        .aria_label("Avatar crop. Drag or use the arrow keys to move the picture.")
        .test_support()
        .track_focus(&editor.focus)
        .key_context("AvatarCrop")
        .when(editor.drag.is_some(), |stage| stage.cursor_grabbing())
        .when(editor.drag.is_none(), |stage| stage.cursor_grab())
        .child(
            // The frame's edge, so the circle reads on dark and light pictures.
            div()
                .absolute()
                .left(px((STAGE - FRAME) / 2.))
                .top(px((STAGE - FRAME) / 2.))
                .size(px(FRAME))
                .rounded_full()
                .border_1()
                .border_color(hsla(0., 0., 1., 0.85)),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if let Some(editor) = &mut this.avatar_crop {
                    editor.focus.focus(window, cx);
                    editor.drag = Some((event.position, editor.geometry.x, editor.geometry.y));
                    cx.notify();
                }
                cx.stop_propagation();
            }),
        )
        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
            if let Some(editor) = &mut this.avatar_crop
                && let Some((start, x, y)) = editor.drag
                && event.pressed_button == Some(MouseButton::Left)
            {
                // Dragging moves the picture, so the square moves the other way.
                let per_point = editor.geometry.side() / FRAME;
                let moved = event.position - start;
                editor.geometry.x = x;
                editor.geometry.y = y;
                editor.geometry.pan(
                    -f32::from(moved.x) * per_point,
                    -f32::from(moved.y) * per_point,
                );
                cx.notify();
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                if let Some(editor) = &mut this.avatar_crop {
                    editor.drag = None;
                    cx.notify();
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                if let Some(editor) = &mut this.avatar_crop {
                    editor.drag = None;
                    cx.notify();
                }
            }),
        )
        .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
            let delta = event.delta.pixel_delta(px(20.));
            this.pan_avatar_crop(-f32::from(delta.x), -f32::from(delta.y), cx);
            cx.stop_propagation();
        }))
        .on_pinch(cx.listener(|this, event: &PinchEvent, window, cx| {
            if let Some(zoom) = this.avatar_crop.as_ref().map(|e| e.geometry.zoom) {
                this.zoom_avatar_crop(zoom * (1. + event.delta), window, cx);
            }
            cx.stop_propagation();
        }))
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            let step = if event.keystroke.modifiers.shift {
                40.
            } else {
                8.
            };
            let zoom = this.avatar_crop.as_ref().map(|e| e.geometry.zoom);
            match event.keystroke.key.as_str() {
                "left" => this.pan_avatar_crop(-step, 0., cx),
                "right" => this.pan_avatar_crop(step, 0., cx),
                "up" => this.pan_avatar_crop(0., -step, cx),
                "down" => this.pan_avatar_crop(0., step, cx),
                "=" | "+" => {
                    if let Some(zoom) = zoom {
                        this.zoom_avatar_crop(zoom * 1.1, window, cx)
                    }
                }
                "-" => {
                    if let Some(zoom) = zoom {
                        this.zoom_avatar_crop(zoom / 1.1, window, cx)
                    }
                }
                "escape" => this.close_avatar_crop(window, cx),
                "enter" => this.save_avatar_crop(window, cx),
                _ => return,
            }
            cx.stop_propagation();
        }));
        let preview = |id: &'static str, size: f32| {
            crop_window(id, &editor.image, &geometry, size, size, surface)
        };
        v_flex()
            .gap(px(12.))
            .child(
                h_flex().items_start().gap(px(20.)).child(stage).child(
                    v_flex()
                        .gap(px(10.))
                        .child(div().text_size(px(12.)).text_color(muted).child("Preview"))
                        .child(
                            h_flex()
                                .items_end()
                                .gap(px(12.))
                                .child(preview("avatar-crop-preview-large", 64.))
                                .child(preview("avatar-crop-preview-medium", 40.))
                                .child(preview("avatar-crop-preview-small", 24.)),
                        ),
                ),
            )
            .child(
                h_flex()
                    .w(px(STAGE))
                    .gap(px(8.))
                    .child(
                        Icon::new(assets::IconName::ZoomOut)
                            .size(px(14.))
                            .text_color(muted),
                    )
                    .child(
                        Slider::new(&editor.zoom)
                            .horizontal()
                            .accessibility_label("Zoom")
                            .flex_1(),
                    )
                    .child(
                        Icon::new(assets::IconName::ZoomIn)
                            .size(px(14.))
                            .text_color(muted),
                    ),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(Button::new("avatar-crop-cancel").label("Cancel").on_click(
                        cx.listener(|this, _, window, cx| this.close_avatar_crop(window, cx)),
                    ))
                    .child(
                        Button::new("avatar-crop-save")
                            .primary()
                            .icon(IconName::Check)
                            .label("Save avatar")
                            .disabled(disabled)
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.save_avatar_crop(window, cx)
                                }),
                            ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{AvatarCrop, CropGeometry, MAX_ZOOM};

    #[test]
    fn opens_centred_on_the_shorter_side() {
        let wide = CropGeometry::new(400, 200);
        assert_eq!(
            wide.crop(),
            AvatarCrop {
                x: 100,
                y: 0,
                size: 200
            }
        );
        let tall = CropGeometry::new(300, 900);
        assert_eq!(
            tall.crop(),
            AvatarCrop {
                x: 0,
                y: 300,
                size: 300
            }
        );
    }

    #[test]
    fn zoom_keeps_the_centre_and_stays_inside_the_picture() {
        let mut geometry = CropGeometry::new(1000, 1000);
        geometry.set_zoom(2.);
        assert_eq!(
            geometry.crop(),
            AvatarCrop {
                x: 250,
                y: 250,
                size: 500
            }
        );
        geometry.pan(10_000., -10_000.);
        assert_eq!(
            geometry.crop(),
            AvatarCrop {
                x: 500,
                y: 0,
                size: 500
            }
        );
        // Zooming back out from a corner pulls the square back inside.
        geometry.set_zoom(1.);
        assert_eq!(
            geometry.crop(),
            AvatarCrop {
                x: 0,
                y: 0,
                size: 1000
            }
        );
    }

    #[test]
    fn zoom_is_bounded_by_picture_detail() {
        let mut small = CropGeometry::new(120, 80);
        assert_eq!(small.max_zoom(), 1.);
        small.set_zoom(4.);
        assert_eq!(small.zoom, 1.);
        let mut large = CropGeometry::new(4096, 4096);
        large.set_zoom(100.);
        assert_eq!(large.zoom, MAX_ZOOM);
    }

    #[test]
    fn rounded_crops_never_leave_odd_sized_pictures() {
        let mut geometry = CropGeometry::new(1001, 777);
        for zoom in [1.0, 1.37, 2.9, 5.55, 8.0] {
            geometry.set_zoom(zoom);
            geometry.pan(1e6, 1e6);
            let crop = geometry.crop();
            assert!(crop.x + crop.size <= 1001, "{crop:?}");
            assert!(crop.y + crop.size <= 777, "{crop:?}");
        }
    }
}
