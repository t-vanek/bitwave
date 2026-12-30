//! Geometry in egui points, after removing the shared controls.
use eframe::egui::*;

pub(super) struct RoomLayout {
    pub rail: Rect,
    pub can_dock: bool,
    pub main: Rect,
    pub members: Option<Rect>,
}

impl RoomLayout {
    pub fn customize(&mut self, area: Rect, rooms: u16, members: u16) {
        if area.width() < 1200. {
            return;
        }
        let mut left = self.rail.width();
        if left > 60. && rooms != 0 {
            left = f32::from(rooms).clamp(264., 440.)
        }
        let mut right = self.members.map_or(0., |m| {
            if members == 0 {
                m.width()
            } else {
                f32::from(members).clamp(220., 420.)
            }
        });
        left = left.min(area.width() - 560. - right.min(220.));
        right = right.min(area.width() - 560. - left);
        self.rail.max.x = area.left() + left;
        self.main.min.x = self.rail.right();
        self.main.max.x = area.right() - right;
        if let Some(panel) = self.members.as_mut() {
            panel.min.x = self.main.max.x;
        }
    }

    pub fn fluent(area: Rect, hidden: bool, collapsed: bool, roster_audio: bool) -> Self {
        let can_dock = area.width() >= 1000.;
        let mini = collapsed || !can_dock;
        let (rooms_width, members_width) = if area.width() >= 1440. {
            (316., 264.)
        } else if area.width() >= 1200. {
            (296., 244.)
        } else {
            (264., 220.)
        };
        let members = (can_dock && !hidden).then(|| area.with_min_x(area.right() - members_width));
        let end = members.map_or(area.right(), |list| list.left());
        let left = area.left() + if mini { 60. } else { rooms_width };
        let footer = if members.is_none() {
            0.
        } else if mini {
            // Stacked profile, optional global listening switch and settings.
            if roster_audio { 88. } else { 131. }
        } else {
            76.
        };
        Self {
            rail: area.with_max_x(left).with_max_y(area.bottom() - footer),
            can_dock,
            main: area.with_min_x(left).with_max_x(end),
            members,
        }
    }

    #[cfg(test)]
    pub fn new(area: Rect, hidden: bool, collapsed: bool) -> Self {
        Self::with_rail(area, hidden, collapsed, true)
    }
    pub fn with_rail(area: Rect, hidden: bool, collapsed: bool, favorites: bool) -> Self {
        // Keep a readable conversation even with an explicitly pinned roster.
        let can_dock = area.width() >= 1000.;
        let left = if collapsed || !can_dock {
            64.
        } else if favorites && area.width() >= 1160. {
            if area.width() >= 1600. { 348. } else { 312. }
        } else if area.width() >= 1600. {
            288.
        } else if hidden {
            248.
        } else {
            (area.width() - 796.).clamp(204., 252.)
        };
        let rail = area.with_max_x(area.left() + left);
        let rest = area.with_min_x(rail.right());
        // Keep the original 548pt usable width plus two 24pt gutters at 860pt.
        let width = if area.width() >= 1600. {
            280.
        } else {
            (rest.width() - 596.).clamp(200., 240.)
        };
        let members = (!hidden).then(|| rest.with_min_x(rest.right() - width));
        let main = rest.with_max_x(members.map_or(rest.right(), |panel| panel.left()));
        Self {
            rail,
            can_dock,
            main,
            members,
        }
    }
}

pub(super) struct Header {
    pub title: Rect,
    pub chevron: Rect,
    pub security: Rect,
    pub room_icon: Rect,
    pub unread: Rect,
    pub files: Rect,
    pub search: Rect,
    pub phone: Rect,
    pub pins: Rect,
    pub invite: Rect,
    pub toggle: Rect,
}

impl Header {
    pub fn fluent(main: Rect, unread: bool, members: bool) -> Self {
        let x = main.left() + 20.;
        let top = main.top();
        let mut right = main.right() - 12.;
        let mut action = || {
            right -= 42.;
            Rect::from_min_size(pos2(right, top + 16.), vec2(40., 40.))
        };
        let chevron = action();
        let toggle = if members { Rect::NOTHING } else { action() };
        let files = action();
        let pins = action();
        let search = action();
        let phone = action();
        let end = phone.left() - 8.;
        let badge = Rect::from_min_size(pos2(end - 46., top + 12.), vec2(46., 24.));
        let title_end = if unread { badge.left() - 6. } else { end };
        Self {
            title: Rect::from_min_max(pos2(x, top + 5.), pos2(title_end, top + 39.)),
            security: Rect::from_min_max(pos2(x, top + 40.), pos2(end.min(x + 355.), top + 65.)),
            room_icon: Rect::from_min_size(pos2(x, top + 15.), vec2(42., 42.)),
            chevron,
            unread: badge,
            search,
            phone,
            pins,
            files,
            toggle,
            invite: Rect::NOTHING,
        }
    }

    pub fn new(main: Rect, unread: bool) -> Self {
        // The invite slot also hosts the mixer while media is active. Reserve
        // its full width so starting playback cannot shift the other controls.
        let tight = main.width() < 658.;
        let inner = main.shrink2(vec2(if tight { 12. } else { 24. }, 0.));
        let mut right = inner.right();
        let top = main.top();
        let mut take = |width| {
            let r = Rect::from_min_size(pos2(right - width, top + 16.), vec2(width, 40.));
            right = r.left() - if tight { 4. } else { 8. };
            r
        };
        let toggle = take(if tight { 48. } else { 62. });
        let phone = take(40.);
        let invite = take(94.);
        let files = take(if inner.width() >= 800. { 110. } else { 40. });
        let pins = take(40.);
        let search = take(40.);
        let icon = Rect::from_min_size(pos2(inner.left(), top + 15.), vec2(42., 42.));
        let start = icon.right() + 12.;
        let end = search.left() - 12.;
        let compact = end - start < 240.;
        let badge = if compact {
            icon
        } else {
            Rect::from_min_size(pos2(end - 46., top + 10.), vec2(46., 24.))
        };
        let chevron_right = if unread && !compact {
            badge.left() - 6.
        } else {
            end
        };
        let chevron = Rect::from_min_size(pos2(chevron_right - 28., top + 8.), vec2(28., 28.));
        let title = Rect::from_min_max(pos2(start, top + 9.), pos2(chevron.left() - 3., top + 35.));
        let security =
            Rect::from_min_size(pos2(start, top + 37.), vec2((end - start).min(330.), 26.));
        Self {
            title,
            chevron,
            security,
            room_icon: icon,
            unread: badge,
            files,
            search,
            phone,
            pins,
            invite,
            toggle,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapsed_profile_reserves_only_the_controls_not_owned_by_the_roster() {
        let area = Rect::from_min_size(pos2(0., 36.), vec2(1280., 554.));
        for (in_call, reserved) in [(true, 88.), (false, 131.)] {
            let docked = RoomLayout::fluent(area, false, true, in_call);
            assert_eq!(area.bottom() - docked.rail.bottom(), reserved);
            let compact = RoomLayout::fluent(area, true, true, in_call);
            assert_eq!(area.bottom(), compact.rail.bottom());
        }
    }

    #[test]
    fn fluent_phone_clears_the_title_and_the_other_actions() {
        for width in [860., 999., 1000., 1040., 1200., 1440., 1920.] {
            let area = Rect::from_min_size(Pos2::ZERO, vec2(width, 590.));
            for hidden in [false, true] {
                let layout = RoomLayout::fluent(area, hidden, false, false);
                for tools in [0., 44.] {
                    let main = layout.main.with_max_x(layout.main.right() - tools);
                    let h = Header::fluent(main, true, layout.members.is_some());
                    assert!(main.contains_rect(h.phone));
                    for other in [h.title, h.security, h.unread, h.files, h.search, h.pins, h.toggle, h.chevron] {
                        assert!(!h.phone.intersects(other));
                    }
                }
            }
        }
    }

    #[test]
    fn header_and_video_fit_at_every_window_width() {
        for width in 860..=1920 {
            let area = Rect::from_min_size(pos2(7., 0.), vec2(width as f32, 538.));
            for hidden in [false, true] {
                for collapsed in [false, true] {
                    let layout = RoomLayout::new(area, hidden, collapsed);
                    assert_eq!(layout.rail.width() == 64., collapsed || width < 1000);
                    let main = layout.main;
                    assert_eq!(layout.rail.right(), main.left());
                    assert!(main.width() - 48. >= 548.);
                    assert_eq!(layout.members.is_none(), hidden);
                    assert_eq!(
                        layout.members.map_or(area.right(), |r| r.left()),
                        main.right()
                    );
                    for unread in [false, true] {
                        let h = Header::new(main, unread);
                        assert!(h.title.width() >= 145.);
                        assert!(h.security.width() >= 180.);
                        let mut controls = vec![
                            h.title, h.chevron, h.security, h.files, h.search, h.pins, h.invite,
                            h.toggle, h.phone,
                        ];
                        if !unread || h.unread != h.room_icon {
                            controls.push(h.room_icon);
                        }
                        if unread {
                            controls.push(h.unread);
                        }
                        for (i, r) in controls.iter().enumerate() {
                            assert!(main.contains_rect(*r));
                            assert!(!controls[..i].iter().any(|other| r.intersects(*other)));
                        }
                    }
                }
            }
        }
    }
}
