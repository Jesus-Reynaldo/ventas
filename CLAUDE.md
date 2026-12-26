# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project state

`ventas` is a Tauri 2 desktop app with a React 19 + TypeScript frontend built by Vite. The backend has the technical base (errors, SQLite, migrations, daily backup) and a vertical slice of sales, cash and stock; the frontend has a minimal point-of-sale UI (`src/Venta.tsx`: shift opening, search by name/code/barcode, cart, payment, ticket; `src/Caja.tsx`: shift summary, cash movements, closing with count; `src/Productos.tsx`: product list, edit, activate/deactivate, presentations with prices and barcodes, and creation with first lot) over a typed `invoke` layer in `src/api.ts`. Login is in place (`src/Acceso.tsx`: first-run wizard, sign-in, forced password change; `src/App.tsx` shows only the tabs the user's permissions allow and returns to sign-in on `SESION_EXPIRADA`/`NO_AUTENTICADO`). There is no router: the tabs are a grouped sidebar. `src/ui.tsx` holds the shared `Dialogo` (native `<dialog>`) and `Maestro` (list + detail); reusable UI decisions are in `docs/ui-decisions.md`. `src/Apariencia.tsx` (button at the bottom of the sidebar, visible to every user) sets theme (dark by default, light or system), density and accent color. It is a per-PC preference in `localStorage`, not in SQLite: `public/apariencia-init.js`, loaded in the `<head>` before React to avoid a flash, is the only code that applies it (`data-theme`, `data-accent`, `data-density` on `<html>`, exposed as `window.apariencia`). Colors, radii, font sizes and control heights are tokens in `src/App.css`; new styles must use them so both themes and the three densities keep working. `src/Usuarios.tsx` administers users (create, change role, activate/deactivate, reset password). `src/Devoluciones.tsx` lists a day's sales and registers partial returns or a full cancellation (needs `venta.devolver` / `venta.anular`; sales with points restore the redemption and reverse earned points; with `stock.ajustar` it also shows "Por revisar": reingreso or write-off of returned stock). `src/Compras.tsx` manages providers and purchases (draft with optional global discount, receive by lots, confirm; cold-chain lines record temperature and go to quarantine when out of range; controlled products are not supported). `src/Existencias.tsx` lists stock with alerts (below minimum, expiring, expired with balance), shows lots, and lets users with `stock.ajustar` or `stock.lote_estado` adjust, write off, load opening balance and change lot state. `src/Configuracion.tsx` edits the pharmacy settings (ticket, backup folder, security policy), lists the installation problems from `v_preparacion` and has a "back up now" button. Later screens: `Laboratorios.tsx`, `Ubicaciones.tsx` (types general/cuarentena/destrucción) with transfers from Existencias, `Promociones.tsx` (Phase 1 promotions and per-role manual discount caps), `Clientes.tsx` (clients and loyalty points), `Conteos.tsx` (physical count per location), `Reportes.tsx` (sales by day and shift, profit, valued kardex, purchase book), and in Compras the "Por pagar" and "Devoluciones al proveedor" sections (`CuentasProveedor.tsx`). `Venta.tsx` asks the backend for a quote (`cotizar_venta`) on every cart change and shows promotions, manual discount, client and points. `greet` from the template still exists in `lib.rs`.

Scope decision (2026-12-25): SIAT invoicing and everything that needs the pharmacist (recetas, control books, controlled products, return deadlines) is out of scope until further notice; those paths keep returning `NO_SOPORTADO`. `docs/manual_operacion.md` is the user manual.

The work so far is the design of a generic pharmacy sales system for Bolivia (one branch, one PC, SQLite, FEFO lots, controlled drugs, SIAT invoicing), kept in `docs/`:

- `docs/modelo/00N_*.md` and `.sql`: modules 001 to 008 (catalog and lots, promotions and loyalty, sales and cash, prescriptions and control books, SIAT billing, purchases, users and permissions, physical count). 008 has no Python suite; its checks are the Rust tests in `conteos.rs`. Each `.md` lists its rules and what was verified against sources and what was not. The `.sql` files are the schema and will become the migrations.
- `docs/modelo/pruebas/`: Python scripts that load the schemas into in-memory SQLite and check the constraints. Run from `docs/modelo`, e.g. `python pruebas/probar_006.py 001_catalogo_lotes.sql 002_promociones_fidelidad.sql 003_ventas_caja.sql 004_recetas_libros.sql 006_compras_proveedores.sql` (each suite lists the schemas it needs in its `.md`). All 512 checks pass, plus 90 for module 007 (`pruebas/probar_007.py`, which needs 001 to 007). Module 007 is migration 007 and is implemented in Rust (`aplicacion/seguridad.rs`, `usuarios.rs`, `configuracion.rs`, `auditoria.rs`); every command goes through `con_sesion` in `comandos.rs`, which checks session, inactivity, pending password change and permission.
- `docs/plan_implementacion.md`: phased implementation plan and confirmed decisions. Phase 0 (technical base) is implemented in `src-tauri/src/` (see "Rust base").

The repository is `Jesus-Reynaldo/ventas` on GitHub, branch `main`. Global git ignore rules on the author's machine exclude `docs/` and `.claude`; this repo's `.gitignore` re-includes them. Money is stored as integer centavos and percentages as basis points, and the database is meant to be the last barrier for the business rules (triggers and the `v_*_descuadre` views), with Rust use cases consulting those views inside the same transaction.

## Rust base (Phase 0)

- `src-tauri/src/error.rs`: `ErrorApp` with a stable `codigo` and a Spanish `mensaje`; it serializes to `{codigo, mensaje}` for the frontend. SQLite constraint errors are mapped by extended code (trigger `RAISE` becomes `REGLA_NEGOCIO` keeping the trigger's Spanish text; the rest get generic messages).
- `src-tauri/src/bd/`: `abrir()` opens the file with WAL, `foreign_keys` and `recursive_triggers` on (per connection, so every new connection must go through `configurar`); `migraciones.rs` applies `src-tauri/migraciones/*.sql` in order, one `IMMEDIATE` transaction each, tracked in `PRAGMA user_version`; `respaldo.rs` makes a daily verified `VACUUM INTO` copy (`ventas-AAAA-MM-DD.db`, last 30 kept) from a background thread, with Bolivia date (UTC-4).
- `src-tauri/migraciones/` is a copy of `docs/modelo/00N_*.sql`. A version that reached a real database is never edited; changes go in a new migration. While nothing is deployed, edit the design in `docs/modelo` and re-copy.
- Data lives in the Tauri `app_data_dir` (`ventas.db`, backups in `respaldos/`). Choosing another drive for backups is pending (Phase 1 configuration).
- Vertical slice (exposed through `comandos.rs` and the screens above; first run seeds user, Mostrador, Caja 1 and `SIN_FACTURA` through `aplicacion/inicio.rs`): `dominio/fefo.rs` (pure FEFO split), `aplicacion/catalogo.rs` (product with base presentation and price, extra presentations, price change, stock entry with lot reuse rule L2), `aplicacion/caja.rs` (open shift, cash movements, shift summary, closing with count: the expected cash comes from `v_turno_efectivo` and a difference requires an observation), `dominio/ticket.rs` (80 mm / 48-column plain-text ticket; printed from the webview with `@page 80mm`, so it relies on the OS printer driver, not ESC/POS) and `aplicacion/venta.rs` (`confirmar_venta`: one `BEGIN IMMEDIATE` transaction, idempotent by `clave_operacion`, FEFO tramos with one `VENTA` movement each, payments, `venta_sin_factura`, then `v_venta_descuadre` must be empty). It only sells `LIBRE` non-antimicrobial products in `SIN_FACTURA` mode; recetas/libros (Phase 4) and `FISCAL` (Phase 5) return `NO_SOPORTADO`. Use cases take `ahora` (UTC `YYYY-MM-DD HH:MM:SS`) so tests use fixed dates. The seed is provisional until the Phase 1 configuration; tests create their own data.
- `dominio/descuentos.rs` holds the pure discount math (largest-remainder `prorratear`, HALF-UP percentages, best promotion per lot). `venta.rs` computes everything in `planificar` (shared by `cotizar` and `confirmar_venta`): FEFO with lots shared across lines, promotions, manual discount, points redemption and accrual. A manual discount above the role cap needs `seguridad::autorizar_descuento`, called inside the same command with the supervisor's credentials. `puntos.rs` keeps FIFO assignments, expiry, debt and restitution; `devoluciones.rs` restores redeemed points and reverses earned ones with cumulative formulas from 002.
- `cargo test --manifest-path src-tauri/Cargo.toml` runs 145 tests against the real migrations (`aplicacion/devoluciones.rs`: returns and cancellations by lot to a no-sale `Devoluciones` location, exact refund, cash expected reduced, review of what waits there: reingreso as a TRASLADO to the counter or write-off; `aplicacion/compras.rs`: providers, purchase draft, reception by lots with exact cost split, confirmation checked against `v_compra_descuadre`, exceptions with a reason; `aplicacion/stock.rs`: stock summary and alerts, adjustments, write-offs and lot states; `aplicacion/productos.rs`: product list and edit with optimistic `version`, activate/deactivate, presentations, barcodes; controlled products return `NO_SOPORTADO` there until the control books of Phase 4). On Linux, building needs the GTK/WebKit dev packages (`libgtk-3-dev`, `libwebkit2gtk-4.1-dev`, `libsoup-3.0-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`).

## Commands

Use npm (`package-lock.json`).

| Command | Purpose |
| --- | --- |
| `npm run tauri dev` | Run the desktop app. Starts Vite through `beforeDevCommand`, then compiles and launches the Rust side. |
| `npm run tauri build` | Build and bundle the release app. Runs `npm run build` first. |
| `npm run dev` | Frontend only, in a browser. `invoke()` calls fail here because there is no Tauri backend. |
| `npm run build` | Type-check with `tsc`, then build the frontend into `dist/`. |
| `cargo check --manifest-path src-tauri/Cargo.toml` | Check the Rust code without launching the app. |

Rust has `cargo test`; there is no frontend test framework or linter. Static checking of the frontend comes from `tsc`, with `strict`, `noUnusedLocals` and `noUnusedParameters` enabled, so unused symbols fail the build. `tsc` only includes `src/`.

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
