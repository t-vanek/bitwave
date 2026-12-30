//! Room actions use the verified profile key. Never send a row index or nickname.
use super::*;
use crate::net::{
    archive::{Hash, now},
    custom::{
        Board, Slot, Value,
        moderation::{self as md, Action as Rule},
    },
    identity,
};

enum Change {
    Order(Rule),
    Role(Option<u8>),
    Rules(md::Options),
}
pub(super) struct Prompt {
    actor: Hash,
    target: Hash,
    name: String,
    version: Hash,
    scope: Hash,
    change: Change,
    minutes: u64,
    permanent: bool,
    reason: String,
    note: String,
}
impl Prompt {
    fn new(b: &Board, actor: Hash, target: Hash, name: &str, change: Change) -> Self {
        Self {
            actor,
            target,
            name: name.into(),
            scope: b.scope,
            version: b.moderation_version(),
            change,
            minutes: 10,
            permanent: false,
            reason: String::new(),
            note: String::new(),
        }
    }
    pub(super) fn hide(b: &Board, actor: Hash, target: Hash, id: Hash) -> Option<Self> {
        let action = Rule::Hide(id);
        b.allows_action(actor, target, action)
            .then(|| Self::new(b, actor, target, "Autor zprávy", Change::Order(action)))
    }
    fn input(&self, b: &Board) -> Option<Input> {
        if self.version != b.moderation_version() || self.scope != b.scope {
            return None;
        }
        let mut policy = b.policy()?.clone();
        let mut options = None;
        match self.change {
            Change::Order(action) => {
                if !b.allows_action(self.actor, self.target, action) {
                    return None;
                }
                let duration = if !action.timed() {
                    0
                } else if self.permanent {
                    if !b.permanent(self.actor, action) {
                        return None;
                    }
                    0
                } else {
                    self.minutes
                        .checked_mul(60_000)
                        .filter(|d| *d > 0 && *d <= b.max_duration(self.actor))?
                };
                return Some(Input::Moderate(Box::new(md::Command {
                    scope: self.scope,
                    policy: b.id(Slot::Policy),
                    target: self.target,
                    action,
                    duration,
                    reason: self.reason.trim().to_owned(),
                    note: self.note.trim().to_owned(),
                })));
            }
            Change::Role(role) => {
                if self.target == self.actor {
                    return None;
                }
                if let Some(rank) = role {
                    policy.members.insert(self.target, rank);
                } else {
                    policy.members.remove(&self.target);
                }
            }
            Change::Rules(o) => options = Some(o),
        }
        if b.owner() != Some(self.actor) {
            return None;
        }
        let mut edit = b.edit(self.actor, Value::Policy(policy));
        edit.rules = options;
        Some(Input::Settings(Box::new(edit)))
    }
}
fn date(t: u64) -> String {
    if t == 0 {
        return "bez konce".into();
    }
    let (day, hour) = bubbles::local_time(t);
    day.map_or_else(String::new, |day| format!("{day} {hour}"))
}
impl BitWave {
    pub(super) fn filter_hidden(&mut self) {
        let b = &self.media.board;
        if b.active(now()).any(|o| matches!(o.action, Rule::Hide(_))) {
            self.chat.retain(|l| {
                l.meta
                    .as_ref()
                    .is_none_or(|m| !b.hidden(m.key, m.details.id))
            });
        }
    }
    pub(super) fn member_moderation_menu(&mut self, ui: &mut Ui, target: Hash, name: &str) {
        let Some(me) = self.my_room_key() else { return };
        let b = self.media.board.clone();
        let Some(p) = b.policy() else { return };
        if me == target || self.media_locked() || b.owner() == Some(target) {
            return;
        }
        if self.media.membership.is_some() && b.owner()==Some(me)
            && context_menu::item(ui,Icon::Shield,"Členství a zařízení…"){
            self.media.member_focus=Some(target);
            self.open_tab(preferences::Tab::Room);
            self.preferences.editor.section=personal::Section::Access;
            ui.close();
            return;
        }
        let mut picked = None;
        if b.owner() == Some(me) {
            context_menu::submenu(ui, Icon::Person, "Spravovat roli", 205., |ui| {
                for (i, r) in p.roles.iter().enumerate() {
                    let current = p.members.get(&target) == Some(&(i as u8));
                    if context_menu::item(
                        ui,
                        if current { Icon::Check } else { Icon::Person },
                        &r.name,
                    ) && !current
                    {
                        picked = Some(Change::Role(Some(i as u8)));
                    }
                }
                if p.members.contains_key(&target)
                    && context_menu::item(ui, Icon::Close, "Vrátit výchozí roli")
                {
                    picked = Some(Change::Role(None));
                }
            });
        }
        let actions = [
            Rule::Warn,
            Rule::Chat,
            Rule::Files,
            Rule::Reactions,
            Rule::Silence,
            Rule::Mute,
            Rule::Disconnect,
            Rule::Stop,
            Rule::Share,
            Rule::Kick,
            Rule::Ban,
        ];
        let allowed = |a: &Rule| b.allows_action(me, target, *a);
        let lifts: Vec<_> = b
            .active(now())
            .filter(|o| o.target == target && allowed(&Rule::Lift(o.id)))
            .collect();
        if actions.iter().any(allowed) || !lifts.is_empty() {
            context_menu::submenu(ui, Icon::Shield, "Moderování", 275., |ui| {
                ScrollArea::vertical().max_height(380.).show(ui, |ui| {
                    for action in actions.into_iter().filter(allowed) {
                        if action == Rule::Kick {
                            ui.separator();
                        }
                        if context_menu::item(ui, Icon::Shield, action.label()) {
                            picked = Some(Change::Order(action));
                        }
                    }
                    if !lifts.is_empty() {
                        ui.separator();
                        ui.label("Zrušit konkrétní omezení");
                    }
                    for o in lifts {
                        if context_menu::item(
                            ui,
                            Icon::Close,
                            &format!("{} · {}", o.action.label(), date(o.at)),
                        ) {
                            picked = Some(Change::Order(Rule::Lift(o.id)));
                        }
                    }
                });
            });
        }
        if let Some(change) = picked {
            self.media.moderation = Some(Prompt::new(&b, me, target, name, change));
            ui.close();
        }
    }
    pub(super) fn moderation_dialog(&mut self, ctx: &Context) {
        let Some(mut p) = self.media.moderation.take() else {
            return;
        };
        if self.media_locked() || self.my_room_key() != Some(p.actor) {
            return;
        }
        let b = &self.media.board;
        let mut close = false;
        let mut send = false;
        let modal=Self::dialog("room-moderation").show(ctx,|ui|{
            Self::dialog_style(ui);
            ui.set_width(390.);
            ui.heading(match p.change{Change::Order(a)=>a.label(),Change::Role(_)=>"Změnit roli",Change::Rules(_)=>"Zveřejnit pravidla moderování"});
            if !matches!(p.change,Change::Rules(_)){
                ui.label(format!("{}  ·  {}",p.name,identity::short(&p.target))).on_hover_text(identity::fingerprint(&p.target));
            }
            if b.moderation_version()!=p.version || b.scope!=p.scope{
                ui.colored_label(ROSE,"Pravidla nebo zásahy se změnily. Otevři akci znovu.");
                close=ui.action_button("Zavřít").clicked();
                return;
            }
            ScrollArea::vertical().max_height((ctx.content_rect().height()-190.).max(140.)).show(ui,|ui|{
                if let Change::Order(a)=p.change{
                    if a.timed(){
                        ui.horizontal_wrapped(|ui|{
                            for (n,title) in [(1,"1 min"),(5,"5 min"),(10,"10 min"),(30,"30 min"),(60,"1 h"),(360,"6 h"),(1440,"24 h")]{
                                if ui.selectable_label(!p.permanent && p.minutes==n,title).clicked(){p.permanent=false;p.minutes=n;}
                            }
                        });
                        ui.horizontal(|ui|{
                            ui.label("Vlastní délka v minutách");
                            ui.add_enabled(!p.permanent,DragValue::new(&mut p.minutes).range(1..=b.max_duration(p.actor)/60_000));
                        });
                        if b.permanent(p.actor,a){ui.checkbox(&mut p.permanent,"Bez časového omezení");}
                    }
                    match a{
                        Rule::Lift(id)=>if let Some(o)=b.order(id){ui.label(format!("{} · {} · od {}",o.action.label(),identity::short(&o.actor),date(o.at)));ui.label("Další omezení zůstanou v platnosti.");},
                        Rule::Ban=>{ui.label("Zákaz platí pro tuto identitu. Pro zneplatnění pozvánky změň přístup do místnosti.");}
                        Rule::Hide(_)=>{ui.label("Zpráva se skryje v chatu. Původní podepsaná data mohou zůstat v archivech.");}
                        Rule::Kick=>{ui.label("Ukončí aktuální spojení. Člen se může za chvíli vrátit.");}
                        Rule::Mute=>{ui.label("Mikrofon si po skončení omezení zapne sám člen.");}
                        _=>{}
                    }
                    ui.separator();
                    ui.label("Důvod pro člena při přímém spojení");
                    ui.horizontal_wrapped(|ui|{
                        for s in ["Spam","Urážky","Rušení hovoru","Porušení pravidel"]{
                            if ui.selectable_label(p.reason==s,s).clicked(){p.reason=s.into();}
                        }
                    });
                    ui.add(TextEdit::singleline(&mut p.reason).desired_width(f32::INFINITY).char_limit(180).hint_text("Volitelný důvod"));
                    ui.add(TextEdit::singleline(&mut p.note).desired_width(f32::INFINITY).char_limit(300).hint_text("Soukromá poznámka jen na tomto zařízení"));
                }else{
                    if let Change::Role(rank)=p.change && let Some(policy)=b.policy(){
                        let role=&policy.roles[rank.unwrap_or(policy.default) as usize];
                        ui.label(format!("Nová role · {}",role.name));
                        use crate::net::custom::{DESIGN,WELCOME,PACK,SHARE};
                        let old=b.rights(&p.target);
                        for (flag,title) in [(DESIGN,"Správa vzhledu"),(WELCOME,"Správa uvítání"),(PACK,"Správa emoji a zvuků"),(SHARE,"Sdílení obrazovky"),(md::NO_CHAT,"Zákaz psaní"),(md::NO_MIC,"Zákaz mikrofonu")].into_iter().chain(md::FLAGS.iter().copied()){
                            let prefix=match (old&flag!=0,role.rights&flag!=0){
                                (true,false)=>"Odebráno",(false,true)=>"Přidáno",(true,true)=>"Ponecháno",_=>continue,
                            };
                            ui.label(format!("{prefix} · {title}"));
                        }
                    }
                    if let Change::Rules(o)=&mut p.change{
                        ui.checkbox(&mut o.strict,"Přísné ověření nových připojení");
                        ui.label("Vyžaduje dostupného vlastníka nebo výslovně pověřenou roli a kompatibilního klienta. Při výpadku může zablokovat vstup.");
                        ui.horizontal(|ui|{ui.label("Historie zásahů ve dnech");ui.add(DragValue::new(&mut o.days).range(1..=365));});
                    }
                    impact(ui,b);
                }
            });
            ui.separator();
            ui.horizontal(|ui|{
                close=ui.action_button("Zrušit").clicked();
                send=ui.add_enabled(p.input(b).is_some(),settings_ui::primary("Potvrdit")).clicked();
            });
        });
        if send {
            if let Some(input) = p.input(b)
                && self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.tx.try_send(input).is_ok())
            {
                return;
            }
            self.error = "Zásah se nepodařilo odeslat.".into();
        }
        if !close && !modal.should_close() {
            self.media.moderation = Some(p);
        }
    }

    pub(super) fn moderation_options(&mut self, ui: &mut Ui) {
        let Some(me) = self.my_room_key() else { return };
        let b = self.media.board.clone();
        if b.privileges(me) == 0 {
            return;
        }
        settings_ui::heading(ui, "Moderování místnosti");
        if b.remaining_orders() <= 12 {
            ui.colored_label(
                ROSE,
                format!(
                    "Zbývá {} nových zásahů. Vlastník obnoví kapacitu potvrzením pravidel vstupu.",
                    b.remaining_orders()
                ),
            );
        }
        let o = b.options();
        ui.label(if o.strict {
            "Přísné ověření vstupu"
        } else {
            "Standardní vstup podle posledních známých pravidel"
        });
        if b.journal_failed {
            ui.colored_label(
                ROSE,
                "Lokální historii a ochranu před starší obnovou se nepodařilo uložit.",
            );
        }
        if b.owner() == Some(me)
            && ui
                .action_button("Nastavit vstup a uchování historie…")
                .clicked()
        {
            self.media.moderation = Some(Prompt::new(&b, me, me, "", Change::Rules(o)));
        }
        ui.horizontal_wrapped(|ui| {
            for (i, s) in ["Aktivní omezení", "Zákazy vstupu", "Varování", "Historie"]
                .iter()
                .enumerate()
            {
                ui.selectable_value(&mut self.media.moderation_tab, i, *s);
            }
        });
        let tab = self.media.moderation_tab;
        let now = now();
        if tab >= 2 {
            ui.label(format!(
                "Lokálně až {} dní · {}",
                o.days,
                if b.privileges(me) & md::AUDIT != 0 {
                    "všechny přijaté zásahy"
                } else {
                    "pouze vlastní zásahy"
                }
            ));
        }
        let mut rows: Vec<_> = if tab >= 2 {
            b.audit
                .iter()
                .filter(|a| {
                    (tab == 3 || a.order.action == Rule::Warn)
                        && (a.order.actor == me || b.privileges(me) & md::AUDIT != 0)
                        && a.order.at >= now.saturating_sub(o.days as u64 * md::DAY)
                })
                .map(|a| (&a.order, Some(a)))
                .collect()
        } else {
            b.active(now)
                .filter(|o| !o.action.once() && (o.action == Rule::Ban) == (tab == 1))
                .map(|o| (o, None))
                .collect()
        };
        rows.sort_by_key(|(o, _)| std::cmp::Reverse(o.at));
        if rows.is_empty() {
            settings_ui::hint(ui, "Žádné záznamy v této kategorii.");
        }
        for (o, audit) in rows {
            let target = identity::short(&o.target);
            let name = self
                .room
                .members
                .values()
                .find(|m| m.profile == Some(o.target))
                .map_or("Offline", |m| m.name.as_str());
            settings_ui::card(ui, |ui| {
                ui.strong(format!("{} · {name} · {target}", o.action.label()))
                    .on_hover_text(identity::fingerprint(&o.target));
                ui.label(format!(
                    "{} · provedl {} · ID {}",
                    date(o.at),
                    identity::short(&o.actor),
                    identity::short(&o.id)
                ));
                if let Some(a) = audit {
                    if !a.reason.is_empty() {
                        ui.label(format!("Důvod · {}", a.reason));
                    }
                    if !a.note.is_empty() && o.actor == me {
                        ui.label(format!("Moje poznámka · {}", a.note));
                    }
                } else {
                    ui.label(format!("Platí do · {}", date(o.until)));
                    if let Some(epoch)=b.inherited_epoch(o.id){
                        ui.label(format!("Převzato z generace {epoch} · předčasné zrušení vyžaduje dva schvalovatele v Obnově správy."));
                    }
                    if b.allows_action(me, o.target, Rule::Lift(o.id))
                        && ui.action_button("Zrušit omezení…").clicked()
                    {
                        self.media.moderation = Some(Prompt::new(
                            &b,
                            me,
                            o.target,
                            name,
                            Change::Order(Rule::Lift(o.id)),
                        ));
                    }
                }
            });
        }
    }
}
pub(super) fn impact(ui: &mut Ui, b: &Board) {
    let active = b.active(now()).filter(|o| !o.action.once()).count();
    ui.label(format!("Vlastník potvrdí aktivní omezení ({active}) a aktuální obsah místnosti. Později doručené zásahy podle starých rolí se odmítnou."));
}
