<p align="center"><img src="docs/images/banner.svg" width="100%" alt="Rusty Outline: Turn ideas into maps, dependencies and tasks"></p>
<h1 align="center"><img src="docs/images/icon.svg" width="40" height="40" align="middle" alt=""> Rusty Outline</h1>
<p align="center">
  <a href="https://github.com/rusty-win-tools/Outline/actions/workflows/windows.yml"><img src="https://github.com/rusty-win-tools/Outline/actions/workflows/windows.yml/badge.svg?branch=main" alt="Windows CI and release"></a>
  <a href="https://github.com/rusty-win-tools/Outline/actions/workflows/security.yml"><img src="https://github.com/rusty-win-tools/Outline/actions/workflows/security.yml/badge.svg?branch=main" alt="Repository security"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
</p>
<p align="center"><a href="#windows-downloads">Install</a> &middot; <a href="#example-organize-a-workshop">Example: organize a workshop</a> &middot; <a href="#keyboard">Shortcuts</a> &middot; <a href="#files-exports-and-privacy">Privacy</a> &middot; <a href="#build">Build</a> &middot; <a href="https://github.com/rusty-win-tools/Outline/blob/main/docs/images/icon.ico?raw=true">Windows icon</a></p>

Outline is a Windows editor for breaking an idea into branches and tracking the work between them. The outline, map and task queue all edit one local project.

## Windows downloads

Choose the download that matches **Settings > System > About > System type**. No GitHub account is required.

| Your PC | Installer | Portable |
| --- | --- | --- |
| Intel or AMD (x64) | [Install x64](https://github.com/rusty-win-tools/Outline/releases/latest/download/Outline-windows-x64.msi) | [x64 ZIP](https://github.com/rusty-win-tools/Outline/releases/latest/download/Outline-windows-x64.zip) |
| Windows on Arm (ARM64) | [Install ARM64](https://github.com/rusty-win-tools/Outline/releases/latest/download/Outline-windows-arm64.msi) | [ARM64 ZIP](https://github.com/rusty-win-tools/Outline/releases/latest/download/Outline-windows-arm64.zip) |

- **Installer:** Close the app before updating. Run the MSI, then open **Rusty Outline** from Start. It installs for your account only. Uninstall in **Settings > Apps** without removing your data or portable copies.
- **Portable:** Extract the **entire ZIP** into a new folder and run `Outline.exe`. Keep `rusty-outline-engine.exe`, the runtime, resources and subfolders together.

Both formats contain the WinUI 3 app, its local Rust engine, .NET and the Windows App SDK.
`Outline.exe` alone is not a portable copy. To check the download in PowerShell, run
`Get-FileHash .\Outline-windows-x64.msi -Algorithm SHA256`, replacing the filename with your MSI or ZIP.
Compare the hash with the entry in [SHA256SUMS.txt](https://github.com/rusty-win-tools/Outline/releases/latest/download/SHA256SUMS.txt) from the same release.

## Example: organize a workshop

1. Use **New…** to name the project `Spring workshop`, then **+ First idea** to add `Opening day`.
2. With Opening day selected, press **Insert** and enter `Book the hall`. In **Details**, choose **Make task** and set **Owner** to `Lee`. Press Escape or click the row to leave the text field.
3. Press **Enter** to create its sibling `Send invitations`. Make that a task, set the owner to `Sam` and put `Waiting for the guest list` in **External blocker**.
4. In **Map**, select Send invitations, choose **Link**, then click Book the hall. The arrow points **from the item to its prerequisite**. The inspector also has **+ Link** and reverse links under **Needed by**.
5. **Tasks → Ready** now shows Book the hall; **Blocked** shows Send invitations. Complete Book the hall. Send invitations still needs the guest list. Clear the external blocker and it becomes ready.
6. Before starting the invitations, **Export → Task checklist** produces a `.md` file with entries like:

   ```md
   - [x] **Book the hall** · #2 · Done · Owner: Lee
     > Branch: Opening day
   - [ ] **Send invitations** · #3 · To do · Owner: Sam
     > Branch: Opening day
     > Depends on: #2 Book the hall (Done)
   ```

## Editing the project

- **Outline:** click a chevron to fold a branch. Double-click a row to rename it. Drag a row onto another item to move the entire branch under it, or use **Move…** for a searchable parent picker and top-level placement. Up/down move among siblings, indent puts the branch under its preceding sibling, and outdent places it after its parent. Rearranging does not change IDs or links.
- Search includes folded items, owners, notes, blocker text, unfinished prerequisites and `#ID`. Clear search to see the full tree and reorder it. Deleting a branch includes folded descendants and asks for confirmation. Unlink dependencies from outside the branch before deleting it.
- **Map:** drag the canvas to pan; use the wheel or `−` / `+` to zoom. The percentage restores actual size. **Fit** frames the map, **Center** finds the selection, and **Details** hides or reveals the inspector. Double-click a branch to fold or expand. Solid connectors show containment; arrows show dependencies. Turn off **All links** to show only links touching the selection. The map uses that focused display automatically above 384 links. Folded descendants and their links are hidden on screen, not removed.
- **Tasks:** an idea becomes a task when set to To do, Doing or Done. Switch back to Idea to remove it from the queue without deleting it. Ready means unblocked To do; Doing includes work in progress that may also be blocked. Owners are plain labels, not accounts. No messages are sent.
- Any item can need another item. A linked idea is unresolved until marked Done. Unfinished prerequisites and a nonblank external blocker prevent completion. Reopen completed dependents first before reopening their prerequisite. Children do **not** automatically block their parents; add an explicit dependency if needed.
- Moving or linking a branch checks the combined parent-to-child and item-to-prerequisite graph. Self-links, duplicate links, missing IDs, cycles (including a child depending on its ancestor), and inconsistent completed tasks are rejected without applying the edit.

## Keyboard

Click a row or card to select it. Leave text fields before using item shortcuts. Tab and Shift+Tab move between controls; Enter activates the focused control.

| Keys | Action |
| --- | --- |
| Ctrl+1 / 2 / 3 / 4 | Outline / Map / Tasks / Export |
| Up / Down, Home / End | Select a visible item |
| Left / Right | Fold or go to parent / expand or go to first child |
| Insert / Enter / Ctrl+Enter | Add child / sibling / top-level item; creates tasks in Tasks |
| Ctrl+Up / Down / Left / Right | Move earlier / later / outdent / indent |
| Ctrl+M / Ctrl+L | Pick a new parent / prerequisite |
| F2 / Delete / Space | Rename / delete branch / make task, complete or reopen |
| Ctrl+F, Escape | Find in Outline or Tasks; leave search or cancel a link/dialog |
| Ctrl+0 / F6 | Fit map / center selection |
| Ctrl+Z / Ctrl+Y | Undo / redo project changes outside text fields |
| Ctrl+N / Ctrl+O / Ctrl+S | New project / open copy / save locally or retry |
| Ctrl+Shift+S / Ctrl+E | Save editable copy / preview exports |
| F1 / Ctrl+B | Quick guide / compact sidebar |

## Files, exports and privacy

Outline autosaves one active project under `%LOCALAPPDATA%\Rusty\Outline.WinUI\project.json`. Use the pencil by the project name to rename it. **Save copy…** writes an editable, versioned UTF-8 JSON `.outline` snapshot. **Open…** or drop one `.outline` file to validate it and inspect the project counts before switching. It opens a local copy, not a live connection to the original. **New…** and **Open…** back up previous work as `Previous-*.outline` in the local folder before replacing it. If a backup or save fails, the switch stops.

Use **Export** to preview and save to an unused filename. The app never replaces a selected project copy or export, even if Windows offers to overwrite it. All exports include folded or filtered content:

- **Markdown outline** preserves hierarchy, task checkboxes, status, owners, notes, blockers and prerequisites. Text is escaped as text rather than treated as embedded markup.
- **Task checklist** exports only tasks, in outline order with their ancestor paths and details. These are shareable Markdown files, not editable project backups.
- **SVG map** draws the full expanded hierarchy and dependency arrows. The on-screen preview uses the interactive renderer; the file uses a light background, shortened card labels and full titles/status/owner in SVG tooltips. It omits note and external-blocker text. Large graphs can have overlapping links.

No service, account or network connection is required. Files, backups and exports are not encrypted. The same local folder stores appearance and session state. Keep backups somewhere safe and delete old copies when no longer needed. If saving fails, retry or save a separate copy before exiting. If startup reports unreadable data, move the damaged local file aside and retry, then open a backup. Don't edit the active file while the app is open.

Limits: 1,024 items, 24 levels, 32 prerequisites per item, 120 characters per title, 80 per owner, 200 per blocker, 4,096 per note and 2 MiB of project text. Undo retains up to 24 changes subject to a memory budget and groups successive edits to the same text field. Undo history, folding, selection and filters are session-only.

## App updates

**App updates > Check for updates** compares this copy with the latest stable release on GitHub.
Turn on **Check automatically** for daily checks while the app is open and an in-app notice for each new version.
Checks are optional and off by default. They request only this app's public release address, never upload
your files or install anything. Check preferences and results are saved locally.

## Worksets and offline guide

Open **Worksets** from the sidebar or press **Ctrl+Alt+J**. Search page names,
saved worksets and the built-in guide. Press Enter to open the first matching page.
Choose **Build**, add pages in the order you use them, rearrange the steps and
save a named workset. Reopen it under **Saved** and choose a step to go there.
Press **Ctrl+Alt+J** again to pick up at the next step. A step changes the view;
it never automatically runs a command. Up to 24 worksets are stored locally in
`worksets.txt` alongside appearance settings.

To reuse inputs, drop them into the app first. **Attach last drop** adds up to
64 local paths to a draft. Saving records the paths in plain text, not the files
or unsaved changes. Review the list and use **Open inputs in this view** to send
it through the normal drop handler. Existing format and item limits still apply.
Removing a workset never removes source files.

From Hub or a shortcut, `Outline.exe --handoff "C:\Example\input"` routes local
paths through the same import flow at startup. Use supported input types only.

## WinUI 3 and local builds

The Windows downloads use WinUI 3 and a local Rust engine. Settings and
Worksets live in `%LOCALAPPDATA%\Rusty\Outline.WinUI`, separate from the classic app.

For a framework-dependent build, use the .NET 10 SDK, Windows App Runtime 2, stable Rust
for MSVC, Visual C++ tools and the Windows SDK:

```powershell
dotnet build .\winui\RustyOutline.csproj -c Release -r win-x64 -p:Platform=x64
cargo test --locked --release --manifest-path .\winui\engine\Cargo.toml
```

Open `Outline.exe` in the build output. Keep `rusty-outline-engine.exe` and
the other output files beside it. Press **Ctrl+Alt+J** for Worksets and help.

For a self-contained build, run `.\release.ps1` from the repository root.
It checks the Rust engine, publishes the WinUI project and verifies the ZIP
under `dist`. The root Cargo project also contains the classic interface.
GitHub Actions builds x64 and ARM64, checks the installers against the ZIPs,
and publishes both formats and checksums only for the PR merge at the tip of `main`.

## Build

Use stable Rust for Windows (MSVC), Visual Studio C++ Build Tools and the Windows SDK resource compiler. The repository includes `pulse_ui` (eframe/egui); Cargo resolves the locked Rust dependencies, including Serde for projects and rfd for Windows file dialogs. Tests use roxmltree to check the SVG output.

```powershell
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
.\release.ps1
```

To build for another supported Windows architecture, install its Rust MSVC target and toolchain components and use `.\release.ps1 -Architecture x64` or `-Architecture arm64`.

### Build the Windows installer

From the repository root in PowerShell 7.3 or later, with the .NET 10 SDK:

```powershell
.\release.ps1 -Architecture x64
.\installer\build.ps1 -Architecture x64
```

Use `arm64` in both commands for Windows on Arm. The installer script restores WiX 5.0.2
in a temporary folder and checks every installed file against the ZIP before writing
the MSI to `dist`.
