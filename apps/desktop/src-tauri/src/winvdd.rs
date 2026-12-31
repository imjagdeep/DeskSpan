//! Windows: extend with the open-source Virtual Display Driver
//! (github.com/VirtualDrivers/Virtual-Display-Driver, MIT, signed by the
//! SignPath Foundation).
//!
//! Install once (administrator): the driver and Nefarius's nefcon (MIT, to
//! create the root device) are downloaded from GitHub, checked against the
//! SHA-256 values below, the driver's signing certificate is trusted and the
//! device installed. After that DeskSpan drives it without admin rights. The
//! driver keeps one monitor plugged in, and Windows' own display settings
//! switch it on and off (screens.rs): asked over its pipe to add or remove
//! one, the driver crashes every other time, and after five crashes Windows
//! stops it. Only a size it doesn't offer yet needs that: it goes into
//! C:\VirtualDisplayDriver\vdd_settings.xml (the installer lets users change
//! that folder) and the driver reads the file again.
//!
//! First version: one extended device at a time; more devices mirror.

use crate::media::DisplayPlan;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const PIPE: &str = r"\\.\pipe\MTTVirtualDisplayPipe";
const CONFIG_DIR: &str = r"C:\VirtualDisplayDriver";

const DRIVER_URL: &str = "https://github.com/VirtualDrivers/Virtual-Display-Driver/releases/download/25.7.23/VirtualDisplayDriver-x86.Driver.Only.zip";
const DRIVER_SHA256: &str = "e24210692b442b39af763536330ce78b423f19342b7a7792c26de3944e418b3a";
const NEFCON_URL: &str =
    "https://github.com/nefarius/nefcon/releases/download/v1.14.0/nefcon_v1.14.0.zip";
const NEFCON_SHA256: &str = "a15557da24a9efca203158de3b43b0eaf982db231f0194031f1ed428bc13e669";

/// The driver is installed and running (its pipe answers).
pub fn installed() -> bool {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(PIPE)
        .is_ok()
}

/// Install the driver: one Windows administrator prompt. Blocking.
pub fn install() -> Result<(), String> {
    if installed() {
        return Ok(());
    }
    let script = std::env::temp_dir().join("deskspan-install-display-driver.ps1");
    std::fs::write(&script, install_script())
        .map_err(|e| format!("cannot prepare the installer: {e}"))?;
    // Start-Process -Verb RunAs shows the UAC prompt; -Wait for the result.
    let launcher = format!(
        "$p = Start-Process -FilePath powershell.exe -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','{}'; exit $p.ExitCode",
        script.display()
    );
    let status = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &launcher,
        ])
        .status()
        .map_err(|e| format!("cannot start the installer: {e}"))?;
    let _ = std::fs::remove_file(&script);
    if !status.success() {
        return Err(match status.code() {
            Some(2) => {
                "a download didn't match its expected checksum; nothing was installed".into()
            }
            Some(1223) | None => "the administrator prompt was cancelled".into(),
            Some(c) => format!("the driver installer stopped (code {c})"),
        });
    }
    // The device takes a moment to start.
    let until = Instant::now() + Duration::from_secs(20);
    while Instant::now() < until {
        if installed() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err("the driver was installed but didn't start; restart Windows and try again".into())
}

/// PowerShell run as administrator: download, verify, trust, install.
fn install_script() -> String {
    format!(
        r#"$ErrorActionPreference = 'Stop'
$tmp = Join-Path $env:TEMP ('deskspan-vdd-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {{
  [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
  $drv = Join-Path $tmp 'driver.zip'; $nef = Join-Path $tmp 'nefcon.zip'
  Invoke-WebRequest -UseBasicParsing -Uri '{DRIVER_URL}' -OutFile $drv
  Invoke-WebRequest -UseBasicParsing -Uri '{NEFCON_URL}' -OutFile $nef
  if ((Get-FileHash $drv -Algorithm SHA256).Hash -ne '{DRIVER_SHA256}') {{ exit 2 }}
  if ((Get-FileHash $nef -Algorithm SHA256).Hash -ne '{NEFCON_SHA256}') {{ exit 2 }}
  Expand-Archive $drv -DestinationPath $tmp -Force
  Expand-Archive $nef -DestinationPath $tmp -Force
  # Trust the driver's signer (SignPath Foundation) for driver installs.
  $certs = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2Collection
  $certs.Import([IO.File]::ReadAllBytes((Join-Path $tmp 'VirtualDisplayDriver\mttvdd.cat')))
  $store = New-Object System.Security.Cryptography.X509Certificates.X509Store('TrustedPublisher','LocalMachine')
  $store.Open('ReadWrite'); foreach ($c in $certs) {{ $store.Add($c) }}; $store.Close()
  # Settings folder DeskSpan may change without admin: no monitors yet.
  New-Item -ItemType Directory -Path '{CONFIG_DIR}' -Force | Out-Null
  $xml = Get-Content (Join-Path $tmp 'VirtualDisplayDriver\vdd_settings.xml') -Raw
  $xml = $xml -replace '<count>\d+</count>', '<count>0</count>'
  Set-Content -Path '{CONFIG_DIR}\vdd_settings.xml' -Value $xml -Encoding UTF8
  & icacls '{CONFIG_DIR}' /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null
  $arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') {{ 'ARM64' }} else {{ 'x64' }}
  # Already there but stopped: start it, never add a second one.
  $old = @(Get-CimInstance Win32_PnPEntity | Where-Object {{ $_.HardwareID -contains 'Root\MttVDD' }})
  if ($old.Count -gt 0) {{ & pnputil /enable-device $old[0].DeviceID | Out-Null; & pnputil /restart-device $old[0].DeviceID | Out-Null; Start-Sleep -Seconds 5; exit 0 }}
  # The driver project's own install command (devcon style).
  $inst = Start-Process -FilePath (Join-Path $tmp "$arch\nefconw.exe") -Wait -PassThru -WorkingDirectory $tmp -ArgumentList 'install','.\VirtualDisplayDriver\MttVDD.inf','Root\MttVDD'
  Start-Sleep -Seconds 5
  # One is enough: two of them stop each other.
  @(Get-CimInstance Win32_PnPEntity | Where-Object {{ $_.HardwareID -contains 'Root\MttVDD' }}) | Select-Object -Skip 1 | ForEach-Object {{ & pnputil /remove-device $_.DeviceID | Out-Null }}
  exit $inst.ExitCode
}} finally {{
  Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}}
"#
    )
}

/// Send one command to the driver ("SETDISPLAYCOUNT 1", "RELOAD_DRIVER").
fn command(cmd: &str) -> Result<(), String> {
    let mut pipe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(PIPE)
        .map_err(|e| format!("the display driver isn't running ({e})"))?;
    let wide: Vec<u8> = cmd
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(|u| u.to_le_bytes())
        .collect();
    pipe.write_all(&wide)
        .map_err(|e| format!("the display driver didn't take the command: {e}"))
}

/// Offered from the start (tablets in points, common monitors), so few
/// devices need the driver to load again.
const SIZES: [(u32, u32); 14] = [
    (1024, 768),
    (1080, 810),
    (1133, 744),
    (1180, 820),
    (1194, 834),
    (1210, 834),
    (1366, 1024),
    (1376, 1032),
    (1280, 800),
    (1920, 1080),
    (1920, 1200),
    (2560, 1440),
    (2560, 1600),
    (3840, 2160),
];

/// The settings with one monitor that offers `w`×`h` too; None when they
/// already say so.
fn offer(xml: &str, w: u32, h: u32) -> Option<String> {
    let mut sizes = sizes_in(xml);
    if sizes.contains(&(w, h)) && xml.contains("<count>1</count>") {
        return None;
    }
    for s in SIZES.into_iter().chain([(w, h)]) {
        if !sizes.contains(&s) {
            sizes.push(s);
        }
    }
    let list: String = sizes
        .iter()
        .map(|(w, h)| {
            format!(
                "\n        <resolution>\n            <width>{w}</width>\n            <height>{h}</height>\n            <refresh_rate>60</refresh_rate>\n        </resolution>"
            )
        })
        .collect();
    let xml = replace_between(xml, "<count>", "</count>", "1");
    Some(replace_between(
        &xml,
        "<resolutions>",
        "</resolutions>",
        &format!("{list}\n    "),
    ))
}

fn sizes_in(xml: &str) -> Vec<(u32, u32)> {
    let number = |part: &str, tag: &str| -> Option<u32> {
        let (_, rest) = part.split_once(&format!("<{tag}>"))?;
        rest.split_once('<')?.0.trim().parse().ok()
    };
    xml.split("<resolution>")
        .skip(1)
        .filter_map(|part| Some((number(part, "width")?, number(part, "height")?)))
        .collect()
}

/// `text` with whatever is between the first `open`…`close` replaced.
fn replace_between(text: &str, open: &str, close: &str, inner: &str) -> String {
    match (text.find(open), text.find(close)) {
        (Some(a), Some(b)) if a + open.len() <= b => {
            format!("{}{}{}", &text[..a + open.len()], inner, &text[b..])
        }
        _ => text.to_string(),
    }
}

/// Show one virtual monitor sized for `plan`; its xcap monitor id.
pub fn create(plan: DisplayPlan) -> Result<u32, String> {
    if !installed() {
        return Err(
            "the Windows display driver isn't installed (DeskSpan › Home › Extend Desktop)".into(),
        );
    }
    // Windows has no Retina-style backing here: the desktop gets the
    // plan's point size, the phone scales it up.
    let (w, h) = (plan.points_w, plan.points_h);
    let path = PathBuf::from(CONFIG_DIR).join("vdd_settings.xml");
    let xml = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read the driver settings: {e}"))?;
    if let Some(xml) = offer(&xml, w, h) {
        std::fs::write(&path, xml)
            .map_err(|e| format!("cannot change the driver settings: {e}"))?;
        command("SETDISPLAYCOUNT 1")?;
    }
    let made = wait_for_screen(w, h);
    match &made {
        Ok(id) => tracing::info!("virtual monitor {id}: {w}x{h}"),
        Err(_) => remove(),
    }
    made
}

/// Switch the new monitor on: Windows leaves it off when it remembers it
/// that way. Its xcap monitor id once it has stayed for a second (a driver
/// that loads again first unplugs what was there).
fn wait_for_screen(w: u32, h: u32) -> Result<u32, String> {
    let until = Instant::now() + Duration::from_secs(12);
    let mut same: (Option<u32>, u32) = (None, 0);
    let mut problem = None;
    // Asked for once: Windows may shift it a little to fit.
    let mut place = read_place();
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(300));
        let found = match crate::screens::own_screen(true) {
            Ok(Some(name)) => match crate::screens::set_size(&name, w, h, place) {
                Ok(()) => {
                    place = None;
                    monitor_id(&name)
                }
                Err(e) => {
                    problem = Some(e);
                    None
                }
            },
            Ok(None) => None,
            Err(e) => {
                problem = Some(e);
                None
            }
        };
        same = match found {
            Some(_) if found == same.0 => (found, same.1 + 1),
            _ => (found, 0),
        };
        if let (Some(id), 3..) = same {
            return Ok(id);
        }
    }
    Err(problem.unwrap_or_else(|| "Windows didn't add the extra monitor".into()))
}

/// Where the monitor was last, so it comes back there.
fn place_file() -> PathBuf {
    PathBuf::from(CONFIG_DIR).join("deskspan-place.txt")
}

fn read_place() -> Option<(i32, i32)> {
    parse_place(&std::fs::read_to_string(place_file()).ok()?)
}

fn parse_place(text: &str) -> Option<(i32, i32)> {
    let (x, y) = text.trim().split_once(',')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

/// Take the virtual monitor away again: windows on it move back.
pub fn remove() {
    if let Some((x, y)) = crate::screens::own_place() {
        if let Err(e) = std::fs::write(place_file(), format!("{x},{y}")) {
            tracing::warn!("the extra screen's place wasn't kept: {e}");
        }
    }
    if let Err(e) = crate::screens::own_screen(false) {
        tracing::warn!("{e}");
    }
}

fn monitor_id(device: &str) -> Option<u32> {
    let all = xcap::Monitor::all().ok()?;
    let it = all.iter().find(|m| m.name().is_ok_and(|n| n == device))?;
    it.id().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_rewritten_in_place() {
        let xml = "<vdd_settings><monitors><count>0</count></monitors><resolutions><resolution><width>1920</width></resolution></resolutions></vdd_settings>";
        let out = replace_between(xml, "<count>", "</count>", "1");
        assert!(out.contains("<count>1</count>"));
        let out = replace_between(&out, "<resolutions>", "</resolutions>", "X");
        assert!(out.contains("<resolutions>X</resolutions>"));
        assert_eq!(replace_between("abc", "<x>", "</x>", "y"), "abc");
    }

    /// The picture isn't black, and moving the pointer makes a new one.
    /// Figures only: nothing of the screen is kept.
    fn shows_pictures(id: u32, x: i32, y: i32) {
        use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SetCursorPos};
        let wait = Duration::from_secs(1);
        let mut c = crate::wgcap::Capture::start(id, 30).unwrap();
        let until = Instant::now() + Duration::from_secs(4);
        let mut newest = None;
        while Instant::now() < until {
            if let Some(p) = c.next(Duration::from_millis(200)).unwrap() {
                newest = Some(p);
            }
        }
        let (still, w, h, _) = newest.expect("no picture");
        let sum: u64 = still
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| u64::from(p[1]))
            .sum();
        println!("  {w}x{h}, average brightness {}", sum / u64::from(w * h));
        assert!(sum / u64::from(w * h) > 5, "black");
        let mut was = Default::default();
        unsafe {
            GetCursorPos(&mut was).unwrap();
            SetCursorPos(x + 300, y + 300).unwrap();
        }
        let moved = c.next(wait).unwrap();
        let back = unsafe { SetCursorPos(was.x, was.y) };
        let (moved, ..) = moved.expect("no picture with the pointer");
        let changed = still
            .as_chunks::<4>()
            .0
            .iter()
            .zip(moved.as_chunks::<4>().0)
            .filter(|(a, b)| a != b)
            .count();
        println!("  pointer: {changed} pixels changed");
        assert!(changed > 20);
        back.unwrap();
    }

    /// Changes this computer's screens for a moment; needs the driver.
    #[test]
    #[ignore = "needs a Windows desktop with the driver"]
    fn really_extends() {
        let ours = || {
            let l = crate::screens::layout().unwrap();
            println!("{} {:?}", l.mode, l.screens);
            l.screens
                .into_iter()
                .filter(|s| s.deskspan)
                .collect::<Vec<_>>()
        };
        let keep = std::fs::read(place_file());
        let mut moved = None;
        for (w, h) in [
            (1180, 820),
            (1366, 1024),
            (1180, 820),
            (1180, 820),
            (1920, 1080),
            (1180, 820),
        ] {
            let plan = DisplayPlan {
                points_w: w,
                points_h: h,
                scale: 2,
            };
            let began = Instant::now();
            let id = create(plan).unwrap();
            println!("monitor {id} after {:?}", began.elapsed());
            let mine = ours();
            assert_eq!(mine.len(), 1);
            assert_eq!((mine[0].w, mine[0].h), (w, h));
            assert_eq!(mine[0].mirror_of, None);
            assert!(crate::video::has_size(id));
            shows_pictures(id, mine[0].x, mine[0].y);
            // Moved to the left of the main screen, it comes back there.
            let left = Some((-(w as i32), 0));
            if moved == left {
                assert_eq!(Some((mine[0].x, mine[0].y)), left);
            }
            let name = crate::screens::own_screen(true).unwrap().unwrap();
            crate::screens::set_size(&name, w, h, left).unwrap();
            assert_eq!(crate::screens::own_place(), left);
            moved = left;
            remove();
            std::thread::sleep(Duration::from_secs(2));
            assert!(ours().is_empty());
        }
        match keep {
            Ok(old) => std::fs::write(place_file(), old).unwrap(),
            Err(_) => std::fs::remove_file(place_file()).unwrap(),
        }
    }

    #[test]
    fn reads_its_place() {
        assert_eq!(parse_place("-1180,40\n"), Some((-1180, 40)));
        assert_eq!(parse_place("4920"), None);
        assert_eq!(parse_place("a,b"), None);
    }

    #[test]
    fn a_known_size_needs_no_reload() {
        let xml = "<count>0</count><resolutions><resolution><width>800</width><height>600</height></resolution></resolutions>";
        let first = offer(xml, 1000, 700).unwrap();
        assert!(first.contains("<count>1</count>"));
        let sizes = sizes_in(&first);
        assert!([(800, 600), (1000, 700), (1180, 820)]
            .iter()
            .all(|s| sizes.contains(s)));
        assert_eq!(offer(&first, 1000, 700), None);
        assert_eq!(offer(&first, 1180, 820), None);
        assert!(offer(&first, 820, 1180).is_some());
    }

    #[test]
    fn installer_pins_both_downloads() {
        let s = install_script();
        assert!(s.contains(DRIVER_SHA256) && s.contains(NEFCON_SHA256));
        assert!(s.contains("Root\\MttVDD"));
    }
}
