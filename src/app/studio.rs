//! Drafts belong to the editor. Only the mesh may replace the displayed board.
use super::*;
use crate::net::custom::{Style,moderation as md};
use crate::{
    audio::Soundscape,
    net::{archive::Hash, custom::*},
};
use settings_ui::{card, heading, hint, inline_switch, slider, switch};
use std::sync::Arc;
mod art;
mod clips;
pub(super) use art::Cache;

const SAMPLES: [&str; 8] = [
    "Vstup",
    "Zpráva",
    "Připojení",
    "Poslech",
    "Odchod",
    "Sdílení",
    "Mikrofon",
    "Konec",
];
fn sample(i: u8) -> alerts::Cue {
    use alerts::Cue::*;
    [Join, Message, Connect, ListenOn, Leave, Share, MicOn, Stop][i as usize]
}
fn input(ui: &mut Ui, label: &str, v: &mut String, n: usize, lines: usize) {
    ui.label(label);
    ui.add(if lines == 1 {
        TextBox::new(v, n)
    } else {
        TextBox::multiline(v, n, lines)
    });
}
fn color(rgb: [u8; 3]) -> Color32 {
    let c = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    if c.r().max(c.g()).max(c.b()) < 150 {
        c.lerp_to_gamma(Color32::WHITE, 0.5)
    } else {
        c
    }
}
fn role_text(ui: &Ui, role: &Role, r: Rect, motion: bool) {
    let mut c = color(role.color);
    if let Some(other) = role.gradient {
        let f = if motion && motion::visible(ui, r) {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            ui.input(|i| 0.5 + 0.5 * (i.time * 2.).sin() as f32)
        } else {
            0.5
        };
        c = c.lerp_to_gamma(color(other), f);
        for i in 0..24 {
            let x = r.left() + r.width() * i as f32 / 24.;
            ui.painter().rect_filled(
                rect(x, r.bottom() - 1., r.width() / 24. + 0.5, 1.),
                0,
                color(role.color).lerp_to_gamma(color(other), i as f32 / 23.),
            );
        }
    }
    fit_text(
        ui.painter(),
        r,
        &format!("{} {}", role.icon, role.name),
        14.,
        c,
    );
}

#[derive(Default)]
pub(super) struct Studio {
    source: Arc<Board>,
    draft: Option<Value>,
    loader: art::Loader,
    selected: usize,
    pending: Option<Instant>,
    pub(super) preview_only: bool,
    pub migrate: bool,
    pub done: bool,
}
fn empty(k: Slot) -> Value {
    match k {
        Slot::Capacity => Value::Capacity(Default::default()),
        Slot::Policy => Value::Policy(Default::default()),
        Slot::Style => Value::Style(Default::default()),
        Slot::Welcome => Value::Welcome(Default::default()),
        Slot::Wall => Value::Wall(Default::default()),
        Slot::Pack => Value::Pack(Default::default()),
        Slot::Profile(_) => Value::Profile(Default::default()),
    }
}
fn validation_hint(value: &Value) -> &'static str {
    match value {
        Value::Style(s) if s.tag.len() > 4 || !s.tag.bytes().all(|c| c.is_ascii_alphanumeric()) => {
            "Značka může mít až 4 znaky. Použij jen A–Z, a–z nebo 0–9 bez mezer."
        }
        Value::Style(s) if !s.title.is_empty() && !crate::net::valid_title(&s.title) => {
            "Název v záhlaví může mít až 24 znaků. Odstraň mezery na okrajích a řídicí znaky."
        }
        Value::Style(_) => "Zkontroluj ikonu, banner a nastavení motivu místnosti.",
        Value::Capacity(_) => "Zvol platný počet členů.",
        Value::Policy(p) | Value::Managed(p,_) if p.members.len() > 128 => {
            "Vlastní roli můžeš přiřadit nejvýše 128 členům. U ostatních zvol výchozí roli."
        }
        Value::Policy(_) | Value::Managed(_,_) => {
            "Každá role potřebuje jedinečný název o 1 až 24 znacích bez mezer na okrajích. Názvy Zakladatel a Vlastník jsou vyhrazené."
        }
        Value::Welcome(_) => "Odstraň řídicí znaky z uvítací karty a zkontroluj pozadí pozvánky.",
        Value::Wall(_) => "Pozadí chatu se nepodařilo načíst. Vyber jiný obrázek.",
        Value::Pack(_) => {
            "Emoji a zvuky potřebují názvy o 1 až 24 znacích bez mezer na okrajích. Vlastní zvuky mohou mít dohromady nejvýše 1 s."
        }
        Value::Profile(_) => "Odstraň řídicí znaky z pole „O mně“ a zkontroluj profilový banner.",
    }
}
impl Studio {
    pub(super) fn select(&mut self, board: &Arc<Board>, k: Slot) {
        *self = Self {
            source: board.clone(),
            draft: Some(board.get(k).cloned().unwrap_or_else(|| empty(k))),
            ..Default::default()
        };
    }
    pub fn clear(&mut self) {
        *self = Default::default()
    }
    pub(super) fn active(&self, me: Hash) -> Option<Slot> {
        self.draft.as_ref().map(|v| v.slot(me))
    }
    pub(super) fn waiting(&self) -> bool {
        self.pending.is_some() || self.loader.busy()
    }
    pub(super) fn busy(&self, me: Hash) -> bool {
        self.pending.is_some() || self.loader.busy() || self.changed(me)
    }
    fn changed(&self, me: Hash) -> bool {
        self.draft.as_ref().is_some_and(|v| {
            let k = v.slot(me);
            if let Some(old) = self.source.get(k) {
                v != old
            } else {
                *v != empty(k)
            }
        })
    }
}
impl BitWave {
    pub(super) fn my_room_key(&self) -> Option<Hash> {
        self.room.members.get(&self.me?)?.profile
    }
    pub(super) fn accept_board(&mut self, board: Arc<Board>) {
        let first = self.media.board.get(Slot::Welcome).is_none();
        if first && !self.media.greeted && board.get(Slot::Welcome).is_some() {
            self.media.greeted = true;
            if !self.local.ignore_style
                && let Some(Value::Welcome(w)) = board.get(Slot::Welcome)
                && (!w.greeting.is_empty() || !w.rules.is_empty())
            {
                self.media.welcome_pending = true;
            }
        }
        let editor = &mut self.preferences.editor;
        if !self.hub.background
            && editor.studio.pending.is_some()
            && editor.studio.source.scope == board.scope
            && let Some(v) = editor.studio.draft.as_ref()
            && let Some(me) = self.me.and_then(|id| self.room.members.get(&id)?.profile)
            && board.get(v.slot(me)) == Some(v)
        {
            editor.studio.select(&board, v.slot(me));
            editor.studio.done = true;
            editor.error = None;
        }
        if board.active(crate::net::archive::now()).any(|o|
            matches!(o.action,md::Action::Hide(id) if !self.media.board.hidden(o.target,id))){
            // Old asynchronous searches and file scans must not repopulate hidden rows.
            self.media.search=Default::default();
            self.media.pause_visuals();
        }
        self.media.board = board;
        self.filter_hidden();
        if self.call.is_some() && self.my_room_key().is_some_and(|k|self.media.board.blocked(k,md::MUTE|md::DROP_CALL)){
            self.sync_call();
        }
    }
    pub(super) fn board_failed(&mut self, err: &str) {
        let editor = &mut self.preferences.editor;
        if !self.hub.background
            && editor.studio.pending.is_some()
            && editor.studio.source.scope == self.media.board.scope
        {
            editor.studio.pending = None;
            editor.error = Some(err.into());
        }
    }
    pub(super) fn studio_actions(&mut self, ui: &mut Ui) {
        let Some(me) = self.my_room_key() else { return };
        let profile = self.preferences.editor.studio.active(me) == Some(Slot::Profile(me));
        let badge_change = profile && self.badge_dirty();
        let badge_valid = !badge_change
            || (!self.find.rooms.portrait.busy()
                && self.me.is_some_and(|id| {
                    self.room
                        .checked_name(id, &self.find.rooms.nickname)
                        .is_ok()
                }));
        let editor = &mut self.preferences.editor;
        let s = &mut editor.studio;
        if s.pending
            .is_some_and(|t| t.elapsed() > Duration::from_secs(8))
        {
            s.pending = None;
            editor.error = Some("Chybí potvrzení uložení. Zkontroluj připojení.".into());
        }
        let Some(v) = &s.draft else { return };
        let k = v.slot(me);
        let editable = s.pending.is_none() && !s.loader.busy();
        let save = editable
            && self.media.board.allows(me, k)
            && (s.changed(me) || badge_change)
            && badge_valid
            && v.valid()
            && self.media.board.id(k) == s.source.id(k)
            && self.media.board.id(Slot::Policy) == s.source.id(Slot::Policy);
        if ui
            .add_enabled(
                save,
                settings_ui::primary("Zveřejnit").min_size(vec2(112., TEXT_BOX_HEIGHT)),
            )
            .clicked()
        {
            let change = s.changed(me).then(|| s.source.edit(me, v.clone()));
            if badge_change && let Err(e) = self.commit_public_profile() {
                self.preferences.editor.error = Some(e.to_string());
                return;
            }
            let Some(change) = change else {
                self.close_tabs();
                return;
            };
            let editor = &mut self.preferences.editor;
            let s = &mut editor.studio;
            if self.session.as_ref().is_some_and(|session| {
                session
                    .tx
                    .try_send(Input::Settings(Box::new(change)))
                    .is_ok()
            }) {
                s.pending = Some(Instant::now());
                editor.error = None;
                s.done = false;
            } else {
                editor.error = Some(
                    if badge_change {
                        "Jméno nebo obrázek byly odeslány. Zbytek profilu se nepodařilo odeslat."
                    } else {
                        "Změnu se nepodařilo odeslat."
                    }
                    .into(),
                );
            }
            return;
        }
        if ui
            .add_enabled(
                editable && (s.changed(me) || badge_change),
                controls::secondary("Zahodit změny"),
            )
            .clicked()
        {
            self.request_room_action(room_settings::Action::Reset);
        }
    }
    pub(super) fn studio_options(&mut self, ui: &mut Ui) {
        let Some(me) = self.my_room_key() else {
            ui.label("Čekám na ověření identity…");
            return;
        };
        let board = self.media.board.clone();
        let b = &board;
        let mut s = std::mem::take(&mut self.preferences.editor.studio);
        if s.draft.is_none() || s.source.scope != b.scope {
            s.select(
                b,
                if b.owner().is_some() {
                    Slot::Style
                } else {
                    Slot::Profile(me)
                },
            );
        }
        let k = s.draft.as_ref().unwrap().slot(me);
        // Follow incoming changes while viewing. Never overwrite a local draft.
        if !Arc::ptr_eq(&s.source, b) && !s.busy(me) {
            if b.id(k) != s.source.id(k) || b.id(Slot::Policy) != s.source.id(Slot::Policy) {
                s.select(b, k);
            } else {
                s.source = b.clone();
            }
        }
        if matches!(k, Slot::Profile(_)) {
            self.find.rooms.portrait.poll(ui.ctx());
        }
        let locked = s.pending.is_some() || s.loader.busy();
        let modified = s.changed(me);
        let badge_dirty = self.badge_dirty();
        if b.owner().is_none() {
            card(ui, |ui| {
                heading(ui, "Správa vyžaduje ověřeného vlastníka");
                hint(
                    ui,
                    "Starší místnost nemá důkaz zakladatele nebo se ještě synchronizuje. Nová místnost dostane vlastní pozvánku. Tato místnost i její historie zůstanou beze změny.",
                );
                let processing = locked || self.find.rooms.portrait.busy();
                if processing {
                    hint(
                        ui,
                        "S přípravou nové místnosti počkej na dokončení zpracování.",
                    );
                } else if modified || badge_dirty {
                    hint(ui, "Nejdřív zveřejni nebo zahoď rozepsané změny profilu.");
                }
                if ui
                    .add_enabled(
                        !modified && !badge_dirty && !processing,
                        controls::secondary("Připravit novou spravovanou místnost…"),
                    )
                    .clicked()
                {
                    s.migrate = true;
                }
            });
        }
        let outdated = b.id(k) != s.source.id(k) || b.id(Slot::Policy) != s.source.id(Slot::Policy);
        let can = b.allows(me, k);
        let v = s.draft.as_mut().unwrap();
        if s.pending.is_some() {
            ui.label("Čekám na ověření podpisu a uložení…");
        } else if outdated {
            ui.colored_label(
                ROSE,
                "Nastavení se mezitím změnilo. Zkopíruj si rozepsaný text a zvol „Zahodit změny“.",
            );
        } else if !v.valid() {
            ui.colored_label(ROSE, validation_hint(v));
        } else if modified || (matches!(k, Slot::Profile(_)) && badge_dirty) {
            hint(ui, "Změny uvidí ostatní až po zveřejnění.");
        } else if s.done {
            ui.colored_label(
                swatch().accent,
                "Uloženo · změny jsou připravené pro ostatní členy.",
            );
        } else if !can {
            hint(
                ui,
                "Jen pro čtení · změny spravuje vlastník nebo pověřená role.",
            );
        } else {
            hint(
                ui,
                "Členové místnosti uvidí zveřejněné změny a mohou si ponechat kopii.",
            );
        }
        if !s.loader.error.is_empty() {
            ui.colored_label(ROSE, &s.loader.error);
        }
        let single = ui.available_width() < 665.;
        if single {
            ui.horizontal(|ui| {
                if tab_button(ui, 133., "Upravit", !s.preview_only).clicked() {
                    s.preview_only = false;
                }
                if tab_button(ui, 148., "Živý náhled", s.preview_only).clicked() {
                    s.preview_only = true;
                }
            });
        }
        if let Value::Policy(policy) = &*v
            && modified
        {
            let original = match b.get(Slot::Policy) {
                Some(Value::Policy(p)) => p.clone(),
                _ => Policy::default(),
            };
            super::moderation::impact(ui,b);
            let mut changes = Vec::new();
            for (i, role) in policy.roles.iter().enumerate() {
                let old = original.roles.get(i).map_or(0, |r| r.rights);
                for (flag, label) in [
                    (DESIGN, "vzhled"),
                    (WELCOME, "uvítání"),
                    (PACK, "emoji a zvuky"),
                    (SHARE, "sdílení"), (md::NO_CHAT,"zakázat chat"),(md::NO_MIC,"zakázat mikrofon"),
                ].into_iter().chain(md::FLAGS.iter().copied()) {
                    if (old ^ role.rights) & flag != 0 {
                        changes.push(format!(
                            "{} {} {label}",
                            role.name,
                            if role.rights & flag != 0 { "+" } else { "−" }
                        ));
                    }
                }
            }
            for role in original.roles.iter().skip(policy.roles.len()) {
                changes.push(format!("− role {}", role.name));
            }
            if original.default != policy.default {
                changes.push("Změna výchozí role".into());
            }
            if original.members != policy.members {
                changes.push("Změna přiřazení členů".into());
            }
            if !changes.is_empty() {
                ui.label(format!("Po zveřejnění · {}", changes.join("  ·  ")));
            }
        }
        let height = (ui.clip_rect().bottom() - ui.cursor().top() - 6.).max(146.);
        let mut audition = None;
        ui.columns(if single{1}else{2}, |cols| {
            if !single||!s.preview_only{
            ScrollArea::vertical()
                .id_salt(("editor", k))
                .auto_shrink([false, true])
                .max_height(height)
                .show(&mut cols[0], |form| {
                    form.set_width((form.available_width() - 10.).max(200.));
                    form.add_enabled_ui(can && s.pending.is_none(), |ui| {
                        card(ui, |ui| {
                            if matches!(k,Slot::Profile(_)){
                                heading(ui,"Moje jméno a avatar");
                                hint(ui,"Členové uvidí nové jméno a avatar i u dřívějších zpráv. Změny profilu se odesílají jednotlivě.");
                                self.badge_settings(ui);
                                ui.separator();
                            }
                            edit_card(
                                ui,
                                v,
                                &mut s.loader,
                                &mut s.selected,
                                &self.room,
                                &b,
                                &self.media.art,
                            );

                        });
                    });
                });
            }
            if !single||s.preview_only{
            ScrollArea::vertical()
                .id_salt(("preview", k))
                .auto_shrink([false, true])
                .max_height(height)
                .show(&mut cols[usize::from(!single)], |right| {
                    right.set_width((right.available_width() - 10.).max(200.));
                    card(right, |ui| {
                        if !single{heading(ui, "Živý náhled");}
                        if matches!(k,Slot::Profile(_)){
                            let (area,_)=ui.allocate_exact_size(Vec2::splat(62.),Sense::hover());
                            let editor=&self.find.rooms.portrait;
                            if let Some(texture)=&editor.preview{portraits::paint(ui,area.center(),56.,texture);}
                            else if editor.change.is_some()||!self.media.portraits.draw(ui,area.center(),56.,self.media.names.avatar(&me)){
                                avatar(ui.painter(),area.center(),&self.find.rooms.nickname,self.me.unwrap_or_default());
                            }
                        }
                        if k==Slot::Style {hint(ui,&format!("V seznamu · {}",self.find.title));
                            if let Some(title)=crate::net::public_title(&self.ticket){hint(ui,&format!("Veřejný katalog · {title}"));}
                            hint(ui,"Záhlaví");
                        }
                        preview(
                            ui,
                            &self.media.art,
                            v,
                            b,
                            if matches!(k,Slot::Profile(_)){self.find.rooms.nickname.as_str()}else{&self.name},
                            self.preferences.appearance,
                            self.effects.moving,
                        );
                    });
                    if let Value::Pack(pack) = v {
                        for (title, data) in &pack.clips {
                            if right
                                .add_enabled(
                                    !self.local.quiet_pack,
                                    controls::secondary(format!("Přehrát · {title}")),
                                )
                                .clicked()
                            {
                                audition = Some(clips::playback(data));
                            }
                        }
                    }
                });}
        });
        if let Some(pcm) = audition {
            self.alerts.play_clip(&pcm);
        }
        self.preferences.editor.studio = s;
    }
}
fn edit_card(
    ui: &mut Ui,
    v: &mut Value,
    loader: &mut art::Loader,
    selected: &mut usize,
    room: &Room,
    board: &Board,
    cache: &Cache,
) {
    match v {
        Value::Style(style) => style_editor(ui, style, loader),
        Value::Welcome(w) => {
            heading(ui, "Uvítací karta");
            hint(
                ui,
                "Noví členové uvidí kartu po ověření vstupu. Kód pozvánky neobsahuje soukromá data.",
            );
            input(ui, "Popis", &mut w.description, 180, 2);
            input(ui, "Uvítání", &mut w.greeting, 280, 2);
            input(ui, "Pravidla", &mut w.rules, 1200, 4);
            loader.picker(ui, &mut w.image, "Pozadí pozvánky…", true);
        }
        Value::Wall(w) => {
            heading(ui, "Pozadí konverzace");
            loader.picker(ui, w, "Vybrat pozadí…", true);
            hint(
                ui,
                "Obrázek překrývá jemný tmavý filtr pro čitelnost textu.",
            );
        }
        Value::Capacity(n) => {
            heading(ui, "Kapacita místnosti");
            settings_ui::slider_row(
                ui,
                "Max. členů",
                Slider::new(&mut n.0, 2..=crate::room::CAPACITY),
            );
            ui.label(format!("Připojeno včetně tebe: {}", room.members.len()));
            hint(
                ui,
                "Snížení kapacity nikoho neodpojí. Další člen se může připojit, až se uvolní místo.",
            );
        }
        Value::Policy(p) | Value::Managed(p,_) => roles(ui, p, selected, room, board),
        Value::Profile(profile) => {
            heading(ui, "Profil v této místnosti");
            input(ui, "O mně", &mut profile.about, 240, 4);
            loader.picker(ui, &mut profile.banner, "Profilový banner…", true);
            rgb_choice(ui, "Vlastní barva", &mut profile.color);
            switch(ui, &mut profile.shimmer, "Pulzující zvýraznění");
            let mut tone = profile.chime.map_or(0, |x| x + 1);
            picker(
                ui,
                "Zvuk vstupu",
                &mut tone,
                &["Výchozí", "Vstup", "Zpráva", "Připojení", "Poslech"],
            );
            profile.chime = tone.checked_sub(1);
        }
        Value::Pack(pack) => pack_ui(ui, pack, loader, cache),
    }
}
fn choice_row(ui: &mut Ui, label: &str, selected: &str, menu: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 112.).max(96.);
        let title = ui.label(label);
        ui.add_space((ui.available_width() - width).max(0.));
        settings_ui::combo(label)
            .width(ui.available_width())
            .selected_text(selected)
            .show_ui(ui, menu)
            .response
            .labelled_by(title.id);
    });
}
fn picker(ui: &mut Ui, label: &str, v: &mut u8, names: &[&str]) {
    choice_row(ui, label, names[*v as usize], |ui| {
        for (i, s) in names.iter().enumerate() {
            ui.selectable_value(v, i as u8, *s);
        }
    });
}
fn rgb_choice(ui: &mut Ui, label: &str, v: &mut Option<[u8; 3]>) {
    ui.horizontal_wrapped(|ui| {
        let mut yes = v.is_some();
        if inline_switch(ui, &mut yes, label).changed() {
            *v = yes.then_some([110, 225, 199]);
        }
        if let Some(color) = v {
            ui.color_edit_button_srgb(color).on_hover_text(label);
        }
    });
}
fn style_editor(ui: &mut Ui, s: &mut Style, l: &mut art::Loader) {
    heading(ui, "Identita místnosti");
    input(ui, "Název v záhlaví", &mut s.title, 24, 1);
    input(
        ui,
        "Značka · až 4 písmena A–Z nebo číslice",
        &mut s.tag,
        4,
        1,
    );
    hint(ui, "Název v seznamu a veřejném katalogu zůstává stejný.");
    l.picker(ui, &mut s.icon, "Ikona místnosti…", false);
    l.picker(ui, &mut s.banner, "Banner…", true);
    ui.separator();
    heading(ui, "Motiv a atmosféra");
    let mut scheme = s.scheme.map_or(0, |n| n + 1);
    picker(
        ui,
        "Motiv",
        &mut scheme,
        &[
            "Osobní",
            "Fluent Dark",
            "Emerald",
            "Ocean",
            "Midnight",
            "Graphite",
            "OLED",
        ],
    );
    s.scheme = scheme.checked_sub(1);
    rgb_choice(ui, "Vlastní barva motivu", &mut s.tint);
    use crate::net::history::ambience::{Accent, Pattern, Theme};
    macro_rules! opt {($label:literal,$field:ident,$($v:path=>$name:literal),*)=>{
        choice_row(ui,$label,match s.$field{None=>"Osobní",$(Some($v)=>$name,)*},|ui|{
            ui.selectable_value(&mut s.$field,None,"Osobní");
            $(ui.selectable_value(&mut s.$field,Some($v),$name);)*
        });
    }}
    opt!("Chat",theme,Theme::Midnight=>"Dle motivu",Theme::Plum=>"Švestka",Theme::Graphite=>"Grafit",Theme::Ocean=>"Oceán");
    opt!("Zvýraznění",accent,Accent::Mint=>"Dle motivu",Accent::Amber=>"Jantar",Accent::Blue=>"Modrá",Accent::Rose=>"Růže");
    opt!("Vzor",pattern,Pattern::Plain=>"Čisté",Pattern::Lines=>"Linky",Pattern::Dots=>"Tečky",Pattern::Lattice=>"Mřížka");
    for (name, value, max) in [
        ("Acrylic", &mut s.acrylic, 100),
        ("Jas záře", &mut s.glow, 100),
        ("Rychlost záře", &mut s.speed, 200),
    ] {
        let mut enabled = value.is_some();
        let control = switch(ui, &mut enabled, name);
        if control.changed() {
            *value = enabled.then_some(80);
        }
        if let Some(n) = value {
            ui.add(slider(Slider::new(n, 0..=max).suffix(" %")))
                .labelled_by(control.id);
        }
    }
    let mut track = s.ambience.map_or(0, |x| x + 1);
    picker(
        ui,
        "Zvuk",
        &mut track,
        &[
            "Osobní", "Drift", "Déšť", "Příboj", "Oheň", "Les", "Orbit", "Potok", "Neon",
        ],
    );
    s.ambience = track.checked_sub(1);
    hint(
        ui,
        "Zvuk nezapíná přehrávání u členů, kteří ho mají vypnuté.",
    );
}

fn roles(ui: &mut Ui, p: &mut Policy, i: &mut usize, room: &Room, board: &Board) {
    let owner = board.owner();
    ui.spacing_mut().item_spacing.y = 5.;
    heading(ui, "Role a oprávnění");
    hint(
        ui,
        "Pouze vlastník může měnit role. Členové se přiřazují podle ověřené identity.",
    );
    *i = (*i).min(p.roles.len() - 1);
    ui.horizontal_wrapped(|ui| {
        for (n, r) in p.roles.iter().enumerate() {
            settings_ui::choose(ui, i, n, r.name.as_str());
        }
        if p.roles.len() < 12 && ui.action_button("+ Role").clicked() {
            *i = p.roles.len();
            p.roles
                .push(Role::new("Nová role", "✦", [117, 197, 245], 0));
        }
    });
    let r = &mut p.roles[*i];
    input(ui, "Název", &mut r.name, 24, 1);
    ui.horizontal(|ui| {
        ui.label("Symbol");
        ui.add(TextBox::new(&mut r.icon, 3).width(68.));
        ui.label("Barva");
        ui.color_edit_button_srgb(&mut r.color);
    });
    rgb_choice(ui, "Přechod", &mut r.gradient);
    ui.add_space(3.);
    heading(ui, "Oprávnění role");
    let rights = [
        (DESIGN, "Upravit vzhled a pozadí"),
        (WELCOME, "Spravovat uvítání a pravidla"),
        (PACK, "Spravovat samolepky a zvuky"),
        (SHARE, "Sdílet obrazovku"),
        (md::NO_CHAT,"Zakázat členům role psaní"),
        (md::NO_MIC,"Zakázat členům role mikrofon"),
    ];
    for (flag, name) in rights {
        let mut yes = r.rights & flag != 0;
        if switch(ui, &mut yes, name).changed() {
            if yes {
                r.rights |= flag;
            } else {
                r.rights &= !flag;
            }
        }
    }
    if *i as u8 != p.default {
        ui.collapsing("Moderování a důvěra",|ui|{
            hint(ui,"Člen může zasáhnout jen proti nižší roli. Pořadí rolí určuje jejich sílu.");
            for &(flag,label) in md::FLAGS{
                if (flag == md::RECOMMEND && !board.guarded) || (flag == md::PERMANENT && board.guarded) { continue; }
                let mut yes=r.rights&flag!=0;
                if switch(ui,&mut yes,label).changed(){r.rights^=flag;}
            }
        });
    }
    if r.rights&md::PRIVILEGES==0 {
        settings_ui::choose(ui, &mut p.default, *i as u8, "Výchozí pro nové členy");
    }else{
        hint(ui,"Role s moderátorskými právy nemůže být výchozí.");
    }
    if p.roles[p.default as usize].rights & (DESIGN | WELCOME | PACK) != 0 {
        ui.colored_label(ROSE, "Výchozí role dává správu i novým členům.");
    }
    ui.horizontal(|ui| {
        for (label, to) in [
            ("Výš", i.checked_sub(1)),
            ("Níže", (*i + 1 < p.roles.len()).then_some(*i + 1)),
        ] {
            if ui
                .add_enabled(to.is_some(), controls::secondary(label))
                .clicked()
                && let Some(n) = to
            {
                p.roles.swap(*i, n);
                for v in p
                    .members
                    .values_mut()
                    .chain(std::iter::once(&mut p.default))
                {
                    if *v == n as u8 {
                        *v = *i as u8;
                    } else if *v == *i as u8 {
                        *v = n as u8;
                    }
                }
                *i = n;
            }
        }
        if ui
            .add_enabled(*i != p.default as usize, controls::secondary("Odebrat"))
            .clicked()
        {
            p.roles.remove(*i);
            p.members.retain(|_, v| *v != *i as u8);
            for v in p
                .members
                .values_mut()
                .chain(std::iter::once(&mut p.default))
            {
                if *v > *i as u8 {
                    *v -= 1;
                }
            }
            *i = 0;
        }
    });
    ui.separator();
    heading(ui, "Přiřazení");
    let mut keys = room
        .members
        .values()
        .filter_map(|m| m.profile)
        .collect::<Vec<_>>();
    keys.extend(
        p.members
            .keys()
            .filter(|id| !room.members.values().any(|m| m.profile == Some(**id)))
            .copied(),
    );
    for id in keys {
        let short = crate::net::identity::short(&id);
        let name = room
            .members
            .values()
            .find(|m| m.profile == Some(id))
            .map_or("Offline", |m| m.name.as_str());
        ui.push_id(id, |ui| {
            ui.label(format!("{name} · {short}"))
                .on_hover_text(crate::net::identity::fingerprint(&id));
            if owner == Some(id) {
                ui.colored_label(swatch().accent, "Vlastník");
                return;
            }
            let mut selected = p.members.get(&id).copied();
            let role = selected.map_or("Výchozí", |n| p.roles[n as usize].name.as_str());
            settings_ui::combo("assigned")
                .width(ui.available_width())
                .selected_text(role)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut selected, None, "Výchozí");
                    for (n, r) in p.roles.iter().enumerate() {
                        ui.selectable_value(&mut selected, Some(n as u8), &r.name);
                    }
                })
                .response
                .on_hover_text(role);
            if let Some(v) = selected {
                p.members.insert(id, v);
            } else {
                p.members.remove(&id);
            }
        });
    }
}
fn pack_ui(ui: &mut Ui, p: &mut Pack, loader: &mut art::Loader, cache: &Cache) {
    heading(ui, "Emoji a samolepky");
    let mut remove = None;
    for (i, (name, a)) in p.emoji.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(38.), Sense::hover());
            cache.draw(ui, r, a, false, false, 255);
            ui.add(TextBox::new(name, 24).width((ui.available_width() - 96.).clamp(72., 162.)));
            if ui.action_button("Odebrat").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        p.emoji.remove(i);
    }
    if p.emoji.len() < 8 {
        let mut tile = Art::default();
        loader.picker(ui, &mut tile, "Přidat obrázek…", false);
        if tile.frames > 0 {
            p.emoji.push((format!("Emoji {}", p.emoji.len() + 1), tile));
        }
    }
    heading(ui, "Vlastní zvuky");
    let mut drop_clip = None;
    for (i, (label, data)) in p.clips.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(TextBox::new(label, 24).width(140.));
                ui.label(format!("{} ms", data.len() / 12));
                if ui.action_button("Odebrat").clicked() {
                    drop_clip = Some(i);
                }
            });
        });
    }
    if let Some(i) = drop_clip {
        p.clips.remove(i);
    }
    let remaining = 12000 - p.clips.iter().map(|(_, data)| data.len()).sum::<usize>();
    hint(
        ui,
        &format!(
            "Zbývá {:.2} s · WAV, 16bitové PCM",
            remaining as f32 / 12000.
        ),
    );
    if ui
        .add_enabled(
            remaining >= 300 && p.clips.len() < 4,
            controls::secondary("Přidat WAV…"),
        )
        .clicked()
    {
        loader.error.clear();
        match clips::choose() {
            Ok(Some(data)) if data.len() <= remaining => {
                p.clips.push((format!("Zvuk {}", p.clips.len() + 1), data))
            }
            Ok(Some(_)) => loader.error = "Klip je delší než zbývající čas.".into(),
            Ok(None) => {}
            Err(e) => loader.error = e.to_string(),
        }
    }
    heading(ui, "Vestavěné zvuky");
    hint(ui, "Výběr pro místní přehrání v kartě místnosti.");
    settings_ui::switch_columns(ui, |cols| {
        for (i, name) in SAMPLES.iter().enumerate() {
            let n = i as u8;
            let mut on = p.sounds.contains(&n);
            if switch(&mut cols[i % 2], &mut on, name).changed() {
                if on {
                    p.sounds.push(n);
                } else {
                    p.sounds.retain(|a| *a != n);
                }
            }
        }
    });
}
fn header(
    ui: &mut Ui,
    cache: &Cache,
    title: &str,
    a: &Art,
    icon: Option<&Art>,
    c: Paint,
    moving: bool,
) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 92.), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 2, c.selected);
    cache.draw(ui, r, a, true, moving, 225);
    p.rect_filled(r, 2, Color32::from_black_alpha(95));
    let mut x = r.left() + 12.;
    if let Some(icon) = icon
        && cache.draw(
            ui,
            rect(x, r.top() + 24., 44., 44.),
            icon,
            false,
            moving,
            255,
        )
    {
        x += 53.;
    }
    fit_text(
        p,
        rect(x, r.center().y - 18., r.right() - x - 8., 36.),
        title,
        18.,
        Color32::WHITE,
    );
}
fn profile(ui: &mut Ui, cache: &Cache, p: &Profile, name: &str, moving: bool) {
    header(ui, cache, name, &p.banner, None, swatch(), moving);
    let mut tint = p.color.map_or(swatch().accent, color);
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.), Sense::hover());
    if p.shimmer && moving && motion::visible(ui, bar.expand2(vec2(0., 18.))) {
        ui.ctx().request_repaint_after(Duration::from_millis(100));
        tint = tint.lerp_to_gamma(
            Color32::WHITE,
            ui.input(|i| 0.24 + 0.22 * (i.time * 2.).sin() as f32),
        );
    }
    ui.painter().rect_filled(bar, 1, tint);
    ui.colored_label(tint, RichText::new(name).strong());
    if !p.about.is_empty() {
        ui.label(&p.about);
    }
    if let Some(i) = p.chime {
        hint(ui, &format!("Při příchodu · {}", SAMPLES[i as usize]));
    }
}
fn tagged(style: &Style, fallback: &str) -> String {
    let title = if style.title.is_empty() {
        fallback
    } else {
        &style.title
    };
    if style.tag.is_empty() {
        title.to_owned()
    } else {
        format!("[{}] {title}", style.tag)
    }
}
fn greeting(ui: &mut Ui, cache: &Cache, w: &Welcome, name: &str, moving: bool) {
    header(ui, cache, name, &w.image, None, swatch(), moving);
    if !w.description.is_empty() {
        hint(ui, &w.description);
    }
    if !w.greeting.is_empty() {
        ui.label(RichText::new(&w.greeting).strong());
    }
    if !w.rules.is_empty() {
        heading(ui, "Pravidla");
        ui.label(&w.rules);
    }
}
fn preview(
    ui: &mut Ui,
    cache: &Cache,
    v: &Value,
    b: &Board,
    name: &str,
    appearance: Appearance,
    moving: bool,
) {
    match v {
        Value::Style(s) => {
            let config = resolve(appearance, s);
            let c = config.paint();
            header(
                ui,
                cache,
                &tagged(s, "Místnost"),
                &s.banner,
                Some(&s.icon),
                c,
                moving,
            );
            let look = shared_look(Default::default(), s);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 106.), Sense::hover());
            let side = r.with_max_x(r.left() + 34.);
            let p = ui.painter();
            p.rect_filled(r, 0, c.bg);
            let mut tint = c.accent;
            preview_palette(config, || {
                let phase =
                    (moving && config.animate_aurora && c.acrylic > 0 && motion::visible(ui, side))
                        .then(|| {
                            ui.ctx().request_repaint_after(Duration::from_millis(60));
                            ui.input(|i| (i.time * s.speed.unwrap_or(100) as f64 / 100.) as f32)
                        });
                if c.acrylic > 0 {
                    acrylic(ui, side, phase);
                } else {
                    p.rect_filled(side, 0, c.panel);
                }
                look.paint(p, r.with_min_x(side.right()));
                tint = look.ink();
            });
            text(p, r.left() + 48., r.top() + 25., "Ty", 16., tint);
            text(
                p,
                r.left() + 48.,
                r.top() + 53.,
                "Na jedné vlně",
                15.,
                c.text,
            );
            text(
                p,
                r.left() + 48.,
                r.top() + 82.,
                config.scheme.label(),
                13.,
                c.sub,
            );
            if let Some(i) = s.ambience {
                hint(ui, Soundscape::ALL[i as usize].label().1);
            }
        }
        Value::Welcome(w) => greeting(
            ui,
            cache,
            w,
            &b.style()
                .map_or_else(|| "Místnost".into(), |s| tagged(s, "Místnost")),
            moving,
        ),
        Value::Wall(a) => {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 168.), Sense::hover());
            ui.painter().rect_filled(r, 2, swatch().bg);
            cache.draw(ui, r, a, true, moving, 68);
            personal::Look::default().preview_messages(ui, r);
        }
        Value::Profile(p) => profile(ui, cache, p, name, moving),
        Value::Capacity(n) => {
            heading(ui, "Kapacita místnosti");
            ui.label(format!("Maximální počet členů: {}", n.0));
        }
        Value::Policy(p) | Value::Managed(p,_) => {
            ui.colored_label(swatch().accent, "Vlastník · všechna oprávnění");
            for (i, r) in p.roles.iter().enumerate() {
                let (area, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 25.), Sense::hover());
                role_text(ui, r, area, moving);
                let mut labels = Vec::new();
                for (flag, s) in [
                    (DESIGN, "vzhled"),
                    (WELCOME, "uvítání"),
                    (PACK, "emoji a zvuky"),
                    (SHARE, "sdílení obrazovky"),
                ] {
                    if r.rights & flag != 0 {
                        labels.push(s);
                    }
                }
                if i == p.default as usize {
                    labels.push("výchozí");
                }
                hint(
                    ui,
                    &if labels.is_empty() {
                        "Bez zvláštních práv".into()
                    } else {
                        labels.join(" · ")
                    },
                );
            }
        }
        Value::Pack(p) => {
            if p.emoji.is_empty() && p.clips.is_empty() && p.sounds.is_empty() {
                hint(
                    ui,
                    "Přidej první emoji, samolepku nebo zvuk. Tady uvidíš náhled a přehraješ si vlastní zvuky.",
                );
            }
            ui.horizontal_wrapped(|ui| {
                for (name, a) in &p.emoji {
                    let (r, hit) = ui.allocate_exact_size(Vec2::splat(44.), Sense::hover());
                    cache.draw(ui, r, a, false, moving, 255);
                    hit.on_hover_text(name);
                }
            });
            for &i in &p.sounds {
                ui.label(SAMPLES[i as usize]);
            }
        }
    }
}

fn resolve(mut config: Appearance, s: &Style) -> Appearance {
    if let Some(i) = s.scheme {
        config.scheme = Scheme::ALL[i as usize];
    }
    config.accent = s.tint.or(config.accent);
    if config.acrylic > 0 {
        config.acrylic = (u16::from(s.acrylic.unwrap_or(config.acrylic))
            * u16::from(s.glow.unwrap_or(100))
            / 100) as u8;
    }
    config.animate_aurora &= s.speed != Some(0);
    config
}
pub(super) fn shared_look(mut look: personal::Look, s: &Style) -> personal::Look {
    if let Some(theme) = s.theme {
        look.theme = theme;
    }
    if let Some(accent) = s.accent {
        look.accent = accent;
    }
    if let Some(pattern) = s.pattern {
        look.pattern = pattern;
    }
    look
}
impl BitWave {
    pub(super) fn shared_style(&self) -> Option<&Style> {
        if self.local.ignore_style || !self.in_room() {
            return None;
        }
        self.media.board.style()
    }
    pub(super) fn room_appearance(&self) -> Appearance {
        let base = self.preferences.appearance;
        if self.social.open {
            return base;
        }
        self.shared_style().map_or(base, |s| resolve(base, s))
    }
    pub(super) fn chat_look(&self) -> personal::Look {
        let base = self.preferences.look;
        self.shared_style()
            .map_or(base, |s| shared_look(base, s))
            .resolve(self.local)
    }
    pub(super) fn display_room_title(&self) -> String {
        let base = if self.find.title.is_empty() {
            "Společný chat"
        } else {
            self.find.title.as_str()
        };
        self.shared_style()
            .map_or_else(|| base.into(), |s| tagged(s, base))
    }
    pub(super) fn shared_header(&self, ui: &Ui, r: Rect) {
        if let Some(s) = self.shared_style() {
            self.media
                .art
                .draw(ui, r, &s.banner, true, self.effects.moving, 88);
        }
    }
    pub(super) fn join_chime(&self, id: Option<Hash>) -> Option<alerts::Cue> {
        if self.local.ignore_style || self.local.quiet_pack {
            return None;
        }
        self.media.board.profile(id?)?.chime.map(sample)
    }
    pub(super) fn custom_dialog(&mut self, ctx: &Context) {
        if self.social.open {
            return;
        }
        if self.media.welcome_pending
            && self.in_room()
            && !self.room_dialog_open()
            && !self.remote_media()
            && self.room.sharing.is_none()
        {
            self.media.welcome_pending = false;
            self.media.info_open = true;
        }
        if !self.media.info_open || !self.in_room() {
            return;
        }
        let mut close = false;
        let mut sticker = None;
        let mut play = None;
        let mut custom_clip = None;
        let mut copy = false;
        let board = self.media.board.clone();
        let modal = Self::dialog("room-details").show(ctx, |ui| {
            Self::dialog_style(ui);
            ui.set_width(448.);
            ui.horizontal(|ui| {
                ui.heading("O místnosti");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (area, _) = ui.allocate_exact_size(Vec2::splat(32.), Sense::hover());
                    close = icon_button(
                        ui,
                        area,
                        Icon::Close,
                        "Zavřít",
                        swatch().field,
                        swatch().sub,
                    );
                });
            });
            let moving = self.effects.moving && !self.local.ignore_style;
            ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 190.).clamp(245., 565.))
                .show(ui, |ui| {
                    ui.set_width(426.);
                    let title = self.display_room_title();
                    if let Some(Value::Welcome(w)) = board.get(Slot::Welcome) {
                        if self.local.ignore_style {
                            ui.heading(&title);
                            for label in [&w.description, &w.greeting, &w.rules] {
                                if !label.is_empty() {
                                    ui.label(label);
                                }
                            }
                        } else {
                            greeting(ui, &self.media.art, w, &title, moving);
                        }
                    } else {
                        ui.heading(&title);
                    }
                    hint(ui, &format!("V mém seznamu · {}", self.find.title));
                    copy = ui.action_button("Kopírovat pozvánku").clicked();
                    if let Some(Value::Pack(pack)) = board.get(Slot::Pack) {
                        heading(ui, "Samolepky a zvuky");
                        ui.horizontal_wrapped(|ui| {
                            for (label, a) in &pack.emoji {
                                let (area, hit) =
                                    ui.allocate_exact_size(Vec2::splat(48.), Sense::click());
                                let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
                                hit.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::Button, hit.enabled(), label)
                                });
                                let (fill, edge) = controls::interaction(
                                    &hit,
                                    Color32::TRANSPARENT,
                                    Color32::TRANSPARENT,
                                );
                                ui.painter().rect_filled(area, radius(8), fill);
                                // Let the pressed state show through opaque stickers too.
                                let pressed = hit.is_pointer_button_down_on() || hit.clicked();
                                let alpha = if hit.enabled() && pressed { 196 } else { 255 };
                                self.media.art.draw(ui, area, a, false, moving, alpha);
                                controls::reveal(ui.painter(), &hit, area);
                                ui.painter().rect_stroke(
                                    area,
                                    radius(8),
                                    Stroke::new(1.5_f32, edge),
                                    StrokeKind::Inside,
                                );
                                if hit
                                    .on_hover_text(format!("Vložit jako samolepku · {label}"))
                                    .clicked()
                                {
                                    sticker = Some((label.clone(), a));
                                }
                            }
                        });
                        if let Some(name) =
                            self.media.sticker.as_ref().map(|(name, _)| name.clone())
                        {
                            ui.horizontal(|ui| {
                                if ui.action_button(format!("Odeslat · {name}")).clicked()
                                    && let Some((label, data)) = self.media.sticker.take()
                                {
                                    if self.session.as_ref().is_some_and(|s| {
                                        s.tx.try_send(Input::Image(label, Arc::new(data))).is_ok()
                                    }) {
                                        close = true;
                                    } else {
                                        self.error = "Samolepku nelze odeslat.".into();
                                    }
                                }
                                if ui.action_button("Zrušit").clicked() {
                                    self.media.sticker = None;
                                }
                            });
                        }
                        ui.horizontal_wrapped(|ui| {
                            for (label, data) in &pack.clips {
                                if ui
                                    .add_enabled(!self.local.quiet_pack, controls::secondary(label))
                                    .on_hover_text("Přehrát jen u mě")
                                    .clicked()
                                {
                                    custom_clip = Some(clips::playback(data));
                                }
                            }
                            for &n in &pack.sounds {
                                if ui
                                    .add_enabled(
                                        !self.local.quiet_pack,
                                        controls::secondary(SAMPLES[n as usize]),
                                    )
                                    .on_hover_text("Přehrát jen u mě")
                                    .clicked()
                                {
                                    play = Some(sample(n));
                                }
                            }
                        });
                    }
                    heading(ui, "Členové a profily");
                    for m in self.room.members.values() {
                        let Some(key) = m.profile else { continue };
                        let access = board.role_label(key);
                        ui.push_id(key, |ui| {
                            CollapsingHeader::new(format!("{}    {access}", m.name))
                                .default_open(Some(key) == board.owner())
                                .show(ui, |ui| {
                                    if let Some(p) = board.profile(key) {
                                        if self.local.ignore_style {
                                            ui.label(&p.about);
                                        } else {
                                            profile(ui, &self.media.art, p, &m.name, moving);
                                        }
                                    }
                                    if board.owner() != Some(key)
                                        && let Some(role) = board.role(&key)
                                    {
                                        let (r, _) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 26.),
                                            Sense::hover(),
                                        );
                                        role_text(ui, role, r, moving);
                                    }
                                    hint(
                                        ui,
                                        &format!(
                                            "Identita · {}",
                                            crate::net::identity::short(&key)
                                        ),
                                    );
                                })
                        });
                    }
                });
        });
        if let Some((name, tile)) = sticker {
            match art::sticker(tile) {
                Ok(data) => self.media.sticker = Some((name, data)),
                Err(e) => self.error = e.to_string(),
            }
        }
        if copy {
            self.copy_room_invite(ctx);
        }
        if let Some(pcm) = custom_clip {
            self.alerts.play_clip(&pcm);
        }
        if let Some(cue) = play {
            self.alerts.pack_sample(cue);
        }
        if close || modal.should_close() {
            self.media.info_open = false;
            self.media.sticker = None;
        }
    }
}
impl Board {
    pub(super) fn role_label(&self, key: Hash) -> String {
        if self.owner() == Some(key) {
            "Vlastník".into()
        } else {
            self.role(&key)
                .map_or_else(String::new, |r| format!("{} {}", r.icon, r.name))
        }
    }
    pub(super) fn member_tint(&self, key: Hash) -> Color32 {
        if self.owner() == Some(key) {
            swatch().accent
        } else {
            self.role(&key).map_or(swatch().text, |r| color(r.color))
        }
    }
}
