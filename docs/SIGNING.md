# Signing and releases

- **CI** (`ci.yml`): checks and tests on every pull request.
- **Build** (`build.yml`): every installer as run artifacts. By hand: Actions › Build › Run workflow.
- **Release** (`release.yml`): push a tag `v<version>` that matches `tauri.conf.json`.

Secrets go in the repository's Settings › Secrets and variables › Actions. Each group is optional; without it that build is unsigned.

| Secret | For | Without it |
|---|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | the in-app updater | no update packages; **Release** stops |
| `APPLE_CERTIFICATE` (base64 .p12), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY` | the Mac app (Developer ID) | ad-hoc signed .dmg |
| `APPLE_API_KEY`, `APPLE_API_ISSUER`, `APPLE_API_KEY_P8` | notarizing the Mac app; iOS signing | not notarized |
| `APPLE_TEAM_ID` | iOS: turns signing on | unsigned .xcarchive and .ipa |
| `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD` | Android upload key | test-signed .apk, unsigned .aab |

Before the first signed iOS build: register the App ID `app.deskspan.screen` and create the app in App Store Connect. The API key needs App Manager or higher with access to cloud-managed distribution certificates.

Android upload key (keep the file and password somewhere safe; losing them means asking Google for a reset):

```sh
keytool -genkeypair -v -keystore upload.jks -alias upload -keyalg RSA -keysize 4096 -validity 10000
base64 -i upload.jks   # → ANDROID_KEYSTORE_BASE64
```

Windows installers aren't code-signed yet, so SmartScreen warns the first time. Azure Artifact Signing or SignPath would fit into the Windows build step.
