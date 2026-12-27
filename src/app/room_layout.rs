//! Geometry in egui points, after removing the shared controls.
use eframe::egui::*;

pub(super) struct RoomLayout {
    pub rail: Rect,
    pub can_dock: bool,
    pub main: Rect,
    pub members: Option<Rect>,
}

impl RoomLayout {
    pub fn new(area: Rect, hidden: bool, collapsed: bool) -> Self {
        // Full panels at the default size, icon strip at minimum width.
        let can_dock = hidden || area.width() >= 1040.;
        let left = if collapsed || !can_dock {
            64.
        } else if hidden {
            264.
        } else {
            (232. + (area.width() - 1040.) * 0.5).min(264.)
        };
        let rail = area.with_max_x(area.left() + left);
        let rest = area.with_min_x(rail.right());
        // Keep the original 548pt usable width plus two 24pt gutters at 860pt.
        let width = (rest.width() - 596.).clamp(200., 240.);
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
    pub gear: Rect,
    pub security: Rect,
    pub room_icon: Rect,
    pub unread: Rect,
    pub search: Rect,
    pub pins: Rect,
    pub settings: Rect,
    pub invite: Rect,
    pub toggle: Rect,
}

impl Header {
    pub fn new(main: Rect, unread: bool) -> Self {
        let inner = main.shrink2(vec2(24., 0.));
        let mut right = inner.right();
        let top = main.top();
        let mut take = |width| {
            let r = Rect::from_min_size(pos2(right - width, top + 16.), vec2(width, 40.));
            right = r.left() - 8.;
            r
        };
        let toggle = take(66.);
        let invite = take(if inner.width() >= 670. { 190. } else { 40. });
        let settings = take(if inner.width() >= 780. { 142. } else { 40. });
        let pins = take(40.);
        let search = take(40.);
        let icon = Rect::from_min_size(pos2(inner.left(), top + 15.), vec2(42., 42.));
        let start = icon.right() + 12.;
        let end = search.left() - 12.;
        let compact = end - start < 240.;
        let badge = if compact {
            icon
        } else {
            Rect::from_min_size(pos2(end - 38., top + 10.), vec2(38., 24.))
        };
        let gear_right = if unread && !compact {
            badge.left() - 6.
        } else {
            end
        };
        let gear = Rect::from_min_size(pos2(gear_right - 28., top + 8.), vec2(28., 28.));
        let title = Rect::from_min_max(pos2(start, top + 9.), pos2(gear.left() - 3., top + 35.));
        let security =
            Rect::from_min_size(pos2(start, top + 37.), vec2((end - start).min(255.), 26.));
        Self {
            title,
            gear,
            security,
            room_icon: icon,
            unread: badge,
            search,
            pins,
            settings,
            invite,
            toggle,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_and_video_fit_at_every_window_width() {
        for width in 860..=1920 {
            let area = Rect::from_min_size(pos2(7., 0.), vec2(width as f32, 538.));
            for hidden in [false, true] {
                for collapsed in [false, true] {
                    let layout = RoomLayout::new(area, hidden, collapsed);
                    assert_eq!(
                        layout.rail.width() == 64.,
                        collapsed || (!hidden && width < 1040)
                    );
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
                            h.title, h.gear, h.security, h.search, h.pins, h.settings, h.invite,
                            h.toggle,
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
