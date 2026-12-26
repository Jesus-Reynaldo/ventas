//! Migraciones numeradas. Los archivos de `src-tauri/migraciones/` son una copia de los `.sql`
//! de `docs/modelo/`. Una vez que una versión llegó a una base real no se edita: los cambios van
//! en una migración nueva. La versión aplicada se guarda en `PRAGMA user_version`.

use crate::error::{ErrorApp, Resultado};
use rusqlite::{Connection, TransactionBehavior};

struct Migracion {
    version: u32,
    nombre: &'static str,
    sql: &'static str,
}

const MIGRACIONES: &[Migracion] = &[
    Migracion { version: 1, nombre: "catalogo_lotes", sql: include_str!("../../migraciones/001_catalogo_lotes.sql") },
    Migracion { version: 2, nombre: "promociones_fidelidad", sql: include_str!("../../migraciones/002_promociones_fidelidad.sql") },
    Migracion { version: 3, nombre: "ventas_caja", sql: include_str!("../../migraciones/003_ventas_caja.sql") },
    Migracion { version: 4, nombre: "recetas_libros", sql: include_str!("../../migraciones/004_recetas_libros.sql") },
    Migracion { version: 5, nombre: "facturacion_siat", sql: include_str!("../../migraciones/005_facturacion_siat.sql") },
    Migracion { version: 6, nombre: "compras_proveedores", sql: include_str!("../../migraciones/006_compras_proveedores.sql") },
    Migracion { version: 7, nombre: "usuarios_permisos", sql: include_str!("../../migraciones/007_usuarios_permisos.sql") },
    Migracion { version: 8, nombre: "conteo_fisico", sql: include_str!("../../migraciones/008_conteo_fisico.sql") },
];

/// Última versión que conoce esta aplicación.
pub const ULTIMA: u32 = MIGRACIONES.len() as u32;

pub fn version(c: &Connection) -> Resultado<u32> {
    Ok(c.pragma_query_value(None, "user_version", |f| f.get(0))?)
}

/// Aplica las migraciones pendientes, cada una en su propia transacción `IMMEDIATE`.
/// Si una falla se deshace y la base queda en la versión anterior.
pub fn aplicar(c: &mut Connection) -> Resultado<()> {
    let actual = version(c)?;
    if actual > ULTIMA {
        return Err(ErrorApp::BaseMasNueva { en_base: actual, soportada: ULTIMA });
    }
    for m in MIGRACIONES.iter().filter(|m| m.version > actual) {
        let falla = |e: rusqlite::Error| ErrorApp::Migracion {
            version: m.version,
            nombre: m.nombre,
            detalle: e.to_string(),
        };
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(falla)?;
        tx.execute_batch(m.sql).map_err(falla)?;
        // PRAGMA no admite parámetros; la versión es un entero propio.
        tx.execute_batch(&format!("PRAGMA user_version = {}", m.version)).map_err(falla)?;
        tx.commit().map_err(falla)?;
    }
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn las_versiones_son_consecutivas() {
        for (i, m) in MIGRACIONES.iter().enumerate() {
            assert_eq!(m.version as usize, i + 1, "{}", m.nombre);
        }
    }

    #[test]
    fn aplica_todas_y_es_idempotente() {
        let mut c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "foreign_keys", true).unwrap();
        c.pragma_update(None, "recursive_triggers", true).unwrap();
        aplicar(&mut c).unwrap();
        assert_eq!(version(&c).unwrap(), ULTIMA);
        aplicar(&mut c).unwrap();
        assert_eq!(version(&c).unwrap(), ULTIMA);
        let tablas: i64 = c
            .query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table'", [], |f| f.get(0))
            .unwrap();
        assert!(tablas > 50, "tablas: {tablas}");
    }

    #[test]
    fn rechaza_una_base_mas_nueva() {
        let mut c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "user_version", ULTIMA + 1).unwrap();
        let e = aplicar(&mut c).unwrap_err();
        assert_eq!(e.codigo(), "BD_MAS_NUEVA");
    }

    #[test]
    fn una_migracion_fallida_no_deja_nada_a_medias() {
        let mut c = Connection::open_in_memory().unwrap();
        // Una tabla con un nombre del esquema 001 hace fallar la primera migración.
        c.execute_batch("CREATE TABLE usuario(x)").unwrap();
        let e = aplicar(&mut c).unwrap_err();
        assert_eq!(e.codigo(), "MIGRACION_FALLIDA");
        assert_eq!(version(&c).unwrap(), 0);
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM sqlite_master WHERE name='producto'", [], |f| f.get(0))
            .unwrap();
        assert_eq!(n, 0, "la migración fallida debe deshacerse completa");
    }
}
