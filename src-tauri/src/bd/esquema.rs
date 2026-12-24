//! Pruebas contra las migraciones reales: reproducen los casos centrales de
//! `docs/modelo/pruebas/probar_esquema.py` y comprueban que `ErrorApp` los clasifica bien.

use super::en_memoria;
use crate::error::ErrorApp;
use rusqlite::Connection;

fn base() -> Connection {
    let c = en_memoria().unwrap();
    c.execute_batch(
        "INSERT INTO usuario(id,nombre) VALUES (1,'prueba');
         INSERT INTO producto(id,codigo_interno,tipo,nombre_comercial,categoria_control_id,unidad_base)
           VALUES (1,'P1','MEDICAMENTO','Demo',1,'tableta');
         INSERT INTO presentacion(id,producto_id,nombre,factor) VALUES (1,1,'Tableta',1),(2,1,'Caja x100',100);
         INSERT INTO ubicacion(id,nombre) VALUES (1,'Mostrador');
         INSERT INTO lote(id,producto_id,numero,fecha_vencimiento) VALUES
           (1,1,'A','2027-06-30'),(3,1,'V','2026-01-31');",
    )
    .unwrap();
    c
}

fn mov(c: &Connection, lote: i64, tipo: &str, cant: i64, motivo: Option<&str>, clave: &str) -> Result<usize, ErrorApp> {
    Ok(c.execute(
        "INSERT INTO movimiento_stock(lote_id,ubicacion_id,tipo,cantidad,motivo,clave_operacion,usuario_id,fecha_hora)
         VALUES (?,1,?,?,?,?,1,'2026-12-01 15:00:00')",
        rusqlite::params![lote, tipo, cant, motivo, clave],
    )?)
}

fn saldo(c: &Connection, lote: i64) -> i64 {
    c.query_row("SELECT cantidad FROM existencia WHERE lote_id=? AND ubicacion_id=1", [lote], |f| f.get(0)).unwrap()
}

#[test]
fn el_stock_cambia_solo_por_movimientos_y_no_baja_de_cero() {
    let c = base();
    mov(&c, 1, "COMPRA", 100, None, "c1").unwrap();
    mov(&c, 1, "VENTA", -10, None, "v1").unwrap();
    assert_eq!(saldo(&c, 1), 90);
    let e = mov(&c, 1, "VENTA", -91, None, "v2").unwrap_err();
    assert_eq!(saldo(&c, 1), 90, "la sobreventa no debe dejar rastro");
    assert!(matches!(e, ErrorApp::Regla(_) | ErrorApp::DatoInvalido { .. }), "{e:?}");
}

#[test]
fn un_reintento_con_la_misma_clave_se_rechaza_como_duplicado() {
    let c = base();
    mov(&c, 1, "COMPRA", 100, None, "c1").unwrap();
    assert_eq!(mov(&c, 1, "COMPRA", 100, None, "c1").unwrap_err().codigo(), "DUPLICADO");
    assert_eq!(saldo(&c, 1), 100);
}

#[test]
fn los_movimientos_no_se_editan_ni_se_borran() {
    let c = base();
    mov(&c, 1, "COMPRA", 100, None, "c1").unwrap();
    let e: ErrorApp = c.execute("UPDATE movimiento_stock SET cantidad=1", []).unwrap_err().into();
    assert_eq!(e.codigo(), "REGLA_NEGOCIO");
    let e: ErrorApp = c.execute("DELETE FROM movimiento_stock", []).unwrap_err().into();
    assert_eq!(e.codigo(), "REGLA_NEGOCIO");
}

#[test]
fn replace_no_salta_los_triggers_gracias_a_recursive_triggers() {
    let c = base();
    mov(&c, 1, "COMPRA", 100, None, "c1").unwrap();
    let r = c.execute(
        "INSERT OR REPLACE INTO movimiento_stock(lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora)
         VALUES (1,1,'COMPRA',5,'c1',1,'2026-12-01 15:00:00')",
        [],
    );
    assert!(r.is_err());
    assert_eq!(saldo(&c, 1), 100);
}

#[test]
fn no_se_vende_un_lote_vencido_y_el_ajuste_exige_motivo() {
    let c = base();
    mov(&c, 3, "SALDO_INICIAL", 20, None, "s1").unwrap();
    assert!(mov(&c, 3, "VENTA", -1, None, "v1").is_err());
    mov(&c, 1, "COMPRA", 10, None, "c1").unwrap();
    assert!(mov(&c, 1, "AJUSTE", -1, None, "a1").is_err());
    mov(&c, 1, "AJUSTE", -1, Some("conteo"), "a2").unwrap();
}

#[test]
fn las_claves_foraneas_estan_activas() {
    let c = base();
    let e = mov(&c, 999, "COMPRA", 1, None, "x").unwrap_err();
    assert!(matches!(e, ErrorApp::Referencia { .. } | ErrorApp::Regla(_)), "{e:?}");
}
