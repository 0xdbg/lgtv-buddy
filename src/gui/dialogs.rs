use super::{
    AppsDialog, Command, Desktop, Dialog, Work,
    form::{AutomationForm, DeviceForm},
    style::*,
};
use gpui::{
    AnyElement, Context, Div, Focusable, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px, rgb, rgba,
    uniform_list,
};
use gpui_component::{Disableable, button::ButtonVariants, switch::Switch};
use std::ops::Range;

const APP_LIST_HEIGHT: f32 = 278.;
const APP_ROW_GAP: f32 = 6.;
const APP_ROW_HEIGHT: f32 = 36. + APP_ROW_GAP;

impl Desktop {
    pub(super) fn overlay(
        &self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dialog = self.dialog.as_ref()?;
        let focus = window.use_keyed_state("dialog-focus", cx, |window, cx| {
            let focus = cx.focus_handle();
            if let Dialog::Apps(dialog) = dialog {
                dialog
                    .search
                    .state()
                    .read(cx)
                    .focus_handle(cx)
                    .focus(window);
            } else {
                focus.focus(window);
            }
            focus
        });
        let (title, body, save) = match dialog {
            Dialog::Device(form) => (
                if form.draft.original.is_some() {
                    "Edit TV"
                } else {
                    "Add a TV"
                }
                .to_owned(),
                self.device_form(form, cx),
                Some("Save TV"),
            ),
            Dialog::Settings(form) => (
                "Automation settings".to_owned(),
                self.settings_form(form, cx),
                Some("Save settings"),
            ),
            Dialog::Discover => ("Discover TVs".to_owned(), self.scan_results(cx), None),
            Dialog::Remove(name) => (
                "Remove TV?".to_owned(),
                column().child(caption(format!(
                    "This removes {} from this configuration.",
                    display_name(name)
                ))),
                Some("Remove TV"),
            ),
            Dialog::Apps(dialog) => (
                format!("Apps on {}", display_name(&dialog.name)),
                self.app_list(dialog, cx),
                None,
            ),
        };
        let buttons = row()
            .justify_end()
            .gap(px(8.))
            .child(
                action(
                    "dialog-close",
                    if save.is_some() { "Cancel" } else { "Close" },
                    cx,
                    |desktop, _, cx| desktop.close(cx),
                )
                .ghost(),
            )
            .when_some(save, |bar, label| {
                let save = action("dialog-save", label, cx, |desktop, _, cx| desktop.save(cx))
                    .disabled(self.current_work.is_some());
                bar.child(if matches!(dialog, Dialog::Remove(_)) {
                    save.danger()
                } else {
                    save.primary()
                })
            });
        Some(
            div()
                .id("overlay")
                .track_focus(focus.read(cx))
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x030409b0))
                .flex()
                .items_center()
                .justify_center()
                .p(px(22.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    panel()
                        .w(px(515.))
                        .max_h(gpui::relative(1.))
                        .shadow_lg()
                        .child(heading(title, 22.).truncate())
                        .child(
                            column()
                                .id("dialog-body")
                                .min_h_0()
                                .overflow_y_scroll()
                                .p(px(2.))
                                .child(body),
                        )
                        .when_some(self.form_error.as_ref(), |view, error| {
                            view.child(caption(error.clone()).text_color(rgb(RED)))
                        })
                        .child(rule())
                        .child(buttons),
                )
                .into_any_element(),
        )
    }

    fn settings_form(&self, form: &AutomationForm, cx: &mut Context<Self>) -> Div {
        column()
            .gap(px(16.))
            .child(form.render())
            .child(
                Switch::new("wake-start")
                    .label("Wake TVs when the service starts")
                    .checked(form.draft.wake_on_start)
                    .on_click(cx.listener(|desktop, checked, _, cx| {
                        if let Some(Dialog::Settings(form)) = &mut desktop.dialog {
                            form.draft.wake_on_start = *checked;
                            cx.notify();
                        }
                    })),
            )
            .child(rule())
            .child(caption(
                "The system service must use this configuration for these settings to take effect.",
            ))
            .child(caption(self.file.path.display().to_string()))
            .child(
                action("reload", "Reload configuration", cx, |desktop, _, cx| {
                    desktop.reload(cx);
                    desktop.close(cx);
                })
                .icon(icon("refresh")),
            )
    }

    fn app_list(&self, dialog: &AppsDialog, cx: &mut Context<Self>) -> Div {
        let body = column()
            .gap(px(10.))
            .child(dialog.search.render("Search installed apps", false));
        let Some(catalog) = dialog.apps.as_ref() else {
            return body.child(
                column()
                    .h(px(APP_LIST_HEIGHT))
                    .flex_shrink_0()
                    .child(caption("Reading the TV’s app list…")),
            );
        };
        let count = catalog.len();
        if count == 0 {
            return body.child(
                column()
                    .h(px(APP_LIST_HEIGHT))
                    .flex_shrink_0()
                    .child(caption("No matching apps.")),
            );
        }
        let list = uniform_list(
            "app-results",
            count,
            cx.processor(|desktop, range: Range<usize>, _, cx| {
                let Some(Dialog::Apps(dialog)) = &desktop.dialog else {
                    return Vec::new();
                };
                let Some(catalog) = dialog.apps.as_ref() else {
                    return Vec::new();
                };
                range
                    .filter_map(|row| {
                        let (index, app) = catalog.get(row)?;
                        let id = app.id.clone();
                        Some(
                            div()
                                .h(px(APP_ROW_HEIGHT))
                                .w_full()
                                .pb(px(APP_ROW_GAP))
                                .child(
                                    action(
                                        ("app", index),
                                        app.title.clone(),
                                        cx,
                                        move |desktop, _, cx| {
                                            desktop.close(cx);
                                            desktop.start_selected(
                                                Work::Control(Command::Launch { id: id.clone() }),
                                                cx,
                                            );
                                        },
                                    )
                                    .justify_start()
                                    .w_full(),
                                ),
                        )
                    })
                    .collect()
            }),
        )
        .h(px(APP_LIST_HEIGHT))
        .w_full()
        .flex_shrink_0()
        .track_scroll(dialog.scroll.clone());
        body.child(list)
    }

    fn device_form(&self, form: &DeviceForm, cx: &mut Context<Self>) -> Div {
        let tab = |id, title, advanced, cx: &mut Context<Self>| {
            let button = action(id, title, cx, move |desktop, _, cx| {
                desktop.update_form(cx, |form| form.advanced = advanced)
            })
            .flex_1();
            if form.advanced == advanced {
                button
            } else {
                button.ghost()
            }
        };
        column()
            .min_h(px(338.))
            .gap(px(16.))
            .child(
                row()
                    .rounded(px(10.))
                    .p(px(3.))
                    .bg(rgb(CANVAS))
                    .child(tab("general", "General", false, cx))
                    .child(tab("advanced", "Advanced", true, cx)),
            )
            .child(if form.advanced {
                Self::advanced_settings(form, cx)
            } else {
                Self::general_settings(form, cx)
            })
    }

    fn general_settings(form: &DeviceForm, cx: &mut Context<Self>) -> Div {
        let hdmi = std::iter::once(None).chain((1..=4).map(Some)).map(|input| {
            let button = action(
                ("preferred-hdmi", input.unwrap_or(0) as usize),
                input.map(|v: u8| v.to_string()).unwrap_or("None".into()),
                cx,
                move |desktop, _, cx| desktop.update_form(cx, |form| form.draft.hdmi = input),
            )
            .flex_1();
            if form.draft.hdmi == input {
                button.primary()
            } else {
                button
            }
        });
        column()
            .gap(px(16.))
            .child(
                row()
                    .gap(px(12.))
                    .child(
                        form.name
                            .render("Device name (no spaces)", form.draft.original.is_some()),
                    )
                    .child(form.address.render("IPv4 address", false)),
            )
            .child(form.macs.render(
                if form.draft.manage {
                    "MAC addresses for Wake-on-LAN (required)"
                } else {
                    "MAC addresses for Wake-on-LAN (optional)"
                },
                false,
            ))
            .child(
                column()
                    .gap(px(7.))
                    .child(label("Preferred HDMI input"))
                    .child(row().gap(px(6.)).children(hdmi)),
            )
            .child(device_switch(
                "manage",
                "Manage power with the system service",
                form.draft.manage,
                cx,
                |form, value| form.draft.manage = value,
            ))
            .child(
                device_switch(
                    "guard",
                    "Limit automatic off and blanking to the preferred input",
                    form.draft.guard && form.draft.hdmi.is_some(),
                    cx,
                    |form, value| form.draft.guard = value,
                )
                .disabled(form.draft.hdmi.is_none()),
            )
    }

    fn advanced_settings(form: &DeviceForm, cx: &mut Context<Self>) -> Div {
        column()
            .gap(px(16.))
            .child(form.connector.render("DRM connector", false))
            .child(
                row()
                    .gap(px(10.))
                    .child(form.port.render("WebSocket port", false))
                    .child(form.wake_to.render("Wake destination", false)),
            )
            .child(device_switch(
                "plaintext",
                "Use an unencrypted connection",
                form.draft.plaintext,
                cx,
                |form, value| form.draft.plaintext = value,
            ))
            .when_some(form.draft.original.as_ref(), |body, name| {
                let name = name.clone();
                body.child(rule()).child(
                    row()
                        .justify_between()
                        .child(action("repair", "Pair again", cx, |desktop, _, cx| {
                            desktop.close(cx);
                            desktop.start_selected(Work::Pair, cx);
                        }))
                        .child(
                            action("remove", "Remove TV…", cx, move |desktop, _, cx| {
                                desktop.form_error = None;
                                desktop.dialog = Some(Dialog::Remove(name.clone()));
                                cx.notify();
                            })
                            .ghost()
                            .text_color(rgb(RED)),
                        ),
                )
            })
    }

    fn update_form(&mut self, cx: &mut Context<Self>, update: impl FnOnce(&mut DeviceForm)) {
        if let Some(Dialog::Device(form)) = &mut self.dialog {
            update(form);
            cx.notify();
        }
    }

    fn scan_results(&self, cx: &mut Context<Self>) -> Div {
        let mut results = column().gap(px(12.));
        match &self.discovered {
            None => results = results.child(caption("Scanning the local network…")),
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
                            .gap(px(10.))
                            .child(icon("tv"))
                            .child(label(address.to_string()).flex_1())
                            .child(
                                action(
                                    ("found", i),
                                    if known { "Already added" } else { "Add TV" },
                                    cx,
                                    move |desktop, window, cx| {
                                        desktop.add_at(Some(address), window, cx)
                                    },
                                )
                                .disabled(known),
                            ),
                    );
                }
            }
            Some(Err(error)) => {
                results = results.child(caption(format!("{error:#}")).text_color(rgb(RED)))
            }
        }
        results.child(
            row()
                .gap(px(8.))
                .pt(px(6.))
                .child(
                    action("manual", "Add by IP", cx, |desktop, window, cx| {
                        desktop.add_at(None, window, cx)
                    })
                    .primary(),
                )
                .child(
                    action("scan-again", "Scan again", cx, |desktop, _, cx| {
                        desktop.scan(cx)
                    })
                    .disabled(self.scanning),
                ),
        )
    }
}

fn device_switch(
    id: &'static str,
    text: &'static str,
    value: bool,
    cx: &mut Context<Desktop>,
    update: impl Fn(&mut DeviceForm, bool) + 'static,
) -> Switch {
    Switch::new(id)
        .label(text)
        .checked(value)
        .on_click(cx.listener(move |desktop, value, _, cx| {
            desktop.update_form(cx, |form| update(form, *value));
        }))
}
