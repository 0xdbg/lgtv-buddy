use super::{AppsDialog, Command, Desktop, Dialog, Switch, TvState, Work, form::Field, style::*};
use crate::config::Device;
use gpui::{
    Context, Div, ElementId, ParentElement, Styled, div, img, prelude::FluentBuilder, px, relative,
    rgb,
};
use gpui_component::{
    Disableable,
    button::{Button, ButtonVariants},
    input::InputEvent,
};

fn section(icon_name: &'static str, title: &'static str) -> Div {
    row()
        .gap(px(9.))
        .child(icon(icon_name).size(px(19.)).text_color(rgb(ACCENT)))
        .child(heading(title, 16.))
}

impl Desktop {
    pub(super) fn dashboard(&self, device: &Device, cx: &mut Context<Self>) -> Div {
        let empty = TvState::default();
        let tv = self.tv.get(&device.name).unwrap_or(&empty);
        let busy = self.current_work.is_some();
        let header = row()
            .gap(px(10.))
            .when(tv.paired, |r| {
                r.child(img("images/tv.svg").w(px(120.)).h(px(72.)).mr(px(8.)))
            })
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(heading(display_name(&device.name), 28.).truncate())
                    .child(
                        row()
                            .gap(px(8.))
                            .child(dot(if tv.screen_on() { GREEN } else { MUTED }))
                            .child(caption(tv.status().to_owned()))
                            .when(device.manage, |r| r.child(caption("·  Managed"))),
                    ),
            )
            .when(tv.paired, |r| {
                r.child(
                    action("refresh", "Refresh", cx, |desktop, _, cx| {
                        desktop.start_selected(Work::Refresh, cx)
                    })
                    .icon(icon("refresh"))
                    .disabled(busy)
                    .ghost()
                    .compact(),
                )
            })
            .child(
                action("edit", "Edit TV", cx, |desktop, window, cx| {
                    if let Some(device) = desktop.selected_device() {
                        desktop.open_editor(device.into(), window, cx);
                    }
                })
                .icon(icon("edit"))
                .disabled(busy),
            );

        let mut layout = column()
            .w_full()
            .max_w(px(960.))
            .px(px(28.))
            .py(px(26.))
            .gap(px(22.))
            .child(header);
        if tv.paired {
            let controls = Controls { busy };
            layout = layout.child(
                div()
                    .flex()
                    .gap(px(18.))
                    .child(controls.display(device, tv, cx))
                    .child(controls.remote(cx)),
            );
        } else {
            layout = layout.child(
                column()
                    .items_center()
                    .pt(px(40.))
                    .child(img("images/tv.svg").w(px(260.)).h(px(156.)))
                    .child(heading("Pair your TV", 26.).mt(px(24.)))
                    .child(
                        caption("Keep the TV on and accept the pairing request with its remote.")
                            .mt(px(8.)),
                    )
                    .child(
                        action("pair", "Pair TV", cx, |desktop, _, cx| {
                            desktop.start_selected(Work::Pair, cx)
                        })
                        .primary()
                        .disabled(busy)
                        .mt(px(22.))
                        .w(px(140.))
                        .h(px(40.)),
                    ),
            );
        }
        let feedback = if let Some((name, note)) = &self.current_work {
            let text = if name == &device.name {
                (*note).to_owned()
            } else {
                format!("{} · {note}", display_name(name))
            };
            Some(caption(text).text_color(rgb(ACCENT)))
        } else if let Some(error) = &tv.error {
            Some(caption(error.clone()).text_color(rgb(RED)))
        } else {
            tv.notice.clone().map(caption)
        };
        layout.children(feedback)
    }

    fn open_apps(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if let Some(name) = self.selected.clone() {
            let search = Field::new(String::new(), "Search apps", window, cx);
            let subscription =
                cx.subscribe(search.state(), |desktop, input, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change)
                        && let Some(Dialog::Apps(dialog)) = &mut desktop.dialog
                    {
                        let query = input.read(cx).value();
                        if dialog.update_query(query.as_ref()) {
                            cx.notify();
                        }
                    }
                });
            self.dialog = Some(Dialog::Apps(AppsDialog::new(name, search, subscription)));
            self.start_selected(Work::Apps, cx);
        }
    }
}

struct Controls {
    busy: bool,
}

impl Controls {
    fn button(
        &self,
        id: impl Into<ElementId>,
        title: &'static str,
        cx: &mut Context<Desktop>,
        command: impl Fn() -> Command + 'static,
    ) -> Button {
        action(id, title, cx, move |desktop, _, cx| {
            desktop.start_selected(Work::Control(command()), cx);
        })
        .disabled(self.busy)
        .flex_1()
        .min_w_0()
        .compact()
        .h(px(38.))
    }

    fn display(&self, device: &Device, tv: &TvState, cx: &mut Context<Desktop>) -> Div {
        let inputs = (1..=4)
            .map(|input| {
                let title = ["1", "2", "3", "4"][input as usize - 1];
                self.button(("hdmi", input as usize), title, cx, move || Command::Hdmi {
                    input,
                })
                .tooltip(format!("Switch to HDMI {input}"))
            })
            .collect::<Vec<_>>();
        panel()
            .flex_1()
            .child(
                column()
                    .gap(px(12.))
                    .child(section("power", "Power"))
                    .child(
                        row()
                            .gap(px(8.))
                            .child(self.button("power-on", "Power on", cx, || Command::PowerOn))
                            .child(self.button("power-off", "Power off", cx, || Command::PowerOff)),
                    ),
            )
            .child(rule())
            .child(
                column().gap(px(12.)).child(section("tv", "Screen")).child(
                    row()
                        .gap(px(8.))
                        .child(self.button("screen-on", "Screen on", cx, || Command::ScreenOn))
                        .child(
                            self.button("screen-off", "Screen off", cx, || Command::ScreenOff)
                                .tooltip("Turn off the screen and keep audio playing"),
                        ),
                ),
            )
            .child(rule())
            .child(
                column()
                    .gap(px(12.))
                    .child(
                        row()
                            .justify_between()
                            .child(section("hdmi", "HDMI input"))
                            .when_some(device.hdmi, |r, input| {
                                r.child(caption(format!("HDMI {input} on wake")))
                            }),
                    )
                    .child(row().gap(px(8.)).children(inputs)),
            )
            .child(rule())
            .child(self.audio(tv, cx))
    }

    fn audio(&self, tv: &TvState, cx: &mut Context<Desktop>) -> Div {
        let muted = tv.mute == Some(true);
        let step = |id, delta, cx: &mut Context<Desktop>| {
            let level = tv.volume_step(delta);
            Button::new(id)
                .icon(icon(id))
                .size(px(36.))
                .disabled(self.busy || level.is_none())
                .tooltip(if delta > 0 {
                    "Volume up"
                } else {
                    "Volume down"
                })
                .on_click(cx.listener(move |desktop, _, _, cx| {
                    if level.is_some() {
                        desktop.start_selected(Work::Control(Command::Volume { level }), cx);
                    }
                }))
        };
        column()
            .gap(px(12.))
            .child(
                row()
                    .justify_between()
                    .child(section(if muted { "muted" } else { "volume" }, "Volume"))
                    .child(caption(
                        tv.volume
                            .map(|v| format!("{v}%"))
                            .unwrap_or_else(|| "Unavailable".into()),
                    )),
            )
            .child(
                row()
                    .gap(px(10.))
                    .child(step("minus", -5, cx))
                    .child(
                        div()
                            .flex_1()
                            .h(px(5.))
                            .rounded_full()
                            .bg(rgb(BUTTON))
                            .when_some(tv.volume, |bar, volume| {
                                bar.child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .w(relative(f32::from(volume) / 100.))
                                        .bg(rgb(if muted { MUTED } else { ACCENT })),
                                )
                            }),
                    )
                    .child(step("plus", 5, cx))
                    .child(
                        self.button(
                            "mute",
                            if muted { "Unmute" } else { "Mute" },
                            cx,
                            move || Command::Mute {
                                mode: if muted { Switch::Off } else { Switch::On },
                            },
                        )
                        .flex_none()
                        .flex_basis(px(78.)),
                    ),
            )
    }

    fn remote(&self, cx: &mut Context<Desktop>) -> Div {
        let key = |id, title, key: &'static str, cx: &mut Context<Desktop>| {
            self.button(id, title, cx, move || Command::Button { key: key.into() })
                .icon(icon(id))
        };
        panel()
            .w(px(254.))
            .flex_shrink_0()
            .child(section("remote", "Remote"))
            .child(
                column()
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .child(self.pad(cx)),
            )
            .child(
                row()
                    .gap(px(8.))
                    .child(key("back", "Back", "BACK", cx))
                    .child(key("home", "Home", "HOME", cx)),
            )
            .child(
                action("apps", "TV apps", cx, Desktop::open_apps)
                    .icon(icon("apps"))
                    .disabled(self.busy)
                    .h(px(40.))
                    .w_full(),
            )
    }

    fn pad(&self, cx: &mut Context<Desktop>) -> Div {
        let arrow = |id, key: &'static str, cx: &mut Context<Desktop>| {
            Button::new(id)
                .child(icon(id).size(px(23.)))
                .compact()
                .ghost()
                .size(px(52.))
                .rounded(px(26.))
                .disabled(self.busy)
                .on_click(cx.listener(move |desktop, _, _, cx| {
                    desktop.start_selected(Work::Control(Command::Button { key: key.into() }), cx);
                }))
        };
        column()
            .size(px(196.))
            .rounded_full()
            .bg(rgb(BUTTON))
            .items_center()
            .justify_between()
            .py(px(6.))
            .child(arrow("up", "UP", cx))
            .child(
                row()
                    .w_full()
                    .px(px(6.))
                    .justify_between()
                    .child(arrow("left", "LEFT", cx))
                    .child(
                        self.button("ok", "OK", cx, || Command::Button {
                            key: "ENTER".into(),
                        })
                        .flex_none()
                        .flex_basis(px(68.))
                        .h(px(68.))
                        .rounded(px(34.))
                        .primary(),
                    )
                    .child(arrow("right", "RIGHT", cx)),
            )
            .child(arrow("down", "DOWN", cx))
    }
}
