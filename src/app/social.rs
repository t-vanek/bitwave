//! Desktop-wide friends, per-room typing and isolated private conversations.
use super::*;
use crate::net::{
    contacts::{Book, Connections, Contact, QuietTimer, Relation},
    identity,
    social::{Presence, Profile, Signal},
};
use std::collections::BTreeMap;

mod attachments;
mod availability;
mod calls;
mod profile;
mod roster;
#[cfg(test)]
mod tests;
mod ui;
#[cfg(test)]
mod ui_tests;
pub(super) use availability::AutoAway;
use calls::{Direct, Phase};

pub(super) const PEOPLE_HEADER_HEIGHT: f32 = 58.;

#[derive(Default)]
pub(super) struct Social {
    pub(super) open: bool,
    pub(super) conversations: bool,
    pub(super) error: String,
    loaded: bool,
    failed: bool,
    book: Book,
    note: String,
    profile_menu: profile::Menu,
    auto_away: bool,
    chosen: Option<Profile>,
    other_chosen: Option<Profile>,
    reveal_chosen: bool,
    query: String,
    // The inline recipient picker has its own filter and never changes the
    // previous recipient until the user explicitly selects a friend.
    recipient_query: Option<String>,
    editing: Option<Profile>,
    layouts: rich::Layouts,
    images: media::ImageCache,
    paste: Option<(Profile, u32)>,
    retry: Option<Instant>,
    removing: Option<Profile>,
    stopping: Option<crate::net::archive::Hash>,
    links: BTreeMap<Profile, Chat>,
    connections: Connections,
    pub(super) call: Option<Direct>,
    pub(super) audio: Option<Call>,
}

mod pages;

struct Chat {
    session: Session,
    connected: bool,
    presence: Option<(Presence, String)>,
    announced: Option<Instant>,
    typing: Typing,
    pages: pages::Window,
    messages: VecDeque<crate::net::archive::Post>,
    delivery: delivery::Delivery,
    names: crate::net::archive::names::Names,
    portraits: portraits::Cache,
    draft: String,
    attachment: attachments::Attachment,
    opening: Option<attachments::Preparing>,
    downloads: crate::files::Downloads,
    downloads_bound: bool,
    unread: u32,
    failure: Option<Instant>,
    problem: String,
}

pub(super) struct SearchConversation<'a> {
    pub(super) peer: Profile,
    pub(super) name: &'a str,
    pub(super) messages: &'a VecDeque<crate::net::archive::Post>,
}

#[derive(Default)]
pub(super) struct Typing {
    last: Option<Instant>,
    remote: BTreeMap<Profile, Instant>,
}

fn signal(session: &Session, to: Option<Profile>, msg: Signal) -> bool {
    session.tx.try_send(Input::Social(to, msg)).is_ok()
}

impl Typing {
    fn receive(&mut self, peer: Profile, active: bool) {
        if active {
            self.remote.insert(peer, Instant::now());
        } else {
            self.remote.remove(&peer);
        }
    }
    fn prune(&mut self) {
        self.remote
            .retain(|_, at| at.elapsed() < Duration::from_secs(4));
    }
    fn update(&mut self, session: &Session, to: Option<Profile>, active: bool, changed: bool) {
        if !active {
            if self.last.take().is_some() {
                signal(session, to, Signal::Typing(false));
            }
        } else if changed
            && self
                .last
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
            && signal(session, to, Signal::Typing(true))
        {
            self.last = Some(Instant::now());
        }
    }
}

impl Social {
    fn list_query(&self) -> &str {
        self.recipient_query
            .as_deref()
            .unwrap_or(&self.query)
            .trim()
    }

    // Bind a paste to the conversation selected at the beginning of this frame.
    pub(super) fn route_paste(&mut self, sequence: Option<u32>) -> Option<u32> {
        self.paste = None;
        if self.open {
            if self.conversations && self.recipient_query.is_none() {
                self.paste = self.chosen.zip(sequence);
            }
            None
        } else {
            sequence
        }
    }

    fn presence(&self) -> Signal {
        let status = self.effective_status();
        Signal::Presence(
            status,
            if status == Presence::Invisible {
                String::new()
            } else {
                self.book.note.clone()
            },
        )
    }
    fn store(&mut self, change: impl FnOnce(&mut Book)) -> bool {
        if self.failed {
            return false;
        }
        let mut book = self.book.clone();
        change(&mut book);
        match book.save() {
            Ok(()) => {
                self.book = book;
                self.error.clear();
                true
            }
            Err(e) => {
                self.error = format!("Změnu se nepodařilo uložit. {e}");
                false
            }
        }
    }
    fn send(&self, peer: Profile, msg: Signal) -> bool {
        self.links
            .get(&peer)
            .is_some_and(|chat| chat.connected && signal(&chat.session, Some(peer), msg))
    }
    pub(super) fn pending_downloads(&self) -> usize {
        self.links
            .values()
            .map(|c| c.downloads.pending_count())
            .sum()
    }
    pub(super) fn download_groups(&mut self, ui: &mut Ui, width: f32) {
        for (key, chat) in &mut self.links {
            if chat.downloads.is_empty() {
                continue;
            }
            let name = self
                .book
                .people
                .get(key)
                .map_or("Přítel", |p| p.name.as_str());
            ui.push_id(("dm-downloads", key), |ui| {
                chat.downloads
                    .group(ui, width, &format!("Soukromé zprávy · {name}"))
            });
        }
    }
    fn unread(&self) -> u32 {
        self.links
            .values()
            .map(|chat| chat.unread)
            .fold(0u32, u32::saturating_add)
    }
    fn requests(&self) -> impl Iterator<Item = Profile> + '_ {
        self.book
            .people
            .iter()
            .filter(|(_, p)| p.relation == Relation::Incoming)
            .map(|(key, _)| *key)
    }
    #[cfg(test)]
    fn count(&self) -> u32 {
        self.unread().saturating_add(self.requests().count() as u32)
    }
    fn editing(&mut self, next: Option<Profile>, keep: bool) {
        if self.editing != next {
            self.images.park();
            self.layouts = Default::default();
        }
        if self.editing != next
            && let Some((peer, chat)) = self
                .editing
                .and_then(|k| self.links.get_mut(&k).map(|c| (k, c)))
        {
            chat.typing.update(&chat.session, Some(peer), false, false);
            if !keep {
                chat.draft.clear();
                chat.opening = None;
                if matches!(chat.attachment, attachments::Attachment::Pending { .. }) {
                    chat.attachment = Default::default();
                }
            }
        }
        self.editing = next;
    }

    fn choose(&mut self, k: Profile) {
        self.recipient_query = None;
        self.chosen = Some(k);
        self.reveal_chosen = true;
        self.removing = None;
        self.stopping = None;
    }
}

impl BitWave {
    // The social page shares the desktop and current room's media session.
    // Keep an independent widget namespace for the list, editor and shortcuts.
    pub(super) fn people_page(&mut self, ui: &mut Ui) {
        let mut r = ui.max_rect();
        if self.remote_media() || self.call.is_some() || self.sharing.is_some() || self.requesting {
            r = self.room_bar(ui, r);
        }
        let mut page = ui.new_child(UiBuilder::new().id_salt("people-page").max_rect(r));
        page.set_clip_rect(r);
        if self.room_dialog_open() {
            page.disable();
        }
        let escape = self.room_shortcuts_enabled(ui.ctx()) && !ui.ctx().wants_keyboard_input();
        let split = r.left() + 60.;
        let nav = r
            .with_max_x(r.left() + rooms::lobby_width(r.width()))
            .with_max_y(r.bottom() - 30.);
        page.painter().rect_filled(r, 0, swatch().bg);
        if swatch().fluent {
            self.room_surface(&page, nav, fluent::Strip::List);
        } else {
            page.painter().rect_filled(nav, 0, swatch().panel);
        }
        self.people_rail(&mut page, r.with_max_x(split));
        if self.social.open {
            self.people_ui(&mut page, r.with_min_x(split), nav.with_min_x(split));
            if escape
                && self.room_shortcuts_enabled(ui.ctx())
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
                && self.social.removing.take().is_none()
                && self.social.stopping.take().is_none()
            {
                if self.social.query.is_empty() {
                    self.people_back();
                } else {
                    self.social.query.clear();
                }
            }
        }
        if !self.social.open {
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn private_unread(&self) -> usize {
        self.social.unread() as usize
    }
    pub(super) fn private_unread_for(&self, key: Profile) -> u32 {
        self.social.links.get(&key).map_or(0, |chat| chat.unread)
    }
    pub(super) fn direct_peer(&self) -> Option<Profile> {
        self.social.call.as_ref().map(|call| call.peer)
    }
    pub(super) fn open_direct_call(&mut self) {
        if let Some(key) = self.direct_peer() {
            self.open_call_contact(key);
        }
    }
    // Answering or declining a call does not imply reading the caller's messages.
    pub(super) fn open_call_contact(&mut self, key: Profile) {
        if self.quick_friends().any(|(id, _)| id == key) {
            self.open_friends(false);
            self.social.choose(key);
        }
    }
    pub(super) fn friend_requests(&self) -> usize {
        self.social.requests().count()
    }

    pub(super) fn first_request(&self) -> Option<Profile> {
        self.social.requests().next()
    }

    pub(super) fn has_request(&self, key: Profile) -> bool {
        self.social
            .book
            .people
            .get(&key)
            .is_some_and(|p| p.relation == Relation::Incoming)
    }

    pub(super) fn open_friend_request(&mut self, peer: Profile) {
        self.open_friends(false);
        if let Some(key) = self
            .has_request(peer)
            .then_some(peer)
            .or_else(|| self.first_request())
        {
            self.social.choose(key);
        }
    }
    pub(super) fn dm_calling(&self) -> bool {
        self.social.call.is_some()
    }

    fn contact_owner(&self) -> Option<Profile> {
        let social = &self.social;
        let owner = social.book.owner?;
        (!self.media_locked()
            && !social.failed
            && self.room_profile().is_none_or(|key| owner == key))
        .then_some(owner)
    }

    pub(super) fn quick_friend_name(&self, key: Profile) -> Option<&str> {
        let owner = self.contact_owner()?;
        let contact = self.social.book.people.get(&key)?;
        (key != owner && contact.relation == Relation::Friend).then_some(contact.name.as_str())
    }

    pub(super) fn quick_friends(&self) -> impl Iterator<Item = (Profile, &str)> {
        let owner = self.contact_owner();
        self.social
            .book
            .people
            .iter()
            .filter_map(move |(&key, contact)| {
                (owner.is_some_and(|id| id != key) && contact.relation == Relation::Friend)
                    .then_some((key, contact.name.as_str()))
            })
    }

    pub(super) fn home_friends(&self) -> impl Iterator<Item = (Profile, &str)> {
        self.quick_friends().filter(|(id, _)| {
            self.social.links.get(id).is_some_and(|chat| {
                chat.connected && matches!(chat.presence, Some((Presence::Online, _)))
            })
        })
    }

    pub(super) fn quick_message(&mut self, key: Profile) {
        if self.quick_friend_name(key).is_some() {
            self.open_friends(true);
            self.social.choose(key);
        }
    }

    // The search overlay itself obscures the conversation. Resolve the
    // selected identity without treating the modal as a read receipt.
    pub(super) fn quick_conversation(&self) -> Option<SearchConversation<'_>> {
        let social = &self.social;
        if !social.open
            || !social.conversations
            || social.recipient_query.is_some()
            || social.stopping.is_some()
            || self.alerts.private
            || self.alerts.hidden
        {
            return None;
        }
        let peer = social.chosen?;
        let contact = self.quick_friend_name(peer)?;
        let name = self
            .room
            .members
            .values()
            .find(|m| m.profile == Some(peer))
            .map_or(contact, |m| m.name.as_str());
        Some(SearchConversation {
            peer,
            name,
            messages: &social.links.get(&peer)?.messages,
        })
    }

    pub(super) fn seek_private_message(
        &mut self,
        peer: Profile,
        cursor: crate::net::archive::Cursor,
    ) {
        if self.quick_conversation().is_some_and(|c| c.peer == peer)
            && let Some(chat) = self.social.links.get_mut(&peer)
        {
            chat.pages.seek_loaded(&chat.messages, cursor);
        }
    }

    pub(super) fn open_people(&mut self) {
        let messages = self.preferences.people_messages.unwrap_or_else(|| {
            self.friend_requests() == 0
                && self.social.links.values().any(|chat| {
                    chat.unread > 0 || !chat.messages.is_empty() || !chat.draft.is_empty()
                })
        });
        self.open_friends(messages);
    }

    pub(super) fn leave_people(&mut self) {
        if !self.social.open {
            return;
        }
        self.social.editing(None, self.preferences.chat.keep_drafts);
        self.social.open = false;
        self.social.query.clear();
        self.social.recipient_query = None;
        self.social.paste = None;
        self.social.removing = None;
        self.social.stopping = None;
        if let Some(session) = &self.session {
            session.video_visible(true);
        }
    }

    pub(super) fn open_friends(&mut self, messages: bool) {
        if self.media_locked() {
            return;
        }
        let entering = !self.social.open;
        if entering {
            self.hub.sidebar.drawer = false;
            self.hub.sidebar.sections_expanded = false;
            self.members_drawer = false;
            self.view.fullscreen = false;
            self.alerts.reading = false;
            self.media.park_chat();
            if let Some(session) = &self.session {
                self.typing.update(session, None, false, false);
                session.video_visible(self.pip_here());
            }
        }
        let social = &mut self.social;
        let changed = social.conversations != messages;
        if changed {
            social.editing(None, self.preferences.chat.keep_drafts);
            std::mem::swap(&mut social.chosen, &mut social.other_chosen);
            social.paste = None;
        }
        social.open = true;
        social.conversations = messages;
        social.query.clear();
        social.recipient_query = None;
        social.reveal_chosen = true;
        social.removing = None;
        social.stopping = None;
        // Restoring a tab must never consume messages that arrived while away.
        if messages
            && (entering || changed)
            && social.chosen.is_some_and(|key| {
                social.links.get(&key).is_none_or(|chat| chat.unread > 0)
                    || !social
                        .book
                        .people
                        .get(&key)
                        .is_some_and(|p| p.relation == Relation::Friend)
            })
        {
            social.chosen = None;
        }
        if self.preferences.people_messages != Some(messages) {
            self.preferences.people_messages = Some(messages);
            self.save_panel_layout();
        }
    }

    fn exposed_conversation(&self) -> Option<Profile> {
        (self.social.open
            && self.social.conversations
            && self.social.recipient_query.is_none()
            && !self.alerts.hidden
            && !self.was_minimized
            && !self.room_dialog_open()
            && self.social.removing.is_none()
            && self.social.stopping.is_none()
            && !self.media_locked())
        .then_some(self.social.chosen)
        .flatten()
    }

    pub(super) fn load_social(&mut self) {
        if !self.social.loaded {
            self.social.loaded = true;
            match Book::load() {
                Ok(book) => {
                    self.social.note = book.note.clone();
                    self.social.book = book;
                }
                Err(e) => {
                    self.social.failed = true;
                    self.social.error = format!("Kontakty se nepodařilo otevřít. {e}");
                }
            }
        }
        self.alerts.quiet = self.social.book.status == Presence::Busy;
    }
    pub(super) fn close_social(&mut self) {
        self.finish_direct(true);
        for chat in self.social.links.values() {
            chat.session.lock_media();
        }
        self.social = Default::default();
        self.typing = Default::default();
    }
    fn room_profile(&self) -> Option<Profile> {
        self.room.members.get(&self.me?)?.profile
    }
    fn room_send_to(&self, peer: Profile, msg: Signal) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| signal(s, Some(peer), msg))
    }
    pub(super) fn refresh_contacts(&mut self) {
        if self.media_locked() {
            return;
        }
        let Some(owner) = self.room_profile() else {
            return;
        };
        if self.social.failed || self.social.book.owner.is_some_and(|p| p != owner) {
            return;
        }
        self.social.book.owner = Some(owner);
        self.typing
            .remote
            .retain(|k, _| self.room.members.values().any(|m| m.profile == Some(*k)));
    }
    pub(super) fn room_signal(&mut self, k: Profile, msg: Signal) {
        if self.media_locked() {
            return;
        }
        let Some(me) = self.room_profile() else {
            return;
        };
        let Some(member) = self.room.members.values().find(|m| m.profile == Some(k)) else {
            return;
        };
        if me == k || !msg.valid() {
            return;
        }
        if let Signal::Typing(active) = msg {
            self.typing.receive(k, active);
            return;
        }
        if self.social.failed || self.social.book.owner != Some(me) {
            return;
        }
        let existing = self.social.book.people.get(&k).cloned();
        match msg {
            Signal::Offer(secret) if secret != [0; 24] => {
                if let Some(entry) = existing {
                    if entry.relation == Relation::Friend && entry.secret == secret {
                        self.room_send_to(k, Signal::Accept(secret));
                    } else if entry.relation == Relation::Sent && me > k {
                        // Crossed requests converge on the lower profile's random token.
                        if self.social.store(|b| {
                            let c = b.people.get_mut(&k).unwrap();
                            c.relation = Relation::Friend;
                            c.secret = secret;
                        }) {
                            self.room_send_to(k, Signal::Accept(secret));
                        }
                    }
                    return;
                }
                if self
                    .social
                    .book
                    .people
                    .values()
                    .filter(|e| e.relation == Relation::Incoming)
                    .count()
                    >= 64
                {
                    return;
                }
                let name = member.name.clone();
                if self.social.store(|b| {
                    b.people.insert(
                        k,
                        Contact {
                            name,
                            secret,
                            relation: Relation::Incoming,
                        },
                    );
                }) {
                    self.alerts.friend_request_notice(k);
                }
            }
            Signal::Cancel(secret)
                if existing
                    .as_ref()
                    .is_some_and(|e| e.secret == secret && e.relation == Relation::Incoming) =>
            {
                self.social.store(|b| {
                    b.people.remove(&k);
                });
            }
            Signal::Accept(secret) | Signal::Decline(secret)
                if existing
                    .as_ref()
                    .is_some_and(|e| e.secret == secret && e.relation == Relation::Sent) =>
            {
                self.social.store(|b| {
                    if matches!(msg, Signal::Accept(_)) {
                        b.people.get_mut(&k).unwrap().relation = Relation::Friend;
                    } else {
                        b.people.remove(&k);
                    }
                });
            }
            _ => {}
        }
    }
    pub(super) fn room_typing(&mut self, response: &Response) {
        if let Some(session) = &self.session {
            self.typing.update(
                session,
                None,
                self.social.book.status != Presence::Invisible
                    && !self.social.open
                    && composer::has_text(&self.draft)
                    && response.has_focus(),
                response.changed(),
            );
        }
    }
    pub(super) fn typing_line(&mut self, ui: &Ui, footer: Rect, draft: &Response) {
        self.typing.prune();
        let names = self
            .room
            .members
            .values()
            .filter(|m| {
                m.profile
                    .is_some_and(|key| self.typing.remote.contains_key(&key))
            })
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>();
        let label = match names.as_slice() {
            [] => {
                self.preferences
                    .chat
                    .paint_hint(ui, footer, draft, &self.draft);
                return;
            }
            [name] => format!("{name} píše…"),
            [a, b] => format!("{a} a {b} píšou…"),
            _ => format!("Píše více lidí ({})…", names.len()),
        };
        fit_text(
            ui.painter(),
            footer.shrink2(vec2(10., 0.)),
            &label,
            12.,
            swatch().accent,
        );
    }

    fn ensure_links(&mut self) {
        let Some(owner) = self.social.book.owner else {
            return;
        };
        for (&peer, entry) in &self.social.book.people {
            if entry.relation != Relation::Friend {
                continue;
            }
            if self.social.links.get(&peer).is_some_and(|c| {
                c.failure
                    .is_none_or(|t| t.elapsed() < Duration::from_secs(30))
            }) {
                continue;
            }
            let session =
                self.social
                    .connections
                    .start(owner, peer, entry.secret, self.nodes.fallback());
            let old = self.social.links.remove(&peer);
            let mut chat = Chat {
                session,
                connected: false,
                presence: None,
                announced: None,
                typing: Default::default(),
                pages: Default::default(),
                messages: Default::default(),
                delivery: Default::default(),
                names: Default::default(),
                portraits: Default::default(),
                draft: String::new(),
                attachment: Default::default(),
                opening: None,
                downloads: Default::default(),
                downloads_bound: false,
                unread: 0,
                failure: None,
                problem: String::new(),
            };
            if let Some(mut old) = old {
                chat.draft = old.draft;
                chat.attachment = old.attachment;
                chat.opening = old.opening;
                old.downloads.interrupt();
                chat.downloads = old.downloads;
                chat.unread = old.unread;
                chat.messages = old.messages;
                chat.names = old.names;
                chat.delivery = old.delivery;
                chat.delivery.close();
                chat.pages = old.pages;
                chat.pages.reconnected();
            }
            self.social.links.insert(peer, chat);
        }
    }

    pub(super) fn receipt_policy(&self, public: bool) -> delivery::Privacy {
        self.preferences
            .chat
            .receipts
            .effective(public, self.social.book.status == Presence::Invisible)
    }
    pub(super) fn poll_social(&mut self, ctx: &Context) {
        let policy = self.receipt_policy(false);
        self.poll_social_notice();
        if self.media_locked() {
            return;
        }
        self.update_auto_away(ctx, self.endpoint.idle_seconds());
        if self
            .social
            .retry
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(15))
        {
            self.social.retry = Some(Instant::now());
            for (&peer, entry) in &self.social.book.people {
                if entry.relation == Relation::Sent {
                    self.send_to_contact(peer, Signal::Offer(entry.secret));
                }
            }
        }
        self.ensure_links();
        let presence = self.social.presence();
        let mut controls = vec![];
        let focused_peer = self.exposed_conversation().filter(|_| self.alerts.focused);
        for (&peer, chat) in &mut self.social.links {
            if chat.failure.is_some() {
                continue;
            }
            chat.poll_attachment(ctx);
            let mut notify = false;
            for _ in 0..96 {
                use std::sync::mpsc::TryRecvError;
                let output = match chat.session.rx.try_recv() {
                    Ok(out) => out,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        Output::Failed("Spojení bylo přerušeno.".into())
                    }
                };
                match output {
                    Output::Report(Event::State(r)) => {
                        if self.social.call.as_ref().is_some_and(|c| c.peer == peer)
                            && let Some(audio) = &self.social.audio
                        {
                            audio.retain(|id| r.members.get(&id).is_some_and(|member| member.mic));
                        }
                        let connected = r.members.values().any(|m| m.profile == Some(peer));
                        if chat.connected != connected {
                            chat.presence = None;
                            chat.announced = None;
                            chat.typing = Default::default();
                            chat.connected = connected;
                            if !connected {
                                controls.push((peer, None));
                            }
                        }
                    }
                    Output::Social(k, signal) if peer == k && chat.connected => match signal {
                        Signal::Presence(p, note) => {
                            if p == Presence::Invisible {
                                chat.typing.remote.clear();
                            }
                            chat.presence = Some((p, note));
                        }
                        Signal::Typing(active)
                            if !matches!(chat.presence, Some((Presence::Invisible, _))) =>
                        {
                            chat.typing.receive(peer, active)
                        }
                        other => controls.push((peer, Some(other))),
                    },
                    Output::Evicted(ids) => {
                        for post in &mut chat.messages {
                            if ids.contains(&post.details.id) && post.image.take().is_some() {
                                post.details.missing_image = true;
                            }
                        }
                        if self.social.chosen == Some(peer) {
                            self.social.images = Default::default();
                            self.social.layouts = Default::default();
                        }
                    }
                    Output::Post(post)
                        if post.key == peer || Some(post.key) == self.social.book.owner =>
                    {
                        if post.mine && !post.historical {
                            chat.delivery.sending = None;
                        }
                        chat.delivery.arrived(&post, policy);
                        chat.downloads.changed(&post);
                        let focused = focused_peer == Some(peer);
                        if chat.pages.receive(&mut chat.messages, post, peer, focused) {
                            chat.unread = chat.unread.saturating_add(1);
                            notify = true;
                        }
                    }
                    Output::Page(page) => {
                        chat.pages
                            .apply(&mut chat.messages, page, self.social.book.owner, peer)
                    }
                    Output::Receipt(event) => chat.delivery.event(event),
                    Output::Names(names) => chat.names = names,
                    Output::Ledger(status) => {
                        chat.pages.records = status.records;
                        // A replacement session must identify its own private
                        // archive before restarting any old transfer.
                        chat.downloads_bound = Some(status.own) == self.social.book.owner;
                        if chat.downloads_bound {
                            chat.downloads
                                .bind(status.room, status.own, status.persistent);
                        }
                    }
                    Output::ChatError(error) => {
                        crate::app::Category::Chat.error("Operace soukromého chatu selhala");
                        chat.delivery.sending = None;
                        chat.problem = error
                    }
                    Output::Failed(error) => {
                        chat.downloads.interrupt();
                        chat.connected = false;
                        chat.presence = None;
                        chat.problem = error;
                        chat.failure = Some(Instant::now());
                        controls.push((peer, None));
                        break;
                    }
                    _ => {}
                }
            }
            if notify {
                self.alerts.direct_notice(peer, false);
            }
            chat.delivery
                .pump(ctx, &chat.session, policy, |k| chat.connected && k == peer);
            if chat.downloads_bound && chat.failure.is_none() {
                chat.downloads.tick(&chat.session, ctx, chat.connected);
            }
            if chat.connected
                && chat
                    .announced
                    .is_none_or(|at| at.elapsed() > Duration::from_secs(25))
                && signal(&chat.session, Some(peer), presence.clone())
            {
                chat.announced = Some(Instant::now());
            }
        }
        for (k, msg) in controls {
            self.direct_signal(k, msg);
        }
        self.tick_direct();
        if !self.social.links.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(if self.social.call.is_some() {
                40
            } else {
                230
            }));
        }
    }
}
