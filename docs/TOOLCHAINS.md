# Layout and tools

```
apps/desktop      Windows, macOS and Linux app (Tauri 2: Rust host + React window)
  src/            the window: Device Matrix, Session Inspector, settings
  receiver/       the page any browser can open to become a screen
  src-tauri/      sharing, pairing, capture, encoding, WebRTC, input, tray
apps/android      Android app (Kotlin, Jetpack Compose)
apps/ios          iPhone and iPad app (Swift, SwiftUI)
packages/protocol messages, telemetry and tunnel bytes (Rust, TypeScript, shared examples)
packages/transport adb and iPhone tunnels, cable and Wi-Fi detection, bitrate control (Rust)
packages/ui       theme tokens → CSS, Swift and Kotlin; component spec
```

`packages/protocol/fixtures/messages.json` holds one example of every message. The Rust, TypeScript, Kotlin and Swift tests all read that file, so a change that only one side knows about fails.

After changing `packages/ui/theme.css` run `npm run tokens`; CI checks that it was done.

## What each platform needs

| To build | You need |
|---|---|
| Everything on the desktop | Node 22+, current stable Rust, CMake 3.16+ (the Opus sound library is built from source) |
| Windows | Windows 10 21H2+ x64, Visual Studio 2022 Build Tools with "Desktop development with C++", WebView2 (part of Windows 11) |
| macOS | macOS 14+, Xcode 16+ (full Xcode for iOS, command line tools for the desktop app only); for one app for both chips: `rustup target add aarch64-apple-darwin x86_64-apple-darwin` |
| Linux | Ubuntu 24.04 or similar, `bash .github/linux-deps.sh` |
| Android | JDK 21, Android SDK Platform 37.1 (Gradle fetches it once the SDK licences are accepted), Gradle 9.9.4 through `./gradlew`. Runs on Android 8.0+ |
| iOS | macOS with Xcode 16+; Swift Package Manager fetches WebRTC 159.0.0. Runs on iOS and iPadOS 17+ |

Exact library versions are pinned in `Cargo.lock`, `package-lock.json`, `apps/android/*.gradle.kts` and `Package.resolved`; the Gradle download is checked against its SHA-256.

## Commands

```sh
npm ci
npm run tauri -w deskspan -- dev      # the desktop app
npm test && cargo test --workspace    # desktop, protocol, transport

npm run tauri -w deskspan -- build --bundles nsis                                     # Windows .exe
npm run tauri -w deskspan -- build --target universal-apple-darwin --bundles app,dmg  # macOS .dmg

cd apps/android && ./gradlew testDebugUnitTest assembleDebug   # .apk
cd apps/android && ./gradlew connectedDebugAndroidTest         # on a phone or emulator

xcodebuild test -project apps/ios/DeskSpan.xcodeproj -scheme DeskSpan \
  -destination 'platform=iOS Simulator,name=iPhone 17 Pro'
```

A local build asks for the update-signing key; without it add `--config '{"bundle":{"createUpdaterArtifacts":false}}'`.

On a Windows PC with Smart App Control on, locally built Rust programs are blocked: build in GitHub Actions instead (workflow **Build**).

### A real session in the simulator

`LiveTests` connects to a real computer and checks that pictures arrive. It shows whatever is on that computer's screen.

```sh
TEST_RUNNER_DESKSPAN_LIVE="192.168.1.5:47800 <device id> <device key>" xcodebuild test … -only-testing:DeskSpanTests/LiveTests
```
