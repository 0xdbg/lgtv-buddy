use super::{
    editor::{AutomationDraft, DeviceDraft},
    style::{caption, column, label},
};
use anyhow::Result;
use gpui::{App, AppContext, Div, Entity, ParentElement, Styled, Window, px};
use gpui_component::input::{Input, InputState};

pub struct Field(Entity<InputState>);

impl Field {
    pub fn new(value: String, hint: &'static str, window: &mut Window, cx: &mut App) -> Self {
        Self(cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(value)
                .placeholder(hint)
        }))
    }

    pub fn state(&self) -> &Entity<InputState> {
        &self.0
    }

    pub fn value(&self, cx: &App) -> String {
        self.0.read(cx).value().to_string()
    }

    pub fn render(&self, title: &'static str, disabled: bool) -> Div {
        column()
            .gap(px(5.))
            .flex_1()
            .min_w_0()
            .child(label(title))
            .child(Input::new(&self.0).disabled(disabled))
    }
}

pub struct DeviceForm {
    pub draft: DeviceDraft,
    pub name: Field,
    pub address: Field,
    pub macs: Field,
    pub connector: Field,
    pub port: Field,
    pub wake_to: Field,
    pub advanced: bool,
}

impl DeviceForm {
    pub fn new(draft: DeviceDraft, window: &mut Window, cx: &mut App) -> Self {
        Self {
            name: Field::new(draft.name.clone(), "Living-room", window, cx),
            address: Field::new(draft.address.clone(), "192.168.1.50", window, cx),
            macs: Field::new(draft.macs.clone(), "00:11:22:33:44:55", window, cx),
            connector: Field::new(draft.connector.clone(), "card1-HDMI-A-1", window, cx),
            port: Field::new(draft.port.clone(), "Default", window, cx),
            wake_to: Field::new(draft.wake_to.clone(), "255.255.255.255:9", window, cx),
            advanced: false,
            draft,
        }
    }

    pub fn build(&self, cx: &App) -> Result<crate::config::Device> {
        let mut draft = self.draft.clone();
        draft.name = self.name.value(cx);
        draft.address = self.address.value(cx);
        draft.macs = self.macs.value(cx);
        draft.connector = self.connector.value(cx);
        draft.port = self.port.value(cx);
        draft.wake_to = self.wake_to.value(cx);
        draft.build()
    }
}

pub struct AutomationForm {
    pub draft: AutomationDraft,
    pub idle: Field,
}

impl AutomationForm {
    pub fn new(draft: AutomationDraft, window: &mut Window, cx: &mut App) -> Self {
        Self {
            idle: Field::new(draft.idle_seconds.clone(), "Disabled", window, cx),
            draft,
        }
    }

    pub fn build(&self, cx: &App) -> Result<crate::config::Automation> {
        let mut draft = self.draft.clone();
        draft.idle_seconds = self.idle.value(cx);
        draft.build()
    }

    pub fn render(&self) -> Div {
        column()
            .gap(px(8.))
            .child(self.idle.render("Blank after inactivity (seconds)", false))
            .child(caption(
                "Requires idle reporting from your desktop session.",
            ))
    }
}
