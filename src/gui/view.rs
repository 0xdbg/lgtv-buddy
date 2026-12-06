use super::{
    Command, Desktop, Dialog, Switch, Work,
    editor::DeviceDraft,
    form::{AutomationForm, Field},
    style::*,
};
use crate::{config::Device, webos::Client};
use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px, rgb, rgba,
};
use gpui_component::{
    Disableable,
    button::{Button, ButtonVariants},
};

fn action(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    enabled: bool,
    primary: bool,
    cx: &mut Context<Desktop>,
    f: impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
) -> Button {
    let button = Button::new(id).label(text).disabled(!enabled).h(px(36.));
    let button = if primary { button.primary() } else { button };
    button.on_click(cx.listener(move |desktop, _, window, cx| f(desktop, window, cx)))
}

fn control(
    id: &'static str,
    text: &'static str,
    enabled: bool,
    primary: bool,
    cx: &mut Context<Desktop>,
    command: impl Fn() -> Work + 'static,
) -> Button {
    action(id, text, enabled, primary, cx, move |desktop, _, cx| {
        desktop.start_selected(command(), cx);
    })
}

fn status_dot(color: u32) -> Div {
    div()
        .flex_shrink_0()
        .size(px(7.))
        .rounded_full()
        .bg(rgb(color))
}

fn status_tag(text: impl Into<SharedString>) -> Div {
    row()
        .rounded_full()
        .bg(rgb(TINT))
        .px(px(10.))
        .py(px(4.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(GREEN))
        .child(text.into())
}

fn display_name(name: &str) -> String {
    name.replace(['-', '_'], " ")
}

fn power_state(power: Option<&str>, paired: bool) -> (&str, bool) {
    match (power, paired) {
        (_, false) => ("Pairing required", false),
        (Some("Active"), true) => ("Display on", true),
        (Some("Screen Off"), true) => ("Screen off", false),
        (Some(state), true) => (state, false),
        _ => ("Status unavailable", false),
    }
}

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar = self.sidebar(cx);
        let main = self.main(cx);
        let overlay = self.overlay(cx);
        let needs_titlebar = matches!(
            window.window_decorations(),
            gpui::Decorations::Client { .. }
        ) && !window.is_fullscreen();
        column()
            .id("desktop")
            .relative()
            .size_full()
            .bg(rgb(CANVAS))
            .text_color(rgb(INK))
            .text_size(px(14.))
            .font_family("sans-serif")
            .on_key_down(cx.listener(|desktop, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && desktop.dialog.is_some() {
                    desktop.close(cx);
                }
            }))
            .when(needs_titlebar, |root| root.child(window_controls(window)))
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .child(sidebar)
                    .child(main),
            )
            .children(overlay)
    }
}

fn window_controls(window: &Window) -> impl IntoElement {
    let zoom = if window.is_maximized() {
        "Restore"
    } else {
        "Maximize"
    };
    row()
        .h(px(36.))
        .flex_shrink_0()
        .pr(px(6.))
        .bg(rgb(RAIL))
        .border_b_1()
        .border_color(rgb(BORDER))
        .child(
            div()
                .h_full()
                .flex_1()
                .on_mouse_down(MouseButton::Left, |event, window, _| {
                    if event.click_count == 2 {
                        window.zoom_window();
                    } else {
                        window.start_window_move();
                    }
                }),
        )
        .child(
            Button::new("window-minimize")
                .label("−")
                .ghost()
                .tooltip("Minimize")
                .h(px(28.))
                .on_click(|_, window, _| window.minimize_window()),
        )
        .child(
            Button::new("window-zoom")
                .label("□")
                .ghost()
                .tooltip(zoom)
                .h(px(28.))
                .on_click(|_, window, _| window.zoom_window()),
        )
        .child(
            Button::new("window-close")
                .label("×")
                .ghost()
                .tooltip("Close")
                .h(px(28.))
                .on_click(|_, window, _| window.remove_window()),
        )
}

impl Desktop {
    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let can_edit = self.current_work.is_none() && self.load_error.is_none();
        let devices = self
            .config
            .devices
            .iter()
            .map(|device| {
                let name = device.name.clone();
                let active = Some(&name) == self.selected.as_ref();
                let pair = Client::is_paired(device, &self.state_dir).unwrap_or_default();
                let (_, on) =
                    power_state(self.tv.get(&name).and_then(|tv| tv.power.as_deref()), pair);
                row()
                    .id(SharedString::from(format!("tv-{name}")))
                    .gap(px(10.))
                    .w_full()
                    .h(px(62.))
                    .px(px(12.))
                    .rounded(px(11.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(rgb(if active { 0xc3d6c6 } else { RAIL }))
                    .bg(rgb(if active { 0xdce9dd } else { RAIL }))
                    .hover(|style| style.bg(rgb(0xdce9dd)))
                    .on_click(
                        cx.listener(move |desktop, _, _, cx| desktop.select(name.clone(), cx)),
                    )
                    .child(status_dot(if on { 0x3e875d } else { 0x98a99c }))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap(px(3.))
                            .child(label(display_name(&device.name)).truncate())
                            .child(caption(device.address.to_string()).truncate()),
                    )
            })
            .collect::<Vec<_>>();
        column()
            .w(px(224.))
            .flex_shrink_0()
            .h_full()
            .bg(rgb(RAIL))
            .border_r_1()
            .border_color(rgb(BORDER))
            .px(px(17.))
            .pt(px(24.))
            .pb(px(17.))
            .child(
                row()
                    .gap(px(11.))
                    .px(px(3.))
                    .child(
                        div()
                            .relative()
                            .flex_shrink_0()
                            .size(px(34.))
                            .rounded(px(10.))
                            .bg(rgb(GREEN))
                            .child(
                                div()
                                    .absolute()
                                    .left(px(8.))
                                    .top(px(9.))
                                    .w(px(18.))
                                    .h(px(12.))
                                    .rounded(px(2.))
                                    .border_1()
                                    .border_color(rgb(0xd4edce)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(15.))
                                    .top(px(21.))
                                    .w(px(4.))
                                    .h(px(3.))
                                    .bg(rgb(0xd4edce)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(12.))
                                    .top(px(24.))
                                    .w(px(10.))
                                    .h(px(1.))
                                    .bg(rgb(0xd4edce)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("LGTV Buddy"),
                    ),
            )
            .child(
                row()
                    .justify_between()
                    .mt(px(39.))
                    .mb(px(10.))
                    .px(px(3.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(MUTED))
                            .child("YOUR TVS"),
                    )
                    .child(
                        action("add", "Add", can_edit, false, cx, |desktop, window, cx| {
                            desktop.add_at(None, window, cx);
                        })
                        .compact()
                        .h(px(29.)),
                    ),
            )
            .child(
                column()
                    .id("tv-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap(px(5.))
                    .when(devices.is_empty(), |view| {
                        view.child(caption("No TVs added"))
                    })
                    .children(devices),
            )
            .child(
                column()
                    .gap(px(8.))
                    .pt(px(13.))
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .child(
                        action(
                            "discover",
                            "Discover TVs",
                            can_edit,
                            false,
                            cx,
                            |desktop, _, cx| desktop.scan(cx),
                        )
                        .w_full(),
                    )
                    .child(
                        action(
                            "settings",
                            "Automation settings",
                            can_edit,
                            false,
                            cx,
                            |desktop, window, cx| {
                                desktop.form_error = None;
                                desktop.dialog = Some(Dialog::Settings(AutomationForm::new(
                                    (&desktop.config.automation).into(),
                                    window,
                                    cx,
                                )));
                                cx.notify();
                            },
                        )
                        .ghost()
                        .w_full(),
                    ),
            )
    }

    fn main(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let content = if let Some(error) = &self.load_error {
            card()
                .child(section_title("Configuration unavailable"))
                .child(caption(error.clone()))
                .child(action(
                    "reload-broken",
                    "Reload configuration",
                    true,
                    true,
                    cx,
                    |desktop, _, cx| {
                        desktop.reload(cx);
                        cx.notify();
                    },
                ))
        } else if let Some(device) = self.selected_device() {
            self.dashboard(device, cx)
        } else {
            card()
                .max_w(px(560.))
                .mt(px(68.))
                .child(
                    div()
                        .text_size(px(31.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Add your LG TV"),
                )
                .child(caption(
                    "Turn on the TV and connect it to the same network as this computer.",
                ))
                .child(
                    row()
                        .gap(px(9.))
                        .pt(px(7.))
                        .child(action(
                            "empty-discover",
                            "Discover TVs",
                            true,
                            true,
                            cx,
                            |desktop, _, cx| desktop.scan(cx),
                        ))
                        .child(action(
                            "empty-add",
                            "Add by IP",
                            true,
                            false,
                            cx,
                            |desktop, window, cx| desktop.add_at(None, window, cx),
                        )),
                )
        };
        column()
            .id("main")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .items_center()
            .child(
                column()
                    .w_full()
                    .max_w(px(1000.))
                    .px(px(30.))
                    .py(px(26.))
                    .child(content),
            )
    }

    fn dashboard(&self, device: &Device, cx: &mut Context<Self>) -> Div {
        let empty = super::TvState::default();
        let tv = self.tv.get(&device.name).unwrap_or(&empty);
        let paired = Client::is_paired(device, &self.state_dir).unwrap_or_default();
        let enabled = self.current_work.is_none();
        let (display, on) = power_state(tv.power.as_deref(), paired);
        let window_name = display_name(&device.name);
        let snapshot = DeviceDraft::from(device);
        column()
            .gap(px(17.))
            .w_full()
            .child(
                row()
                    .justify_between()
                    .gap(px(14.))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(34.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(window_name),
                            )
                            .child(
                                row()
                                    .gap(px(7.))
                                    .child(caption(device.address.to_string()))
                                    .when(device.manage, |r| {
                                        r.child(caption("·"))
                                            .child(caption("Managed by system service"))
                                    }),
                            ),
                    )
                    .child(
                        row()
                            .gap(px(8.))
                            .child(control(
                                "refresh",
                                "Refresh",
                                enabled && paired,
                                false,
                                cx,
                                || Work::Refresh,
                            ))
                            .child(action(
                                "edit",
                                "Edit TV",
                                enabled,
                                false,
                                cx,
                                move |desktop, window, cx| {
                                    desktop.open_editor(snapshot.clone(), window, cx);
                                },
                            )),
                    ),
            )
            .child(
                row()
                    .min_h(px(105.))
                    .rounded(px(18.))
                    .px(px(23.))
                    .py(px(17.))
                    .bg(rgb(DARK))
                    .text_color(rgb(0xf6faf4))
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        column()
                            .gap(px(6.))
                            .flex_1()
                            .min_w_0()
                            .child(
                                row()
                                    .gap(px(8.))
                                    .text_size(px(12.))
                                    .text_color(rgb(MINT))
                                    .child(status_dot(if on { MINT } else { 0xb9c7bc }))
                                    .child(if paired {
                                        "Paired over LAN"
                                    } else {
                                        "TV setup"
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(25.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(display.to_owned()),
                            ),
                    )
                    .child(if paired {
                        row()
                            .gap(px(8.))
                            .child(control(
                                "power-off",
                                "Power off",
                                enabled,
                                false,
                                cx,
                                || Work::Control(Command::PowerOff, "Power off sent."),
                            ))
                            .child(control("power-on", "Power on", enabled, true, cx, || {
                                Work::Control(Command::PowerOn, "TV is awake.")
                            }))
                    } else {
                        row().child(control("pair", "Pair TV", enabled, true, cx, || Work::Pair))
                    }),
            )
            .when_some(self.current_work.as_ref(), |layout, (name, note)| {
                let text = if name == &device.name {
                    (*note).to_owned()
                } else {
                    format!("{} · {note}", display_name(name))
                };
                layout.child(
                    row()
                        .gap(px(8.))
                        .child(status_dot(0x7d9168))
                        .child(caption(text)),
                )
            })
            .when_some(tv.notice.as_ref(), |layout, (notice, error)| {
                layout.child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(if *error { RED } else { GREEN }))
                        .child(notice.clone()),
                )
            })
            .when(!paired, |layout| {
                layout.child(caption(
                    "Keep the TV awake and accept the pairing request with its remote.",
                ))
            })
            .when(paired, |layout| {
                layout.child(
                    row()
                        .items_start()
                        .gap(px(16.))
                        .child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .gap(px(14.))
                                .child(self.display_card(device, enabled, cx))
                                .child(self.audio_card(tv, enabled, cx)),
                        )
                        .child(self.remote_card(enabled, cx)),
                )
            })
    }

    fn display_card(&self, device: &Device, enabled: bool, cx: &mut Context<Self>) -> Div {
        let inputs = (1..=4)
            .map(|input| {
                action(
                    ("hdmi", input as usize),
                    format!("HDMI {input}"),
                    enabled,
                    false,
                    cx,
                    move |desktop, _, cx| {
                        desktop.start_selected(
                            Work::Control(Command::Hdmi { input }, "HDMI input selected."),
                            cx,
                        );
                    },
                )
                .flex_1()
                .min_w_0()
                .compact()
            })
            .collect::<Vec<_>>();
        card()
            .child(
                row()
                    .justify_between()
                    .gap(px(8.))
                    .child(section_title("Display"))
                    .when_some(device.hdmi, |row, input| {
                        row.child(status_tag(format!("Preferred HDMI {input}")))
                    }),
            )
            .child(
                row()
                    .gap(px(8.))
                    .child(
                        control("screen-on", "Screen on", enabled, false, cx, || {
                            Work::Control(Command::ScreenOn, "Screen turned on.")
                        })
                        .flex_1(),
                    )
                    .child(
                        control("screen-off", "Screen off", enabled, false, cx, || {
                            Work::Control(Command::ScreenOff, "Screen turned off.")
                        })
                        .flex_1(),
                    ),
            )
            .child(horizontal_rule())
            .child(
                column()
                    .gap(px(7.))
                    .child(caption("Switch input"))
                    .child(row().gap(px(6.)).children(inputs)),
            )
    }

    fn audio_card(&self, tv: &super::TvState, enabled: bool, cx: &mut Context<Self>) -> Div {
        let volume = tv.volume;
        let muted = tv.mute == Some(true);
        let step = move |amount: i16, desktop: &mut Desktop, cx: &mut Context<Self>| {
            if let Some(volume) = volume {
                let level = (i16::from(volume) + amount).clamp(0, 100) as u8;
                if level != volume {
                    desktop.start_selected(
                        Work::Control(Command::Volume { level: Some(level) }, "Volume set."),
                        cx,
                    );
                }
            }
        };
        card()
            .child(row().justify_between().child(section_title("Audio")).child(
                if let Some(level) = volume {
                    status_tag(format!("{level}%"))
                } else {
                    status_tag("Volume unavailable")
                },
            ))
            .when_some(volume, |view, level| {
                view.child(
                    div()
                        .relative()
                        .h(px(5.))
                        .rounded_full()
                        .w_full()
                        .bg(rgb(0xe4ebe2))
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .w(gpui::relative(f32::from(level) / 100.))
                                .bg(rgb(0x638d69)),
                        ),
                )
            })
            .child(
                row()
                    .gap(px(7.))
                    .child(
                        action(
                            "vm",
                            "−",
                            enabled && volume.is_some_and(|level| level > 0),
                            false,
                            cx,
                            move |desktop, _, cx| step(-5, desktop, cx),
                        )
                        .flex_1(),
                    )
                    .child(
                        action(
                            "vp",
                            "+",
                            enabled && volume.is_some_and(|level| level < 100),
                            false,
                            cx,
                            move |desktop, _, cx| step(5, desktop, cx),
                        )
                        .flex_1(),
                    )
                    .child(
                        action(
                            "mute",
                            if muted { "Unmute" } else { "Mute" },
                            enabled,
                            false,
                            cx,
                            move |desktop, _, cx| {
                                let mode = if muted { Switch::Off } else { Switch::On };
                                desktop.start_selected(
                                    Work::Control(Command::Mute { mode }, "Audio updated."),
                                    cx,
                                );
                            },
                        )
                        .flex_1(),
                    ),
            )
    }

    fn remote_card(&self, enabled: bool, cx: &mut Context<Self>) -> Div {
        let key = |id, text, key: &'static str, cx: &mut Context<Self>| {
            control(id, text, enabled, false, cx, move || {
                Work::Control(
                    Command::Button {
                        key: key.to_owned(),
                    },
                    "Remote button sent.",
                )
            })
            .w(px(57.))
            .h(px(42.))
        };
        card()
            .w(px(273.))
            .flex_shrink_0()
            .child(section_title("Remote"))
            .child(
                column()
                    .items_center()
                    .gap(px(7.))
                    .px(px(3.))
                    .pt(px(6.))
                    .pb(px(10.))
                    .child(key("up", "↑", "UP", cx))
                    .child(
                        row()
                            .gap(px(7.))
                            .child(key("left", "←", "LEFT", cx))
                            .child(key("ok", "OK", "ENTER", cx))
                            .child(key("right", "→", "RIGHT", cx)),
                    )
                    .child(key("down", "↓", "DOWN", cx)),
            )
            .child(horizontal_rule())
            .child(
                row()
                    .gap(px(7.))
                    .child(
                        control("back", "Back", enabled, false, cx, || {
                            Work::Control(
                                Command::Button { key: "BACK".into() },
                                "Remote button sent.",
                            )
                        })
                        .flex_1(),
                    )
                    .child(
                        control("home", "Home", enabled, false, cx, || {
                            Work::Control(
                                Command::Button { key: "HOME".into() },
                                "Remote button sent.",
                            )
                        })
                        .flex_1(),
                    ),
            )
            .child(
                action(
                    "apps",
                    "TV apps",
                    enabled,
                    false,
                    cx,
                    |desktop, window, cx| {
                        if let Some(device) = desktop.selected_device() {
                            let search = Field::new(String::new(), "Search apps", window, cx);
                            cx.observe(search.state(), |_, _, cx| cx.notify()).detach();
                            desktop.dialog = Some(Dialog::Apps {
                                name: device.name.clone(),
                                apps: None,
                                search,
                            });
                            desktop.start_selected(Work::Apps, cx);
                        }
                    },
                )
                .w_full(),
            )
    }

    fn overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.dialog.as_ref()?;
        let (title, body, save) = match dialog {
            Dialog::Device(form) => (
                if form.draft.original.is_some() { "Edit TV" } else { "Add a TV" }.to_owned(),
                self.device_form(form, cx),
                Some("Save TV"),
            ),
            Dialog::Settings(form) => (
                "Automation settings".to_owned(),
                column().gap(px(12.))
                    .child(form.render())
                    .child(action("wake-start", if form.draft.wake_on_start { "Wake at service start: on" } else { "Wake at service start: off" }, true, false, cx,
                        |desktop, _, cx| if let Some(Dialog::Settings(form)) = &mut desktop.dialog {
                            form.draft.wake_on_start = !form.draft.wake_on_start;
                            cx.notify();
                        }))
                    .child(caption("The system service must read this configuration for these settings to take effect."))
                    .child(caption(self.file.path.display().to_string()))
                    .child(action("reload", "Reload configuration", self.current_work.is_none(), false, cx,
                        |desktop, _, cx| { desktop.reload(cx); desktop.close(cx); })),
                Some("Save settings"),
            ),
            Dialog::Discover => ("Discover TVs".to_owned(), self.scan_results(cx), None),
            Dialog::Remove(name) => (
                format!("Remove {}?", display_name(name)),
                column().child(caption("This removes the TV from this configuration.")),
                Some("Remove TV"),
            ),
            Dialog::Apps { name, apps, search } => {
                let query = search.value(cx).to_lowercase();
                let mut body = column().gap(px(10.)).child(search.render("Search installed apps", false));
                match apps {
                    None => body = body.child(caption("Reading the TV’s app list…")),
                    Some(apps) => {
                        let found = apps.iter().filter(|app| app.title.to_lowercase().contains(query.trim())).enumerate()
                            .map(|(index, app)| {
                                let id = app.id.clone();
                                action(("app", index), app.title.clone(), self.current_work.is_none(), false, cx,
                                    move |desktop, _, cx| {
                                        desktop.close(cx);
                                        desktop.start_selected(Work::Control(Command::Launch { id: id.clone() }, "App opened."), cx);
                                    }).w_full()
                            }).collect::<Vec<_>>();
                        body = if found.is_empty() { body.child(caption("No matching apps.")) } else { body.children(found) };
                    }
                }
                (format!("Apps on {}", display_name(name)), body, None)
            }
        };
        let buttons = row()
            .justify_end()
            .gap(px(8.))
            .child(action(
                "dialog-close",
                if save.is_some() { "Cancel" } else { "Close" },
                true,
                false,
                cx,
                |desktop, _, cx| desktop.close(cx),
            ))
            .when_some(save, |bar, label| {
                bar.child(action(
                    "dialog-save",
                    label,
                    self.current_work.is_none(),
                    !matches!(dialog, Dialog::Remove(_)),
                    cx,
                    |desktop, _, cx| desktop.save(cx),
                ))
            });
        Some(
            div()
                .id("overlay")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x16271c6b))
                .flex()
                .items_center()
                .justify_center()
                .p(px(22.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    card()
                        .w(px(515.))
                        .max_h(gpui::relative(1.))
                        .shadow_lg()
                        .child(section_title_static(title))
                        .child(
                            column()
                                .id("dialog-body")
                                .min_h_0()
                                .overflow_y_scroll()
                                .pr(px(2.))
                                .child(body),
                        )
                        .when_some(self.form_error.as_ref(), |view, error| {
                            view.child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(rgb(RED))
                                    .child(error.clone()),
                            )
                        })
                        .child(horizontal_rule())
                        .child(buttons),
                )
                .into_any_element(),
        )
    }

    fn device_form(&self, form: &super::form::DeviceForm, cx: &mut Context<Self>) -> Div {
        let hdmi = std::iter::once(None)
            .chain((1..=4).map(Some))
            .map(|input| {
                action(
                    ("preferred-hdmi", input.unwrap_or(0) as usize),
                    input
                        .map(|input| input.to_string())
                        .unwrap_or("None".to_owned()),
                    true,
                    form.draft.hdmi == input,
                    cx,
                    move |desktop, _, cx| {
                        if let Some(Dialog::Device(form)) = &mut desktop.dialog {
                            form.draft.hdmi = input;
                            cx.notify();
                        }
                    },
                )
            })
            .collect::<Vec<_>>();
        column()
            .gap(px(12.))
            .child(
                row()
                    .gap(px(10.))
                    .child(
                        form.name
                            .render("Device name", form.draft.original.is_some()),
                    )
                    .child(form.address.render("IPv4 address", false)),
            )
            .child(form.macs.render("MAC addresses for Wake-on-LAN", false))
            .child(
                column()
                    .gap(px(6.))
                    .child(label("Preferred HDMI input"))
                    .child(row().gap(px(6.)).children(hdmi)),
            )
            .child(
                row()
                    .gap(px(7.))
                    .child(action(
                        "manage",
                        if form.draft.manage {
                            "System service: on"
                        } else {
                            "System service: off"
                        },
                        true,
                        false,
                        cx,
                        |desktop, _, cx| {
                            if let Some(Dialog::Device(form)) = &mut desktop.dialog {
                                form.draft.manage = !form.draft.manage;
                                cx.notify();
                            }
                        },
                    ))
                    .child(action(
                        "guard",
                        if form.draft.guard {
                            "HDMI guard: on"
                        } else {
                            "HDMI guard: off"
                        },
                        form.draft.hdmi.is_some(),
                        false,
                        cx,
                        |desktop, _, cx| {
                            if let Some(Dialog::Device(form)) = &mut desktop.dialog {
                                form.draft.guard = !form.draft.guard;
                                cx.notify();
                            }
                        },
                    )),
            )
            .child(
                action(
                    "advanced",
                    if form.advanced {
                        "Hide advanced settings"
                    } else {
                        "Advanced settings"
                    },
                    true,
                    false,
                    cx,
                    |desktop, _, cx| {
                        if let Some(Dialog::Device(form)) = &mut desktop.dialog {
                            form.advanced = !form.advanced;
                            cx.notify();
                        }
                    },
                )
                .ghost(),
            )
            .when(form.advanced, |body| {
                body.child(form.connector.render("DRM connector", false))
                    .child(
                        row()
                            .gap(px(10.))
                            .child(form.port.render("WebSocket port", false))
                            .child(form.wake_to.render("Wake destination", false)),
                    )
                    .child(action(
                        "plaintext",
                        if form.draft.plaintext {
                            "Connection: unencrypted"
                        } else {
                            "Connection: TLS"
                        },
                        true,
                        false,
                        cx,
                        |desktop, _, cx| {
                            if let Some(Dialog::Device(form)) = &mut desktop.dialog {
                                form.draft.plaintext = !form.draft.plaintext;
                                cx.notify();
                            }
                        },
                    ))
            })
            .when_some(form.draft.original.as_ref(), |body, name| {
                let name = name.clone();
                body.child(
                    row()
                        .gap(px(8.))
                        .child(action(
                            "repair",
                            "Pair again",
                            self.current_work.is_none(),
                            false,
                            cx,
                            |desktop, _, cx| {
                                desktop.close(cx);
                                desktop.start_selected(Work::Pair, cx);
                            },
                        ))
                        .child(
                            action(
                                "remove",
                                "Remove TV…",
                                self.current_work.is_none(),
                                false,
                                cx,
                                move |desktop, _, cx| {
                                    desktop.form_error = None;
                                    desktop.dialog = Some(Dialog::Remove(name.clone()));
                                    cx.notify();
                                },
                            )
                            .ghost(),
                        ),
                )
            })
    }

    fn scan_results(&self, cx: &mut Context<Self>) -> Div {
        let mut results = column().gap(px(9.));
        if self.scanning {
            results = results.child(caption("Scanning the local network…"));
        } else {
            match &self.discovered {
                Some(Ok(addresses)) if addresses.is_empty() => {
                    results = results.child(caption(
                        "No TVs responded. Keep the TV awake or enter its IP address.",
                    ));
                }
                Some(Ok(addresses)) => {
                    for (i, &address) in addresses.iter().enumerate() {
                        let known = self
                            .config
                            .devices
                            .iter()
                            .any(|device| device.address == address);
                        results = results.child(
                            row()
                                .justify_between()
                                .gap(px(8.))
                                .child(label(address.to_string()))
                                .child(action(
                                    ("found", i),
                                    if known { "Already added" } else { "Add TV" },
                                    !known,
                                    !known,
                                    cx,
                                    move |desktop, window, cx| {
                                        desktop.add_at(Some(address), window, cx)
                                    },
                                )),
                        );
                    }
                }
                Some(Err(error)) => results = results.child(caption(format!("{error:#}"))),
                None => {}
            }
        }
        results.child(
            row()
                .gap(px(8.))
                .pt(px(6.))
                .child(action(
                    "manual",
                    "Add by IP",
                    true,
                    true,
                    cx,
                    |desktop, window, cx| desktop.add_at(None, window, cx),
                ))
                .child(action(
                    "scan-again",
                    "Scan again",
                    !self.scanning,
                    false,
                    cx,
                    |desktop, _, cx| desktop.scan(cx),
                )),
        )
    }
}

fn section_title_static(text: String) -> Div {
    div()
        .text_size(px(23.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}
