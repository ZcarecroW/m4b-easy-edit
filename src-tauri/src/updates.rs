//! The app keeps itself up to date: when asked from the menu, at its start, and regularly - as the user has set it.
//!
//! This runs here and not in the interface, because that one is frozen or unloaded while nobody looks at it. Whether an
//! update is genuine is decided by its signature (tauri.conf.json `plugins.updater.pubkey`), not by where it comes from.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::utils::config::BundleType;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_store::StoreExt;
use tauri_plugin_updater::{Update, UpdaterExt};
use tauri_plugin_window_state::AppHandleExt;
use tokio::sync::Notify;
use ts_rs::TS;

use crate::error::{AppError, AppResult};
use crate::jobs::Jobs;
use crate::library::lock;
use crate::system::{self, Work};
use crate::{background, window};

/// The same file as the settings of the interface (`src/stores/settings.ts`), with keys of its own.
const FILE: &str = "settings.json";
const POLICY: &str = "updates";
const CHECKED: &str = "updatesChecked";
/// After a regular check, whatever came out of it. Without internet it is tried again then.
const PAUSE: Duration = Duration::from_secs(30 * 60);

/// When to look for updates by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, export_to = "UpdatePolicy.ts")]
pub struct UpdatePolicy {
    pub at_start: bool,
    /// 0 = never
    pub every_hours: u32,
    /// Load an update by itself and install it when the app is closed. Otherwise: only say that there is one.
    pub install: bool,
}

impl Default for UpdatePolicy {
    fn default() -> Self {
        Self { at_start: true, every_hours: 24, install: false }
    }
}

impl UpdatePolicy {
    /// Time until the next regular check. `checked` and `now` are seconds since 1970.
    fn wait(&self, checked: Option<u64>, now: u64) -> Option<Duration> {
        let every = u64::from(self.every_hours) * 3600;
        if every == 0 {
            return None;
        }
        // a check "in the future" means that the clock was changed
        let passed = checked.and_then(|c| now.checked_sub(c)).unwrap_or(every);
        Some(Duration::from_secs(every.saturating_sub(passed)))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "state")]
#[ts(export, export_to = "UpdateState.ts")]
pub enum UpdateState {
    Idle,
    Checking,
    /// This is the newest version.
    Current,
    Available {
        version: String,
        notes: String,
    },
    Downloading {
        version: String,
        progress: f32,
    },
    /// Loaded and checked. It is installed when the app is closed, or at once if wanted.
    Ready {
        version: String,
        notes: String,
    },
    Failed {
        message: String,
    },
}

struct Inner {
    state: UpdateState,
    update: Option<Update>,
    /// The loaded installer.
    loaded: Option<Vec<u8>>,
    /// The user has asked for it, so it does not matter whether the app may install updates by itself.
    wanted: bool,
}

impl Inner {
    /// The app may not install updates by itself any more: a loaded one nobody has asked for is only an available one again.
    fn forbid(&mut self) -> Option<UpdateState> {
        let UpdateState::Ready { version, notes } = self.state.clone() else { return None };
        if self.wanted {
            return None;
        }
        self.loaded = None;
        Some(UpdateState::Available { version, notes })
    }
}

pub struct Updates {
    inner: Mutex<Inner>,
    policy_changed: Notify,
    /// Held while an update is loaded: whoever wants it, too, waits for that.
    loading: tokio::sync::Mutex<()>,
}

impl Default for Updates {
    fn default() -> Self {
        let inner = Inner { state: UpdateState::Idle, update: None, loaded: None, wanted: false };
        Self { inner: Mutex::new(inner), policy_changed: Notify::new(), loading: Default::default() }
    }
}

fn updates(app: &AppHandle) -> tauri::State<'_, Updates> {
    app.state::<Updates>()
}

fn set(app: &AppHandle, state: UpdateState) {
    lock(&updates(app).inner).state = state.clone();
    // a frozen interface asks again when it wakes up
    if background::awake() {
        let _ = app.emit("app://update", state);
    }
}

pub fn state(app: &AppHandle) -> UpdateState {
    lock(&updates(app).inner).state.clone()
}

pub fn policy(app: &AppHandle) -> UpdatePolicy {
    let value = app.store(FILE).ok().and_then(|s| s.get(POLICY));
    value.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

pub fn set_policy(app: &AppHandle, policy: UpdatePolicy) -> AppResult<()> {
    let store = app.store(FILE).map_err(|e| AppError::InvalidInput(e.to_string()))?;
    store.set(POLICY, json!(policy));
    if !policy.install {
        let state = lock(&updates(app).inner).forbid();
        if let Some(state) = state {
            set(app, state);
        }
    }
    updates(app).policy_changed.notify_one();
    Ok(())
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Installed in a way the app can update without asking for a password.
fn can_install_quietly() -> bool {
    matches!(tauri::utils::platform::bundle_type(), Some(BundleType::Nsis | BundleType::AppImage))
}

/// What the settings can promise. A `.deb` or `.rpm` belongs to the system, which asks for a password.
pub fn can_install_by_itself() -> bool {
    !matches!(tauri::utils::platform::bundle_type(), Some(BundleType::Deb | BundleType::Rpm))
}

/// Looks for updates in the background as the settings say. Not in tests and not while developing: these programs were
/// never installed, and nobody should be asked for updates by them.
pub fn start(app: &AppHandle) {
    let testing =
        app.config().app.app_directories_override.is_some() && std::env::var_os("M4B_TEST_UPDATES").is_none();
    if cfg!(debug_assertions) || testing || tauri::utils::platform::bundle_type().is_none() {
        return;
    }
    if cfg!(windows) {
        let product = app.package_info().name.clone();
        std::thread::spawn(move || remove_old_installers(&std::env::temp_dir(), &product));
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        background::settled().await;
        // the window first
        tokio::time::sleep(Duration::from_secs(4)).await;
        if policy(&app).at_start {
            look(&app).await;
            pause(&app, PAUSE).await;
        }
        loop {
            let checked = app.store(FILE).ok().and_then(|s| s.get(CHECKED)).and_then(|v| v.as_u64());
            let wait = policy(&app).wait(checked, now()).map(system::interval);
            // never more than an hour at once: a computer that was asleep would otherwise look much too late
            let nap = wait.unwrap_or(Duration::MAX).min(Duration::from_secs(3600));
            if wait.is_none_or(|w| w > Duration::ZERO) {
                pause(&app, nap).await;
                continue;
            }
            system::until_allowed(Work::Light).await;
            look(&app).await;
            // Always: a check may do nothing (an update is loaded already) or fail, and then it is still due.
            pause(&app, PAUSE).await;
        }
    });
}

/// Until the time is over or the settings are different ones.
async fn pause(app: &AppHandle, time: Duration) {
    let updates = updates(app);
    tokio::select! {
        () = tokio::time::sleep(time) => {}
        () = updates.policy_changed.notified() => {}
    }
}

/// The updater starts an installer from the temp folder and leaves it there (`<product>-<version>-updater-<random>`).
fn remove_old_installers(folder: &Path, product: &str) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let rest = name.strip_prefix(product).and_then(|rest| rest.strip_prefix('-'));
        if rest.is_some_and(|rest| rest.contains("-updater-")) && entry.file_type().is_ok_and(|t| t.is_dir())
        {
            // The installer that has just finished may still be there for a moment: next time, then.
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// One check that nobody has asked for: it speaks up only when there is something new.
async fn look(app: &AppHandle) {
    if matches!(
        state(app),
        UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Ready { .. }
    ) {
        return;
    }
    match check(app).await {
        Ok(UpdateState::Available { .. }) if policy(app).install && can_install_quietly() => {
            system::until_allowed(Work::Download).await;
            // hours may have passed
            let still = matches!(state(app), UpdateState::Available { .. }) && policy(app).install;
            if still && let Err(e) = download(app).await {
                log::warn!("update: {e}");
            }
        }
        Ok(_) => {}
        Err(e) => {
            log::info!("no answer about updates: {e}");
            // no internet is no news
            set(app, UpdateState::Idle);
        }
    }
}

fn remember_check(app: &AppHandle) {
    if let Ok(store) = app.store(FILE) {
        store.set(CHECKED, json!(now()));
    }
}

/// Asks for the newest version.
pub async fn check(app: &AppHandle) -> AppResult<UpdateState> {
    if let ready @ (UpdateState::Ready { .. } | UpdateState::Downloading { .. }) = state(app) {
        return Ok(ready);
    }
    set(app, UpdateState::Checking);
    let found = async { app.updater_builder().timeout(Duration::from_secs(30)).build()?.check().await }.await;
    let next = match found {
        Ok(Some(update)) => {
            log::info!("update {} -> {}", update.current_version, update.version);
            let next = UpdateState::Available {
                version: update.version.clone(),
                notes: update.body.clone().unwrap_or_default(),
            };
            lock(&updates(app).inner).update = Some(update);
            next
        }
        Ok(None) => UpdateState::Current,
        Err(e) => {
            set(app, UpdateState::Failed { message: e.to_string() });
            return Err(e.into());
        }
    };
    remember_check(app);
    set(app, next.clone());
    Ok(next)
}

/// The user wants this update: loads it. Whatever happens next, it is installed at the latest when the app is closed.
pub async fn load(app: &AppHandle) -> AppResult<()> {
    lock(&updates(app).inner).wanted = true;
    download(app).await
}

/// Loads the update that was found. The signature is checked here.
async fn download(app: &AppHandle) -> AppResult<()> {
    let updates = updates(app);
    let _turn = updates.loading.lock().await;
    if lock(&updates.inner).loaded.is_some() {
        return Ok(());
    }
    let update = lock(&updates.inner).update.clone();
    let update = update.ok_or_else(|| AppError::InvalidInput("no update was found".into()))?;
    let version = update.version.clone();
    set(app, UpdateState::Downloading { version: version.clone(), progress: 0.0 });
    let mut done = 0u64;
    let mut shown = 0.0;
    let loaded = update
        .download(
            |chunk, total| {
                done += chunk as u64;
                let progress = total.filter(|t| *t > 0).map_or(0.0, |t| done as f32 / t as f32);
                if progress - shown >= 0.02 {
                    shown = progress;
                    set(app, UpdateState::Downloading { version: version.clone(), progress });
                }
            },
            || {},
        )
        .await;
    match loaded {
        Ok(bytes) => {
            lock(&updates.inner).loaded = Some(bytes);
            set(app, UpdateState::Ready { version, notes: update.body.unwrap_or_default() });
            // switched off while it was loading
            let state = if policy(app).install { None } else { lock(&updates.inner).forbid() };
            if let Some(state) = state {
                set(app, state);
            }
            Ok(())
        }
        Err(e) => {
            set(app, UpdateState::Failed { message: e.to_string() });
            Err(e.into())
        }
    }
}

/// "Install and restart": installs the loaded update and ends this program - but never while a book is being saved. Then it
/// stays ready until the app is closed.
pub async fn install(app: &AppHandle) -> AppResult<()> {
    let jobs = app.state::<Jobs>();
    if !jobs.close_unless_saving() {
        return Ok(());
    }
    let result = install_now(app);
    // still here: it did not work
    jobs.open();
    result
}

fn install_now(app: &AppHandle) -> AppResult<()> {
    let (update, bytes) = {
        let updates = updates(app);
        let mut inner = lock(&updates.inner);
        (inner.update.clone(), inner.loaded.take())
    };
    let (Some(update), Some(bytes)) = (update, bytes) else {
        return Err(AppError::InvalidInput("no update was loaded".into()));
    };
    // On Windows the installer takes over and this program ends right there.
    let _ = app.save_window_state(window::STATE_FLAGS);
    if let Ok(store) = app.store(FILE) {
        let _ = store.save();
    }
    if let Err(e) = update.restart_after_install(true).install(bytes) {
        set(app, UpdateState::Failed { message: e.to_string() });
        return Err(e.into());
    }
    app.restart()
}

/// The app is being closed: a loaded update is installed now, without starting the app again.
pub fn install_at_exit(app: &AppHandle) {
    let (update, bytes) = {
        let updates = updates(app);
        let mut inner = lock(&updates.inner);
        if !inner.wanted && !policy(app).install {
            return;
        }
        (inner.update.take(), inner.loaded.take())
    };
    if let (Some(update), Some(bytes)) = (update, bytes) {
        log::info!("installing {} on exit", update.version);
        if let Err(e) = update.restart_after_install(false).install(bytes) {
            log::error!("update on exit: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regular_checks() {
        let daily = UpdatePolicy::default();
        let hours = |h: u64| Some(Duration::from_secs(h * 3600));
        assert_eq!(daily.wait(None, 1_000_000), hours(0));
        assert_eq!(daily.wait(Some(1_000_000), 1_000_000), hours(24));
        assert_eq!(daily.wait(Some(1_000_000), 1_000_000 + 20 * 3600), hours(4));
        assert_eq!(daily.wait(Some(1_000_000), 9_000_000), hours(0));
        // the clock was set back
        assert_eq!(daily.wait(Some(2_000_000), 1_000_000), hours(0));
        assert_eq!(UpdatePolicy { every_hours: 0, ..daily }.wait(None, 1_000_000), None);
    }

    #[test]
    fn nothing_is_installed_against_the_settings() {
        let ready = UpdateState::Ready { version: "2.0.0".into(), notes: "new".into() };
        let inner = |state: &UpdateState, wanted| Inner {
            state: state.clone(),
            update: None,
            loaded: Some(vec![1]),
            wanted,
        };
        let mut by_itself = inner(&ready, false);
        let available = UpdateState::Available { version: "2.0.0".into(), notes: "new".into() };
        assert_eq!((by_itself.forbid(), by_itself.loaded), (Some(available), None));
        // the user has asked for it
        let mut asked = inner(&ready, true);
        assert_eq!((asked.forbid(), asked.loaded), (None, Some(vec![1])));
        assert_eq!(inner(&UpdateState::Current, false).forbid(), None);
    }

    #[test]
    fn only_our_own_old_installers_go() {
        let folder = tempfile::tempdir().unwrap();
        let names = [
            "M4B Easy Edit-1.0.1-updater-FD5OTD",
            "M4B Easy Edit-notes",
            "M4B Easy Edit Two-1.0.1-updater-x",
            "other-updater-1",
        ];
        for name in names {
            std::fs::create_dir(folder.path().join(name)).unwrap();
            std::fs::write(folder.path().join(name).join("installer.exe"), "x").unwrap();
        }
        remove_old_installers(folder.path(), "M4B Easy Edit");
        let left = names.map(|name| folder.path().join(name).exists());
        assert_eq!(left, [false, true, true, true]);
    }

    #[test]
    fn old_or_partial_settings_keep_working() {
        let policy: UpdatePolicy = serde_json::from_value(json!({ "everyHours": 6 })).unwrap();
        assert_eq!(policy, UpdatePolicy { at_start: true, every_hours: 6, install: false });
    }
}
