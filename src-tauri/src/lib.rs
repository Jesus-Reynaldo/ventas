mod aplicacion;
mod bd;
mod dominio;
mod error;

use error::ErrorApp;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::Manager;

/// Conexión de la aplicación. Las escrituras se serializan con este candado.
pub struct Bd(pub Mutex<rusqlite::Connection>);

/// Ubicación de los datos y de los respaldos.
pub struct Rutas {
    pub datos: PathBuf,
    pub respaldos: PathBuf,
}

/// Crea un respaldo del día ahora si todavía no existe uno. Devuelve su ruta.
#[tauri::command]
fn respaldar_ahora(bd: tauri::State<Bd>, rutas: tauri::State<Rutas>) -> Result<Option<String>, ErrorApp> {
    let c = bd.0.lock().map_err(|_| ErrorApp::Bd("candado envenenado".into()))?;
    let r = bd::respaldo::respaldar_si_falta(&c, &rutas.respaldos, &bd::respaldo::fecha_hoy(), bd::respaldo::CONSERVAR)?;
    Ok(r.map(|p| p.to_string_lossy().into_owned()))
}

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // Carpeta de datos de la app; los respaldos van en una subcarpeta hasta que la
            // configuración (Fase 1) permita elegir otra unidad.
            let base = app.path().app_data_dir()?;
            let rutas = Rutas { datos: base.join("ventas.db"), respaldos: base.join("respaldos") };
            let conexion = bd::abrir(&rutas.datos)?;
            bd::respaldo::iniciar_diario(rutas.datos.clone(), rutas.respaldos.clone());
            app.manage(Bd(Mutex::new(conexion)));
            app.manage(rutas);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![greet, respaldar_ahora])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
