//! The Firmware screen's controller (DPS-133, DPS-134): runs the effects of
//! `dp_dfu::flow::Flow` and feeds it what happens. Downloads, the backup and
//! the flash run off the UI thread; their results come back through an inbox
//! that `Studio::poll` drains every 250 ms.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dp_device::ConnectionState;
use dp_dfu::catalogue::{self, Release, UpdateStatus};
use dp_dfu::flow::{Effect, Event, Flow, ImageInfo, Phase, Step};
use dp_dfu::{FirmwareImage, Outcome, Progress, Version};
use dp_sync::DumpProgress;
use gpui_kit::*;

use crate::studio::{Screen, Studio};

/// Everything the flow touches outside the app: GitHub and USB. Tests swap
/// in canned releases and a simulated bootloader.
pub trait FirmwareEnv: Send + Sync {
    fn releases(&self) -> Result<Vec<Release>, String>;
    fn download(&self, release: &Release) -> Result<Vec<u8>, String>;
    /// Number of STM32 bootloaders (USB 0483:DF11) connected now.
    fn bootloaders(&self) -> Result<usize, String>;
    fn flash(
        &self,
        image: &FirmwareImage,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Outcome, String>;
}

/// GitHub through curl, USB through nusb (DEC-017, DEC-018).
pub struct RealEnv;

impl FirmwareEnv for RealEnv {
    fn releases(&self) -> Result<Vec<Release>, String> {
        catalogue::fetch_releases(&dp_dfu::fetch::Curl).map_err(|e| e.to_string())
    }
    fn download(&self, release: &Release) -> Result<Vec<u8>, String> {
        catalogue::download(&dp_dfu::fetch::Curl, release).map_err(|e| e.to_string())
    }
    fn bootloaders(&self) -> Result<usize, String> {
        dp_dfu::detect::bootloaders()
            .map(|v| v.len())
            .map_err(|e| e.to_string())
    }
    fn flash(
        &self,
        image: &FirmwareImage,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Outcome, String> {
        let info = dp_dfu::detect::single().map_err(|e| e.to_string())?;
        let t = dp_dfu::transport::NusbTransport::open(&info, 0).map_err(|e| e.to_string())?;
        dp_dfu::flash(&t, image, cancel, progress).map_err(|e| e.to_string())
    }
}

/// Where the firmware file comes from.
#[derive(Debug, Clone)]
pub enum FwSource {
    Release(Release),
    Local(PathBuf),
}

/// The catalogue as last fetched.
#[derive(Debug, Clone)]
pub enum Catalogue {
    NotChecked,
    Checking,
    Loaded(Vec<Release>),
    Failed(String),
}

pub struct FirmwareUi {
    pub flow: Flow,
    pub catalogue: Catalogue,
    pub env: Arc<dyn FirmwareEnv>,
    source: Option<FwSource>,
    image: Arc<Mutex<Option<FirmwareImage>>>,
    inbox: Arc<Mutex<Vec<Event>>>,
    cancel: Arc<AtomicBool>,
    watch: Option<Task<()>>,
    reconnect_since: Option<Instant>,
    reconnect_hinted: bool,
    /// How long to wait for the duckyPad before the RESET hint (tests shorten it).
    pub(crate) reconnect_wait: Duration,
    /// Set when Recompile and save needs a read first.
    pub(crate) recompile_after_read: bool,
}

impl FirmwareUi {
    pub fn new(env: Arc<dyn FirmwareEnv>) -> Self {
        FirmwareUi {
            flow: Flow::new(),
            catalogue: Catalogue::NotChecked,
            env,
            source: None,
            image: Arc::new(Mutex::new(None)),
            inbox: Arc::new(Mutex::new(Vec::new())),
            cancel: Arc::new(AtomicBool::new(false)),
            watch: None,
            reconnect_since: None,
            reconnect_hinted: false,
            reconnect_wait: dp_dfu::post::RECONNECT_WAIT,
            recompile_after_read: false,
        }
    }

    pub fn latest(&self) -> Option<&Release> {
        match &self.catalogue {
            Catalogue::Loaded(r) => catalogue::latest(r),
            _ => None,
        }
    }

    pub fn status(&self, running: Option<Version>) -> UpdateStatus {
        match (&self.catalogue, running) {
            (Catalogue::Loaded(r), Some(v)) => catalogue::status(r, v),
            _ => UpdateStatus::Unknown,
        }
    }

    fn push(inbox: &Arc<Mutex<Vec<Event>>>, e: Event) {
        lock(inbox).push(e);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// How often the app looks for the bootloader while waiting for DFU mode.
const WATCH_EVERY: Duration = Duration::from_millis(500);

impl Studio {
    /// The running firmware of the connected duckyPad.
    pub fn fw_running(&self) -> Option<Version> {
        match &self.conn {
            ConnectionState::Ready { info, .. } | ConnectionState::FileAccess { info } => {
                Some(info.firmware)
            }
            _ => None,
        }
    }

    /// Opens the Firmware screen and checks GitHub once per visit.
    pub fn fw_open(&mut self, cx: &mut Context<Self>) {
        self.show(Screen::Firmware, cx);
        if !self.fw.flow.is_running() {
            self.fw_check_catalogue(cx);
        }
    }

    pub fn fw_check_catalogue(&mut self, cx: &mut Context<Self>) {
        if matches!(self.fw.catalogue, Catalogue::Checking) {
            return;
        }
        self.fw.catalogue = Catalogue::Checking;
        cx.notify();
        let env = self.fw.env.clone();
        cx.spawn(async move |this, cx| {
            let r = cx.background_spawn(async move { env.releases() }).await;
            let _ = this.update(cx, |s, cx| {
                s.fw.catalogue = match r {
                    Ok(list) => Catalogue::Loaded(list),
                    Err(e) => Catalogue::Failed(e),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Starts the flow with a file from GitHub or the disk. Needs the
    /// duckyPad connected normally (for its serial and the card backup).
    pub fn fw_start(&mut self, source: FwSource, cx: &mut Context<Self>) {
        let ConnectionState::Ready { info, .. } = &self.conn else {
            return;
        };
        if self.busy.is_some() || self.sheet.is_some() || self.fw.flow.is_running() {
            return;
        }
        let event = Event::Start {
            serial: info.serial(),
            running: info.firmware,
        };
        self.fw.source = Some(source);
        *lock(&self.fw.image) = None;
        self.fw.cancel.store(false, Ordering::SeqCst);
        self.fw_event(event, cx);
    }

    /// Asks for a `.dfu` file, then starts the flow with it.
    pub fn fw_choose_file(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Use this firmware".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut picked))) = paths.await
                && let Some(path) = picked.pop()
            {
                let _ = this.update(cx, |s, cx| s.fw_start(FwSource::Local(path), cx));
            }
        })
        .detach();
    }

    pub fn fw_event(&mut self, event: Event, cx: &mut Context<Self>) {
        let effects = self.fw.flow.handle(event);
        for e in effects {
            self.fw_effect(e, cx);
        }
        cx.notify();
    }

    fn fw_effect(&mut self, effect: Effect, cx: &mut Context<Self>) {
        let inbox = self.fw.inbox.clone();
        match effect {
            // `feed_autoswitch` reports the app busy while the flow runs.
            Effect::PauseAutoSwitch | Effect::ResumeAutoSwitch => {}
            Effect::CheckFile => {
                let Some(source) = self.fw.source.clone() else {
                    return;
                };
                let env = self.fw.env.clone();
                let slot = self.fw.image.clone();
                cx.background_spawn(async move {
                    let r = check_file(env.as_ref(), &source);
                    let event = match r {
                        Ok(img) => {
                            let info = ImageInfo {
                                version: img.version,
                                name: img.name.clone(),
                                summary: img.summary(),
                            };
                            *lock(&slot) = Some(img);
                            Event::FileChecked(Ok(info))
                        }
                        Err(e) => Event::FileChecked(Err(e)),
                    };
                    FirmwareUi::push(&inbox, event);
                })
                .detach();
            }
            Effect::BackUp => self.fw_backup(cx),
            Effect::WatchBootloader => {
                let env = self.fw.env.clone();
                self.fw.watch = Some(cx.spawn(async move |this, cx| {
                    loop {
                        let env = env.clone();
                        let n = cx
                            .background_spawn(async move { env.bootloaders() })
                            .await
                            .unwrap_or(0);
                        let alive = this
                            .update(cx, |s, cx| {
                                let on_hid = matches!(
                                    s.conn,
                                    ConnectionState::Ready { .. }
                                        | ConnectionState::FileAccess { .. }
                                );
                                s.fw_event(
                                    Event::Bootloaders {
                                        count: n,
                                        duckypad_on_hid: on_hid,
                                    },
                                    cx,
                                );
                            })
                            .is_ok();
                        if !alive {
                            break;
                        }
                        cx.background_executor().timer(WATCH_EVERY).await;
                    }
                }));
            }
            Effect::StopWatching => self.fw.watch = None,
            Effect::Flash => {
                let Some(image) = lock(&self.fw.image).clone() else {
                    FirmwareUi::push(
                        &inbox,
                        Event::Flashed(Err("The checked file is missing. Start again.".into())),
                    );
                    return;
                };
                let env = self.fw.env.clone();
                let cancel = self.fw.cancel.clone();
                // A plain thread: the flash blocks on USB for a while.
                std::thread::spawn(move || {
                    let mut last: Option<Progress> = None;
                    let r = env.flash(&image, &cancel, &mut |p| {
                        // Keep the inbox short: one entry per page or block.
                        if last != Some(p) {
                            last = Some(p);
                            FirmwareUi::push(&inbox, Event::FlashProgress(p));
                        }
                    });
                    FirmwareUi::push(&inbox, Event::Flashed(r));
                });
            }
            Effect::WaitForDevice => {
                self.fw.reconnect_since = Some(Instant::now());
                self.fw.reconnect_hinted = false;
            }
            Effect::OpenRecompile => {
                let main = self.main_window;
                let this = cx.entity();
                cx.defer(move |cx| {
                    let _ = main.update(cx, |_, window, cx| {
                        this.update(cx, |s, cx| {
                            if s.ws.is_loaded() {
                                s.show(Screen::Editor, cx);
                                s.save(window, cx);
                            } else {
                                s.fw.recompile_after_read = true;
                                s.read_now(window, cx);
                            }
                        });
                    });
                });
            }
        }
    }

    /// Step 2: read the card and keep a backup labelled `before-firmware`,
    /// with the same progress card as every other read.
    fn fw_backup(&mut self, cx: &mut Context<Self>) {
        self.set_busy("Backing up the duckyPad's card. Its keys pause until it restarts.");
        let handle = self.handle.clone();
        let store = self.store.clone();
        let (progress, fraction) = self.progress_slots();
        let inbox = self.fw.inbox.clone();
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move {
                    dp_sync::read_card(&handle, &store, "before-firmware", move |p| {
                        if let DumpProgress::Fetching { index, total, .. } = &p {
                            *lock(&fraction) = Some((*index + 1) as f32 / (*total).max(1) as f32);
                        }
                        *lock(&progress) = Some(crate::studio::describe_dump(&p));
                    })
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.busy = None;
                s.refresh_backups();
                let event = Event::BackedUp(r.map(|_| ()).map_err(|e| e.to_string()));
                FirmwareUi::push(&inbox, event);
                cx.notify();
            });
        })
        .detach();
    }

    /// Called from `Studio::poll`: delivers results from other threads and
    /// watches for the duckyPad after the flash. Returns true if anything
    /// changed.
    pub(crate) fn fw_poll(&mut self, cx: &mut Context<Self>) -> bool {
        let events: Vec<Event> = std::mem::take(&mut *lock(&self.fw.inbox));
        let mut changed = !events.is_empty();
        for e in events {
            self.fw_event(e, cx);
        }
        if self.fw.flow.phase == Phase::Working(Step::Reconnect) {
            if let ConnectionState::Ready { info, .. } = &self.conn {
                let e = Event::DeviceSeen {
                    serial: info.serial(),
                    version: info.firmware,
                };
                self.fw_event(e, cx);
                changed = true;
            } else if !self.fw.reconnect_hinted
                && self
                    .fw
                    .reconnect_since
                    .is_some_and(|t| t.elapsed() >= self.fw.reconnect_wait)
            {
                self.fw.reconnect_hinted = true;
                self.fw_event(Event::ReconnectTimedOut, cx);
                changed = true;
            }
        }
        changed
    }
}

/// Step 1: get the bytes (GitHub download checked against its SHA, or a
/// local file) and run the image checks.
fn check_file(env: &dyn FirmwareEnv, source: &FwSource) -> Result<FirmwareImage, String> {
    let (name, bytes) = match source {
        FwSource::Release(r) => (r.name.clone(), env.download(r)?),
        FwSource::Local(p) => (
            p.to_string_lossy().into_owned(),
            std::fs::read(p).map_err(|e| format!("Couldn't read {}: {e}", p.display()))?,
        ),
    };
    FirmwareImage::from_file(&name, &bytes, &dp_device::SUPPORTED_FIRMWARE)
        .map_err(|e| e.to_string())
}
