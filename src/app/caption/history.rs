//! The desktop owns this trail. Parked rooms can be polled or exchanged
//! without creating visits, and leaving a room never reopens its invitation.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    Home,
    People,
    Room(u64),
}

#[derive(Default)]
pub(in crate::app) struct Navigation {
    entries: VecDeque<Place>,
    index: usize,
}

impl Navigation {
    fn visit(&mut self, place: Place) {
        if self.entries.get(self.index) == Some(&place) {
            return;
        }
        self.entries.truncate(self.index + 1);
        if self.entries.len() >= 64 {
            self.entries.pop_front();
        }
        self.index = self.entries.len();
        self.entries.push_back(place);
    }

    fn next(
        &self,
        forward: bool,
        hub: &tabs::Hub,
        active_room: Option<u64>,
    ) -> Option<(usize, Place)> {
        let current = *self.entries.get(self.index)?;
        let mut i = self.index;
        loop {
            i = if forward { i + 1 } else { i.checked_sub(1)? };
            let place = *self.entries.get(i)?;
            if place != current
                && match place {
                    Place::Home | Place::People => true,
                    Place::Room(id) => active_room == Some(id) || hub.parked().any(|s| s.id == id),
                }
            {
                return Some((i, place));
            }
        }
    }
}

impl BitWave {
    fn current_place(&self) -> Option<Place> {
        if self.social.open {
            Some(Place::People)
        } else if self.in_room() {
            Some(Place::Room(self.tab_id))
        } else if self.session.is_none() {
            Some(Place::Home)
        } else {
            None
        }
    }

    fn next_place(&self, forward: bool) -> Option<(usize, Place)> {
        self.hub
            .navigation
            .next(forward, &self.hub, self.in_room().then_some(self.tab_id))
    }

    pub(super) fn can_navigate(&self, forward: bool) -> bool {
        self.next_place(forward).is_some()
    }

    pub(super) fn navigate(&mut self, forward: bool) {
        let Some((index, place)) = self.next_place(forward) else {
            return;
        };
        match place {
            Place::People => self.open_people(),
            // Going back to the lobby restores its form. Only the Home button
            // explicitly requests the landing page.
            Place::Home => self.add_room(),
            Place::Room(id) => self.activate(id),
        }
        if self.current_place() == Some(place) {
            self.hub.navigation.index = index;
        }
    }

    // Use the same cursor as Alt+Left, even with native window decorations.
    pub(in crate::app) fn people_back(&mut self) {
        if self.can_navigate(false) {
            self.navigate(false);
        } else {
            self.leave_people();
        }
    }

    pub(super) fn caption_navigation(&mut self, ctx: &Context) -> bool {
        let Some(place) = self.current_place() else {
            return false;
        };
        self.hub.navigation.visit(place);
        if !self.room_shortcuts_enabled(ctx)
            || self.hub.sidebar.drawer
            || self.find.offline.is_some()
            || self.view.fullscreen
        {
            return false;
        }
        let keyboard = !ctx.wants_keyboard_input();
        let direction = ctx.input_mut(|input| {
            for (forward, key, button) in [
                (false, Key::ArrowLeft, PointerButton::Extra1),
                (true, Key::ArrowRight, PointerButton::Extra2),
            ] {
                if (keyboard && input.consume_key(Modifiers::ALT, key))
                    || input.pointer.button_pressed(button)
                {
                    return Some(forward);
                }
            }
            None
        });
        if let Some(forward) = direction {
            self.navigate(forward);
            ctx.request_repaint();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_is_bounded_and_does_not_reopen_closed_rooms() {
        let mut trail = Navigation::default();
        trail.visit(Place::Home);
        trail.visit(Place::Room(0));
        trail.visit(Place::Room(0));
        trail.visit(Place::Room(1));
        let empty = tabs::Hub::default();
        assert_eq!(trail.next(false, &empty, None), Some((0, Place::Home)));
        assert_eq!(trail.entries.len(), 3);
        trail.index = 0;
        trail.visit(Place::Room(2));
        assert_eq!(trail.entries.len(), 2);
        for id in 3..103 {
            trail.visit(Place::Room(id));
        }
        assert_eq!(trail.entries.len(), 64);
        assert_eq!(trail.index, 63);
        assert_eq!(trail.next(false, &empty, None), None);
    }

    #[test]
    fn people_travel_keeps_the_live_room_and_skips_closed_ones() {
        let mut trail = Navigation::default();
        let empty = tabs::Hub::default();
        trail.visit(Place::Home);
        trail.visit(Place::Room(7));
        trail.visit(Place::People);
        assert_eq!(
            trail.next(false, &empty, Some(7)),
            Some((1, Place::Room(7)))
        );
        assert_eq!(trail.next(false, &empty, None), Some((0, Place::Home)));
        trail.index = 1;
        assert_eq!(trail.next(true, &empty, Some(7)), Some((2, Place::People)));
    }
}
