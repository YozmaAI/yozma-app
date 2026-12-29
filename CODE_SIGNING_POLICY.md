# Code signing policy

This page says how the Yozma installer for Windows is built and signed, who approves a signature, and what the app sends over the network.

**Status, December 2026.** Yozma is applying to SignPath Foundation. Until the application is approved, the Windows installers have no digital signature. The line below applies to releases signed after approval.

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

## What is signed

- Only the Windows app (`Yozma.exe`) and its installer (`Yozma-setup.exe`), built from the source code in this repository.
- The files are built by GitHub Actions from the `main` branch, in the [Release workflow](.github/workflows/release.yml). Nothing built on a personal computer is signed.
- Every release is approved by hand before it is signed.
- Files that come from other open source projects are not signed as Yozma.

## Team roles

- Authors (committers): [samirdevuz](https://github.com/samirdevuz)
- Reviewers: [samirdevuz](https://github.com/samirdevuz). Pull requests from anyone else are reviewed before they are merged.
- Approvers: [samirdevuz](https://github.com/samirdevuz)

Every member uses multi-factor authentication on GitHub and on SignPath.

## Privacy

Full text: [privacy policy](https://yozma.app/en/privacy/). The Windows app connects to the network for these things:

- **Signing in and the account.** An account is needed. Name and email, word counts, the dictionary, snippets, notes and settings are kept with the account.
- **Speech.** Dictation is turned into text on the computer. Audio goes to the Yozma server when the model on the computer fails or does not finish in time, when the person chooses the cloud model, when a file is turned into text, and when "Retry transcript" is pressed.
- **Giving voice recordings.** Only after the person agrees. Off by default.
- **Updates.** The app checks yozma.app for a new version and installs it when asked, or when the computer has been idle for a while.
- **Crash reports.** After a crash, the version and the place in the code may be sent. Text, voice and dictionary are not.

## Removing the app

Windows Settings, Apps, Installed apps, Yozma, Uninstall. The uninstaller can also delete the history, the dictionary and the sign-in kept on the computer.

## Reporting a problem

If a signed Yozma file looks wrong or harmful, write to salom@yozma.app. You can also write to SignPath at support@signpath.io.
