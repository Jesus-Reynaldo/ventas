//! Respaldo diario de la base: una copia consistente del archivo SQLite en otra carpeta.
//!
//! La copia se hace con `VACUUM INTO`, que produce un archivo íntegro aunque la app esté
//! escribiendo (copiar el `.db` a mano en modo WAL puede dejar una copia inconsistente).
//! Se escribe primero a un `.tmp`, se verifica y recién entonces se renombra, así un corte a mitad
//! de copia nunca deja un respaldo "de hoy" corrupto.

use crate::error::{ErrorApp, Resultado};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::time::Duration;
use time::{OffsetDateTime, UtcOffset};

const PREFIJO: &str = "ventas-";
const EXTENSION: &str = ".db";
/// Cuántos respaldos diarios se conservan.
pub const CONSERVAR: usize = 30;
const REVISAR_CADA: Duration = Duration::from_secs(30 * 60);

/// Fecha local de Bolivia (UTC-4, sin horario de verano) como `YYYY-MM-DD`.
pub fn fecha_hoy() -> String {
    let utc_menos_4 = UtcOffset::from_hms(-4, 0, 0).expect("desplazamiento válido");
    let d = OffsetDateTime::now_utc().to_offset(utc_menos_4).date();
    format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day())
}

fn ruta_del_dia(dir: &Path, fecha: &str) -> PathBuf {
    dir.join(format!("{PREFIJO}{fecha}{EXTENSION}"))
}

/// Crea el respaldo de `fecha` si todavía no existe. Devuelve su ruta si lo creó.
pub fn respaldar_si_falta(
    c: &Connection,
    dir: &Path,
    fecha: &str,
    conservar: usize,
) -> Resultado<Option<PathBuf>> {
    let destino = ruta_del_dia(dir, fecha);
    if destino.exists() {
        return Ok(None);
    }
    std::fs::create_dir_all(dir)?;
    let tmp = destino.with_extension("db.tmp");
    let _ = std::fs::remove_file(&tmp); // resto de un intento interrumpido

    let sql = format!("VACUUM INTO '{}'", tmp.to_string_lossy().replace('\'', "''"));
    c.execute_batch(&sql).map_err(|e| ErrorApp::Respaldo(e.to_string()))?;

    if let Err(e) = verificar(&tmp, c) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, &destino)?;
    podar(dir, conservar)?;
    Ok(Some(destino))
}

/// El respaldo debe abrir, pasar `integrity_check` y tener la misma versión de esquema.
fn verificar(copia: &Path, origen: &Connection) -> Resultado<()> {
    let r = |e: rusqlite::Error| ErrorApp::Respaldo(format!("verificación: {e}"));
    let b = Connection::open_with_flags(copia, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(r)?;
    let estado: String = b.query_row("PRAGMA integrity_check", [], |f| f.get(0)).map_err(r)?;
    if estado != "ok" {
        return Err(ErrorApp::Respaldo(format!("integrity_check: {estado}")));
    }
    let v_copia: u32 = b.pragma_query_value(None, "user_version", |f| f.get(0)).map_err(r)?;
    let v_origen: u32 = origen.pragma_query_value(None, "user_version", |f| f.get(0)).map_err(r)?;
    if v_copia != v_origen {
        return Err(ErrorApp::Respaldo(format!("versión {v_copia} distinta de {v_origen}")));
    }
    Ok(())
}

/// Borra los respaldos más antiguos y deja los `conservar` más recientes.
/// Solo toca archivos con el nombre exacto `ventas-AAAA-MM-DD.db`.
fn podar(dir: &Path, conservar: usize) -> Resultado<()> {
    let mut nombres: Vec<String> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| es_respaldo(n))
        .collect();
    nombres.sort(); // la fecha ISO ordena cronológicamente
    let sobran = nombres.len().saturating_sub(conservar);
    for n in nombres.into_iter().take(sobran) {
        std::fs::remove_file(dir.join(n))?;
    }
    Ok(())
}

fn es_respaldo(nombre: &str) -> bool {
    let Some(fecha) = nombre.strip_prefix(PREFIJO).and_then(|n| n.strip_suffix(EXTENSION)) else {
        return false;
    };
    let b = fecha.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() })
}

/// Carpeta y cantidad de respaldos a conservar según `config_farmacia`; sin carpeta configurada
/// se usa `defecto` (una subcarpeta de los datos de la aplicación).
pub fn destino(c: &Connection, defecto: &Path) -> (PathBuf, usize) {
    let fila: Option<(Option<String>, i64)> = c
        .query_row("SELECT ruta_respaldos, respaldos_conservar FROM config_farmacia WHERE id = 1", [], |f| Ok((f.get(0)?, f.get(1)?)))
        .ok();
    match fila {
        Some((ruta, n)) => (ruta.filter(|r| !r.trim().is_empty()).map_or_else(|| defecto.to_path_buf(), PathBuf::from), n.max(7) as usize),
        None => (defecto.to_path_buf(), CONSERVAR),
    }
}

/// Hilo que revisa cada 30 minutos si falta el respaldo del día y lo crea. Usa su propia conexión,
/// así no compite con la conexión de la aplicación. Los errores se registran en `stderr` y se
/// reintentan en la siguiente revisión.
pub fn iniciar_diario(ruta_bd: PathBuf, dir_defecto: PathBuf) {
    std::thread::spawn(move || {
        loop {
            let resultado = crate::bd::abrir_existente(&ruta_bd).and_then(|c| {
                let (dir, conservar) = destino(&c, &dir_defecto);
                respaldar_si_falta(&c, &dir, &fecha_hoy(), conservar)
            });
            match resultado {
                Ok(Some(ruta)) => eprintln!("respaldo creado: {}", ruta.display()),
                Ok(None) => {}
                Err(e) => eprintln!("respaldo fallido: {e}"),
            }
            std::thread::sleep(REVISAR_CADA);
        }
    });
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn carpeta(nombre: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ventas-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn crea_un_respaldo_legible_y_no_repite_el_mismo_dia() {
        let dir = carpeta("resp1");
        let c = crate::bd::en_memoria().unwrap();
        c.execute("INSERT INTO usuario(id,nombre) VALUES (1,'prueba')", []).unwrap();

        let ruta = respaldar_si_falta(&c, &dir, "2026-12-01", CONSERVAR).unwrap().unwrap();
        assert!(ruta.ends_with("ventas-2026-12-01.db"));
        assert!(respaldar_si_falta(&c, &dir, "2026-12-01", CONSERVAR).unwrap().is_none());

        let copia = Connection::open(&ruta).unwrap();
        let n: i64 = copia.query_row("SELECT COUNT(*) FROM usuario", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 1);
        assert!(!dir.join("ventas-2026-12-01.db.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn conserva_solo_los_mas_recientes_y_no_toca_otros_archivos() {
        let dir = carpeta("resp2");
        let c = crate::bd::en_memoria().unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("notas.txt"), "no borrar").unwrap();
        for dia in 1..=5 {
            respaldar_si_falta(&c, &dir, &format!("2026-11-{dia:02}"), 3).unwrap();
        }
        let mut quedan: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        quedan.sort();
        assert_eq!(
            quedan,
            ["notas.txt", "ventas-2026-11-03.db", "ventas-2026-11-04.db", "ventas-2026-11-05.db"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_destino_sale_de_la_configuracion() {
        let c = crate::bd::en_memoria().unwrap();
        let defecto = std::path::Path::new("/datos/respaldos");
        assert_eq!(destino(&c, defecto), (defecto.to_path_buf(), 30));
        c.execute("UPDATE config_farmacia SET ruta_respaldos='/mnt/usb/respaldos', respaldos_conservar=10", []).unwrap();
        assert_eq!(destino(&c, defecto), (PathBuf::from("/mnt/usb/respaldos"), 10));
    }

    #[test]
    fn reconoce_solo_nombres_de_respaldo() {
        assert!(es_respaldo("ventas-2026-12-01.db"));
        assert!(!es_respaldo("ventas-2026-12-01.db.tmp"));
        assert!(!es_respaldo("ventas.db"));
        assert!(!es_respaldo("ventas-26-12-01.db"));
    }

    #[test]
    fn la_fecha_de_hoy_tiene_formato_iso() {
        let f = fecha_hoy();
        assert!(es_respaldo(&format!("ventas-{f}.db")), "{f}");
    }
}
