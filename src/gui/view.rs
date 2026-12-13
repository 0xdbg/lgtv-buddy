use super::{Desktop, Dialog, form::AutomationForm, style::*};
use gpui::{
    AnyView, Context, Div, InteractiveElement, IntoElement, MouseButton, ParentElement, Render,
    SharedString, StatefulInteractiveElement, StyleRefinement, Styled, WeakEntity, Window, div,
    img, prelude::FluentBuilder, px, rgb,
};
use gpui_component::{
    Disableable,
    button::{Button, ButtonVariants},
};

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let needs_titlebar = matches!(
            window.window_decorations(),
            gpui::Decorations::Client { .. }
        ) && !window.is_fullscreen();
        let desktop = cx.weak_entity();
        let body = window.use_keyed_state("desktop-body", cx, |_, _| DesktopBody(desktop));
        let body = AnyView::from(body);
        // Once the TV has replied, only the search dialog changes while typing.
        let body = if matches!(&self.dialog, Some(Dialog::Apps(dialog)) if dialog.apps.is_some()) {
            body.cached(StyleRefinement::default().flex_1().min_h_0().w_full())
        } else {
            body
        };
        column()
            .id("desktop")
            .relative()
            .size_full()
            .bg(rgb(CANVAS))
            .text_color(rgb(INK))
            .text_size(px(14.))
            .on_key_down(cx.listener(|desktop, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && desktop.dialog.is_some() {
                    desktop.close(cx);
                }
            }))
            .when(needs_titlebar, |root| root.child(window_controls(window)))
            .child(body)
            .children(self.overlay(window, cx))
    }
}

fn brand() -> Div {
    row()
        .gap(px(10.))
        .child(icon("buddy").size(px(28.)).text_color(rgb(ACCENT)))
        .child(heading("LGTV Buddy", 17.))
}

fn settings(cx: &mut Context<Desktop>) -> Button {
    action(
        "settings",
        "Automation settings",
        cx,
        |desktop, window, cx| {
            desktop.dialog = Some(Dialog::Settings(AutomationForm::new(
                (&desktop.config.automation).into(),
                window,
                cx,
            )));
            cx.notify();
        },
    )
    .icon(icon("settings"))
    .ghost()
    .compact()
}

struct DesktopBody(WeakEntity<Desktop>);

impl Render for DesktopBody {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0
            .update(cx, |desktop, cx| desktop.body(cx))
            .unwrap_or_else(|_| div())
    }
}

impl Desktop {
    fn body(&self, cx: &mut Context<Self>) -> Div {
        if let Some(error) = &self.load_error {
            column().flex_1().items_center().justify_center().child(
                panel()
                    .w(px(520.))
                    .child(heading("Configuration unavailable", 22.))
                    .child(caption(error.clone()))
                    .child(
                        action(
                            "reload-broken",
                            "Reload configuration",
                            cx,
                            |desktop, _, cx| {
                                desktop.reload(cx);
                                cx.notify();
                            },
                        )
                        .primary(),
                    ),
            )
        } else if let Some(device) = self.selected_device() {
            row()
                .size_full()
                .flex_1()
                .min_h_0()
                .child(self.sidebar(cx))
                .child(
                    column()
                        .id("main")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_y_scroll()
                        .items_center()
                        .child(self.dashboard(device, cx)),
                )
        } else {
            self.welcome(cx)
        }
    }

    fn welcome(&self, cx: &mut Context<Self>) -> Div {
        column().flex_1()
            .child(row().justify_between().px(px(28.)).h(px(76.)).child(brand()).child(settings(cx)))
            .child(column().flex_1().items_center().justify_center().pb(px(76.))
                .child(img("images/tv.svg").w(px(330.)).h(px(198.)))
                .child(heading("Connect your LG TV", 32.).mt(px(28.)))
                .child(div().mt(px(8.)).text_size(px(15.)).text_color(rgb(MUTED))
                    .child("Turn on your TV and connect it to the same network as this computer."))
                .child(row().gap(px(12.)).mt(px(28.))
                    .child(action("discover", "Discover TVs", cx, |desktop, _, cx| desktop.scan(cx))
                        .icon(icon("discover")).primary().h(px(42.)).px(px(20.)))
                    .child(action("add", "Add by IP", cx, |desktop, window, cx| desktop.add_at(None, window, cx))
                        .icon(icon("plus")).h(px(42.)).px(px(20.)))))
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let busy = self.current_work.is_some();
        let devices = self.config.devices.iter().map(|device| {
            let name = device.name.clone();
            let active = Some(&name) == self.selected.as_ref();
            let on = self.tv.get(&name).is_some_and(super::TvState::screen_on);
            row()
                .id(SharedString::from(format!("tv-{name}")))
                .gap(px(11.))
                .w_full()
                .h(px(60.))
                .flex_shrink_0()
                .px(px(12.))
                .rounded(px(9.))
                .cursor_pointer()
                .when(active, |item| item.bg(rgb(TINT)))
                .when(!active, |item| item.hover(|style| style.bg(rgb(PANEL))))
                .on_click(cx.listener(move |desktop, _, _, cx| desktop.select(name.clone(), cx)))
                .child(icon("tv").size(px(20.)).text_color(rgb(if active {
                    ACCENT
                } else {
                    MUTED
                })))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(label(display_name(&device.name)).truncate())
                        .child(caption(device.address.to_string()).truncate()),
                )
                .when(on, |item| item.child(dot(GREEN)))
        });
        column()
            .w(px(218.))
            .flex_shrink_0()
            .h_full()
            .bg(rgb(RAIL))
            .border_r_1()
            .border_color(rgb(BORDER))
            .px(px(14.))
            .pt(px(26.))
            .pb(px(14.))
            .child(brand().pl(px(8.)))
            .child(
                row()
                    .justify_between()
                    .mt(px(36.))
                    .mb(px(8.))
                    .pl(px(10.))
                    .child(caption("My TVs"))
                    .child(
                        Button::new("add")
                            .icon(icon("plus"))
                            .ghost()
                            .tooltip("Add by IP")
                            .disabled(busy)
                            .on_click(cx.listener(|desktop, _, window, cx| {
                                desktop.add_at(None, window, cx)
                            })),
                    ),
            )
            .child(
                column()
                    .id("tv-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap(px(4.))
                    .children(devices)
                    .child(
                        action("discover", "Discover TVs", cx, |desktop, _, cx| {
                            desktop.scan(cx)
                        })
                        .icon(icon("discover"))
                        .ghost()
                        .disabled(busy)
                        .mt(px(8.))
                        .justify_start()
                        .px(px(11.)),
                    ),
            )
            .child(rule().mb(px(10.)))
            .child(settings(cx).disabled(busy).justify_start().px(px(11.)))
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
