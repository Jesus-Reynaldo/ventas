# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project state

`ventas` is a Tauri 2 desktop app with a React 19 + TypeScript frontend built by Vite. It is still the unmodified `create-tauri-app` template: the only feature is the `greet` demo, and there is no sales ("ventas") domain code, persistence, or routing yet. The directory is not a git repository.

## Commands

Use npm (`package-lock.json`).

| Command | Purpose |
| --- | --- |
| `npm run tauri dev` | Run the desktop app. Starts Vite through `beforeDevCommand`, then compiles and launches the Rust side. |
| `npm run tauri build` | Build and bundle the release app. Runs `npm run build` first. |
| `npm run dev` | Frontend only, in a browser. `invoke()` calls fail here because there is no Tauri backend. |
| `npm run build` | Type-check with `tsc`, then build the frontend into `dist/`. |
| `cargo check --manifest-path src-tauri/Cargo.toml` | Check the Rust code without launching the app. |

No test framework or linter is configured on either side. Static checking of the frontend comes from `tsc`, with `strict`, `noUnusedLocals` and `noUnusedParameters` enabled, so unused symbols fail the build. `tsc` only includes `src/`.

## Architecture

The app has two sides that communicate over Tauri IPC:

- **Frontend** (`src/`): runs in the webview. It calls the backend with `invoke("command_name", { args })` from `@tauri-apps/api/core`.
- **Backend** (`src-tauri/`): Rust, edition 2024. App setup, plugins and commands live in `src/lib.rs`. `src/main.rs` only calls `ventas_lib::run()`, which keeps the library usable as the mobile entry point.

Adding backend functionality can touch several places:

1. Write a `#[tauri::command]` function and add it to `tauri::generate_handler![...]` in `lib.rs`. A command that is not listed there fails only at runtime.
2. For a plugin, add the crate in `src-tauri/Cargo.toml`, its JavaScript package in `package.json` if it has one, register it with `.plugin(...)` in `lib.rs`, and grant its permissions in `src-tauri/capabilities/default.json`. That capability file applies to the `main` window only, so any new window must be added to it.

## Dev server and configuration

- Vite must serve on port 1420 (`strictPort`), matching `devUrl` in `src-tauri/tauri.conf.json`. Change both together. If `TAURI_DEV_HOST` is set, HMR uses port 1421.
- Vite does not watch `src-tauri/`; `tauri dev` handles Rust rebuilds.
- `tauri.conf.json` has `security.csp` set to `null`, so no Content Security Policy is applied.
