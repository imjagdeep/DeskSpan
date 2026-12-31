//! DeskSpan: use a phone, tablet or another computer as a second screen.
//! Tray app with a small local server (server.rs) that receivers open in a
//! browser; media.rs gives each receiver a WebRTC connection (peer.rs) with
//! the encoded screen (video.rs, Cisco's OpenH264 via h264lib.rs).

mod account;
mod adb;
mod audio;
mod beacon;
mod desklab;
mod devices;
mod discover;
mod h264lib;
mod input;
mod keys;
mod log;
mod media;
mod nearby;
mod peer;
mod permissions;
mod quality;
#[cfg(target_os = "macos")]
mod scaudio;
#[cfg(target_os = "macos")]
mod sck;
mod screens;
#[cfg(target_os = "macos")]
mod scstream;
mod secret;
mod server;
mod settings;
mod tray;
#[cfg(target_os = "macos")]
mod vdisplay;
mod video;
#[cfg(target_os = "macos")]
mod vtenc;
#[cfg(windows)]
mod wgcap;
#[cfg(windows)]
mod winvdd;

use server::{Decision, Hub};
use settings::Settings;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::{AppHandle, Manager, State, WindowEvent};
use tauri_plugin_opener::OpenerExt;

type CmdResult<T> = Result<T, String>;

pub struct AppState {
    data_dir: PathBuf,
    settings: Mutex<Settings>,
}

impl AppState {
    /// A panic elsewhere must not lock everyone out: take the data anyway.
    fn settings(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// A small system notification; failures only matter to the log.
pub fn notify(app: &AppHandle, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        tracing::warn!("notification failed: {e}");
    }
}

/// Start the server with the saved port and network choice.
pub async fn start_sharing_now(app: &AppHandle) -> CmdResult<()> {
    let (port, everywhere) = {
        let st = app.state::<AppState>();
        let s = st.settings();
        (s.port, s.listen_everywhere)
    };
    let hub = app.state::<Arc<Hub>>().inner().clone();
    hub.start(port, everywhere).await
}

pub fn stop_sharing_now(app: &AppHandle) {
    app.state::<Arc<Hub>>().stop();
}

#[derive(serde::Serialize)]
struct AppInfo {
    version: String,
    platform: &'static str,
    /// This computer's name, as receivers see it.
    host_name: String,
}

#[tauri::command]
fn app_info(app: AppHandle) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        platform: std::env::consts::OS,
        host_name: discover::display_name(),
    }
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings().clone()
}

/// Saved; if the port or network choice changed while sharing, sharing
/// restarts with the new ones.
#[tauri::command]
async fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    hub: State<'_, Arc<Hub>>,
    settings: Settings,
) -> CmdResult<Settings> {
    let mut next = settings.clamp();
    let before = state.settings().clone();
    // The app decides these, not the page.
    next.autostart_applied = before.autostart_applied;
    next.easy_applied = before.easy_applied;
    next.smooth_applied = before.smooth_applied;
    next.save(&state.data_dir)?;
    *state.settings() = next.clone();
    hub.set_sound(next.sound);
    if next.extend != before.extend {
        hub.set_mode(next.extend)?;
    }
    let moved = next.port != before.port || next.listen_everywhere != before.listen_everywhere;
    if moved && hub.status().running {
        hub.stop();
        start_sharing_now(&app).await?;
    }
    Ok(next)
}

#[tauri::command]
async fn start_sharing(app: AppHandle) -> CmdResult<()> {
    start_sharing_now(&app).await
}

#[tauri::command]
fn stop_sharing(hub: State<'_, Arc<Hub>>) {
    hub.stop();
}

/// Phones and tablets with the DeskSpan app open.
#[tauri::command]
async fn find_screens() -> CmdResult<Vec<discover::Found>> {
    nearby::find().await
}

/// Ask one of them to be a screen; shares first if that's still off.
#[tauri::command]
async fn invite_screen(
    app: AppHandle,
    name: String,
    address: String,
    control: bool,
) -> CmdResult<()> {
    start_sharing_now(&app).await?;
    let hub = app.state::<Arc<Hub>>().inner().clone();
    nearby::invite(&hub, &name, &address, control).await
}

/// DeskSpan computers sharing on the network (not this one).
#[tauri::command]
async fn find_computers() -> CmdResult<Vec<discover::Found>> {
    tauri::async_runtime::spawn_blocking(|| discover::find(std::time::Duration::from_millis(1500)))
        .await
        .map_err(|e| format!("the search stopped: {e}"))?
}

/// Show another computer's screen in a DeskSpan window: its screen page
/// (the same one a phone opens), from its own DeskSpan.
#[tauri::command]
async fn open_viewer(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    address: String,
) -> CmdResult<()> {
    let port = state.settings().port;
    let address = discover::normalize_address(&address, port)?;
    if !discover::is_local_address(&address) {
        return Err(
            "DeskSpan only opens computers on your own network (like 192.168.x.x or a .local name)"
                .into(),
        );
    }
    let shown = name.trim();
    let shown = if shown.is_empty() {
        address.as_str()
    } else {
        shown
    };
    // Is it sharing? Say so here rather than in a browser error page.
    let reach = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        tokio::net::TcpStream::connect(address.as_str()),
    )
    .await;
    if !matches!(reach, Ok(Ok(_))) {
        return Err(format!(
            "{shown} isn't sharing right now: open DeskSpan on it and turn on sharing, then try again"
        ));
    }
    show_viewer(&app, shown, &address, None)
}

/// The page's title while its picture wants the whole screen (receiver/src/main.ts).
const FULL_SCREEN_TITLE: &str = "DeskSpan (full screen)";

/// Its screen page in a window; `token` when it invited this computer.
fn show_viewer(app: &AppHandle, shown: &str, address: &str, token: Option<&str>) -> CmdResult<()> {
    use tauri::{WebviewUrl, WebviewWindowBuilder};
    // The name the other computer shows in its Allow question.
    let me = discover::display_name();
    let mut url = tauri::Url::parse_with_params(
        &format!("http://{address}/"),
        // full=1: this window goes full screen when the page asks (below).
        &[("viewer", "1"), ("full", "1"), ("name", me.as_str())],
    )
    .map_err(|e| format!("cannot open {address}: {e}"))?;
    url.set_fragment(token.map(|t| format!("t={t}")).as_deref());
    let label = format!(
        "viewer-{}",
        address
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
    );
    if let Some(w) = app.get_webview_window(&label) {
        if token.is_some() {
            w.navigate(url).map_err(|e| e.to_string())?;
            // The same page with another token doesn't load by itself.
            w.reload().map_err(|e| e.to_string())?;
        }
        let _ = w.unminimize();
        let _ = w.show();
        return w.set_focus().map_err(|e| e.to_string());
    }
    let window = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url))
        .title(format!("{shown} — DeskSpan"))
        .inner_size(1280.0, 800.0)
        .min_inner_size(480.0, 320.0)
        .center()
        // The page belongs to the other computer, so it can't use our
        // commands. Its title says whether the picture wants the whole screen
        // (a web page's own full screen only fills the window on Windows).
        .on_document_title_changed(|w, title| {
            if let Err(e) = w.set_fullscreen(title == FULL_SCREEN_TITLE) {
                tracing::warn!("full screen: {e}");
            }
        })
        .build()
        .map_err(|e| format!("cannot open the window: {e}"))?;
    let view = window.clone();
    window.on_window_event(move |e| {
        // Left another way (the green button on a Mac): the page's button follows.
        if let (tauri::WindowEvent::Resized(_), Ok(full)) = (e, view.is_fullscreen()) {
            let _ = view.eval(format!("window.deskspanFull?.({full})"));
        }
    });
    Ok(())
}

#[tauri::command]
fn hub_status(hub: State<'_, Arc<Hub>>) -> server::Status {
    hub.status()
}

/// The picture: preparing / streaming / error, size and frame rate.
#[tauri::command]
fn video_status(video: State<'_, video::Video>) -> video::VideoStatus {
    video.status()
}

/// Phones and tablets on a USB cable, and what the cable carries.
#[tauri::command]
async fn cable_report() -> CmdResult<deskspan_transport::cable::Report> {
    tauri::async_runtime::spawn_blocking(deskspan_transport::cable::look)
        .await
        .map_err(|e| format!("cannot look at the USB ports: {e}"))?
}

/// The newest log lines, for Connection details.
#[tauri::command]
fn recent_log() -> Vec<String> {
    log::recent()
}

/// Show the picture on a connected device now: a copy, or an extra display.
#[tauri::command]
fn session_show(hub: State<'_, Arc<Hub>>, session: u64, extend: bool) -> CmdResult<()> {
    hub.show_on(session, extend)
}

/// The picture isn't coming: try again from the start.
#[tauri::command]
fn session_restart(hub: State<'_, Arc<Hub>>, session: u64) -> CmdResult<()> {
    hub.restart_picture(session)
}

/// Another computer asks this one to be its screen.
#[tauri::command]
fn screen_invite(beacon: State<'_, beacon::Beacon>) -> Option<beacon::Invited> {
    beacon.invited()
}

#[tauri::command]
fn answer_invite(beacon: State<'_, beacon::Beacon>, id: u64, yes: bool) {
    beacon.answer(id, yes);
}

/// What macOS lets DeskSpan do (always yes elsewhere).
#[tauri::command]
fn permissions() -> permissions::Permissions {
    permissions::look()
}

#[tauri::command]
fn session_disconnect(hub: State<'_, Arc<Hub>>, session: u64) -> CmdResult<()> {
    hub.disconnect(session)
}

/// Windows: is the extend display driver installed? (Always "n/a" elsewhere.)
#[tauri::command]
fn extend_driver_status() -> &'static str {
    #[cfg(windows)]
    {
        if winvdd::installed() {
            "installed"
        } else {
            "missing"
        }
    }
    #[cfg(not(windows))]
    {
        "not-needed"
    }
}

/// Windows: install the extend display driver (one administrator prompt).
#[tauri::command]
async fn install_extend_driver() -> CmdResult<()> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(winvdd::install)
            .await
            .map_err(|e| format!("cannot run the installer: {e}"))?
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// Android phones by USB cable: find or download adb, remember it's on.
#[tauri::command]
async fn usb_setup(state: State<'_, AppState>, hub: State<'_, Arc<Hub>>) -> CmdResult<()> {
    hub.inner().usb_setup().await?;
    let mut s = state.settings().clone();
    s.usb_cable = true;
    s.save(&state.data_dir)?;
    *state.settings() = s;
    Ok(())
}

#[tauri::command]
fn usb_off(state: State<'_, AppState>, hub: State<'_, Arc<Hub>>) -> CmdResult<()> {
    hub.usb_off();
    let mut s = state.settings().clone();
    s.usb_cable = false;
    s.save(&state.data_dir)?;
    *state.settings() = s;
    Ok(())
}

/// A fresh QR link and code; the old ones stop working.
#[tauri::command]
fn new_pairing(hub: State<'_, Arc<Hub>>) -> CmdResult<()> {
    hub.new_pairing()
}

/// The answer to "Allow <device>?".
#[tauri::command]
fn answer_request(
    hub: State<'_, Arc<Hub>>,
    id: String,
    allow: bool,
    control: bool,
) -> CmdResult<()> {
    hub.answer(&id, Decision { allow, control })
}

#[tauri::command]
fn devices_list(hub: State<'_, Arc<Hub>>) -> Vec<devices::Device> {
    hub.devices()
}

#[tauri::command]
fn device_remove(hub: State<'_, Arc<Hub>>, id: String) -> CmdResult<()> {
    hub.remove_device(&id)
}

#[tauri::command]
fn device_set_control(hub: State<'_, Arc<Hub>>, id: String, control: bool) -> CmdResult<()> {
    hub.set_control(&id, control)
}

/// Extend (its own extra display) or mirror; used at its next connection.
#[tauri::command]
fn device_set_extend(hub: State<'_, Arc<Hub>>, id: String, extend: bool) -> CmdResult<()> {
    hub.set_extend(&id, extend)
}

#[tauri::command]
fn device_set_main(hub: State<'_, Arc<Hub>>, id: String, main: bool) -> CmdResult<()> {
    hub.set_main_display(&id, main)
}

/// Every screen on the computer (Displays page).
#[tauri::command]
async fn screens_layout() -> CmdResult<screens::Layout> {
    tauri::async_runtime::spawn_blocking(screens::layout)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn screens_arrange(places: Vec<screens::Place>) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || screens::arrange(places))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn screens_set_main(id: String) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || screens::set_main(&id))
        .await
        .map_err(|e| e.to_string())?
}

/// Duplicate (true) or extend (false) the screens.
#[tauri::command]
async fn screens_set_mode(duplicate: bool) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || screens::set_mode(duplicate))
        .await
        .map_err(|e| e.to_string())?
}

/// A device's own picture settings, or None to follow the default.
#[tauri::command]
fn device_set_picture(
    hub: State<'_, Arc<Hub>>,
    id: String,
    picture: Option<quality::Quality>,
) -> CmdResult<()> {
    hub.set_picture(&id, picture)
}

#[tauri::command]
fn device_rename(hub: State<'_, Arc<Hub>>, id: String, name: String) -> CmdResult<()> {
    hub.rename_device(&id, &name)
}

/// Only these pages can be opened from the app.
#[tauri::command]
fn open_link(app: AppHandle, hub: State<'_, Arc<Hub>>, id: String) -> CmdResult<()> {
    // The page other devices open, to see it here.
    if id == "page" {
        let url = hub.status().urls.into_iter().next();
        return app
            .opener()
            .open_url(url.ok_or("start sharing first")?, None::<&str>)
            .map_err(|e| e.to_string());
    }
    #[cfg(target_os = "macos")]
    match id.as_str() {
        "screen-permission" => permissions::list_in_settings(false),
        "control-permission" => permissions::list_in_settings(true),
        _ => {}
    }
    let url = match id.as_str() {
        "site" => "https://getdesklab.com/",
        "repo" => "https://github.com/imjagdeep/DeskSpan",
        "issues" => "https://github.com/imjagdeep/DeskSpan/issues",
        "releases" => "https://github.com/imjagdeep/DeskSpan/releases/latest",
        "developer" => "https://github.com/imjagdeep",
        "deskzero" => "https://github.com/imjagdeep/DeskZero/releases/latest",
        "deskmedic" => "https://github.com/imjagdeep/DeskMedic/releases/latest",
        "deskfolio" => "https://github.com/imjagdeep/DeskFolio/releases/latest",
        "deskshot" => "https://github.com/imjagdeep/DeskShot/releases/latest",
        #[cfg(target_os = "macos")]
        "wifi" => "x-apple.systempreferences:com.apple.wifi-settings-extension",
        #[cfg(target_os = "macos")]
        "hotspot" => "x-apple.systempreferences:com.apple.Sharing-Settings.extension",
        #[cfg(windows)]
        "wifi" => "ms-settings:network-wifi",
        #[cfg(windows)]
        "hotspot" => "ms-settings:network-mobilehotspot",
        // macOS: System Settings › Privacy & Security › Screen Recording.
        "screen-permission" => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
        }
        "control-permission" => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        }
        _ => return Err(format!("unknown link {id}")),
    };
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

/// The other DeskLab tools and whether each is installed here.
#[tauri::command]
fn desklab_tools() -> Vec<desklab::LabTool> {
    desklab::list("deskspan")
}

/// Start another DeskLab tool, optionally handing it one file.
#[tauri::command]
fn open_tool(id: String, file: Option<PathBuf>) -> CmdResult<()> {
    desklab::open(&id, file.as_deref())
}

// ---------- the optional DeskLab account (all calls go through account.rs) ----------

type Acct<'a> = State<'a, account::Account>;

#[tauri::command]
async fn account_status(acct: Acct<'_>) -> CmdResult<account::Status> {
    acct.status().await.map_err(account::plain)
}

#[tauri::command]
async fn account_send_code(acct: Acct<'_>, email: String) -> CmdResult<()> {
    acct.send_code(&email).await.map_err(account::plain)
}

#[tauri::command]
async fn account_verify(acct: Acct<'_>, email: String, code: String) -> CmdResult<()> {
    acct.verify(&email, &code).await.map_err(account::plain)
}

#[tauri::command]
async fn account_login(acct: Acct<'_>, email: String, password: String) -> CmdResult<()> {
    acct.login(&email, &password).await.map_err(account::plain)
}

#[tauri::command]
async fn account_logout(acct: Acct<'_>) -> CmdResult<()> {
    acct.logout().await.map_err(account::plain)
}

#[tauri::command]
async fn account_set_password(
    acct: Acct<'_>,
    password: String,
    current: Option<String>,
) -> CmdResult<()> {
    acct.set_password(&password, current.as_deref())
        .await
        .map_err(account::plain)
}

#[tauri::command]
async fn account_remove_password(acct: Acct<'_>) -> CmdResult<()> {
    acct.remove_password().await.map_err(account::plain)
}

#[tauri::command]
async fn account_sign_out_device(acct: Acct<'_>, id: String) -> CmdResult<()> {
    acct.sign_out_device(&id).await.map_err(account::plain)
}

#[tauri::command]
async fn account_delete(acct: Acct<'_>, confirm: String) -> CmdResult<()> {
    acct.delete(&confirm).await.map_err(account::plain)
}

/// A downloaded update is ready: tell someone who only has the tray icon.
#[tauri::command]
fn notify_update(app: AppHandle, version: String) {
    notify(
        &app,
        &format!("DeskSpan {version} is ready"),
        "Open DeskSpan and choose Restart to update. It takes a few seconds.",
    );
}

/// Installed copies start with the computer (tray ready, trusted devices
/// can reconnect); offered once, then it's the user's setting.
fn first_start_autostart(app: &AppHandle, s: &mut Settings) {
    use tauri_plugin_autostart::ManagerExt;
    if s.autostart_applied {
        return;
    }
    s.autostart_applied = true;
    let installed = std::env::current_exe()
        .map(|p| {
            let p = p.to_string_lossy().to_lowercase();
            p.contains("appdata") || p.starts_with("/applications")
        })
        .unwrap_or(false);
    if installed {
        if let Err(e) = app.autolaunch().enable() {
            tracing::warn!("could not turn on start with the computer: {e}");
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Ignored if a subscriber is already set (tests).
    let _ = tracing_subscriber::fmt()
        .with_writer(|| log::Tee)
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .try_init();
    tauri::Builder::default()
        // Must be first: a second launch opens the running window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--background"]),
        ))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        // Reopen where it was left, never hidden.
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::all()
                        - tauri_plugin_window_state::StateFlags::VISIBLE,
                )
                .build(),
        )
        .setup(|app| {
            // DESKSPAN_DATA_DIR points it elsewhere (testing, portable use).
            let data_dir = match std::env::var_os("DESKSPAN_DATA_DIR") {
                Some(d) => PathBuf::from(d),
                None => app.path().app_data_dir()?,
            };
            std::fs::create_dir_all(&data_dir)?;
            let mut settings = Settings::load(&data_dir);
            first_start_autostart(app.handle(), &mut settings);
            // Once; turned off in Settings after that, it stays off.
            if !settings.easy_applied {
                settings.easy_applied = true;
                settings.start_on_launch = true;
            }
            if !settings.smooth_applied {
                settings.smooth();
            }
            if let Err(e) = settings.save(&data_dir) {
                tracing::warn!("{e}");
            }
            // Left on by a crash, or switched on by Windows: nobody is there yet.
            #[cfg(windows)]
            winvdd::remove();
            let start_now = settings.start_on_launch;
            let usb_cable = settings.usb_cable;
            let hub = Hub::new(app.handle().clone(), &data_dir);
            let video = video::Video::new(data_dir.clone());
            media::start(
                app.handle().clone(),
                hub.clone(),
                video.clone(),
                data_dir.clone(),
            );
            if usb_cable {
                // Finds the adb set up before (no download unless it's gone).
                let hub = hub.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = hub.usb_setup().await {
                        tracing::warn!("USB cable: {e}");
                    }
                });
            }
            app.manage(hub);
            app.manage(video);
            app.manage(AppState {
                data_dir,
                settings: Mutex::new(settings),
            });
            app.manage(account::Account::new("deskspan")?);
            beacon::start(app.handle().clone());
            tray::build(app.handle())?;
            // Monitors plugged in later: ask whether to extend or duplicate.
            screens::watch(app.handle().clone());

            if start_now {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = start_sharing_now(&handle).await {
                        notify(&handle, "DeskSpan could not start sharing", &e);
                    }
                });
            }
            // Started with the computer: stay in the tray.
            if !std::env::args().any(|a| a == "--background") {
                tray::show_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps DeskSpan (and sharing) in the tray.
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            get_settings,
            save_settings,
            start_sharing,
            stop_sharing,
            hub_status,
            video_status,
            cable_report,
            recent_log,
            session_show,
            session_disconnect,
            session_restart,
            screen_invite,
            answer_invite,
            permissions,
            new_pairing,
            usb_setup,
            extend_driver_status,
            install_extend_driver,
            usb_off,
            answer_request,
            devices_list,
            device_remove,
            device_set_control,
            device_set_extend,
            device_set_main,
            device_set_picture,
            find_computers,
            find_screens,
            invite_screen,
            open_viewer,
            device_rename,
            screens_layout,
            screens_arrange,
            screens_set_main,
            screens_set_mode,
            open_link,
            desklab_tools,
            open_tool,
            notify_update,
            account_status,
            account_send_code,
            account_verify,
            account_login,
            account_logout,
            account_set_password,
            account_remove_password,
            account_sign_out_device,
            account_delete,
        ])
        .run(tauri::generate_context!())
        .expect("error while running DeskSpan");
}
