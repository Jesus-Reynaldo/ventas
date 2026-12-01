# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project state

`ventas` is a Tauri 2 desktop app with a React 19 + TypeScript frontend built by Vite. The app code is still the unmodified `create-tauri-app` template: the only feature is the `greet` demo, and there is no sales ("ventas") domain code, persistence, or routing yet.

The work so far is the design of a generic pharmacy sales system for Bolivia (one branch, one PC, SQLite, FEFO lots, controlled drugs, SIAT invoicing), kept in `docs/`:

- `docs/modelo/00N_*.md` and `.sql`: modules 001 to 006 (catalog and lots, promotions and loyalty, sales and cash, prescriptions and control books, SIAT billing, purchases). Each `.md` lists its rules and what was verified against sources and what was not. The `.sql` files are the schema and will become the migrations.
- `docs/modelo/pruebas/`: Python scripts that load the schemas into in-memory SQLite and check the constraints. Run from `docs/modelo`, e.g. `python pruebas/probar_006.py 001_catalogo_lotes.sql 002_promociones_fidelidad.sql 003_ventas_caja.sql 004_recetas_libros.sql 006_compras_proveedores.sql` (each suite lists the schemas it needs in its `.md`). All 512 checks pass.
- `docs/plan_implementacion.md`: phased implementation plan and confirmed decisions. Phase 0 (technical base) has not started.

The repository is `Jesus-Reynaldo/ventas` on GitHub, branch `main`. Global git ignore rules on the author's machine exclude `docs/` and `.claude`; this repo's `.gitignore` re-includes them. Money is stored as integer centavos and percentages as basis points, and the database is meant to be the last barrier for the business rules (triggers and the `v_*_descuadre` views), with Rust use cases consulting those views inside the same transaction.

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
