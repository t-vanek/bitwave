//! A bounded view of the pair archive. Browsing never changes the signed log.
use super::*;
use crate::net::archive::{Cursor, Direction, Hash, PAGE, Page, Post};

const WINDOW: usize = 3 * PAGE;
type Rows = VecDeque<Post>;

#[derive(Default)]
pub(super) struct Window {
    pub(super) records: usize,
    older: bool,
    newer: bool,
    scrolled: bool,
    pending: Option<(Direction, Instant)>,
    // Arrivals while the worker is reading its snapshot. The archive itself
    // holds everything outside the current view.
    arrivals: Rows,
    recent: VecDeque<Hash>,
    error: String,
    visible: Option<(Hash, f32)>,
    anchor: Option<(Hash, f32)>,
    previous: f32,
    jump: bool,
}

fn cursor(post: &Post) -> Cursor {
    (post.stamp, post.details.id)
}

fn replace(rows: &mut Rows, post: Post) {
    if let Some(old) = rows.iter_mut().find(|m| m.details.id == post.details.id) {
        if !old.details.deleted && post.details.revision >= old.details.revision {
            *old = post;
        }
    } else {
        let key = cursor(&post);
        let at = rows.partition_point(|m| cursor(m) < key);
        rows.insert(at, post);
    }
}

impl Window {
    pub(super) fn at_end(&self) -> bool {
        !self.newer && !self.scrolled && self.pending.is_none() && !self.jump
    }

    pub(super) fn error(&self) -> Option<&str> {
        (!self.error.is_empty()).then_some(&self.error)
    }

    pub(super) fn reconnected(&mut self) {
        self.pending = None;
        self.arrivals.clear();
        self.error.clear();
    }

    fn trim(&mut self, rows: &mut Rows, backward: bool) {
        while rows.len() > WINDOW {
            if backward {
                rows.pop_back();
                self.newer = true;
            } else {
                rows.pop_front();
                self.older = true;
            }
        }
    }

    /// Returns true exactly when a remote delivery needs an unread badge.
    pub(super) fn receive(
        &mut self,
        rows: &mut Rows,
        mut post: Post,
        peer: Profile,
        focused: bool,
    ) -> bool {
        // The direct composer and bubbles support text only.
        post.image = None;
        let id = post.details.id;
        if rows.iter().any(|m| m.details.id == id) {
            replace(rows, post);
            return false;
        }
        let fresh = post.key == peer
            && (!post.historical || post.details.newly_synced)
            && !post.details.deleted
            && post.details.revision == 0
            && !self.recent.contains(&id);
        if fresh {
            self.recent.push_back(id);
            if self.recent.len() > WINDOW {
                self.recent.pop_front();
            }
        }
        let key = cursor(&post);
        let before = self.older && rows.front().is_some_and(|m| key < cursor(m));
        let frozen = self.newer || self.pending.is_some() || (self.scrolled && !self.jump);
        let after = frozen && rows.back().is_some_and(|m| key > cursor(m));
        if before || after {
            self.newer |= after;
            if self.pending.is_some() {
                replace(&mut self.arrivals, post);
                if self.arrivals.len() > PAGE {
                    // A very busy link can outpace a disk read. Retain the old
                    // viewport and retry rather than merging across a gap.
                    self.fail("Historie se změnila. Zkus načtení znovu.".into());
                }
            }
        } else {
            replace(rows, post);
            self.trim(rows, false);
        }
        fresh && !(focused && self.at_end())
    }

    fn fail(&mut self, error: String) {
        self.reconnected();
        self.error = error;
    }

    pub(super) fn apply(
        &mut self,
        rows: &mut Rows,
        result: Result<Page, String>,
        owner: Option<Profile>,
        peer: Profile,
    ) {
        let Some((dir, _)) = self.pending else { return };
        let page = match result {
            Ok(page) if page.direction == dir => page,
            Ok(_) => return,
            Err(error) => return self.fail(error),
        };
        if page
            .posts
            .iter()
            .any(|post| post.key != peer && Some(post.key) != owner)
        {
            return self.fail("Zpráva nepatří do této konverzace.".into());
        }
        self.pending = None;
        self.error.clear();
        self.anchor = self.visible;
        match dir {
            Direction::Older(_) => self.older = page.older,
            Direction::Newer(_) => self.newer = page.newer,
            Direction::Latest => {
                self.older = page.older;
                self.newer = page.newer;
                self.jump = true;
                self.anchor = None;
                // Preserve newer revisions and deletions already on screen.
                rows.retain(|m| page.posts.iter().any(|p| p.details.id == m.details.id));
            }
            Direction::At(_) => return,
        }
        for mut post in page.posts {
            post.image = None;
            replace(rows, post);
        }
        let tail = matches!(dir, Direction::Latest | Direction::Newer(_)) && !page.newer;
        for post in self.arrivals.drain(..) {
            // Equal timestamps are ordered by document ID. A new post can
            // belong inside the freshly loaded range, not just after its end.
            let key = cursor(&post);
            if rows.front().is_none_or(|m| key >= cursor(m))
                && (tail || rows.back().is_some_and(|m| key <= cursor(m)))
            {
                replace(rows, post);
            }
        }
        self.trim(rows, matches!(dir, Direction::Older(_)));
    }

    fn request(&mut self, session: &Session, dir: Direction) {
        if self.pending.is_some() {
            return;
        }
        if session.tx.try_send(Input::Browse(dir)).is_ok() {
            self.pending = Some((dir, Instant::now()));
            self.error.clear();
        } else {
            self.fail("Historii teď nelze načíst.".into());
        }
    }

    pub(super) fn header(
        &mut self,
        ui: &mut Ui,
        info: Rect,
        session: &Session,
        unread: u32,
    ) -> Rect {
        if self
            .pending
            .is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(30))
        {
            self.fail("Načítání trvá příliš dlouho. Zkus to znovu.".into());
        }
        if self.at_end() {
            return info;
        }
        let action = info.with_min_x(info.right() - 150.);
        if self.pending.is_some() {
            center(
                ui.painter(),
                action.center(),
                "Načítám historii…",
                13.,
                swatch().sub,
            );
        } else {
            let label = if unread == 0 {
                "K nejnovějším".into()
            } else {
                format!("Na konec · {}", unread.min(999))
            };
            if button(ui, action, &label, None, swatch().field, swatch().accent) {
                if self.newer {
                    self.request(session, Direction::Latest);
                } else {
                    self.jump = true;
                }
            }
        }
        info.with_max_x(action.left() - 6.)
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        peer: Profile,
        session: &Session,
        rows: &Rows,
        mut draw: impl FnMut(&mut Ui, &Post) -> Rect,
    ) {
        // A ledger update may arrive just before its corresponding live post.
        // Compare with the displayed count after polling both events.
        let has_older = self.older || (!self.newer && self.records > rows.len());
        let older = rows
            .front()
            .filter(|_| has_older)
            .map(|p| Direction::Older(cursor(p)));
        let newer = rows
            .back()
            .filter(|_| self.newer)
            .map(|p| Direction::Newer(cursor(p)));
        let idle = self.pending.is_none();
        let jump = std::mem::take(&mut self.jump);
        let anchor = self.anchor.take();
        let mut visible = None;
        let mut shift = None;
        let mut request = None;
        let mut scroll = ScrollArea::vertical()
            .id_salt(("direct", peer))
            .stick_to_bottom(!self.newer && anchor.is_none())
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if older.is_some() {
                    ui.vertical_centered(|ui| {
                        if ui.add_enabled(idle, Button::new("Starší zprávy")).clicked() {
                            request = older;
                        }
                    });
                }
                for post in rows {
                    let line = draw(ui, post);
                    let y = line.top() - ui.clip_rect().top();
                    if reading::preserve(ui) {
                        self.anchor = Some((post.details.id, y.max(0.)));
                    }
                    if visible.is_none() && ui.is_rect_visible(line) {
                        visible = Some((post.details.id, y));
                    }
                    if let Some((id, old)) = anchor
                        && post.details.id == id
                    {
                        shift = Some(y - old);
                    }
                }
                if newer.is_some() {
                    ui.vertical_centered(|ui| {
                        if ui
                            .add_enabled(idle, Button::new("Novější zprávy"))
                            .clicked()
                        {
                            request = newer;
                        }
                    });
                }
                if jump {
                    ui.scroll_to_cursor(Some(Align::BOTTOM));
                }
            });
        let y = scroll.state.offset.y;
        let distance = scroll.content_size.y - y - scroll.inner_rect.height();
        self.scrolled = distance > 4.;
        if let Some(delta) = shift {
            scroll.state.offset.y = (y + delta).clamp(0., (y + distance).max(0.));
            scroll.state.store(ui.ctx(), scroll.id);
            ui.ctx()
                .request_discard("Keep private messages in place as pages change");
        } else if idle && !jump && self.error.is_empty() && request.is_none() {
            let wheel = ui.input(|i| {
                if i.pointer
                    .hover_pos()
                    .is_some_and(|p| scroll.inner_rect.contains(p))
                {
                    i.raw_scroll_delta.y
                } else {
                    0.
                }
            });
            if y <= 96. && (wheel > 0. || y < self.previous - 0.1) {
                request = older;
            } else if distance <= 96. && (wheel < 0. || y > self.previous + 0.1) {
                request = newer;
            }
        }
        self.previous = scroll.state.offset.y;
        self.visible = if shift.is_some() { anchor } else { visible };
        if let Some(dir) = request {
            self.request(session, dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{archive::Details, identity::test_profile};

    const PEER: Profile = [3; 32];
    const OWNER: Profile = [2; 32];

    fn message(n: u8) -> Post {
        Post {
            details: Details {
                id: [n; 32],
                ..Default::default()
            },
            key: PEER,
            name: "Eva".into(),
            stamp: u64::from(n / 2),
            body: n.to_string(),
            image: None,
            mine: false,
            historical: false,
        }
    }

    #[test]
    fn active_history_waits_for_live_posts_without_moving_or_counting_twice() {
        let mut window = Window::default();
        let mut rows = Rows::new();
        for n in (0..96).rev() {
            window.receive(&mut rows, message(n), PEER, false);
        }
        assert_eq!(rows.len(), WINDOW);
        assert!(rows.iter().map(cursor).is_sorted());
        window.scrolled = true;
        let first = cursor(rows.front().unwrap());
        let last = cursor(rows.back().unwrap());
        assert!(window.receive(&mut rows, message(96), PEER, true));
        assert!(!window.receive(&mut rows, message(96), PEER, true));
        assert!(window.newer && !window.at_end());
        assert_eq!(cursor(rows.front().unwrap()), first);
        assert_eq!(cursor(rows.back().unwrap()), last);

        window.pending = Some((Direction::Latest, Instant::now()));
        assert!(window.receive(&mut rows, message(97), PEER, true));
        let mut deleted = message(95);
        deleted.details.deleted = true;
        deleted.details.revision = 2;
        assert!(!window.receive(&mut rows, deleted, PEER, true));
        let page = Page {
            direction: Direction::Latest,
            older: true,
            newer: false,
            posts: (73..=96).map(message).collect(),
        };
        window.apply(&mut rows, Ok(page), Some(OWNER), PEER);
        assert_eq!(rows.len(), PAGE + 1);
        assert_eq!(rows.back().unwrap().body, "97");
        assert!(
            rows.iter()
                .any(|m| m.details.id == [95; 32] && m.details.deleted)
        );
        assert!(window.older && !window.newer && window.jump);
        assert!(window.arrivals.is_empty());
    }

    #[test]
    fn stale_foreign_and_failed_pages_leave_the_current_chat_intact() {
        let mut rows = Rows::from([message(5)]);
        let dir = Direction::Older(cursor(&rows[0]));
        let mut window = Window {
            pending: Some((dir, Instant::now())),
            ..Default::default()
        };
        let mut page = Page {
            direction: Direction::Latest,
            posts: vec![message(2)],
            older: false,
            newer: false,
        };
        window.apply(&mut rows, Ok(page), Some(OWNER), PEER);
        assert!(window.pending.is_some());
        page = Page {
            direction: dir,
            posts: vec![message(2)],
            older: false,
            newer: true,
        };
        page.posts[0].key = [9; 32];
        window.apply(&mut rows, Ok(page), Some(OWNER), PEER);
        assert!(window.error().is_some() && window.pending.is_none());
        window.pending = Some((dir, Instant::now()));
        window.apply(&mut rows, Err("Chyba čtení".into()), Some(OWNER), PEER);
        assert_eq!(window.error(), Some("Chyba čtení"));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].body, "5");
    }

    #[test]
    fn offline_pair_browses_past_128_and_returns_to_the_latest_page() {
        use std::collections::BTreeSet;
        let mut app = BitWave::default();
        app.social.book.owner = Some(test_profile());
        app.social.book.people.insert(
            PEER,
            Contact {
                name: "Eva".into(),
                secret: rand::random(),
                relation: Relation::Friend,
            },
        );
        let ctx = Context::default();
        let deadline = Instant::now() + Duration::from_secs(60);
        let poll = |app: &mut BitWave, done: &dyn Fn(&Chat) -> bool| loop {
            app.poll_social(&ctx);
            let chat = &app.social.links[&PEER];
            assert!(
                chat.failure.is_none() && chat.problem.is_empty(),
                "{}",
                chat.problem
            );
            assert!(chat.pages.error().is_none(), "{:?}", chat.pages.error());
            assert!(chat.messages.len() <= WINDOW);
            if done(chat) {
                break;
            }
            assert!(Instant::now() < deadline, "pair history timed out");
            std::thread::sleep(Duration::from_millis(5));
        };
        poll(&mut app, &|_| true);
        for batch in 0..10 {
            for n in 0..15 {
                let session = &app.social.links[&PEER].session;
                assert!(session.action(Action::Chat(format!("{batch}-{n}"))));
            }
            let last = format!("{batch}-14");
            poll(&mut app, &|chat| {
                chat.messages.iter().any(|m| m.body == last)
            });
        }
        let browse = |app: &mut BitWave, dir| {
            let chat = app.social.links.get_mut(&PEER).unwrap();
            chat.pages.request(&chat.session, dir);
            poll(app, &|chat| chat.pages.pending.is_none());
        };
        let mut seen = BTreeSet::new();
        loop {
            let chat = &app.social.links[&PEER];
            seen.extend(chat.messages.iter().map(|m| m.body.clone()));
            if !chat.pages.older {
                break;
            }
            let dir = Direction::Older(cursor(chat.messages.front().unwrap()));
            browse(&mut app, dir);
        }
        assert_eq!(seen.len(), 150);
        let oldest = &app.social.links[&PEER];
        assert!(oldest.pages.newer);
        let last = cursor(oldest.messages.back().unwrap());
        browse(&mut app, Direction::Newer(last));
        assert!(cursor(app.social.links[&PEER].messages.back().unwrap()) > last);
        browse(&mut app, Direction::Latest);
        let latest = &app.social.links[&PEER];
        assert!(!latest.pages.newer && latest.pages.older);
        assert_eq!(latest.messages.len(), PAGE);
        assert!(latest.messages.iter().any(|m| m.body == "9-14"));
        assert_eq!(latest.unread, 0);
    }
}
