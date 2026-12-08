//! Call view logic with no GPUI in it: how tiles fill the space the call
//! has, who the "follow the speaker" mode shows, and when the full-screen
//! controls hide. Sizes and times are passed in so the rules are testable.
use std::time::{Duration, Instant};

/// Someone must speak this long, without a break, before the view moves to them.
pub(crate) const ONSET: Duration = Duration::from_millis(1000);
/// The view stays on a speaker at least this long before it can move again.
pub(crate) const HOLD: Duration = Duration::from_secs(4);
/// Full-screen controls hide after the pointer has been still this long.
pub(crate) const CONTROLS_IDLE: Duration = Duration::from_secs(3);

/// What the user chose to show large in the call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CallFocus {
    /// A participant, by (user, device).
    Person(String, String),
    /// A shared screen, by video track ID.
    Screen(String),
}

/// Space between tiles.
pub(crate) const GAP: f32 = 8.;
/// No tile gets smaller than this, however crowded the call.
const MIN_TILE_WIDTH: f32 = 96.;

/// The largest 16:9 tile size that fits `count` equal tiles in the area, as
/// Discord and Teams lay out a gallery: every tile the same size, growing and
/// shrinking with the window.
pub(crate) fn fit_grid(count: usize, width: f32, height: f32) -> (f32, f32) {
    let count = count.max(1);
    let best = (1..=count)
        .map(|cols| {
            let rows = count.div_ceil(cols);
            let by_width = (width - GAP * (cols as f32 - 1.)) / cols as f32;
            let by_height = (height - GAP * (rows as f32 - 1.)) / rows as f32 * 16. / 9.;
            by_width.min(by_height)
        })
        .fold(0., f32::max)
        .max(MIN_TILE_WIDTH);
    (best.floor(), (best * 9. / 16.).floor())
}

/// Where everyone else goes while one tile is in the spotlight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rail {
    /// A row under the spotlight, for tall or narrow stages.
    Bottom,
    /// A column beside it, for wide stages (Element Call, Jitsi).
    Side,
}

/// One large tile with a rail of everyone else beside or under it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spotlight {
    /// The largest 16:9 box for the person in the spotlight.
    pub main: (f32, f32),
    /// The whole area left for the spotlight, which a shared screen fills,
    /// keeping its own shape inside.
    pub main_area: (f32, f32),
    /// Each rail tile; zero when nobody else is shown.
    pub strip: (f32, f32),
    pub rail: Rail,
}

/// A stage at least this much wider than tall puts the rail at the side.
const SIDE_RAIL_ASPECT: f32 = 1.6;

/// Splits the area between the spotlight and a rail of `others` tiles. The
/// rail grows with the area, within readable limits.
pub(crate) fn spotlight(others: usize, width: f32, height: f32) -> Spotlight {
    let fit = |w: f32, h: f32| {
        let main_w = w.min(h * 16. / 9.).max(MIN_TILE_WIDTH);
        (main_w.floor(), (main_w * 9. / 16.).floor())
    };
    if others == 0 {
        return Spotlight {
            main: fit(width, height),
            main_area: (width.floor(), height.floor()),
            strip: (0., 0.),
            rail: Rail::Bottom,
        };
    }
    if width >= height * SIDE_RAIL_ASPECT {
        let rail_w = (width * 0.18).clamp(140., 240.).floor();
        let area = ((width - rail_w - GAP).floor(), height.floor());
        return Spotlight {
            main: fit(area.0, area.1),
            main_area: area,
            strip: (rail_w, (rail_w * 9. / 16.).floor()),
            rail: Rail::Side,
        };
    }
    let strip_h = (height * 0.18).clamp(54., 132.).floor();
    let area = (width.floor(), (height - strip_h - GAP).max(90.).floor());
    Spotlight {
        main: fit(area.0, area.1),
        main_area: area,
        strip: ((strip_h * 16. / 9.).floor(), strip_h),
        rail: Rail::Bottom,
    }
}

/// Your own picture-in-picture over the other person's tile in a one-to-one
/// call, as in FaceTime, Element Call and Discord.
pub(crate) fn picture_in_picture(tile_w: f32, tile_h: f32) -> (f32, f32) {
    let w = (tile_w * 0.22)
        .clamp(96., 260.)
        .min(tile_h * 0.4 * 16. / 9.)
        .floor();
    (w, (w * 9. / 16.).floor())
}

/// Below this height a tile keeps its avatar clear of the name label.
pub(crate) const SMALL_TILE: f32 = 140.;
/// The label's band at the bottom of a tile, kept clear in small tiles.
pub(crate) const LABEL_ROOM: f32 = 26.;

/// The avatar for a tile without video: about a third of the tile's short
/// side, and in a small tile no taller than the space above the name label.
pub(crate) fn tile_avatar(width: f32, height: f32) -> f32 {
    let size = (width.min(height) * 0.36).clamp(20., 128.);
    if height < SMALL_TILE {
        size.min((height - LABEL_ROOM) * 0.7).max(16.).floor()
    } else {
        size.floor()
    }
}

/// The call stage's height in the conversation when nobody has dragged it:
/// about half the window, leaving room for the chat.
pub(crate) fn default_stage_height(window_height: f32) -> f32 {
    clamp_stage_height(window_height * 0.5, window_height)
}

/// Keeps a dragged call stage tall enough for the tiles and the controls,
/// and short enough to leave the composer and some chat.
pub(crate) fn clamp_stage_height(height: f32, window_height: f32) -> f32 {
    let max = (window_height - 260.).max(MIN_STAGE_HEIGHT);
    height.clamp(MIN_STAGE_HEIGHT, max).floor()
}
const MIN_STAGE_HEIGHT: f32 = 200.;

/// Debounces the raw voice-activity flags into one stable pick.
#[derive(Debug, Default)]
pub(crate) struct SpeakerFollow {
    /// The person the view is on, and when it moved there.
    picked: Option<(String, Instant)>,
    /// Who has been speaking without a break, and since when.
    candidate: Option<(String, Instant)>,
}

impl SpeakerFollow {
    pub(crate) fn picked(&self) -> Option<&str> {
        self.picked.as_ref().map(|(id, _)| id.as_str())
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Feed the current voice-activity flags of the remote participants.
    /// Returns the person to show, if any.
    pub(crate) fn update(&mut self, now: Instant, people: &[(&str, bool)]) -> Option<&str> {
        if let Some((id, _)) = &self.picked
            && !people.iter().any(|(person, _)| person == id)
        {
            self.picked = None;
        }
        // The longest-running continuous speaker is the candidate.
        let still = |id: &str| people.iter().any(|(person, on)| *person == id && *on);
        if let Some((id, _)) = &self.candidate
            && !still(id)
        {
            self.candidate = None;
        }
        if self.candidate.is_none()
            && let Some((id, _)) = people.iter().find(|(_, on)| *on)
        {
            self.candidate = Some(((*id).to_owned(), now));
        }
        if let Some((id, since)) = &self.candidate {
            let spoken = now.saturating_duration_since(*since) >= ONSET;
            let held = self
                .picked
                .as_ref()
                .is_some_and(|(_, at)| now.saturating_duration_since(*at) < HOLD);
            let same = self.picked.as_ref().is_some_and(|(pick, _)| pick == id);
            if spoken && !held && !same {
                self.picked = Some((id.clone(), now));
            }
        }
        self.picked()
    }

    /// When `update` should next run even if nothing changes.
    pub(crate) fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let (_, since) = self.candidate.as_ref()?;
        let onset = *since + ONSET;
        let hold = self.picked.as_ref().map_or(onset, |(_, at)| *at + HOLD);
        let at = onset.max(hold);
        (at > now).then_some(at)
    }
}

/// Whether the floating full-screen controls are shown.
#[derive(Debug, Default)]
pub(crate) struct ControlsVisibility {
    last_activity: Option<Instant>,
}

impl ControlsVisibility {
    /// Records pointer or key activity. True when the controls were hidden or
    /// the hide timer should be pushed back (not on every tiny mouse move).
    pub(crate) fn activity(&mut self, now: Instant, force: bool) -> bool {
        let renew = force
            || self
                .last_activity
                .is_none_or(|at| now.saturating_duration_since(at) >= Duration::from_millis(250));
        if renew {
            self.last_activity = Some(now);
        }
        renew
    }

    /// `pinned`: the pointer is over the bar, a control has keyboard focus or
    /// a menu is open. Before any pointer movement the controls are shown.
    pub(crate) fn visible(&self, now: Instant, pinned: bool) -> bool {
        pinned
            || self
                .last_activity
                .is_none_or(|at| now.saturating_duration_since(at) < CONTROLS_IDLE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(base: Instant, n: u64) -> Instant {
        base + Duration::from_millis(n)
    }

    #[test]
    fn grid_fits_the_area_and_stays_16_by_9() {
        // Two people side by side in a wide stage.
        let (w, h) = fit_grid(2, 1000., 500.);
        assert_eq!((w, h), (496., 279.));
        // Four fill a 2x2 block when the stage is tall enough.
        let (w, _) = fit_grid(4, 900., 700.);
        assert!(w <= (900. - GAP) / 2.);
        // Everything fits inside the area.
        for count in 1..=9 {
            let (w, h) = fit_grid(count, 1200., 600.);
            let cols = (1..=count)
                .find(|c| {
                    let rows = count.div_ceil(*c);
                    (*c as f32) * w + (*c as f32 - 1.) * GAP <= 1200.
                        && rows as f32 * h + (rows as f32 - 1.) * GAP <= 600.
                })
                .is_some();
            assert!(cols, "{count} tiles of {w}x{h} don't fit");
        }
    }

    #[test]
    fn a_lone_tile_fills_the_stage_and_tiles_never_vanish() {
        // One person in a big window gets a big tile, as in Discord.
        let (w, h) = fit_grid(1, 1600., 800.);
        assert_eq!((w, h), (1422., 800.));
        // Even a crowd keeps a usable minimum.
        assert_eq!(fit_grid(40, 300., 200.).0, MIN_TILE_WIDTH);
    }

    #[test]
    fn spotlight_puts_the_rail_beside_wide_stages_and_under_tall_ones() {
        let wide = spotlight(3, 1600., 600.);
        assert_eq!(wide.rail, Rail::Side);
        assert!(wide.main_area.0 + GAP + wide.strip.0 <= 1600.);
        let tall = spotlight(3, 900., 800.);
        assert_eq!(tall.rail, Rail::Bottom);
        assert!(tall.main_area.1 + GAP + tall.strip.1 <= 800.);
        // The rail grows with the stage.
        assert!(spotlight(3, 1200., 1000.).strip.1 > spotlight(3, 600., 500.).strip.1);
        for layout in [wide, tall] {
            assert!(layout.main.0 <= layout.main_area.0);
            assert!(layout.main.1 <= layout.main_area.1);
        }
        // Alone in the spotlight, there's no rail to leave room for.
        let alone = spotlight(0, 1000., 500.);
        assert_eq!(alone.strip, (0., 0.));
        assert_eq!(alone.main_area, (1000., 500.));
    }

    #[test]
    fn picture_in_picture_stays_small_inside_the_tile() {
        let (w, h) = picture_in_picture(1200., 675.);
        assert_eq!((w, h), (260., 146.));
        let (w, h) = picture_in_picture(400., 225.);
        assert!(w <= 400. * 0.3 && h <= 225. * 0.4);
    }

    #[test]
    fn the_stage_leaves_room_for_the_chat() {
        assert_eq!(default_stage_height(1000.), 500.);
        // A drag can't swallow the composer or squash the tiles.
        assert_eq!(clamp_stage_height(2000., 1000.), 740.);
        assert_eq!(clamp_stage_height(50., 1000.), MIN_STAGE_HEIGHT);
        // A tiny window still gets a usable stage.
        assert_eq!(clamp_stage_height(300., 400.), MIN_STAGE_HEIGHT);
    }

    #[test]
    fn avatars_grow_with_the_tile() {
        assert!(tile_avatar(800., 450.) > tile_avatar(160., 90.));
        assert_eq!(tile_avatar(2000., 2000.), 128.);
        // A filmstrip tile leaves the label its own band.
        let (w, h) = (120., 67.);
        assert!(tile_avatar(w, h) <= h - LABEL_ROOM);
    }

    #[test]
    fn a_short_burst_does_not_switch() {
        let t = Instant::now();
        let mut follow = SpeakerFollow::default();
        assert_eq!(follow.update(t, &[("a", true), ("b", false)]), None);
        assert_eq!(follow.update(ms(t, 600), &[("a", true)]), None);
        assert_eq!(follow.update(ms(t, 700), &[("a", false)]), None);
        // The break restarts the clock.
        assert_eq!(follow.update(ms(t, 800), &[("a", true)]), None);
        assert_eq!(follow.update(ms(t, 1700), &[("a", true)]), None);
        assert_eq!(follow.update(ms(t, 1800), &[("a", true)]), Some("a"));
    }

    #[test]
    fn the_pick_holds_before_moving_on() {
        let t = Instant::now();
        let mut follow = SpeakerFollow::default();
        follow.update(t, &[("a", true), ("b", false)]);
        assert_eq!(
            follow.update(ms(t, 1000), &[("a", true), ("b", false)]),
            Some("a")
        );
        // b talks over a's silence but must wait out the hold.
        follow.update(ms(t, 1500), &[("a", false), ("b", true)]);
        assert_eq!(
            follow.update(ms(t, 3000), &[("a", false), ("b", true)]),
            Some("a")
        );
        assert_eq!(
            follow.update(ms(t, 4900), &[("a", false), ("b", true)]),
            Some("a")
        );
        // The hold ends 4 s after the move at t+1000.
        assert_eq!(
            follow.update(ms(t, 5000), &[("a", false), ("b", true)]),
            Some("b")
        );
    }

    #[test]
    fn silence_keeps_the_pick_and_departure_clears_it() {
        let t = Instant::now();
        let mut follow = SpeakerFollow::default();
        follow.update(t, &[("a", true)]);
        follow.update(ms(t, 1000), &[("a", true)]);
        assert_eq!(follow.update(ms(t, 9000), &[("a", false)]), Some("a"));
        assert_eq!(follow.update(ms(t, 9500), &[("b", false)]), None);
    }

    #[test]
    fn deadline_points_at_the_next_possible_switch() {
        let t = Instant::now();
        let mut follow = SpeakerFollow::default();
        follow.update(t, &[("a", true)]);
        assert_eq!(follow.next_deadline(t), Some(ms(t, 1000)));
        follow.update(ms(t, 1000), &[("a", true)]);
        // Nothing pending once the candidate is the pick.
        follow.update(ms(t, 1100), &[("a", true), ("b", true)]);
        assert_eq!(follow.picked(), Some("a"));
        assert_eq!(follow.next_deadline(ms(t, 6000)), None);
    }

    #[test]
    fn controls_hide_after_idle_unless_pinned() {
        let t = Instant::now();
        let mut controls = ControlsVisibility::default();
        assert!(controls.visible(t, false));
        controls.activity(t, false);
        assert!(controls.visible(ms(t, 2900), false));
        assert!(!controls.visible(ms(t, 3000), false));
        assert!(controls.visible(ms(t, 9000), true));
    }
}
