//! Commands callable from the frontend through `src/lib/ipc.ts`.
//! Every payload type derives `TS` so `cargo test` regenerates `src/bindings/*.ts`.

use std::path::PathBuf;
use std::time::Duration;

use m4b::Cover;
use m4b::convert::Conversion;
use m4b::level::{Levels, USUAL};
use m4b::preview;
use m4b::sound::Format;
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;

use crate::error::{AppErrorKind, AppResult};
use crate::jobs::{Jobs, Kind};
use crate::library::{BookInfo, Library, LoudnessInfo, Outlook, SoundSettings, files_in, shown};
use crate::player::{Player, PlayerState, Speaker};
use crate::saving::{self, Bin, Means, Reporter, SaveProgress, SaveRequest, Saved, Unfinished};
use crate::updates::{self, UpdatePolicy, UpdateState};

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "AppInfo.ts")]
pub struct AppInfo {
    pub version: String,
    pub os: String,
    pub arch: String,
    /// Can the app install updates without asking for a password?
    pub updates_itself: bool,
}

#[tauri::command]
pub fn app_info(app: AppHandle) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        updates_itself: updates::can_install_by_itself(),
    }
}

/// The licences of everything this program is made of (`pnpm notices`).
#[tauri::command]
pub async fn licences(app: AppHandle) -> AppResult<String> {
    aside(move || Ok(std::fs::read_to_string(app.path().resolve("LICENCES.txt", BaseDirectory::Resource)?)?))
        .await
}

/// Runs on a thread for waiting work, so the window stays alive.
async fn aside<T: Send + 'static>(work: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(work).await?
}

// --- books -----------------------------------------------------------------------------------------------------

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "kind")]
#[ts(export, export_to = "Opened.ts")]
pub enum Opened {
    Book { book: Box<BookInfo> },
    Failed { file_name: String, error: AppErrorKind, message: String },
}

/// Opens files, and all audiobooks in folders.
#[tauri::command]
pub async fn open_books(app: AppHandle, paths: Vec<PathBuf>) -> AppResult<Vec<Opened>> {
    open_all(app, paths).await
}

/// Opens the files the program was started with ("Open with"). Each is given out once. The interface never gets their names
/// first: on Linux they are not always text.
#[tauri::command]
pub async fn open_launch_files(app: AppHandle) -> AppResult<Vec<Opened>> {
    let paths = app.state::<Library>().take_waiting();
    open_all(app, paths).await
}

async fn open_all(app: AppHandle, paths: Vec<PathBuf>) -> AppResult<Vec<Opened>> {
    aside(move || {
        let library = app.state::<Library>();
        let open = |path: PathBuf| match library.open(&path) {
            Ok(entry) => Opened::Book { book: entry.info().into() },
            Err(e) => {
                log::warn!("{}: {e}", path.display());
                let name = path.file_name().unwrap_or(path.as_os_str());
                Opened::Failed {
                    file_name: name.to_string_lossy().into(),
                    error: e.kind(),
                    message: e.to_string(),
                }
            }
        };
        Ok(files_in(&paths).into_iter().map(open).collect())
    })
    .await
}

/// All opened books: the interface may be a new one.
#[tauri::command]
pub fn books(library: State<'_, Library>) -> Vec<BookInfo> {
    library.all().iter().map(|b| b.info()).collect()
}

#[tauri::command]
pub fn close_book(library: State<'_, Library>, book: u32) {
    library.close(book);
}

/// Reads and checks a picture for a cover. Its number is part of its address and of a [`SaveRequest`].
#[tauri::command]
pub async fn choose_picture(app: AppHandle, path: PathBuf) -> AppResult<u32> {
    aside(move || {
        if std::fs::metadata(&path)?.len() > m4b::cover::LARGEST_FILE {
            return Err(m4b::Error::Picture("the file is too large".into()).into());
        }
        let cover = Cover::from_picture(std::fs::read(&path)?)?;
        Ok(app.state::<Library>().keep_picture(cover))
    })
    .await
}

#[tauri::command]
pub fn drop_picture(library: State<'_, Library>, picture: u32) {
    library.drop_picture(picture);
}

// --- sound -----------------------------------------------------------------------------------------------------

#[tauri::command]
pub fn outlook(library: State<'_, Library>, book: u32, settings: SoundSettings) -> AppResult<Outlook> {
    library.get(book)?.outlook(settings)
}

/// Measures the whole book (once), about 10 seconds for 10 hours.
#[tauri::command]
pub async fn loudness(
    app: AppHandle,
    job: u32,
    book: u32,
    channels: u16,
    on_progress: Channel<f32>,
) -> AppResult<LoudnessInfo> {
    let entry = app.state::<Library>().get(book)?;
    app.state::<Jobs>()
        .run(job, Kind::Look, move |means| {
            let progress = |p| {
                let _ = on_progress.send(p);
            };
            let levels = saving::levels(&entry, channels.clamp(1, 2), means, &progress)?;
            Ok(LoudnessInfo { loudness: levels.as_heard(), gain: levels.gain_to(USUAL) })
        })
        .await
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "ListenRequest.ts")]
pub struct ListenRequest {
    pub book: u32,
    /// `null`: only the original
    pub sound: Option<SoundSettings>,
    pub start_ms: u32,
    pub length_ms: u32,
    /// Begin with the converted version.
    pub converted: bool,
}

/// Longest passage: both versions are kept in memory.
const LONGEST_PASSAGE_MS: u32 = 60_000;

/// Plays a passage. Ends when it is over, stopped, or replaced by another one.
#[tauri::command]
pub async fn listen(app: AppHandle, request: ListenRequest, on_state: Channel<PlayerState>) -> AppResult<()> {
    let ticket = app.state::<Player>().begin();
    let work = {
        let app = app.clone();
        move || prepare(&app, ticket, &request)
    };
    aside(work).await?;
    let player = app.state::<Player>();
    loop {
        let state = player.state(ticket);
        // a closed interface does not listen any more
        let heard = on_state.send(state).is_ok();
        if !state.playing || !heard {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if player.is_current(ticket) {
        player.stop();
    }
    Ok(())
}

fn prepare(app: &AppHandle, ticket: u32, request: &ListenRequest) -> AppResult<()> {
    let player = app.state::<Player>();
    let entry = app.state::<Library>().get(request.book)?;
    let source = entry.book.source()?;
    let (start, length) = (u64::from(request.start_ms), u64::from(request.length_ms.min(LONGEST_PASSAGE_MS)));
    let speaker = Speaker::open()?;
    let before = preview::original(source, start, length)?;
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let means = Means { threads: crate::efficiency::worker_threads(), on_thread: &|| {}, cancel: &cancel };
    let after = match request.sound {
        None => None,
        Some(settings) => {
            let plan = settings.plan(source.sound)?;
            let levels = if plan.loudness.is_some() {
                Some(saving::levels(&entry, plan.channels, &means, &|_| {})?)
            } else if plan.format == Format::XheAac {
                // The numbers only go into the description of the stream: those of the passage are good enough here.
                let pcm = m4b::convert::mix(before.samples.clone(), before.channels, plan.channels);
                Some(std::sync::Arc::new(Levels::measure(&pcm, before.sample_rate, plan.channels, 0)?))
            } else {
                None
            };
            let conversion = Conversion::new(source, plan, levels.as_deref())?;
            let control =
                m4b::work::Control { threads: 1, on_thread: &|| {}, progress: &|_| {}, cancel: &cancel };
            Some(preview::converted(source, &conversion, start, length, &control)?)
        }
    };
    if !player.is_current(ticket) {
        return Ok(());
    }
    player.play(ticket, &speaker, [Some(before), after], request.converted, is_test(app))
}

/// Which of the two versions is to be heard.
#[tauri::command]
pub fn listen_to(player: State<'_, Player>, converted: bool) {
    player.choose(converted);
}

#[tauri::command]
pub fn stop_listening(player: State<'_, Player>) {
    player.stop();
}

// --- saving ----------------------------------------------------------------------------------------------------

/// Tests run with folders of their own (`appDirectoriesOverride`): no sound, and no traces in the recycle bin.
fn is_test(app: &AppHandle) -> bool {
    app.config().app.app_directories_override.is_some()
}

pub fn unfinished(app: &AppHandle) -> AppResult<Unfinished> {
    Ok(Unfinished::new(app.path().app_data_dir()?.join("unfinished.txt")))
}

#[tauri::command]
pub async fn save_book(
    app: AppHandle,
    job: u32,
    request: SaveRequest,
    on_progress: Channel<SaveProgress>,
) -> AppResult<Saved> {
    let unfinished = unfinished(&app)?;
    let bin = if is_test(&app) { Bin::Folder(app.path().app_data_dir()?.join("bin")) } else { Bin::System };
    let inner = app.clone();
    let saved = app
        .state::<Jobs>()
        .run(job, Kind::Save, move |means| {
            let send = |progress| {
                let _ = on_progress.send(progress);
            };
            let library = inner.state::<Library>();
            let result = saving::save(&library, request, means, &Reporter::new(&send), &bin, &|folder| {
                unfinished.note(folder)
            });
            unfinished.done();
            result
        })
        .await;
    if let Err(e) = &saved
        && e.kind() != AppErrorKind::Cancelled
    {
        log::warn!("saving: {e}");
    }
    saved
}

/// A free name next to the original, for the save dialog.
#[tauri::command]
pub fn suggested_path(library: State<'_, Library>, book: u32, suffix: String) -> AppResult<String> {
    Ok(shown(&saving::beside(&library.get(book)?.book.path, &suffix)))
}

#[tauri::command]
pub fn cancel(jobs: State<'_, Jobs>, job: u32) {
    jobs.cancel(job);
}

// --- updates ---------------------------------------------------------------------------------------------------

#[tauri::command]
pub fn update_state(app: AppHandle) -> UpdateState {
    updates::state(&app)
}

#[tauri::command]
pub fn update_policy(app: AppHandle) -> UpdatePolicy {
    updates::policy(&app)
}

#[tauri::command]
pub fn set_update_policy(app: AppHandle, policy: UpdatePolicy) -> AppResult<()> {
    updates::set_policy(&app, policy)
}

/// "Check for updates" in the menu.
#[tauri::command]
pub async fn check_for_update(app: AppHandle) -> AppResult<UpdateState> {
    updates::check(&app).await
}

/// The user wants the update that was found.
#[tauri::command]
pub async fn load_update(app: AppHandle) -> AppResult<()> {
    updates::load(&app).await
}

/// "Install and restart", with a loaded update.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> AppResult<()> {
    updates::install(&app).await
}
