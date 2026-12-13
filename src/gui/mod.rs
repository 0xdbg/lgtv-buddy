mod assets;
mod dashboard;
mod dialogs;
mod editor;
mod form;
mod model;
mod style;
mod view;

use crate::{
    Command, Switch,
    config::{Config, Device},
    discovery::discover,
    webos::Client,
};
use anyhow::Result;
use editor::{ConfigFile, DeviceDraft};
use form::{AutomationForm, DeviceForm, Field};
use gpui::{
    App, AppContext, Application, Bounds, Context, ScrollStrategy, Subscription, TitlebarOptions,
    UniformListScrollHandle, Window, WindowBounds, WindowDecorations, WindowOptions, px, size,
};
use gpui_component::Root;
use model::{AppCatalog, InstalledApp, TvState, Work, installed_apps};
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::HashMap,
    net::{IpAddr, Ipv4Addr},
    path::PathBuf,
    rc::Rc,
};

const APP_ID: &str = "io.github._0xdbg.LGTVBuddy";

pub fn run(config: PathBuf, state: PathBuf) -> Result<()> {
    let runtime = tokio::runtime::Handle::current();
    let result = Rc::new(RefCell::new(Ok(())));
    let window_result = Rc::clone(&result);
    Application::new()
        .with_assets(assets::Assets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            style::init(cx);
            let bounds = Bounds::centered(None, size(px(1040.), px(680.)), cx);
            let opened = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(890.), px(640.))),
                    window_decorations: Some(WindowDecorations::Server),
                    app_id: Some(APP_ID.to_owned()),
                    titlebar: Some(TitlebarOptions {
                        title: Some("LGTV Buddy".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    let desktop = cx.new(|cx| {
                        let mut desktop = Desktop::new(config, state, runtime);
                        desktop.reload(cx);
                        desktop
                    });
                    cx.new(|cx| Root::new(desktop, window, cx))
                },
            );
            if let Err(error) = opened {
                *window_result.borrow_mut() = Err(error);
                cx.quit();
            } else {
                cx.on_window_closed(|cx| {
                    if cx.windows().is_empty() {
                        cx.quit();
                    }
                })
                .detach();
                cx.activate(true);
            }
        });
    result.replace(Ok(()))
}

struct AppsDialog {
    name: String,
    apps: Option<AppCatalog>,
    search: Field,
    scroll: UniformListScrollHandle,
    _search_subscription: Subscription,
}

impl AppsDialog {
    fn new(name: String, search: Field, search_subscription: Subscription) -> Self {
        Self {
            name,
            apps: None,
            search,
            scroll: UniformListScrollHandle::new(),
            _search_subscription: search_subscription,
        }
    }

    fn set_apps(&mut self, apps: Vec<InstalledApp>, query: &str) {
        let mut catalog = AppCatalog::new(apps);
        catalog.set_query(query);
        self.apps = Some(catalog);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn update_query(&mut self, query: &str) -> bool {
        let Some(catalog) = &mut self.apps else {
            return false;
        };
        if catalog.set_query(query) {
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
            true
        } else {
            false
        }
    }
}

enum Dialog {
    Device(Box<DeviceForm>),
    Settings(AutomationForm),
    Discover,
    Remove(String),
    Apps(AppsDialog),
}

struct Desktop {
    file: ConfigFile,
    state_dir: PathBuf,
    config: Config,
    load_error: Option<String>,
    selected: Option<String>,
    tv: HashMap<String, TvState>,
    current_work: Option<(String, &'static str)>,
    scanning: bool,
    discovered: Option<Result<Vec<Ipv4Addr>>>,
    dialog: Option<Dialog>,
    form_error: Option<String>,
    runtime: tokio::runtime::Handle,
}

impl Desktop {
    fn new(path: PathBuf, state_dir: PathBuf, runtime: tokio::runtime::Handle) -> Self {
        Self {
            file: ConfigFile::new(path),
            state_dir,
            config: Config::default(),
            load_error: None,
            selected: None,
            tv: HashMap::new(),
            current_work: None,
            scanning: false,
            discovered: None,
            dialog: None,
            form_error: None,
            runtime,
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        match self.file.read() {
            Ok(config) => {
                self.apply_config(config, self.selected.clone(), cx);
            }
            Err(error) => self.load_error = Some(format!("{error:#}")),
        }
    }

    fn selected_device(&self) -> Option<&Device> {
        self.config
            .devices
            .iter()
            .find(|device| Some(&device.name) == self.selected.as_ref())
    }

    fn apply_config(&mut self, config: Config, selected: Option<String>, cx: &mut Context<Self>) {
        self.config = config;
        self.load_error = None;
        self.tv.clear();
        self.selected = selected;
        if let Some(device) = self
            .selected_device()
            .or_else(|| self.config.devices.first())
        {
            self.select(device.name.clone(), cx);
        } else {
            self.selected = None;
        }
    }

    fn select(&mut self, name: String, cx: &mut Context<Self>) {
        self.selected = Some(name.clone());
        if let Some(device) = self.selected_device() {
            let pairing = Client::is_paired(device, &self.state_dir);
            self.tv.entry(name).or_default().sync_pairing(pairing);
            self.refresh_if_needed(cx);
        }
        cx.notify();
    }

    fn refresh_if_needed(&mut self, cx: &mut Context<Self>) {
        if let Some(name) = &self.selected
            && self.tv.get(name).is_some_and(TvState::needs_refresh)
        {
            self.start_selected(Work::Refresh, cx);
        }
    }

    fn start_selected(&mut self, work: Work, cx: &mut Context<Self>) {
        if self.current_work.is_some() {
            return;
        }
        let Some(device) = self.selected_device().cloned() else {
            return;
        };
        let name = device.name.clone();
        let state = self.state_dir.clone();
        self.tv.entry(name.clone()).or_default().clear_feedback();
        self.current_work = Some((name.clone(), work.description()));
        let task = self.runtime.spawn(async move {
            let result = work.run(&device, &state).await;
            (work, result)
        });
        cx.spawn(async move |entity, cx| {
            let completed = task.await;
            let _ = entity.update(cx, |desktop, cx| {
                desktop.current_work = None;
                let changed = desktop.selected.as_ref() != Some(&name);
                match completed {
                    Ok((work, result)) => desktop.finished(name, work, result, cx),
                    Err(error) => {
                        desktop.tv.entry(name).or_default().error = Some(error.to_string())
                    }
                }
                if changed {
                    desktop.refresh_if_needed(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn finished(
        &mut self,
        name: String,
        work: Work,
        result: Result<Value>,
        cx: &mut Context<Self>,
    ) {
        let tv = self.tv.entry(name.clone()).or_default();
        let apps_dialog = match &mut self.dialog {
            Some(Dialog::Apps(dialog)) if dialog.name == name => Some(dialog),
            _ => None,
        };
        match result {
            Err(error) => {
                tv.failed(&work, error);
                if apps_dialog.is_some() {
                    self.close(cx);
                }
            }
            Ok(value) => match work {
                Work::Pair => {
                    tv.reset_after_pairing();
                    if self.selected.as_ref() == Some(&name) {
                        self.start_selected(Work::Refresh, cx);
                    }
                }
                Work::Apps => {
                    if let Some(dialog) = apps_dialog {
                        let query = dialog.search.state().read(cx).value();
                        dialog.set_apps(installed_apps(&value), query.as_ref());
                    }
                }
                Work::Refresh => tv.refresh(&value),
                Work::Control(command) => tv.controlled(command, &value),
            },
        }
    }

    fn scan(&mut self, cx: &mut Context<Self>) {
        self.dialog = Some(Dialog::Discover);
        cx.notify();
        if self.scanning {
            return;
        }
        self.scanning = true;
        self.discovered = None;
        let task = self.runtime.spawn(discover(3));
        cx.spawn(async move |entity, cx| {
            let result = task
                .await
                .map_err(anyhow::Error::from)
                .and_then(|result| result)
                .map(|devices| {
                    devices
                        .into_iter()
                        .filter_map(|device| match device.address {
                            IpAddr::V4(address) => Some(address),
                            IpAddr::V6(_) => None,
                        })
                        .collect()
                });
            let _ = entity.update(cx, |desktop, cx| {
                desktop.scanning = false;
                desktop.discovered = Some(result);
                cx.notify();
            });
        })
        .detach();
    }

    fn open_editor(&mut self, draft: DeviceDraft, window: &mut Window, cx: &mut Context<Self>) {
        self.form_error = None;
        self.dialog = Some(Dialog::Device(Box::new(DeviceForm::new(draft, window, cx))));
        cx.notify();
    }

    fn add_at(&mut self, address: Option<Ipv4Addr>, window: &mut Window, cx: &mut Context<Self>) {
        let draft = DeviceDraft {
            address: address
                .map(|address| address.to_string())
                .unwrap_or_default(),
            ..Default::default()
        };
        self.open_editor(draft, window, cx);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let result = self.persist_dialog(cx);
        match result {
            Ok(()) => self.close(cx),
            Err(error) => {
                self.form_error = Some(format!("{error:#}"));
                cx.notify();
            }
        }
    }

    fn persist_dialog(&mut self, cx: &mut Context<Self>) -> Result<()> {
        let mut devices = self.config.devices.clone();
        let mut automation = self.config.automation.clone();
        let mut next = self.selected.clone();
        match self.dialog.as_ref() {
            Some(Dialog::Device(form)) => {
                let device = form.build(cx)?;
                next = Some(device.name.clone());
                if let Some(original) = &form.draft.original {
                    let target = devices
                        .iter_mut()
                        .find(|device| &device.name == original)
                        .ok_or_else(|| {
                            anyhow::anyhow!("The TV was removed. Reload the configuration.")
                        })?;
                    *target = device;
                } else {
                    devices.push(device);
                }
            }
            Some(Dialog::Settings(form)) => automation = form.build(cx)?,
            Some(Dialog::Remove(name)) => {
                devices.retain(|device| &device.name != name);
                next = devices.first().map(|device| device.name.clone());
            }
            _ => return Ok(()),
        }
        let config = Config {
            devices,
            automation,
        };
        self.file.save(&config)?;
        self.apply_config(config, next, cx);
        Ok(())
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        self.form_error = None;
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
