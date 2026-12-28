//! Folders at the left side, by `window_filters_menu.cpp` and
//! `side_bar_button.cpp`.

use super::original::*;
use super::*;
use komaru_style as st;

/// By `kIcons` of `filter_icons.cpp`, the usual and the active ones.
fn folder_icon(name: &str) -> [st::Icon; 2] {
    match name {
        "All" => [st::foldersAll, st::foldersAllActive],
        "Unread" => [st::foldersUnread, st::foldersUnreadActive],
        "Unmuted" => [st::foldersUnmuted, st::foldersUnmutedActive],
        "Bots" => [st::foldersBots, st::foldersBotsActive],
        "Channels" => [st::foldersChannels, st::foldersChannelsActive],
        "Groups" => [st::foldersGroups, st::foldersGroupsActive],
        "Private" => [st::foldersPrivate, st::foldersPrivateActive],
        "Setup" => [st::foldersSetup, st::foldersSetupActive],
        "Cat" => [st::foldersCat, st::foldersCatActive],
        "Crown" => [st::foldersCrown, st::foldersCrownActive],
        "Favorite" => [st::foldersFavorite, st::foldersFavoriteActive],
        "Flower" => [st::foldersFlower, st::foldersFlowerActive],
        "Game" => [st::foldersGame, st::foldersGameActive],
        "Home" => [st::foldersHome, st::foldersHomeActive],
        "Love" => [st::foldersLove, st::foldersLoveActive],
        "Mask" => [st::foldersMask, st::foldersMaskActive],
        "Party" => [st::foldersParty, st::foldersPartyActive],
        "Sport" => [st::foldersSport, st::foldersSportActive],
        "Study" => [st::foldersStudy, st::foldersStudyActive],
        "Trade" => [st::foldersTrade, st::foldersTradeActive],
        "Travel" => [st::foldersTravel, st::foldersTravelActive],
        "Work" => [st::foldersWork, st::foldersWorkActive],
        "Airplane" => [st::foldersAirplane, st::foldersAirplaneActive],
        "Book" => [st::foldersBook, st::foldersBookActive],
        "Light" => [st::foldersLight, st::foldersLightActive],
        "Like" => [st::foldersLike, st::foldersLikeActive],
        "Money" => [st::foldersMoney, st::foldersMoneyActive],
        "Note" => [st::foldersNote, st::foldersNoteActive],
        "Palette" => [st::foldersPalette, st::foldersPaletteActive],
        _ => [st::foldersCustom, st::foldersCustomActive],
    }
}

fn folder_button(id: u64, name: String, icons: [st::Icon; 2], active: bool, badge: (usize, bool)) -> gpui::Stateful<Div> {
    let style = st::windowFiltersButton;
    let width = st::windowFiltersWidth;
    let icon = icons[usize::from(active)];
    let (icon_width, icon_height) = icon_size(icon);
    let (left, top) = (((width - icon_width) / 2.).floor(), style.iconPosition.y);
    let (count, muted) = badge;
    let under = style.minHeight - style.textTop - height(style.style.font);
    let group = gpui::SharedString::from(format!("folder-{id}"));
    div()
        .id(("folder-button", id))
        .group(group.clone())
        .relative()
        .flex_shrink_0()
        .w(px(width))
        .pt(px(style.textTop))
        .pb(px(under.max(0.)))
        .px(px(style.textSkip))
        .cursor_pointer()
        .hover(|s| s.bg(color(st::sideBarBgRipple)))
        .child(widgets::ripple(("folder", id), 0., style.ripple.color))
        .when(active, |s| {
            // Two pixels around the icon, as in `SideBarButton::paintEvent`.
            s.child(
                div()
                    .absolute()
                    .left(px(left - 8.))
                    .top(px(top + 4.))
                    .w(px(icon_width + 16.))
                    .h(px(icon_height - 8.))
                    .rounded_full()
                    .bg(color(style.textBgActive)),
            )
        })
        .child(div().absolute().left(px(left)).top(px(top)).child(glyph(icon)))
        .child(
            div()
                .w_full()
                .text_center()
                .text_size(px(real_size(style.style.font.size)))
                .line_height(px(height(style.style.font)))
                .font_weight(bold())
                .text_color(color(if active { style.textFgActive } else { style.textFg }))
                .line_clamp(3)
                .text_ellipsis()
                .child(name),
        )
        .when(count > 0, |s| {
            let text = if count > 999 { "99+".to_owned() } else { count.to_string() };
            let bg = match (active, muted) {
                (true, true) => style.badgeBgMutedActive,
                (true, false) => style.badgeBgActive,
                (false, true) => style.badgeBgMuted,
                (false, false) => style.badgeBg,
            };
            let stroke = style.badgeStroke;
            s.child(
                div()
                    .absolute()
                    .left(px(width / 2. + style.badgePosition.x - stroke))
                    .top(px(style.badgePosition.y - stroke))
                    .rounded_full()
                    .p(px(stroke))
                    .bg(color(style.textBg))
                    .group_hover(group, |s| s.bg(color(st::sideBarBgRipple)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(style.badgeHeight))
                            .min_w(px(style.badgeHeight))
                            .px(px(style.badgeSkip))
                            .rounded_full()
                            .bg(color(bg))
                            .text_color(color(style.badgeFg))
                            .child(line(style.badgeStyle.font).child(text)),
                    ),
            )
        })
}

impl LiveWindow {
    /// The width of the folders, there are none when it is zero.
    pub(super) fn strip_width(&self) -> f32 {
        if self.session.account.folders.is_empty() { 0. } else { st::windowFiltersWidth }
    }

    pub(super) fn open_folder(&mut self, folder: i64, cx: &mut Context<Self>) {
        if self.search_mode {
            self.toggle_search(cx);
        }
        self.open_forum = None;
        self.session.open_folder_list(folder);
        self.hovered_chat = None;
        self.chats.reset(0);
        self.refresh(cx);
    }

    /// Opens a folder by its place or the one next to the current one.
    pub(super) fn folder_shortcut(&mut self, place: Result<usize, isize>, cx: &mut Context<Self>) -> bool {
        let folders = self.session.folders();
        if folders.len() < 2 {
            return false;
        }
        let at = match place {
            Ok(place) => Some(place),
            Err(step) => {
                let now = folders.iter().position(|id| *id == self.session.list());
                now.unwrap_or(0).checked_add_signed(step)
            }
        };
        if let Some(folder) = at.and_then(|at| folders.get(at)) {
            self.open_folder(*folder, cx);
        }
        true
    }

    pub(super) fn folder_strip(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.strip_width() == 0. {
            return None;
        }
        let p = self.preferences;
        let menu = st::windowFiltersMainMenu;
        let current = self.session.list();
        let buttons = self.session.folders().into_iter().map(|id| {
            let folder = self.session.account.folders.iter().find(|folder| folder.id == id);
            let (name, icon) = match folder {
                Some(folder) => (folder.name.clone(), folder.icon.as_str()),
                None => (p.text("Все чаты", "All chats").to_owned(), "All"),
            };
            let active = current == id && !self.session.archived;
            folder_button(id as u64, name, folder_icon(icon), active, self.session.list_unread(id))
                .on_click(cx.listener(move |v, _, _, cx| v.open_folder(id, cx)))
        });
        let buttons = buttons.collect::<Vec<_>>();
        let edit = folder_button(
            u64::MAX,
            p.text("Изм.", "Edit").to_owned(),
            [st::filtersEdit; 2],
            false,
            (0, false),
        );
        Some(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .w(px(st::windowFiltersWidth))
                .h_full()
                .bg(color(menu.textBg))
                .child(
                    div()
                        .id("open-menu")
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .w_full()
                        .h(px(menu.minHeight))
                        .cursor_pointer()
                        .hover(|s| s.bg(color(st::sideBarBgRipple)))
                        .child(glyph(menu.icon))
                        .on_click(cx.listener(|v, _, _, cx| v.toggle_menu(cx))),
                )
                .child(
                    div()
                        .id("folders")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(buttons)
                        .child(edit.on_click(cx.listener(|v, _, _, cx| {
                            v.open_settings(cx);
                            v.show_section(settings::Section::Folders, cx);
                        }))),
                ),
        )
    }
}
