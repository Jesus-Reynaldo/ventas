//! Apertura de turno. El cierre con arqueo (K3 y K4) llega con la Fase 4.

use super::escritura;
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

/// K1: un punto de venta y un usuario tienen como máximo un turno abierto (lo exige un índice único).
pub fn abrir_turno(c: &mut Connection, punto_venta_id: i64, usuario_id: i64, apertura_centavos: i64, ahora: &str) -> Resultado<i64> {
    if apertura_centavos < 0 {
        return Err(ErrorApp::Validacion("El efectivo de apertura no puede ser negativo".into()));
    }
    let tx = escritura(c)?;
    // Se avisa quién lo tiene: el índice único solo diría que el registro ya existe.
    let abierto = tx
        .query_row(
            "SELECT t.usuario_id, u.nombre, strftime('%d/%m/%Y %H:%M', t.abierto_en, '-4 hours'), p.nombre
             FROM turno_caja t JOIN usuario u ON u.id = t.usuario_id JOIN punto_venta p ON p.id = t.punto_venta_id
             WHERE t.estado = 'ABIERTO' AND (t.usuario_id = ?1 OR t.punto_venta_id = ?2)
             ORDER BY t.usuario_id = ?1 DESC LIMIT 1",
            params![usuario_id, punto_venta_id],
            |f| Ok((f.get::<_, i64>(0)?, f.get::<_, String>(1)?, f.get::<_, String>(2)?, f.get::<_, String>(3)?)),
        )
        .optional()?;
    if let Some((dueno, nombre, desde, punto)) = abierto {
        return Err(ErrorApp::Regla(if dueno == usuario_id {
            format!("Ya tiene un turno abierto en {punto} desde el {desde}")
        } else {
            format!("{nombre} tiene un turno abierto en {punto} desde el {desde}. Debe cerrarlo antes de abrir otro")
        }));
    }
    tx.execute(
        "INSERT INTO turno_caja(punto_venta_id,usuario_id,abierto_en,apertura_centavos) VALUES (?,?,?,?)",
        params![punto_venta_id, usuario_id, ahora, apertura_centavos],
    )?;
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(id)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CobroPorMedio {
    pub medio: String,
    pub cobrado_centavos: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumenTurno {
    pub turno_id: i64,
    pub apertura_centavos: i64,
    pub ventas: i64,
    pub total_ventas_centavos: i64,
    pub por_medio: Vec<CobroPorMedio>,
    /// K3: apertura + cobros en efectivo ± movimientos de caja − reembolsos en efectivo.
    pub esperado_efectivo_centavos: i64,
}

pub fn resumen_turno(c: &Connection, turno_id: i64) -> Resultado<ResumenTurno> {
    let (apertura, esperado): (i64, i64) = c
        .query_row(
            "SELECT t.apertura_centavos, e.esperado_centavos FROM turno_caja t JOIN v_turno_efectivo e ON e.turno_id = t.id WHERE t.id = ?",
            [turno_id],
            |f| Ok((f.get(0)?, f.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado(format!("turno {turno_id}")))?;
    let (ventas, total): (i64, i64) = c.query_row(
        "SELECT count(*), coalesce(sum(total_centavos),0) FROM venta WHERE turno_id = ? AND estado = 'COMPLETADA'",
        [turno_id],
        |f| Ok((f.get(0)?, f.get(1)?)),
    )?;
    let mut st = c.prepare(
        "SELECT m.nombre, pm.cobrado_centavos - pm.reembolsado_centavos FROM v_turno_por_medio pm
         JOIN medio_pago m ON m.id = pm.medio_pago_id WHERE pm.turno_id = ? ORDER BY m.id",
    )?;
    let por_medio = st
        .query_map([turno_id], |f| Ok(CobroPorMedio { medio: f.get(0)?, cobrado_centavos: f.get(1)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ResumenTurno { turno_id, apertura_centavos: apertura, ventas, total_ventas_centavos: total, por_medio, esperado_efectivo_centavos: esperado })
}

/// K6: ingreso, retiro o gasto de efectivo fuera de las ventas. Exige motivo; quién puede hacerlo
/// y cuándo se requiere autorización queda para el módulo de permisos.
pub fn registrar_movimiento(c: &mut Connection, turno_id: i64, tipo: &str, monto_centavos: i64, motivo: &str, usuario_id: i64, ahora: &str) -> Resultado<()> {
    super::requerir_texto(motivo, "El motivo")?;
    if monto_centavos <= 0 {
        return Err(ErrorApp::Validacion("El monto debe ser mayor que cero".into()));
    }
    let tx = escritura(c)?;
    tx.execute(
        "INSERT INTO movimiento_caja(turno_id,tipo,monto_centavos,motivo,usuario_id,fecha_hora) VALUES (?,?,?,?,?,?)",
        params![turno_id, tipo, monto_centavos, motivo.trim(), usuario_id, ahora],
    )?;
    tx.commit()?;
    Ok(())
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CierreTurno {
    pub esperado_centavos: i64,
    pub contado_centavos: i64,
    /// Contado − esperado: negativo es faltante, positivo es sobrante.
    pub diferencia_centavos: i64,
}

/// K4 y K5: el esperado lo calcula la base; una diferencia exige observación y el turno queda cerrado.
pub fn cerrar_turno(c: &mut Connection, turno_id: i64, usuario_id: i64, contado_centavos: i64, observacion: Option<&str>, ahora: &str) -> Resultado<CierreTurno> {
    if contado_centavos < 0 {
        return Err(ErrorApp::Validacion("El efectivo contado no puede ser negativo".into()));
    }
    let tx = escritura(c)?;
    let (estado, dueno): (String, i64) = tx
        .query_row("SELECT estado, usuario_id FROM turno_caja WHERE id = ?", [turno_id], |f| Ok((f.get(0)?, f.get(1)?)))
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado(format!("turno {turno_id}")))?;
    if estado != "ABIERTO" {
        return Err(ErrorApp::Validacion("El turno ya está cerrado".into()));
    }
    if dueno != usuario_id {
        return Err(ErrorApp::Validacion("Solo quien abrió el turno puede cerrarlo".into()));
    }
    let esperado: i64 = tx.query_row("SELECT esperado_centavos FROM v_turno_efectivo WHERE turno_id = ?", [turno_id], |f| f.get(0))?;
    let diferencia = contado_centavos - esperado;
    let obs = observacion.map(str::trim).filter(|o| !o.is_empty());
    if diferencia != 0 && obs.is_none() {
        return Err(ErrorApp::Validacion(format!(
            "Hay una diferencia de Bs {}: indique una observación",
            crate::dominio::ticket::bs(diferencia)
        )));
    }
    tx.execute(
        "UPDATE turno_caja SET estado='CERRADO', cerrado_en=?, cerrado_por=?, esperado_efectivo_centavos=?,
                contado_efectivo_centavos=?, diferencia_centavos=?, observacion=? WHERE id=?",
        params![ahora, usuario_id, esperado, contado_centavos, diferencia, obs, turno_id],
    )?;
    tx.commit()?;
    Ok(CierreTurno { esperado_centavos: esperado, contado_centavos, diferencia_centavos: diferencia })
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::{catalogo, inicio, venta};

    const T0: &str = "2026-12-01 13:00:00";
    const T1: &str = "2026-12-01 14:00:00";

    /// Turno con apertura de Bs 100 y dos ventas: Bs 3,00 en efectivo y Bs 2,00 por QR.
    fn caso() -> (Connection, i64) {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        let turno = abrir_turno(&mut c, 1, 1, 10_000, T0).unwrap();
        let p = catalogo::crear_producto(&mut c, &catalogo::NuevoProducto { codigo_interno: "X", nombre_comercial: "X", tipo: "OTRO", categoria: "LIBRE",
            es_antimicrobiano: false, unidad_base: "u", precio_base_centavos: 100 }, 1, "2026-01-01 00:00:00").unwrap();
        catalogo::registrar_entrada(&mut c, &catalogo::EntradaStock { producto_id: p.producto_id, numero_lote: "L", vencimiento: Some("2027-01-01"),
            ubicacion_id: 1, cantidad_base: 50, tipo: "COMPRA", clave_operacion: "e" }, 1, T0).unwrap();
        let v = |clave: &str, cant, medio, ref_: Option<&str>| venta::NuevaVenta {
            clave_operacion: clave.into(), punto_venta_id: 1, turno_id: turno, usuario_id: 1, descuento: None, fidelidad: None,
            lineas: vec![venta::LineaVenta { presentacion_id: p.presentacion_base_id, cantidad: cant }],
            pagos: vec![venta::PagoVenta { medio_pago_id: medio, monto_centavos: cant * 100, entregado_centavos: cant * 100, referencia: ref_.map(Into::into) }],
        };
        venta::confirmar_venta(&mut c, &v("a", 3, 1, None), T1).unwrap();
        venta::confirmar_venta(&mut c, &v("b", 2, 3, Some("QR1")), T1).unwrap();
        (c, turno)
    }

    #[test]
    fn el_resumen_separa_efectivo_de_otros_medios() {
        let (c, turno) = caso();
        let r = resumen_turno(&c, turno).unwrap();
        assert_eq!((r.ventas, r.total_ventas_centavos), (2, 500));
        assert_eq!(r.esperado_efectivo_centavos, 10_300, "apertura + efectivo; el QR no cuenta");
        let medios: Vec<_> = r.por_medio.iter().map(|m| (m.medio.as_str(), m.cobrado_centavos)).collect();
        assert_eq!(medios, [("Efectivo", 300), ("QR", 200)]);
    }

    #[test]
    fn los_movimientos_de_caja_cambian_el_esperado() {
        let (mut c, turno) = caso();
        registrar_movimiento(&mut c, turno, "RETIRO", 5_000, "Depósito al banco", 1, T1).unwrap();
        registrar_movimiento(&mut c, turno, "GASTO", 150, "Bolsas", 1, T1).unwrap();
        assert_eq!(resumen_turno(&c, turno).unwrap().esperado_efectivo_centavos, 10_300 - 5_000 - 150);
        assert_eq!(registrar_movimiento(&mut c, turno, "RETIRO", 100, "  ", 1, T1).unwrap_err().codigo(), "VALIDACION");
    }

    #[test]
    fn cierre_exacto_sin_observacion() {
        let (mut c, turno) = caso();
        let r = cerrar_turno(&mut c, turno, 1, 10_300, None, "2026-12-01 22:00:00").unwrap();
        assert_eq!(r, CierreTurno { esperado_centavos: 10_300, contado_centavos: 10_300, diferencia_centavos: 0 });
        assert!(crate::aplicacion::consulta::turno_abierto(&c, 1).unwrap().is_none());
    }

    #[test]
    fn una_diferencia_exige_observacion_y_queda_registrada() {
        let (mut c, turno) = caso();
        let e = cerrar_turno(&mut c, turno, 1, 10_000, None, "2026-12-01 22:00:00").unwrap_err();
        assert_eq!(e.codigo(), "VALIDACION");
        assert!(crate::aplicacion::consulta::turno_abierto(&c, 1).unwrap().is_some(), "no se cerró");
        let r = cerrar_turno(&mut c, turno, 1, 10_000, Some("Faltó un billete"), "2026-12-01 22:00:00").unwrap();
        assert_eq!(r.diferencia_centavos, -300);
    }

    #[test]
    fn un_turno_cerrado_no_admite_ventas_ni_otro_cierre() {
        let (mut c, turno) = caso();
        cerrar_turno(&mut c, turno, 1, 10_300, None, "2026-12-01 22:00:00").unwrap();
        assert_eq!(cerrar_turno(&mut c, turno, 1, 10_300, None, "2026-12-01 23:00:00").unwrap_err().codigo(), "VALIDACION");
        assert!(registrar_movimiento(&mut c, turno, "INGRESO", 100, "x", 1, T1).is_err());
        assert_eq!(cerrar_turno(&mut c, 999, 1, 0, None, T1).unwrap_err().codigo(), "NO_ENCONTRADO");
    }

    #[test]
    fn solo_quien_abrio_el_turno_lo_cierra() {
        let (mut c, turno) = caso();
        c.execute("INSERT INTO usuario(id,nombre) VALUES (2,'otro')", []).unwrap();
        assert_eq!(cerrar_turno(&mut c, turno, 2, 10_300, None, T1).unwrap_err().codigo(), "VALIDACION");
    }

    #[test]
    fn el_turno_ya_abierto_dice_quien_lo_tiene() {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        c.execute("UPDATE usuario SET nombre = 'Ana' WHERE id = 1", []).unwrap();
        abrir_turno(&mut c, 1, 1, 0, "2026-03-02 01:30:00").unwrap();

        // La hora se muestra en la de Bolivia (UTC-4).
        let propio = abrir_turno(&mut c, 1, 1, 0, "2026-03-02 02:00:00").unwrap_err().to_string();
        assert_eq!(propio, "Ya tiene un turno abierto en Caja 1 desde el 01/03/2026 21:30");

        // Otro usuario en la misma caja: se nombra a quien lo tiene (se avisa antes de insertar).
        let ajeno = abrir_turno(&mut c, 1, 2, 0, "2026-03-02 02:00:00").unwrap_err().to_string();
        assert_eq!(ajeno, "Ana tiene un turno abierto en Caja 1 desde el 01/03/2026 21:30. Debe cerrarlo antes de abrir otro");
    }
}
