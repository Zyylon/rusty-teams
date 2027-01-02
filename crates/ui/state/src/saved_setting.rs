//! Settings of the account, and marks of a message, that show at once and are saved one after the
//! other: of several quick choices only the newest goes out, and a failure goes back to what Teams
//! has.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

use app_base::ui_locale::{tr, tr_with};
use chrono::Utc;
use gpui_kit::Context;
use store::ChannelNotifications;
use teams_core::{PinnedMessage, SavedMessage};

use crate::app_state::{AppEvent, AppState};
use crate::backend::Engine;
use crate::channel_menu::{
    channel_visibility_failure, post_pin_failure, post_pin_notice, team_visibility_failure,
};
use crate::newest_save::{AfterSave, NewestSave};
use crate::notice::short_error;

pub(crate) trait SavedSetting: Clone + 'static {
    type Value: Clone + PartialEq + Send + 'static;

    fn save<'a>(&self, state: &'a mut AppState) -> &'a mut NewestSave<Self::Value>;
    fn shown(&self, state: &AppState) -> Option<Self::Value>;
    fn show(&self, state: &mut AppState, value: &Self::Value, cx: &mut Context<AppState>);
    fn send(
        &self,
        engine: Arc<Engine>,
        value: Self::Value,
    ) -> impl Future<Output = teams_core::Result<()>> + Send + 'static;
    /// The notice for a save that failed, which can write the reason to the log. Without an error
    /// the save was cancelled.
    fn failure(
        &self,
        state: &AppState,
        sent: &Self::Value,
        error: Option<&teams_core::Error>,
    ) -> String;
    /// After the last save, when what was chosen last shows. A save can have failed: then Teams
    /// should have had that value before, but after a timeout nobody knows.
    fn settled(
        &self,
        _: &mut AppState,
        _sent: &Self::Value,
        _worked: bool,
        _: &mut Context<AppState>,
    ) {
    }
}

fn action_failed(label: &str, error: Option<&teams_core::Error>) -> String {
    let reason = error.map_or_else(|| tr("state.cancelled"), short_error);
    tr_with(
        "state.action_failed",
        &[("label", &tr(label)), ("reason", &reason)],
    )
}

/// The notice says only what failed; the reason goes to the diagnostics log.
fn logged(state: &AppState, failure: String, error: Option<&teams_core::Error>) -> String {
    if let Some(error) = error {
        let log = &state.diagnostics;
        log.record_debug(format!("{failure}: {error}"));
        log.record(format!("channel action: {failure}: {error}"));
    }
    failure
}

impl AppState {
    /// Says whether it was changed here only, as in the demo.
    pub(crate) fn choose<S: SavedSetting>(
        &mut self,
        setting: S,
        wanted: S::Value,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(shown) = setting.shown(self) else {
            return false;
        };
        // The app can show an older choice for a moment, as the engine stores what it sent.
        let previous = setting.save(self).newest().cloned().unwrap_or(shown);
        if previous == wanted {
            return false;
        }
        let Some(engine_or_demo) = self.chat_action_engine(cx) else {
            return false;
        };
        setting.show(self, &wanted, cx);
        let Some(engine) = engine_or_demo else {
            return true;
        };
        if setting.save(self).start(previous, wanted.clone()) {
            self.send_setting(setting, engine, wanted, cx);
        }
        false
    }

    fn send_setting<S: SavedSetting>(
        &mut self,
        setting: S,
        engine: Arc<Engine>,
        sent: S::Value,
        cx: &mut Context<Self>,
    ) {
        let answer = crate::runtime::spawn(setting.send(engine.clone(), sent.clone()));
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |state, cx| {
                let worked = matches!(answer, Ok(Ok(())));
                let shown = setting.shown(state).filter(|_| !worked);
                let save = setting.save(state);
                if let Some(shown) = shown {
                    save.found(shown, &sent);
                }
                match save.finish(sent.clone(), worked) {
                    // It shows, or something newer does.
                    AfterSave::Done(_) => setting.settled(state, &sent, worked, cx),
                    // The engine has stored what it sent.
                    AfterSave::SendNewest(newest) => {
                        setting.show(state, &newest, cx);
                        let engine = state.engine.clone().unwrap_or(engine);
                        state.send_setting(setting, engine, newest, cx);
                    }
                    AfterSave::GoBack(saved) => {
                        setting.show(state, &saved, cx);
                        let error = answer
                            .as_ref()
                            .ok()
                            .and_then(|answer| answer.as_ref().err());
                        let text = setting.failure(state, &sent, error);
                        state.raise_notice(text, None, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}

#[derive(Clone)]
pub(crate) struct NotificationsOfChannel(pub String);

impl SavedSetting for NotificationsOfChannel {
    type Value = ChannelNotifications;

    fn save<'a>(&self, state: &'a mut AppState) -> &'a mut NewestSave<Self::Value> {
        let saves = &mut state.setting_saves.channel_notifications;
        saves.entry(self.0.clone()).or_default()
    }

    fn shown(&self, state: &AppState) -> Option<Self::Value> {
        state.channel_notifications(&self.0)
    }

    fn show(&self, state: &mut AppState, value: &Self::Value, cx: &mut Context<AppState>) {
        let _ = state.store.set_channel_notifications(&self.0, *value);
        state.show_changed_teams(cx);
    }

    fn send(
        &self,
        engine: Arc<Engine>,
        value: Self::Value,
    ) -> impl Future<Output = teams_core::Result<()>> + Send + 'static {
        let id = self.0.clone();
        async move { engine.set_channel_notifications(&id, value).await }
    }

    fn failure(&self, _: &AppState, _: &Self::Value, error: Option<&teams_core::Error>) -> String {
        action_failed("state.label.change_notifications", error)
    }
}

/// Whether the channel is in the list.
#[derive(Clone)]
pub(crate) struct ChannelShown(pub String);

impl SavedSetting for ChannelShown {
    type Value = bool;

    fn save<'a>(&self, state: &'a mut AppState) -> &'a mut NewestSave<bool> {
        let saves = &mut state.setting_saves.channel_shown;
        saves.entry(self.0.clone()).or_default()
    }

    fn shown(&self, state: &AppState) -> Option<bool> {
        let id = &self.0;
        let mut teams = state.sidebar.teams.iter();
        let team = teams.find(|team| team.channels.iter().any(|channel| channel.id == *id))?;
        Some(!team.hidden_channel_ids.contains(id))
    }

    fn show(&self, state: &mut AppState, value: &bool, cx: &mut Context<AppState>) {
        let _ = state.store.set_channel_hidden(&self.0, !value);
        state.show_changed_teams(cx);
    }

    fn send(
        &self,
        engine: Arc<Engine>,
        value: bool,
    ) -> impl Future<Output = teams_core::Result<()>> + Send + 'static {
        let id = self.0.clone();
        async move { engine.set_channel_shown(&id, value).await }
    }

    fn failure(&self, state: &AppState, sent: &bool, error: Option<&teams_core::Error>) -> String {
        logged(state, channel_visibility_failure(*sent), error)
    }
}

/// Whether the team is in the list.
#[derive(Clone)]
pub(crate) struct TeamShown(pub String);

impl SavedSetting for TeamShown {
    type Value = bool;

    fn save<'a>(&self, state: &'a mut AppState) -> &'a mut NewestSave<bool> {
        let saves = &mut state.setting_saves.team_shown;
        saves.entry(self.0.clone()).or_default()
    }

    fn shown(&self, state: &AppState) -> Option<bool> {
        let mut teams = state.sidebar.teams.iter();
        teams
            .find(|team| team.team.id == self.0)
            .map(|team| !team.hidden)
    }

    fn show(&self, state: &mut AppState, value: &bool, cx: &mut Context<AppState>) {
        let _ = state.store.set_team_hidden(&self.0, !value);
        state.show_changed_teams(cx);
    }

    fn send(
        &self,
        engine: Arc<Engine>,
        value: bool,
    ) -> impl Future<Output = teams_core::Result<()>> + Send + 'static {
        let id = self.0.clone();
        async move { engine.set_team_shown(&id, value).await }
    }

    fn failure(&self, state: &AppState, sent: &bool, error: Option<&teams_core::Error>) -> String {
        logged(state, team_visibility_failure(*sent), error)
    }
}

#[derive(Clone)]
pub(crate) struct DefaultReactions;

impl SavedSetting for DefaultReactions {
    type Value = Vec<String>;

    fn save<'a>(&self, state: &'a mut AppState) -> &'a mut NewestSave<Self::Value> {
        &mut state.setting_saves.default_reactions
    }

    fn shown(&self, state: &AppState) -> Option<Self::Value> {
        Some(state.default_reactions())
    }

    fn show(&self, state: &mut AppState, value: &Self::Value, cx: &mut Context<AppState>) {
        let _ = teams_core::store_account_default_reactions(&state.store, Some(value));
        state.changed(cx);
    }

    fn send(
        &self,
        engine: Arc<Engine>,
        value: Self::Value,
    ) -> impl Future<Output = teams_core::Result<()>> + Send + 'static {
        async move { engine.set_default_reactions(&value).await }
    }

    fn failure(&self, _: &AppState, _: &Self::Value, error: Option<&teams_core::Error>) -> String {
        action_failed("state.label.default_reactions", error)
    }
}

#[derive(Clone)]
pub(crate) struct NameOfGroup(pub String);

impl SavedSetting for NameOfGroup {
    type Value = String;

    fn save<'a>(&self, state: &'a mut AppState) -> &'a mut NewestSave<String> {
        let saves = &mut state.setting_saves.group_name;
        saves.entry(self.0.clone()).or_default()
    }

    fn shown(&self, state: &AppState) -> Option<String> {
        let chat = state.store.chat(&self.0).ok().flatten()?;
        Some(chat.title)
    }

    fn show(&self, state: &mut AppState, value: &String, cx: &mut Context<AppState>) {
        state.change_chat(&self.0, |now| now.title = value.clone(), cx);
    }

    fn send(
        &self,
        engine: Arc<Engine>,
        value: String,
    ) -> impl Future<Output = teams_core::Result<()>> + Send + 'static {
        let id = self.0.clone();
        async move { engine.rename_chat(&id, &value).await }
    }

    fn failure(&self, _: &AppState, _: &String, error: Option<&teams_core::Error>) -> String {
        action_failed("state.label.rename_group", error)
    }
}

/// Whether the message is pinned in its chat or channel.
#[derive(Clone)]
pub(crate) struct MessagePinned {
    pub conversation_id: String,
    pub message_id: String,
    /// The pin and its place before the first of the changes that run, to go back to.
    pub before: Option<(usize, PinnedMessage)>,
}

impl MessagePinned {
    pub fn now(state: &mut AppState, conversation_id: &str, message_id: &str) -> Self {
        let key = (conversation_id.to_owned(), message_id.to_owned());
        let mut pins = state.pinned_messages(conversation_id).iter().enumerate();
        let pin = pins.find(|(_, pin)| pin.message_id == message_id);
        let pin = pin.map(|(place, pin)| (place, pin.clone()));
        let saves = state.setting_saves.message_pinned.entry(key).or_default();
        if saves.save.newest().is_none() {
            saves.before = pin;
        }
        MessagePinned {
            conversation_id: conversation_id.to_owned(),
            message_id: message_id.to_owned(),
            before: saves.before.clone(),
        }
    }
}

#[derive(Default)]
struct PinSave {
    save: NewestSave<bool>,
    before: Option<(usize, PinnedMessage)>,
}

impl SavedSetting for MessagePinned {
    type Value = bool;

    fn save<'a>(&self, state: &'a mut AppState) -> &'a mut NewestSave<bool> {
        let key = (self.conversation_id.clone(), self.message_id.clone());
        let saves = state.setting_saves.message_pinned.entry(key).or_default();
        &mut saves.save
    }

    fn shown(&self, state: &AppState) -> Option<bool> {
        Some(state.is_pinned(&self.conversation_id, &self.message_id))
    }

    /// Only this one: other messages may have been pinned or unpinned meanwhile.
    fn show(&self, state: &mut AppState, value: &bool, cx: &mut Context<AppState>) {
        if state.is_pinned(&self.conversation_id, &self.message_id) == *value {
            return;
        }
        let mut pins = state.pinned_messages(&self.conversation_id).to_vec();
        pins.retain(|pin| pin.message_id != self.message_id);
        if *value {
            let new = || PinnedMessage {
                message_id: self.message_id.clone(),
                pinned_at: Some(Utc::now()),
                parent_id: None,
            };
            let (place, pin) = self.before.clone().unwrap_or_else(|| (0, new()));
            pins.insert(place.min(pins.len()), pin);
        }
        state.store_pins(&self.conversation_id, pins, cx);
    }

    fn send(
        &self,
        engine: Arc<Engine>,
        value: bool,
    ) -> impl Future<Output = teams_core::Result<()>> + Send + 'static {
        let (chat, message) = (self.conversation_id.clone(), self.message_id.clone());
        let parent = (self.before.as_ref()).and_then(|(_, pin)| pin.parent_id.clone());
        async move {
            match value {
                true => engine.pin_message(&chat, &message).await,
                false => {
                    engine
                        .unpin_message(&chat, &message, parent.as_deref())
                        .await
                }
            }
        }
    }

    fn failure(&self, state: &AppState, sent: &bool, error: Option<&teams_core::Error>) -> String {
        if state.channel_name(&self.conversation_id).is_some() {
            return logged(state, post_pin_failure(*sent), error);
        }
        let label = match sent {
            true => "state.label.pin",
            false => "state.label.unpin",
        };
        action_failed(label, error)
    }

    fn settled(&self, state: &mut AppState, sent: &bool, worked: bool, cx: &mut Context<AppState>) {
        if !worked {
            state.refresh_pins(&self.conversation_id, cx);
        } else if state.channel_name(&self.conversation_id).is_some() {
            state.raise_notice(post_pin_notice(*sent), None, cx);
        }
    }
}

/// Whether the message is in the list of saved messages.
#[derive(Clone)]
pub(crate) struct MessageSaved(pub SavedMessage);

impl SavedSetting for MessageSaved {
    type Value = bool;

    fn save<'a>(&self, state: &'a mut AppState) -> &'a mut NewestSave<bool> {
        let key = (self.0.conversation_id.clone(), self.0.message_id.clone());
        state.setting_saves.message_saved.entry(key).or_default()
    }

    fn shown(&self, state: &AppState) -> Option<bool> {
        let (chat, message) = (&self.0.conversation_id, &self.0.message_id);
        Some(state.saved.contains(chat, message))
    }

    fn show(&self, state: &mut AppState, value: &bool, cx: &mut Context<AppState>) {
        if self.shown(state) == Some(*value) {
            return;
        }
        match value {
            true => state.saved.insert(self.0.clone()),
            false => {
                let (chat, message) = (&self.0.conversation_id, &self.0.message_id);
                state.saved.remove(chat, message);
            }
        }
        cx.emit(AppEvent::Saved);
        cx.notify();
    }

    fn send(
        &self,
        engine: Arc<Engine>,
        value: bool,
    ) -> impl Future<Output = teams_core::Result<()>> + Send + 'static {
        let entry = self.0.clone();
        async move {
            let root = (entry.root_id != entry.message_id).then_some(entry.root_id.as_str());
            (engine.set_saved(&entry.conversation_id, &entry.message_id, root, value)).await
        }
    }

    fn failure(&self, _: &AppState, sent: &bool, error: Option<&teams_core::Error>) -> String {
        let label = match sent {
            true => "state.label.save",
            false => "state.label.unsave",
        };
        action_failed(label, error)
    }

    fn settled(&self, state: &mut AppState, _: &bool, worked: bool, cx: &mut Context<AppState>) {
        if !worked {
            state.refresh_saved(cx);
        }
    }
}

/// The saves that run, by the id of the channel, team or group, or of the chat and the message.
#[derive(Default)]
pub(crate) struct SettingSaves {
    channel_notifications: HashMap<String, NewestSave<ChannelNotifications>>,
    channel_shown: HashMap<String, NewestSave<bool>>,
    team_shown: HashMap<String, NewestSave<bool>>,
    group_name: HashMap<String, NewestSave<String>>,
    message_pinned: HashMap<(String, String), PinSave>,
    message_saved: HashMap<(String, String), NewestSave<bool>>,
    default_reactions: NewestSave<Vec<String>>,
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use gpui_kit::{AppContext as _, Entity, TestAppContext};
    use store::Store;

    use super::{
        ChannelShown, DefaultReactions, MessagePinned, MessageSaved, NameOfGroup,
        NotificationsOfChannel, SavedSetting, TeamShown,
    };
    use crate::app_state::{AppState, Mode, failing_test_engine};

    /// Quick choices, all refused. The engine stores the first one, as if Teams had taken it.
    fn goes_back<S: SavedSetting>(
        cx: &mut TestAppContext,
        app: &Entity<AppState>,
        setting: S,
        choices: &[S::Value],
    ) where
        S::Value: std::fmt::Debug,
    {
        let before = app.update(cx, |state, cx| {
            state.notice = None;
            let before = setting.shown(state).unwrap();
            for choice in choices {
                state.choose(setting.clone(), choice.clone(), cx);
                assert_eq!(setting.shown(state).as_ref(), Some(choice));
            }
            setting.show(state, &choices[0], cx);
            before
        });
        let end = Instant::now() + Duration::from_secs(10);
        while app.update(cx, |state, _| setting.save(state).newest().is_some()) {
            assert!(Instant::now() < end, "never answered");
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
        app.read_with(cx, |state, _| {
            assert_eq!(setting.shown(state), Some(before));
        });
    }

    #[gpui_kit::test]
    fn two_quick_choices_that_fail_go_back_to_the_first_value(cx: &mut TestAppContext) {
        use store::{ChannelNotificationLevel, ChannelNotifications};

        cx.executor().allow_parking();
        cx.update(gpui_kit::init);
        let store = Arc::new(Store::open_in_memory().unwrap());
        let team = store::TeamRecord {
            id: "t1".into(),
            name: "Team".into(),
        };
        let channel = store::ChannelRecord {
            id: "c1".into(),
            team_id: "t1".into(),
            name: "Plans".into(),
            membership_type: None,
            last_message_at: None,
            unread: false,
        };
        let group = store::ChatRecord {
            id: "group".into(),
            title: "Old".into(),
            kind: "group".into(),
            ..Default::default()
        };
        store.upsert_teams(&[team]).unwrap();
        store.upsert_channels(&[channel]).unwrap();
        store.upsert_chats(&[group]).unwrap();
        let engine = failing_test_engine(store.clone());
        let app = cx.new(|_| AppState::new(store, Mode::default()));
        app.update(cx, |state, cx| {
            state.engine = Some(engine);
            state.reload_sidebar(cx);
        });
        let replies = ChannelNotifications {
            include_replies: true,
            ..Default::default()
        };
        let off = ChannelNotifications::default().with_level(ChannelNotificationLevel::Off);
        goes_back(
            cx,
            &app,
            NotificationsOfChannel("c1".into()),
            &[replies, off],
        );
        let notice = |cx: &mut TestAppContext| app.read_with(cx, |state, _| state.notice.is_some());
        assert!(notice(cx));
        let names = ["First".to_owned(), "Second".to_owned()];
        goes_back(cx, &app, NameOfGroup("group".into()), &names);
        assert!(notice(cx));
        let reactions = [vec!["heart".to_owned()], vec!["laugh".to_owned()]];
        goes_back(cx, &app, DefaultReactions, &reactions);
        assert!(notice(cx));
        goes_back(cx, &app, ChannelShown("c1".into()), &[false]);
        assert!(notice(cx));
        goes_back(cx, &app, TeamShown("t1".into()), &[false]);
        assert!(notice(cx));
        let message = teams_core::SavedMessage {
            conversation_id: "group".into(),
            message_id: "1".into(),
            root_id: "1".into(),
            author_id: None,
            author_name: None,
            preview: String::new(),
            saved_at: chrono::Utc::now(),
            topic: None,
        };
        goes_back(cx, &app, MessageSaved(message), &[true]);
        assert!(notice(cx));
        for conversation in ["group", "c1"] {
            let pin = MessagePinned {
                conversation_id: conversation.into(),
                message_id: "1".into(),
                before: None,
            };
            goes_back(cx, &app, pin, &[true]);
            assert!(notice(cx));
        }
    }

    #[gpui_kit::test]
    fn only_a_post_in_a_channel_says_that_it_was_pinned(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let store = Arc::new(Store::open_in_memory().unwrap());
        crate::demo::seed(&store);
        let app = cx.new(|_| AppState::new(store, Mode::default()));
        app.update(cx, |state, cx| {
            state.reload_sidebar(cx);
            for (conversation, says_so) in [("demo-chat-jonas", false), ("demo-channel-1-1", true)]
            {
                let pin = MessagePinned::now(state, conversation, "1");
                pin.settled(state, &true, true, cx);
                assert_eq!(state.notice.take().is_some(), says_so, "{conversation}");
            }
        });
    }

    /// The first request fails, and then Teams has what was chosen last.
    #[gpui_kit::test]
    fn a_message_unpinned_and_pinned_again_at_once_stays_pinned(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(gpui_kit::init);
        let store = Arc::new(Store::open_in_memory().unwrap());
        let engine = failing_test_engine(store.clone());
        let app = cx.new(|_| AppState::new(store, Mode::default()));
        let key = ("chat".to_owned(), "b".to_owned());
        let mut before = Vec::new();
        app.update(cx, |state, cx| {
            state.engine = Some(engine);
            let pin = |id: &str| teams_core::PinnedMessage {
                message_id: id.into(),
                pinned_at: None,
                parent_id: Some("folder".into()),
            };
            before = ["a", "b"].map(pin).to_vec();
            state.store_pins("chat", before.clone(), cx);
            state.toggle_pinned("chat", "b", cx);
            state.toggle_pinned("chat", "b", cx);
            assert_eq!(
                state.setting_saves.message_pinned[&key].save.newest(),
                Some(&true)
            );
        });
        let end = Instant::now() + Duration::from_secs(10);
        while app.read_with(cx, |state, _| {
            state.setting_saves.message_pinned[&key]
                .save
                .newest()
                .is_some()
        }) {
            assert!(Instant::now() < end, "never answered");
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
        app.read_with(cx, |state, _| {
            assert_eq!(state.pinned_messages("chat"), before);
            assert!(state.notice.is_none(), "nothing changed in the end");
        });
    }

    #[gpui_kit::test]
    fn a_name_that_someone_else_gave_meanwhile_stays(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(gpui_kit::init);
        let store = Arc::new(Store::open_in_memory().unwrap());
        let group = |title: &str| store::ChatRecord {
            id: "group".into(),
            title: title.into(),
            kind: "group".into(),
            ..Default::default()
        };
        store.upsert_chats(&[group("Old")]).unwrap();
        let engine = failing_test_engine(store.clone());
        let app = cx.new(|_| AppState::new(store.clone(), Mode::default()));
        let setting = NameOfGroup("group".into());
        app.update(cx, |state, cx| {
            state.engine = Some(engine);
            state.choose(setting.clone(), "Mine".into(), cx);
            state.choose(setting.clone(), "Mine too".into(), cx);
            store.upsert_chats(&[group("Theirs")]).unwrap();
        });
        let end = Instant::now() + Duration::from_secs(10);
        while app.update(cx, |state, _| setting.save(state).newest().is_some()) {
            assert!(Instant::now() < end, "never answered");
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
        let shown = app.read_with(cx, |state, _| setting.shown(state));
        assert_eq!(shown.as_deref(), Some("Theirs"));
    }
}
