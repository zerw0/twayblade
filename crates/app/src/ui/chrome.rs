//! Window chrome: title bar, space rail, sidebar and the account menu.
use super::*;

/// One space-rail tile. `space: None` is Home.
struct RailTile {
    space: Option<String>,
    name: String,
    content: AnyElement,
    fill: Option<Hsla>,
    selected: bool,
    unread: u64,
}

/// A control inside a toolbar. Its presses must not reach the toolbar, which
/// on macOS is the title bar: there a press starts a window drag and two quick
/// clicks (say, hiding then showing the sidebar) would zoom the window.
pub(crate) trait ToolbarControl: InteractiveElement + Sized {
    fn toolbar_control(self) -> Self {
        self.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }
}
impl<T: InteractiveElement> ToolbarControl for T {}

impl MatrixApp {
    /// A toolbar row. On macOS it is also the window's title bar: dragging moves
    /// the window and double-clicking zooms it, as in native apps.
    pub(crate) fn toolbar(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        h_flex()
            .id(id)
            .h(px(TOOLBAR_HEIGHT))
            .flex_none()
            .when(cfg!(target_os = "macos"), |bar| {
                bar.window_control_area(WindowControlArea::Drag)
                    .on_double_click(|_, window, _| window.titlebar_double_click())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.window_drag = true),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.window_drag = false),
                    )
                    .on_mouse_down_out(cx.listener(|this, _, _, _| this.window_drag = false))
                    .on_mouse_move(cx.listener(|this, _, window, _| {
                        if this.window_drag {
                            this.window_drag = false;
                            window.start_window_move();
                        }
                    }))
            })
    }

    fn rail_tile(&self, tile: RailTile, cx: &mut Context<Self>) -> AnyElement {
        let RailTile {
            space,
            name,
            content,
            fill,
            selected,
            unread,
        } = tile;
        let palette = theme::palette(cx);
        let (bg, fg) = match fill {
            Some(fill) => (fill, palette.on_avatar),
            None => (cx.theme().secondary, cx.theme().foreground),
        };
        let element_id = SharedString::from(match &space {
            Some(id) => format!("space-{id}"),
            None => "home".to_owned(),
        });
        let tooltip = if unread > 0 {
            format!("{name} · {unread} unread")
        } else {
            name.clone()
        };
        let label = match (selected, unread > 0) {
            (true, true) => format!("{name}, selected, {unread} unread"),
            (true, false) => format!("{name}, selected"),
            (false, true) => format!("{name}, {unread} unread"),
            (false, false) => name,
        };
        // A bar on the rail's left edge marks the selection (tall) or unread (short),
        // and the tile itself never changes shape.
        let bar = if selected {
            24.
        } else if unread > 0 {
            8.
        } else {
            0.
        };
        h_flex()
            .relative()
            .w_full()
            .h(px(36.))
            .justify_center()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px((36. - bar) / 2.))
                    .w(px(3.))
                    .h(px(bar))
                    .rounded_r(px(3.))
                    .bg(cx.theme().foreground),
            )
            .child(
                Button::new(element_id)
                    .ghost()
                    .size(px(34.))
                    .p_0()
                    .rounded(px(9.))
                    // macOS reports selection only for list-like roles, so the
                    // label says it too; the edge bar shows it.
                    .selected(selected)
                    .bg(gpui_kit::transparent_black())
                    .accessibility_label(label)
                    .tooltip(tooltip)
                    .child(
                        div()
                            .size(px(34.))
                            .rounded(px(9.))
                            .overflow_hidden()
                            .bg(bg)
                            .text_color(fg)
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(!selected, |tile| tile.opacity(0.85))
                            .child(content),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_space(space.clone(), window, cx)
                    })),
            )
            .into_any_element()
    }

    pub(crate) fn rail_view(&self, cx: &mut Context<Self>) -> AnyElement {
        use gpui_kit::component::menu::DropdownMenu as _;
        let palette = theme::palette(cx);
        let selected = self.navigation.selected_space.clone();
        let in_any_space = |id: &str| {
            self.snapshot
                .spaces
                .iter()
                .any(|space| space.room_ids.iter().any(|room| room == id))
        };
        let home_unread = self
            .snapshot
            .rooms
            .iter()
            .filter(|room| {
                !room.is_space && !room.muted && (room.direct || !in_any_space(&room.id))
            })
            .fold(0u64, |sum, room| sum.saturating_add(room.unread));
        let mut rail = v_flex()
            .id("space-rail")
            .role(Role::Group)
            .aria_label("Spaces")
            .w(px(RAIL_WIDTH))
            .h_full()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .py(px(10.))
            .bg(palette.rail)
            .border_r_1()
            .border_color(cx.theme().border)
            .overflow_y_scroll();
        rail = rail.child(self.rail_tile(
            RailTile {
                space: None,
                name: "Home".into(),
                content: Icon::new(IconName::House).size(px(15.)).into_any_element(),
                fill: None,
                selected: selected.is_none(),
                unread: if self.snapshot.spaces_loaded {
                    home_unread
                } else {
                    0
                },
            },
            cx,
        ));
        for space in self
            .snapshot
            .spaces
            .clone()
            .into_iter()
            .filter(|space| crate::model::Navigation::rail_space(space, &self.snapshot))
        {
            let unread = self
                .snapshot
                .rooms
                .iter()
                .filter(|room| {
                    !room.is_space
                        && !room.direct
                        && !room.muted
                        && space.room_ids.contains(&room.id)
                })
                .fold(0u64, |sum, room| sum.saturating_add(room.unread));
            // A space's own picture fills the tile; initials remain the fallback.
            let label = if space.avatar.is_some() {
                self.avatar_image(space.avatar.as_deref(), &space.id, &space.name, 34., 9., cx)
                    .into_any_element()
            } else {
                div().child(theme::initials(&space.name)).into_any_element()
            };
            let name = if space.level > 0 {
                format!("{} (subspace)", space.name)
            } else {
                space.name.clone()
            };
            let weak = cx.weak_entity();
            let browse_id = space.id.clone();
            let leave_id = space.id.clone();
            let tile = self.rail_tile(
                RailTile {
                    fill: Some(theme::avatar_color(&space.id)),
                    selected: selected.as_ref() == Some(&space.id)
                        || selected
                            .as_ref()
                            .is_some_and(|id| space.room_ids.contains(id)),
                    space: Some(space.id.clone()),
                    name,
                    content: label,
                    unread,
                },
                cx,
            );
            rail = rail.child(
                div()
                    .id(SharedString::from(format!("space-context-{}", space.id)))
                    .w_full()
                    .child(tile)
                    .context_menu(move |menu, _, _| {
                        let browse = browse_id.clone();
                        let leave = leave_id.clone();
                        let view = weak.clone();
                        let leave_view = weak.clone();
                        menu.item(
                            PopupMenuItem::new("Space Home")
                                .icon(IconName::House)
                                .on_click(move |_, window, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        this.open_management(
                                            crate::ui::spaces::ManageKind::Directory(
                                                browse.clone(),
                                            ),
                                            window,
                                            cx,
                                        )
                                    });
                                }),
                        )
                        .item(
                            PopupMenuItem::new("Leave space…")
                                .icon(IconName::LogOut)
                                .on_click(move |_, window, cx| {
                                    let _ = leave_view.update(cx, |this, cx| {
                                        this.open_management(
                                            crate::ui::spaces::ManageKind::Leave(leave.clone()),
                                            window,
                                            cx,
                                        )
                                    });
                                }),
                        )
                    }),
            );
        }
        rail = rail.child(
            Button::new("join-space")
                .ghost()
                .size(px(34.))
                .rounded(px(9.))
                .border_1()
                .border_dashed()
                .border_color(cx.theme().border)
                .icon(IconName::Plus)
                .accessibility_label("Add a space")
                .tooltip("Create or Join a Space…")
                .dropdown_menu_with_anchor(Anchor::TopLeft, {
                    let weak = cx.entity().downgrade();
                    move |menu, _, _| {
                        let create = weak.clone();
                        let join = weak.clone();
                        menu.item(
                            PopupMenuItem::new("Create Space…")
                                .icon(IconName::SquarePlus)
                                .on_click(move |_, window, cx| {
                                    let _ = create.update(cx, |this, cx| {
                                        this.open_management(
                                            crate::ui::spaces::ManageKind::CreateSpace,
                                            window,
                                            cx,
                                        )
                                    });
                                }),
                        )
                        .item(
                            PopupMenuItem::new("Join a Space…")
                                .icon(IconName::LogIn)
                                .on_click(move |_, window, cx| {
                                    let _ = join.update(cx, |this, cx| {
                                        this.open_management(
                                            crate::ui::spaces::ManageKind::JoinSpace,
                                            window,
                                            cx,
                                        )
                                    });
                                }),
                        )
                    }
                }),
        );
        rail.into_any_element()
    }

    pub(crate) fn room_row(
        &self,
        room: &Room,
        order: Option<crate::ui::ordering::RowOrder>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scope = self.order_scope();
        let moved = order.is_some() && self.sidebar_order.is_moved(&scope, &room.id);
        let has_local = order.is_some() && self.sidebar_order.has_local(&scope);
        let palette = theme::palette(cx);
        let density = self.preferences.appearance.sidebar_density;
        let selected = self.navigation.selected_room.as_ref() == Some(&room.id);
        let id = room.id.clone();
        let unread = room.unread > 0 && !selected && !room.muted;
        let muted = cx.theme().muted_foreground;
        let two_lines = self.preferences.appearance.room_previews;
        // Two-line rows get a larger picture, as in Mail and Messages.
        let size = if two_lines { 30. } else { 16. };
        // DMs and rooms with their own picture show it; others show # or a lock.
        let icon = if room.channel_kind == twayblade_core::channels::ChannelKind::Voice {
            Icon::new(IconName::Mic)
                .size(px(12.))
                .text_color(muted)
                .into_any_element()
        } else if room.direct || room.avatar.is_some() {
            let avatar = self
                .avatar_image(
                    room.avatar.as_deref(),
                    &room.id,
                    &room.name,
                    size,
                    size / 2.,
                    cx,
                )
                .text_size(px(size / 2.))
                .into_any_element();
            if room.direct {
                self.with_presence(avatar, room.presence.as_ref(), size, cx)
            } else {
                avatar
            }
        } else {
            div()
                .w(px(size))
                .h(px(size))
                .flex()
                .items_center()
                .justify_center()
                .when(two_lines, |tile| {
                    tile.rounded_full().bg(cx.theme().secondary)
                })
                .child(
                    Icon::new(if room.info_channel {
                        IconName::ScrollText
                    } else if room.public {
                        IconName::Hash
                    } else {
                        IconName::Lock
                    })
                    .size(px(if two_lines { 15. } else { 13. }))
                    .text_color(muted),
                )
                .into_any_element()
        };
        // Mentions get the accent; ordinary unread counts stay quiet grey.
        let badge =
            (!selected && !room.muted && (room.mentions > 0 || room.unread > 0)).then(|| {
                if room.mentions > 0 {
                    badge(room.mentions, cx)
                        .bg(cx.theme().primary)
                        .text_color(cx.theme().primary_foreground)
                } else {
                    badge(room.unread, cx)
                }
            });
        // With previews on, a second line shows the latest message.
        let preview = self
            .preferences
            .appearance
            .room_previews
            .then(|| self.snapshot.activity_previews.get(&room.id))
            .flatten()
            .map(|preview| crate::ui::activity::preview_line(preview, room.direct));
        let hover_fill = {
            let accent = cx.theme().accent;
            if cx.theme().is_dark() {
                accent.opacity(0.5)
            } else {
                accent
            }
        };
        let hovered = self.hovered_room.as_ref() == Some(&room.id);
        let leaving = self.unhovered_room.as_ref() == Some(&room.id);
        let reduce = self.snapshot.reduce_motion;
        let row = Button::new(SharedString::from(format!("room-{}", room.id)))
            // A known handle, so F6 and the Archive menu item can focus the row.
            .track_focus(&self.room_focus(&room.id, cx))
            // The row paints its own hover fill so it can fade (#179); the
            // button keeps the ghost press colour.
            .custom(
                gpui_kit::component::button::ButtonCustomVariant::new(cx)
                    .hover(gpui_kit::transparent_black())
                    .active(hover_fill),
            )
            .w_full()
            .h(px(if two_lines {
                density.preview_row()
            } else {
                density.row()
            }))
            .p_0()
            .rounded(px(6.))
            // macOS reports selection only for list-like roles, so the label
            // says it too; the inner row paints it.
            .selected(selected)
            .bg(gpui_kit::transparent_black())
            .accessibility_label(match &preview {
                Some(line) => format!("{}, {line}", room_label(room, selected)),
                None => room_label(room, selected),
            })
            .child(crate::ui::motion::hover_fill(
                h_flex()
                    .size_full()
                    .px(px(8.))
                    .gap(px(if two_lines { 10. } else { 8. }))
                    .rounded(px(6.))
                    .when(selected, |row| row.bg(palette.selection))
                    .when(room.muted && !selected, |row| row.opacity(0.55))
                    .text_color(cx.theme().foreground)
                    .child(icon)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_left()
                                    .text_size(px(13.))
                                    .when(unread || selected, |name| {
                                        name.font_weight(FontWeight::SEMIBOLD)
                                    })
                                    .child(room.name.clone()),
                            )
                            .when(two_lines, |column| {
                                // Keep the line's height when the preview is
                                // still loading, so rows don't jump.
                                column.child(
                                    div()
                                        .truncate()
                                        .text_left()
                                        .text_size(px(12.))
                                        .text_color(if unread {
                                            cx.theme().foreground
                                        } else {
                                            muted
                                        })
                                        .child(preview.clone().unwrap_or_else(|| "\u{a0}".into())),
                                )
                            }),
                    )
                    .when(moved, |row| {
                        row.child(self.local_order_mark(
                            SharedString::from(format!("room-moved-{}", room.id)),
                            cx,
                        ))
                    })
                    .children(badge),
                SharedString::from(format!("room-hover-{}", room.id)),
                hovered && !selected,
                leaving && !selected,
                hover_fill,
                reduce,
            ))
            .on_click(cx.listener(move |this, _, window, cx| {
                // Choosing a search result ends the conversation search.
                if !this.search.read(cx).value().is_empty() && !this.search_open {
                    this.search
                        .update(cx, |state, cx| state.set_value("", window, cx));
                }
                this.select_room(id.clone(), window, cx)
            }));
        let room_id = room.id.clone();
        let favourite = room.favourite;
        let archived = room.archived;
        let has_unread = room.unread > 0 || room.mentions > 0;
        let weak = cx.entity().downgrade();
        let available = self.preview || self.snapshot.notifications.ready;
        let selected_mode = self.snapshot.notifications.room_mode(&room.id);
        div()
            .id(SharedString::from(format!("room-context-{}", room.id)))
            .on_hover({
                let room_id = room.id.clone();
                cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered {
                        if this.hovered_room.as_ref() != Some(&room_id) {
                            this.unhovered_room = this.hovered_room.replace(room_id.clone());
                            cx.notify();
                        }
                    } else if this.hovered_room.as_ref() == Some(&room_id) {
                        this.unhovered_room = this.hovered_room.take();
                        cx.notify();
                    }
                })
            })
            .child(row)
            .context_menu(move |mut menu, _, _| {
                use twayblade_core::notifications::{RoomMode, RuleChange};
                let favourite_view = weak.clone();
                let favourite_room = room_id.clone();
                menu = menu
                    .item(
                        PopupMenuItem::new(if favourite {
                            "Remove from Favourites"
                        } else {
                            "Add to Favourites"
                        })
                        .icon(if favourite {
                            IconName::StarOff
                        } else {
                            IconName::Star
                        })
                        .on_click(move |_, window, cx| {
                            let _ = favourite_view.update(cx, |this, cx| {
                                this.set_favourite(favourite_room.clone(), !favourite, window, cx)
                            });
                        }),
                    )
                    .separator();
                if !has_unread {
                    let unread_view = weak.clone();
                    let unread_room = room_id.clone();
                    menu = menu.item(
                        PopupMenuItem::new("Mark as unread")
                            .icon(IconName::Mail)
                            .on_click(move |_, window, cx| {
                                let _ = unread_view.update(cx, |this, cx| {
                                    this.set_unread(unread_room.clone(), window, cx)
                                });
                            }),
                    );
                }
                let archive_view = weak.clone();
                let archive_room = room_id.clone();
                menu = menu.item(
                    PopupMenuItem::new(if archived {
                        "Move out of Archive"
                    } else {
                        "Archive"
                    })
                    .icon(if archived {
                        IconName::ArchiveRestore
                    } else {
                        IconName::Archive
                    })
                    .on_click(move |_, window, cx| {
                        let _ = archive_view.update(cx, |this, cx| {
                            this.set_archived(archive_room.clone(), !archived, window, cx)
                        });
                    }),
                );
                let leave_view = weak.clone();
                let leave_room = room_id.clone();
                menu = menu
                    .item(
                        PopupMenuItem::new("Leave…")
                            .icon(IconName::LogOut)
                            .on_click(move |_, window, cx| {
                                let _ = leave_view.update(cx, |this, cx| {
                                    this.open_management(
                                        crate::ui::spaces::ManageKind::LeaveRoom(
                                            leave_room.clone(),
                                        ),
                                        window,
                                        cx,
                                    )
                                });
                            }),
                    )
                    .separator();
                // Personal order without dragging, for the keyboard.
                if let Some(order) = &order {
                    for (label, neighbour) in [
                        ("Move Up for Me", order.up.clone()),
                        ("Move Down for Me", order.down.clone()),
                    ] {
                        let view = weak.clone();
                        let (scope, section, room) =
                            (scope.clone(), order.section, room_id.clone());
                        let (shown, shared) = (order.shown.clone(), order.shared.clone());
                        menu = menu.item(
                            PopupMenuItem::new(label)
                                .disabled(neighbour.is_none())
                                .on_click(move |_, _, cx| {
                                    let Some(target) = &neighbour else { return };
                                    let _ = view.update(cx, |this, cx| {
                                        this.drop_room(
                                            &crate::ui::ordering::RoomDrag {
                                                scope: scope.clone(),
                                                section,
                                                id: room.clone(),
                                                name: String::new(),
                                                local: true,
                                            },
                                            target,
                                            &shown,
                                            &shared,
                                            cx,
                                        )
                                    });
                                }),
                        );
                    }
                    if has_local {
                        let view = weak.clone();
                        menu = menu.item(PopupMenuItem::new("Reset My Order").on_click(
                            move |_, _, cx| {
                                let _ = view.update(cx, |this, cx| this.reset_local_order(cx));
                            },
                        ));
                    }
                    menu = menu.separator();
                }
                if !available {
                    return menu;
                }
                for (label, mode) in [
                    ("Notifications: Default", RoomMode::Default),
                    ("All messages", RoomMode::All),
                    ("Mentions and keywords", RoomMode::Mentions),
                    ("Mute", RoomMode::Mute),
                ] {
                    let weak = weak.clone();
                    let room_id = room_id.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(mode == selected_mode)
                            .on_click(move |_, window, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.change_notification_rule(
                                        RuleChange::Room(room_id.clone(), mode),
                                        window,
                                        cx,
                                    )
                                });
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    /// One collapsible sidebar section with an uppercase header and an optional
    /// hover "+" action.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn sidebar_section(
        &self,
        scope: &str,
        key: &'static str,
        label: &'static str,
        rooms: Vec<&Room>,
        add: Option<(&'static str, crate::ui::spaces::ManageKind)>,
        reorderable: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::ui::ordering::{DragGhost, RoomDrag, SectionDrag};
        let density = self.preferences.appearance.sidebar_density;
        let collapsed = self.collapsed_sections.contains(key);
        let group_name = SharedString::from(format!("section-{key}"));
        let local = reorderable && self.local_reorder_active();
        let shared = self.sidebar_order.shared_ids(scope, key, &rooms);
        let rooms = self.sidebar_order.arrange(scope, key, rooms);
        let shown: Vec<String> = rooms.iter().map(|room| room.id.clone()).collect();
        let drag_rooms = reorderable && (local || self.can_reorder_shared(scope, key));
        let target = cx.theme().primary.opacity(0.14);
        let section_moved = reorderable && self.sidebar_order.section_moved(scope, key);
        let header = h_flex()
            .id(SharedString::from(format!("section-header-{key}")))
            .group(group_name.clone())
            .h(px(24.))
            .when(local, |header| {
                let drag = SectionDrag {
                    scope: scope.to_owned(),
                    section: key,
                    label,
                };
                header
                    .cursor_grab()
                    .on_drag(drag, |drag, _, _, cx| DragGhost::new(drag.label, true, cx))
            })
            .child(
                div()
                    .id(SharedString::from(format!("section-toggle-{key}")))
                    .role(Role::Button)
                    // macOS doesn't report the expanded state, so say it.
                    .aria_label(format!(
                        "{label}, {}",
                        if collapsed { "collapsed" } else { "expanded" }
                    ))
                    .aria_expanded(!collapsed)
                    .flex_1()
                    .min_w_0()
                    .h(px(22.))
                    .px(px(4.))
                    .flex()
                    .items_center()
                    .rounded(px(5.))
                    .hover(|style| style.bg(cx.theme().secondary.opacity(0.5)))
                    .child(
                        h_flex()
                            .gap(px(4.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                Icon::new(if collapsed {
                                    IconName::ChevronRight
                                } else {
                                    IconName::ChevronDown
                                })
                                .size(px(10.)),
                            )
                            .child(label),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.collapsed_sections.remove(key) {
                            this.collapsed_sections.insert(key);
                        }
                        cx.notify();
                    })),
            )
            .when(section_moved, |header| {
                header.child(div().pr(px(4.)).child(
                    self.local_order_mark(SharedString::from(format!("section-moved-{key}")), cx),
                ))
            })
            .when_some(add, |header, (tooltip, kind)| {
                header.child(
                    div()
                        .opacity(0.)
                        .group_hover(group_name.clone(), |style| style.opacity(1.))
                        .child(
                            Button::new(SharedString::from(format!("section-add-{key}")))
                                .ghost()
                                .size(px(20.))
                                .icon(IconName::Plus)
                                .accessibility_label(tooltip)
                                .tooltip(tooltip)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_management(kind.clone(), window, cx)
                                })),
                        ),
                )
            });
        let selected = self.navigation.selected_room.as_deref();
        let section_scope = scope.to_owned();
        let drop_scope = scope.to_owned();
        let mut section = v_flex()
            .id(SharedString::from(format!("sidebar-section-{key}")))
            .role(Role::Group)
            .aria_label(label)
            .pt(px(density.section_gap()))
            .rounded(px(6.))
            // A section dropped on another takes its place (personal order only).
            .can_drop(move |dragged, _, _| {
                dragged
                    .downcast_ref::<SectionDrag>()
                    .is_some_and(|drag| drag.scope == section_scope && drag.section != key)
            })
            .drag_over::<SectionDrag>(move |style, _, _, _| style.bg(target))
            .on_drop(cx.listener(move |this, drag: &SectionDrag, _, cx| {
                if drag.scope == drop_scope {
                    this.drop_section(drag, key, cx);
                }
            }))
            .child(header);
        for room in rooms {
            // Collapsed sections still show the open room and anything needing attention.
            let keep = !collapsed
                || selected == Some(room.id.as_str())
                || (!room.muted && (room.mentions > 0 || room.unread > 0));
            if !keep {
                continue;
            }
            let ix = shown.iter().position(|id| *id == room.id).unwrap_or(0);
            let neighbours = (
                ix.checked_sub(1).and_then(|ix| shown.get(ix)).cloned(),
                shown.get(ix + 1).cloned(),
            );
            let order = reorderable.then(|| crate::ui::ordering::RowOrder {
                section: key,
                shown: shown.clone(),
                shared: shared.clone(),
                up: neighbours.0,
                down: neighbours.1,
            });
            let row = self.room_row(room, order, cx);
            let drag = RoomDrag {
                scope: scope.to_owned(),
                section: key,
                id: room.id.clone(),
                name: room.name.clone(),
                local,
            };
            let drop_scope = scope.to_owned();
            let target_id = room.id.clone();
            let accept_id = room.id.clone();
            let (shown_ids, shared_ids) = (shown.clone(), shared.clone());
            section = section.child(
                div()
                    .id(SharedString::from(format!("room-drag-{}", room.id)))
                    .rounded(px(6.))
                    .when(drag_rooms, |row| {
                        row.on_drag(drag, |drag, _, _, cx| {
                            DragGhost::new(drag.name.clone(), drag.local, cx)
                        })
                    })
                    // Rooms move within their own section; another section would
                    // mean changing Favourites or the direct-message flag.
                    .can_drop(move |dragged, _, _| {
                        dragged.downcast_ref::<RoomDrag>().is_some_and(|drag| {
                            drag.scope == drop_scope && drag.section == key && drag.id != accept_id
                        })
                    })
                    .drag_over::<RoomDrag>(move |style, _, _, _| style.bg(target))
                    .on_drop(cx.listener(move |this, drag: &RoomDrag, _, cx| {
                        this.drop_room(drag, &target_id, &shown_ids, &shared_ids, cx)
                    }))
                    .child(row),
            );
        }
        section.into_any_element()
    }

    /// A status dot over an avatar's corner, only when the server shares presence.
    /// Your avatar in the title bar: profile, status (when the server shares
    /// presence) and account settings.
    pub(crate) fn own_menu(&self, user: String, cx: &mut Context<Self>) -> AnyElement {
        use gpui_kit::component::menu::DropdownMenu;
        use twayblade_core::presence::State;
        let avatar = self.avatar_image(self.own_avatar.as_deref(), &user, &user, 22., 11., cx);
        let own = self.snapshot.own_presence.clone();
        let enabled = self.snapshot.presence_enabled && !self.preview;
        let current = own.as_ref().map(|presence| presence.state);
        let status_msg = own
            .as_ref()
            .and_then(|presence| presence.status_msg.clone());
        let has_archive = self.snapshot.rooms.iter().any(|room| room.archived);
        let accounts = self.snapshot.accounts.clone();
        let other = other_accounts_unread(&accounts);
        let sign_out_label = format!("Sign Out of {}…", account_label(&user, &accounts));
        let weak = cx.entity().downgrade();
        Button::new("my-profile")
            .ghost()
            .h(px(28.))
            .px(px(3.))
            .accessibility_label(match other {
                (_, mentions) if mentions > 0 => format!(
                    "Account and status, {mentions} {} in other accounts",
                    if mentions == 1 { "mention" } else { "mentions" }
                ),
                (unread, _) if unread > 0 => {
                    format!("Account and status, {unread} unread in other accounts")
                }
                _ => "Account and status".into(),
            })
            .tooltip(user.clone())
            .child(
                div()
                    .relative()
                    .child(self.with_presence(avatar.into_any_element(), own.as_ref(), 22., cx))
                    // Other accounts have something new; their counts are in the menu.
                    .when(other.0 > 0 || other.1 > 0, |avatar| {
                        avatar.child(
                            div()
                                .absolute()
                                .top(px(-2.))
                                .right(px(-2.))
                                .size(px(8.))
                                .rounded_full()
                                .border_1()
                                .border_color(theme::palette(cx).chrome)
                                .bg(if other.1 > 0 {
                                    cx.theme().primary
                                } else {
                                    cx.theme().muted_foreground
                                }),
                        )
                    }),
            )
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                // Saved accounts first, the open one checked (shown once there
                // is more than one), then Add Account….
                if accounts.len() > 1 {
                    for account in &accounts {
                        let switch = weak.clone();
                        let id = account.id.clone();
                        menu =
                            menu.item(account_menu_row(account).checked(account.active).on_click(
                                move |_, window, cx| {
                                    let _ = switch.update(cx, |this, cx| {
                                        this.switch_account(id.clone(), window, cx)
                                    });
                                },
                            ));
                    }
                }
                let add = weak.clone();
                menu = menu
                    .item(
                        PopupMenuItem::new("Add Account…")
                            .icon(IconName::UserRoundPlus)
                            .on_click(move |_, window, cx| {
                                let _ =
                                    add.update(cx, |this, cx| this.begin_add_account(window, cx));
                            }),
                    )
                    .separator();
                let profile = weak.clone();
                let id = user.clone();
                menu = menu.item(
                    PopupMenuItem::new("Your Profile")
                        .icon(IconName::CircleUser)
                        .on_click(move |_, window, cx| {
                            let _ = profile.update(cx, |this, cx| {
                                this.open_profile(id.clone(), "You".into(), window, cx)
                            });
                        }),
                );
                if enabled {
                    menu = menu.separator();
                    for (label, state) in [
                        ("Online", State::Online),
                        ("Away", State::Unavailable),
                        ("Invisible", State::Offline),
                    ] {
                        let weak = weak.clone();
                        let message = status_msg.clone();
                        menu = menu.item(
                            PopupMenuItem::new(label)
                                .checked(current == Some(state))
                                .on_click(move |_, window, cx| {
                                    let _ = weak.update(cx, |this, cx| {
                                        this.set_presence(state, message.clone(), window, cx)
                                    });
                                }),
                        );
                    }
                    {
                        let weak = weak.clone();
                        menu = menu.item(
                            PopupMenuItem::new(if status_msg.is_some() {
                                "Change Status Message…"
                            } else {
                                "Set Status Message…"
                            })
                            .icon(IconName::MessageSquareText)
                            .on_click(move |_, window, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.open_management(
                                        crate::ui::spaces::ManageKind::StatusMessage,
                                        window,
                                        cx,
                                    )
                                });
                            }),
                        );
                    }
                }
                let create = weak.clone();
                let dm = weak.clone();
                let archive = weak.clone();
                let invite = weak.clone();
                let settings = weak.clone();
                let sign_out = weak.clone();
                menu.separator()
                    .item(
                        PopupMenuItem::new("Explore Public Rooms…")
                            .icon(IconName::Compass)
                            .on_click({
                                let explore = weak.clone();
                                move |_, window, cx| {
                                    let _ = explore
                                        .update(cx, |this, cx| this.open_explore(window, cx));
                                }
                            }),
                    )
                    .item(
                        PopupMenuItem::new("Create Room…")
                            .icon(IconName::MessageSquarePlus)
                            .on_click(move |_, window, cx| {
                                let _ = create.update(cx, |this, cx| {
                                    this.open_management(
                                        crate::ui::spaces::ManageKind::Create,
                                        window,
                                        cx,
                                    )
                                });
                            }),
                    )
                    .item(
                        PopupMenuItem::new("Start a Direct Message…")
                            .icon(IconName::MessageCirclePlus)
                            .on_click(move |_, window, cx| {
                                let _ = dm.update(cx, |this, cx| {
                                    this.open_management(
                                        crate::ui::spaces::ManageKind::Dm,
                                        window,
                                        cx,
                                    )
                                });
                            }),
                    )
                    .item(
                        PopupMenuItem::new("Invite a Contact…")
                            .icon(IconName::Send)
                            .on_click(move |_, window, cx| {
                                let _ = invite.update(cx, |this, cx| {
                                    this.open_management(
                                        crate::ui::spaces::ManageKind::InviteContact,
                                        window,
                                        cx,
                                    )
                                });
                            }),
                    )
                    .item(
                        PopupMenuItem::new("Archive")
                            .icon(IconName::Archive)
                            .disabled(!has_archive)
                            .on_click(move |_, window, cx| {
                                let _ =
                                    archive.update(cx, |this, cx| this.show_archive(window, cx));
                            }),
                    )
                    .separator()
                    .item(
                        PopupMenuItem::new("Account Settings…")
                            .icon(IconName::Settings)
                            .on_click(move |_, _, cx| {
                                let _ = settings.update(cx, |this, cx| {
                                    this.open_settings(crate::ui::settings::Section::Account, cx)
                                });
                            }),
                    )
                    .item(
                        PopupMenuItem::new(sign_out_label.clone())
                            .icon(IconName::LogOut)
                            .on_click(move |_, window, cx| {
                                let _ = sign_out.update(cx, |this, cx| {
                                    this.open_management(
                                        crate::ui::spaces::ManageKind::SignOut,
                                        window,
                                        cx,
                                    )
                                });
                            }),
                    )
            })
            .into_any_element()
    }

    pub(crate) fn with_presence(
        &self,
        avatar: AnyElement,
        presence: Option<&twayblade_core::presence::Presence>,
        size: f32,
        cx: &App,
    ) -> AnyElement {
        use twayblade_core::presence::State;
        let palette = theme::palette(cx);
        let Some(presence) = presence.filter(|_| self.snapshot.presence_enabled) else {
            return avatar;
        };
        let dot = (size * 0.38).clamp(7., 11.);
        let (fill, hollow) = match presence.state {
            State::Online => (palette.online, false),
            State::Unavailable => (palette.warning, false),
            State::Offline => (cx.theme().muted_foreground, true),
        };
        div()
            .relative()
            .flex_none()
            .child(avatar)
            .child(
                div()
                    .absolute()
                    .right(px(-2.))
                    .bottom(px(-2.))
                    .size(px(dot))
                    .rounded_full()
                    .border_2()
                    .border_color(cx.theme().background)
                    .bg(if hollow { cx.theme().background } else { fill })
                    .when(hollow, |dot| {
                        dot.child(
                            div()
                                .size_full()
                                .rounded_full()
                                .border_1()
                                .border_color(fill),
                        )
                    }),
            )
            .into_any_element()
    }

    fn subspace_group(
        &self,
        space: &crate::backend::Space,
        path: &mut std::collections::HashSet<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let expanded = self.expanded_subspaces.contains(&space.id);
        let id = space.id.clone();
        let avatar =
            self.avatar_image(space.avatar.as_deref(), &space.id, &space.name, 24., 6., cx);
        let header = Button::new(SharedString::from(format!("subspace-toggle-{}", space.id)))
            .ghost()
            .w_full()
            .h(px(36.))
            .px(px(4.))
            .rounded(px(6.))
            .accessibility_label(format!(
                "{}, {}",
                space.name,
                if expanded { "expanded" } else { "collapsed" }
            ))
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap(px(6.))
                    .child(
                        Icon::new(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(px(12.)),
                    )
                    .child(avatar)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_left()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(space.name.clone()),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.expanded_subspaces.remove(&id) {
                    this.expanded_subspaces.insert(id.clone());
                }
                cx.notify();
            }));
        let weak = cx.weak_entity();
        let browse_id = space.id.clone();
        let leave_id = space.id.clone();
        let mut group = v_flex()
            .id(SharedString::from(format!("subspace-group-{}", space.id)))
            .role(Role::Group)
            .aria_label(space.name.clone())
            .aria_expanded(expanded)
            .child(
                div()
                    .id(SharedString::from(format!("subspace-context-{}", space.id)))
                    .child(header)
                    .context_menu(move |menu, _, _| {
                        let browse = browse_id.clone();
                        let leave = leave_id.clone();
                        let view = weak.clone();
                        let leave_view = weak.clone();
                        menu.item(
                            PopupMenuItem::new("Browse rooms")
                                .icon(IconName::Compass)
                                .on_click(move |_, window, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        this.open_management(
                                            crate::ui::spaces::ManageKind::Directory(
                                                browse.clone(),
                                            ),
                                            window,
                                            cx,
                                        )
                                    });
                                }),
                        )
                        .item(
                            PopupMenuItem::new("Leave space…")
                                .icon(IconName::LogOut)
                                .on_click(move |_, window, cx| {
                                    let _ = leave_view.update(cx, |this, cx| {
                                        this.open_management(
                                            crate::ui::spaces::ManageKind::Leave(leave.clone()),
                                            window,
                                            cx,
                                        )
                                    });
                                }),
                        )
                    }),
            );
        if expanded && path.len() < 32 && path.insert(space.id.clone()) {
            let mut contents = v_flex().pl(px(12.));
            for room in &self.snapshot.rooms {
                if !room.is_space
                    && !room.direct
                    && !room.archived
                    && crate::model::Navigation::room_in_space_group(
                        space,
                        &room.id,
                        &self.snapshot,
                    )
                {
                    contents = contents.child(self.room_row(room, None, cx));
                }
            }
            for child in crate::model::Navigation::child_spaces(space, &self.snapshot) {
                if !path.contains(&child.id) {
                    contents = contents.child(self.subspace_group(child, path, cx));
                }
            }
            path.remove(&space.id);
            group = group.child(contents);
        }
        group.into_any_element()
    }

    pub(crate) fn sidebar_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let query = self.search.read(cx).value().to_lowercase();
        let selected_space = self
            .snapshot
            .spaces
            .iter()
            .find(|space| Some(&space.id) == self.navigation.selected_space.as_ref());
        let subspaces = selected_space
            .filter(|_| query.is_empty())
            .map(|space| crate::model::Navigation::child_spaces(space, &self.snapshot))
            .unwrap_or_default();
        let visible: Vec<Room> = self
            .snapshot
            .rooms
            .iter()
            .filter(|room| {
                // A query finds conversations everywhere (Home, every space,
                // DMs), not only in the space currently shown.
                !room.is_space
                    && if query.is_empty() {
                        self.navigation.room_visible(&room.id, &self.snapshot)
                            && (room.archived
                                || selected_space.is_none_or(|space| {
                                    crate::model::Navigation::room_in_space_group(
                                        space,
                                        &room.id,
                                        &self.snapshot,
                                    )
                                }))
                    } else {
                        room.name.to_lowercase().contains(&query)
                    }
            })
            .cloned()
            .collect();
        let selected = self.navigation.selected_space.as_ref();
        let title = self
            .snapshot
            .spaces
            .iter()
            .find(|space| Some(&space.id) == selected)
            .map(|space| space.name.clone())
            .unwrap_or_else(|| "Home".into());
        let title = if query.is_empty() {
            title
        } else {
            "All conversations".into()
        };
        let mut list = v_flex()
            .id("room-list")
            .flex_1()
            .min_h_0()
            .px(px(8.))
            .pb(px(10.))
            .overflow_y_scroll()
            .track_scroll(&self.sidebar_scroll);
        // Direct children so far; the Archive is scrolled to by its index.
        let mut children = 0;
        if !self.snapshot.invites.is_empty() {
            list = list.child(self.invite_section(cx));
            children += 1;
        }
        // Search results are not an arrangement; reordering applies to the
        // sections of Home or a space.
        let reorderable = query.is_empty();
        let show_tip_button =
            !self.preferences.sidebar.reorder_tip_dismissed && !self.reorder_tip_hidden;
        if reorderable && self.local_reorder_active() {
            list = list.child(self.local_reorder_banner(cx));
            children += 1;
        }
        let mut favourites: Vec<&Room> = visible
            .iter()
            .filter(|room| room.favourite && !room.archived)
            .collect();
        let mut channels: Vec<&Room> = visible
            .iter()
            .filter(|room| !room.favourite && !room.archived && !room.direct)
            .collect();
        let mut direct: Vec<&Room> = visible
            .iter()
            .filter(|room| !room.favourite && !room.archived && room.direct)
            .collect();
        let archived: Vec<&Room> = visible.iter().filter(|room| room.archived).collect();
        let scope = self.order_scope();
        for key in self.sidebar_order.sections(&scope) {
            let (label, rooms, add) = match key {
                "favourites" => ("Favourites", std::mem::take(&mut favourites), None),
                "rooms" => (
                    "Rooms",
                    std::mem::take(&mut channels),
                    Some(("Create Room…", crate::ui::spaces::ManageKind::Create)),
                ),
                _ => (
                    "Direct messages",
                    std::mem::take(&mut direct),
                    Some(("New Direct Message…", crate::ui::spaces::ManageKind::Dm)),
                ),
            };
            if !rooms.is_empty() {
                list = list.child(self.sidebar_section(
                    &scope,
                    key,
                    label,
                    rooms,
                    add,
                    reorderable,
                    cx,
                ));
                children += 1;
            }
            // Subspaces stay grouped right after the space's own rooms.
            if key == "rooms" {
                for space in &subspaces {
                    let mut path = std::collections::HashSet::new();
                    if let Some(parent) = selected_space {
                        path.insert(parent.id.clone());
                    }
                    list = list.child(self.subspace_group(space, &mut path, cx));
                    children += 1;
                }
            }
        }
        if !archived.is_empty() {
            // The Archive keeps its own order and cannot be rearranged.
            list = list.child(
                self.sidebar_section(&scope, "archive", "Archive", archived, None, false, cx),
            );
            if self.reveal_archive {
                self.sidebar_scroll.scroll_to_item(children);
            }
        }
        if visible.is_empty() && subspaces.is_empty() {
            let empty = if !query.is_empty() {
                "No conversations match your search."
            } else if self.snapshot.spaces_loaded {
                "No conversations here yet."
            } else {
                "Organizing your rooms…"
            };
            list = list.child(
                div()
                    .id("sidebar-empty")
                    .role(Role::Status)
                    .aria_label(empty)
                    .p(px(8.))
                    .text_color(muted)
                    .child(empty),
            );
        }
        v_flex()
            .id("sidebar")
            .track_focus(&self.sidebar_area)
            .role(Role::Navigation)
            .aria_label("Conversations")
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .h(px(44.))
                    .flex_none()
                    .pl(px(12.))
                    .pr(px(8.))
                    .gap(px(4.))
                    .child({
                        let heading = div()
                            .id("sidebar-title")
                            .role(Role::Heading)
                            .aria_label(title.clone())
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_left()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title.clone());
                        // A space's name opens its home (#177).
                        match self.navigation.selected_space.clone() {
                            Some(space) => Button::new("open-space-home")
                                .ghost()
                                .flex_1()
                                .min_w_0()
                                .h(px(28.))
                                .px(px(4.))
                                .ml(px(-4.))
                                .justify_start()
                                .accessibility_label(format!("{title}, Space Home"))
                                .tooltip("Space Home")
                                .child(heading)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_management(
                                        crate::ui::spaces::ManageKind::Directory(space.clone()),
                                        window,
                                        cx,
                                    )
                                }))
                                .into_any_element(),
                            None => heading.into_any_element(),
                        }
                    })
                    // How to arrange rooms just for yourself, until dismissed.
                    .when(show_tip_button, |header| {
                        header.child(
                            Button::new("reorder-info")
                                .ghost()
                                .size(px(26.))
                                .icon(IconName::Info)
                                .accessibility_label("About arranging rooms")
                                .tooltip("Arranging Rooms")
                                .selected(self.reorder_tip_open)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.reorder_tip_open = !this.reorder_tip_open;
                                    cx.notify();
                                })),
                        )
                    })
                    .when(self.navigation.selected_space.is_some(), |header| {
                        header.child(
                            Button::new("new-room")
                                .disabled(self.navigation.selected_space.is_none())
                                .ghost()
                                .size(px(26.))
                                .icon(IconName::Plus)
                                .accessibility_label("Create a room")
                                .tooltip("Create Room…  ⇧⌘N")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_management(
                                        crate::ui::spaces::ManageKind::Create,
                                        window,
                                        cx,
                                    )
                                })),
                        )
                    })
                    .when(self.navigation.selected_space.is_none(), |header| {
                        header.child(
                            Button::new("new-dm")
                                .size(px(26.))
                                .rounded(px(7.))
                                .icon(IconName::SquarePen)
                                .accessibility_label("Start a direct message")
                                .tooltip("New Direct Message…  ⌘N")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_management(
                                        crate::ui::spaces::ManageKind::Dm,
                                        window,
                                        cx,
                                    )
                                })),
                        )
                    }),
            )
            .when(show_tip_button && self.reorder_tip_open, |sidebar| {
                sidebar.child(self.reorder_tip(cx))
            })
            .child(list)
            // The reorder key only counts while the pointer is over the sidebar.
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.sidebar_hovered != *hovered {
                    this.sidebar_hovered = *hovered;
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    /// The window title bar: native window controls, search in the middle,
    /// status and account on the right. On macOS it is also the drag region.
    pub(crate) fn window_titlebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = theme::palette(cx);
        let muted = cx.theme().muted_foreground;
        let user = self.snapshot.user_id.clone();
        let connected = self.snapshot.sync_status.starts_with("Connected");
        self.toolbar("window-titlebar", cx)
            .h(px(if cfg!(target_os = "macos") { 32. } else { 40. }))
            .gap(px(12.))
            .pl(px(if cfg!(target_os = "macos") {
                TRAFFIC_LIGHTS_WIDTH
            } else {
                8.
            }))
            .pr(px(10.))
            .bg(palette.chrome)
            .border_b_1()
            .border_color(cx.theme().border)
            .child({
                // Back and Forward, as in Safari and Finder; Settings ›
                // Appearance can hide them (⌘[ and ⌘] still work).
                let arrows = self.preferences.appearance.navigation_arrows;
                let arrow =
                    |id: &'static str, icon: IconName, label: &'static str, enabled: bool| {
                        Button::new(id)
                            .toolbar_control()
                            .ghost()
                            .small()
                            .icon(Icon::new(icon).size(px(16.)))
                            .accessibility_label(label)
                            .tooltip(label)
                            .disabled(!enabled)
                    };
                h_flex().flex_1().min_w_0().gap(px(2.)).when(arrows, |bar| {
                    bar.child(
                        arrow(
                            "nav-back",
                            IconName::ChevronLeft,
                            "Back  ⌘[",
                            self.can_navigate(true),
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.navigate_history(true, window, cx)
                        })),
                    )
                    .child(
                        arrow(
                            "nav-forward",
                            IconName::ChevronRight,
                            "Forward  ⌘]",
                            self.can_navigate(false),
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.navigate_history(false, window, cx)
                        })),
                    )
                })
            })
            .child(
                div()
                    .id("title-search")
                    .toolbar_control()
                    .w(px(400.))
                    .max_w(relative(0.4))
                    .flex_none()
                    .child(
                        Input::new(&self.search)
                            .aria_label("Search conversations")
                            .small()
                            .prefix(Icon::new(IconName::Search).xsmall().text_color(muted))
                            .suffix(
                                div()
                                    .px(px(5.))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .text_size(px(10.5))
                                    .text_color(muted)
                                    .child("⌘K"),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_end()
                    .gap(px(4.))
                    // A healthy connection shows nothing (your avatar already carries
                    // your status); a dot and text appear only when it needs attention.
                    .when(!connected, |bar| {
                        bar.child({
                            let status = self.snapshot.sync_status.clone();
                            h_flex()
                                .id("sync-status")
                                .min_w_0()
                                .gap(px(6.))
                                .px(px(6.))
                                .text_size(px(11.5))
                                .text_color(muted)
                                .child(div().flex_none().size(px(7.)).rounded(px(4.)).bg(
                                    if connected {
                                        palette.online
                                    } else {
                                        palette.warning
                                    },
                                ))
                                .when(!connected, |row| {
                                    row.child(div().truncate().child(status.clone()))
                                })
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(status.clone())
                                        .build(window, cx)
                                })
                        })
                    })
                    .children(self.update_available_button(cx))
                    .child(self.notifications_button(cx))
                    .child(
                        Button::new("open-settings")
                            .toolbar_control()
                            .ghost()
                            .size(px(26.))
                            .icon(IconName::Settings)
                            .accessibility_label("Settings")
                            .tooltip("Settings  ⌘,")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_settings(crate::ui::settings::Section::Appearance, cx)
                            })),
                    )
                    .child(
                        div()
                            .toolbar_control()
                            .child(self.own_menu(user.clone(), cx)),
                    ),
            )
            .into_any_element()
    }
}

impl MatrixApp {
    /// A quiet title-bar notice while a newer release is available (#56); it
    /// opens Settings › General, where the notes and the download are.
    fn update_available_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use twayblade_platform::updates::Phase;
        let updater = &self.snapshot.updater;
        let available = updater
            .available
            .as_ref()
            .filter(|_| updater.phase == Phase::Available)?;
        let label = format!("Twayblade {} is available", available.version);
        Some(
            Button::new("update-available")
                .toolbar_control()
                .ghost()
                .xsmall()
                .h(px(24.))
                .px(px(8.))
                .accessibility_label(format!("{label}. Open update settings"))
                .tooltip(label)
                .child(
                    h_flex()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .child(
                            div()
                                .flex_none()
                                .size(px(6.))
                                .rounded_full()
                                .bg(cx.theme().primary),
                        )
                        .child("Update"),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_settings(crate::ui::settings::Section::General, cx)
                }))
                .into_any_element(),
        )
    }
}

/// What a screen reader says for a room row: name, then selection and what
/// needs attention. macOS reports selection only for list-like roles, so it is
/// part of the label.
pub(crate) fn room_label(room: &Room, selected: bool) -> String {
    let mut label = room.name.clone();
    if selected {
        label.push_str(", selected");
    }
    if room.muted {
        label.push_str(", notifications muted");
    } else if room.mentions == 1 {
        label.push_str(", 1 mention");
    } else if room.mentions > 1 {
        label.push_str(&format!(", {} mentions", room.mentions));
    } else if room.unread > 0 && !selected {
        label.push_str(&format!(", {} unread", room.unread));
    }
    label
}

/// How the account menu names a user: the local part (`alice`) while it is
/// unique among saved accounts, else the full Matrix ID.
/// A saved account in the avatar menu: its ID, then for an account that is not
/// open its unread count, accented only for mentions, as in the sidebar.
fn account_menu_row(account: &crate::backend::AccountEntry) -> PopupMenuItem {
    let user = account.user_id.clone();
    let count = (!account.active).then_some((account.unread, account.mentions));
    let label = account_row_label(account);
    PopupMenuItem::element(move |_, cx| {
        let badge = count.and_then(|(unread, mentions)| {
            if mentions > 0 {
                Some(
                    badge(mentions, cx)
                        .bg(cx.theme().primary)
                        .text_color(cx.theme().primary_foreground),
                )
            } else {
                (unread > 0).then(|| badge(unread, cx))
            }
        });
        h_flex()
            .id(SharedString::from(format!("account-row-{user}")))
            .aria_label(label.clone())
            .w_full()
            .min_w(px(220.))
            .gap(px(12.))
            .child(div().flex_1().min_w_0().truncate().child(user.clone()))
            .children(badge)
    })
}

/// What a screen reader hears for an account row; the open account's counts
/// are in its sidebar, so only other accounts mention theirs.
pub(crate) fn account_row_label(account: &crate::backend::AccountEntry) -> String {
    let user = &account.user_id;
    match (account.active, account.unread, account.mentions) {
        (false, _, mentions) if mentions > 0 => format!(
            "{user}, {mentions} {}",
            if mentions == 1 { "mention" } else { "mentions" }
        ),
        (false, unread, _) if unread > 0 => format!("{user}, {unread} unread"),
        _ => user.clone(),
    }
}

/// Unread messages in signed-in accounts that are not open.
pub(crate) fn other_accounts_unread(accounts: &[crate::backend::AccountEntry]) -> (u64, u64) {
    accounts
        .iter()
        .filter(|account| !account.active)
        .fold((0, 0), |(unread, mentions), account| {
            (
                unread.saturating_add(account.unread),
                mentions.saturating_add(account.mentions),
            )
        })
}

pub(crate) fn account_label(user_id: &str, accounts: &[crate::backend::AccountEntry]) -> String {
    let local = |id: &str| {
        id.strip_prefix('@')
            .and_then(|rest| rest.split(':').next())
            .unwrap_or(id)
            .to_owned()
    };
    let mine = local(user_id);
    let shared = accounts
        .iter()
        .filter(|account| account.user_id != user_id && local(&account.user_id) == mine)
        .count();
    if shared == 0 && !mine.is_empty() {
        mine
    } else {
        user_id.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::{Room, account_row_label, other_accounts_unread, room_label};
    use crate::backend::AccountEntry;

    #[test]
    fn other_accounts_announce_mentions_before_unread() {
        let entry = |active, unread, mentions| AccountEntry {
            user_id: "@sam:example.org".into(),
            active,
            unread,
            mentions,
            ..Default::default()
        };
        assert_eq!(
            account_row_label(&entry(false, 5, 2)),
            "@sam:example.org, 2 mentions"
        );
        assert_eq!(
            account_row_label(&entry(false, 5, 1)),
            "@sam:example.org, 1 mention"
        );
        assert_eq!(
            account_row_label(&entry(false, 3, 0)),
            "@sam:example.org, 3 unread"
        );
        assert_eq!(account_row_label(&entry(false, 0, 0)), "@sam:example.org");
        // The open account's counts are in its sidebar.
        assert_eq!(account_row_label(&entry(true, 3, 1)), "@sam:example.org");
        assert_eq!(
            other_accounts_unread(&[entry(true, 9, 9), entry(false, 3, 1), entry(false, 2, 0)]),
            (5, 1)
        );
    }

    #[test]
    fn room_rows_read_name_selection_and_attention() {
        let room = |unread, mentions, muted| Room {
            name: "Design".into(),
            unread,
            mentions,
            muted,
            ..Default::default()
        };
        assert_eq!(room_label(&room(0, 0, false), false), "Design");
        assert_eq!(room_label(&room(3, 0, false), true), "Design, selected");
        assert_eq!(room_label(&room(3, 0, false), false), "Design, 3 unread");
        assert_eq!(room_label(&room(3, 1, false), false), "Design, 1 mention");
        assert_eq!(
            room_label(&room(3, 2, false), true),
            "Design, selected, 2 mentions"
        );
        assert_eq!(
            room_label(&room(3, 2, true), false),
            "Design, notifications muted"
        );
    }
}
