//! Conexión a SQLite y ciclo de vida de la base de datos.

pub mod migraciones;
pub mod respaldo;
#[cfg(test)]
mod esquema;

use crate::error::Resultado;
use rusqlite::Connection;
use std::path::Path;
use std::time::Duration;

/// Configura una conexión con los PRAGMA que exige el esquema (`docs/modelo`):
/// sin `foreign_keys` y `recursive_triggers` las reglas de la base no se cumplen.
/// Los PRAGMA son por conexión, así que toda conexión nueva debe pasar por aquí.
fn configurar(c: &Connection) -> Resultado<()> {
    c.busy_timeout(Duration::from_secs(5))?;
    c.pragma_update(None, "foreign_keys", true)?;
    c.pragma_update(None, "recursive_triggers", true)?;
    Ok(())
}

/// Abre (o crea) la base en `ruta` y aplica las migraciones pendientes.
pub fn abrir(ruta: &Path) -> Resultado<Connection> {
    if let Some(dir) = ruta.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut c = Connection::open(ruta)?;
    // WAL: lecturas concurrentes con una escritura y menos riesgo de corrupción ante cortes.
    c.pragma_update(None, "journal_mode", "WAL")?;
    c.pragma_update(None, "synchronous", "FULL")?;
    configurar(&c)?;
    migraciones::aplicar(&mut c)?;
    Ok(c)
}

/// Base en memoria con todas las migraciones; para pruebas.
#[cfg(test)]
pub fn en_memoria() -> Resultado<Connection> {
    let mut c = Connection::open_in_memory()?;
    configurar(&c)?;
    migraciones::aplicar(&mut c)?;
    Ok(c)
}

/// Conexión adicional a un archivo ya migrado (por ejemplo, para el hilo de respaldo).
pub fn abrir_existente(ruta: &Path) -> Resultado<Connection> {
    let c = Connection::open(ruta)?;
    configurar(&c)?;
    Ok(c)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn pragma(c: &Connection, nombre: &str) -> i64 {
        c.query_row(&format!("PRAGMA {nombre}"), [], |f| f.get(0)).unwrap()
    }

    #[test]
    fn la_conexion_activa_los_pragma_del_esquema() {
        let c = en_memoria().unwrap();
        assert_eq!(pragma(&c, "foreign_keys"), 1);
        assert_eq!(pragma(&c, "recursive_triggers"), 1);
    }

    #[test]
    fn abrir_crea_el_archivo_migrado_y_reabrir_no_repite_migraciones() {
        let dir = std::env::temp_dir().join(format!("ventas-prueba-{}", std::process::id()));
        let ruta = dir.join("datos").join("ventas.db");
        let _ = std::fs::remove_dir_all(&dir);
        {
            let c = abrir(&ruta).unwrap();
            assert_eq!(migraciones::version(&c).unwrap(), migraciones::ULTIMA);
            let modo: String = c.query_row("PRAGMA journal_mode", [], |f| f.get(0)).unwrap();
            assert_eq!(modo, "wal");
            assert_eq!(pragma(&c, "foreign_keys"), 1);
        }
        let c = abrir(&ruta).unwrap();
        assert_eq!(migraciones::version(&c).unwrap(), migraciones::ULTIMA);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
