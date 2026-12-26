//! Reportes de solo lectura. Las fechas son locales de Bolivia (`YYYY-MM-DD`, UTC-4) e incluyen ambos
//! extremos. Los costos salen del costo por lote de `006` (`v_costo_lote`, CT2); lo que no tiene costo se
//! informa aparte en lugar de contarse como cero.

use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

fn validar_rango(c: &Connection, desde: &str, hasta: &str) -> Resultado<()> {
    let (d, h): (Option<String>, Option<String>) = c.query_row("SELECT date(?1), date(?2)", params![desde, hasta], |f| Ok((f.get(0)?, f.get(1)?)))?;
    match (d, h) {
        (Some(d), Some(h)) if d == desde && h == hasta && d <= h => Ok(()),
        (Some(d), Some(h)) if d == desde && h == hasta => Err(ErrorApp::Validacion("La fecha inicial es posterior a la final".into())),
        _ => Err(ErrorApp::Validacion("Las fechas deben tener la forma AAAA-MM-DD".into())),
    }
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VentasDia {
    pub fecha: String,
    pub ventas: i64,
    pub total_centavos: i64,
    /// Reembolsos de devoluciones y anulaciones registrados ese día.
    pub devuelto_centavos: i64,
    pub neto_centavos: i64,
}

pub fn ventas_por_dia(c: &Connection, desde: &str, hasta: &str) -> Resultado<Vec<VentasDia>> {
    validar_rango(c, desde, hasta)?;
    let mut st = c.prepare(
        "WITH v AS (SELECT fecha_local AS fecha, count(*) AS n, sum(total_centavos) AS total FROM venta
                    WHERE fecha_local BETWEEN ?1 AND ?2 GROUP BY fecha_local),
              d AS (SELECT date(fecha_hora, '-4 hours') AS fecha, sum(reembolso_centavos) AS devuelto FROM devolucion
                    WHERE date(fecha_hora, '-4 hours') BETWEEN ?1 AND ?2 GROUP BY 1),
              dias AS (SELECT fecha FROM v UNION SELECT fecha FROM d)
         SELECT dias.fecha, coalesce(v.n, 0), coalesce(v.total, 0), coalesce(d.devuelto, 0)
         FROM dias LEFT JOIN v ON v.fecha = dias.fecha LEFT JOIN d ON d.fecha = dias.fecha ORDER BY dias.fecha",
    )?;
    let filas = st
        .query_map(params![desde, hasta], |f| {
            let total: i64 = f.get(2)?;
            let devuelto: i64 = f.get(3)?;
            Ok(VentasDia { fecha: f.get(0)?, ventas: f.get(1)?, total_centavos: total, devuelto_centavos: devuelto, neto_centavos: total - devuelto })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VentasTurno {
    pub turno_id: i64,
    pub usuario: String,
    pub abierto_en: String,
    pub cerrado_en: Option<String>,
    pub estado: String,
    pub ventas: i64,
    pub total_centavos: i64,
    pub devuelto_centavos: i64,
    /// Del cierre si el turno está cerrado; si sigue abierto, lo que debería haber ahora.
    pub esperado_efectivo_centavos: i64,
    pub contado_efectivo_centavos: Option<i64>,
    pub diferencia_centavos: Option<i64>,
}

/// Turnos abiertos dentro del rango.
pub fn ventas_por_turno(c: &Connection, desde: &str, hasta: &str) -> Resultado<Vec<VentasTurno>> {
    validar_rango(c, desde, hasta)?;
    let mut st = c.prepare(
        "SELECT t.id, u.nombre, t.abierto_en, t.cerrado_en, t.estado,
                (SELECT count(*) FROM venta WHERE turno_id = t.id),
                coalesce((SELECT sum(total_centavos) FROM venta WHERE turno_id = t.id), 0),
                coalesce((SELECT sum(reembolso_centavos) FROM devolucion WHERE turno_id = t.id), 0),
                coalesce(t.esperado_efectivo_centavos, e.esperado_centavos), t.contado_efectivo_centavos, t.diferencia_centavos
         FROM turno_caja t JOIN usuario u ON u.id = t.usuario_id JOIN v_turno_efectivo e ON e.turno_id = t.id
         WHERE date(t.abierto_en, '-4 hours') BETWEEN ?1 AND ?2
         ORDER BY t.abierto_en",
    )?;
    let filas = st
        .query_map(params![desde, hasta], |f| {
            Ok(VentasTurno {
                turno_id: f.get(0)?,
                usuario: f.get(1)?,
                abierto_en: f.get(2)?,
                cerrado_en: f.get(3)?,
                estado: f.get(4)?,
                ventas: f.get(5)?,
                total_centavos: f.get(6)?,
                devuelto_centavos: f.get(7)?,
                esperado_efectivo_centavos: f.get(8)?,
                contado_efectivo_centavos: f.get(9)?,
                diferencia_centavos: f.get(10)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UtilidadProducto {
    pub producto_id: i64,
    pub producto: String,
    pub unidad_base: String,
    /// Unidades base vendidas menos las devueltas.
    pub unidades: i64,
    pub ingreso_centavos: i64,
    /// Costo de las unidades con costo conocido.
    pub costo_centavos: i64,
    pub utilidad_centavos: i64,
    /// Utilidad sobre ingreso, en puntos básicos; `None` si no hubo ingreso.
    pub margen_pb: Option<i64>,
    /// Unidades de lotes sin costo registrado: su ingreso cuenta pero su costo no (ver `v_lote_sin_costo`).
    pub unidades_sin_costo: i64,
}

/// Utilidad por producto de las ventas de esas fechas, por tramo de lote (CT3). El ingreso de cada tramo es
/// la parte del neto de su línea; lo devuelto después resta unidades, ingreso y costo de la venta original.
pub fn utilidad(c: &Connection, desde: &str, hasta: &str) -> Resultado<Vec<UtilidadProducto>> {
    validar_rango(c, desde, hasta)?;
    let mut st = c.prepare(
        "WITH tramo AS (
           SELECT vd.producto_id, vd.neto_centavos, vd.cantidad_base AS base_linea, vl.lote_id,
                  vl.cantidad_base - coalesce((SELECT sum(ddl.cantidad_base) FROM devolucion_detalle_lote ddl
                                               WHERE ddl.venta_detalle_lote_id = vl.id), 0) AS neta
           FROM venta_detalle_lote vl JOIN venta_detalle vd ON vd.id = vl.venta_detalle_id JOIN venta v ON v.id = vd.venta_id
           WHERE v.fecha_local BETWEEN ?1 AND ?2)
         SELECT t.producto_id, p.nombre_comercial, p.unidad_base, sum(t.neta),
                sum(t.neto_centavos * t.neta / t.base_linea),
                sum(CASE WHEN cl.lote_id IS NULL THEN 0 ELSE CAST(round(cl.costo_unitario_centavos * t.neta) AS INTEGER) END),
                sum(CASE WHEN cl.lote_id IS NULL THEN t.neta ELSE 0 END)
         FROM tramo t JOIN producto p ON p.id = t.producto_id LEFT JOIN v_costo_lote cl ON cl.lote_id = t.lote_id
         GROUP BY t.producto_id HAVING sum(t.neta) > 0
         ORDER BY 5 - 6 DESC, p.nombre_comercial COLLATE NOCASE",
    )?;
    let filas = st
        .query_map(params![desde, hasta], |f| {
            let ingreso: i64 = f.get(4)?;
            let costo: i64 = f.get(5)?;
            let utilidad = ingreso - costo;
            Ok(UtilidadProducto {
                producto_id: f.get(0)?,
                producto: f.get(1)?,
                unidad_base: f.get(2)?,
                unidades: f.get(3)?,
                ingreso_centavos: ingreso,
                costo_centavos: costo,
                utilidad_centavos: utilidad,
                margen_pb: (ingreso > 0).then(|| utilidad * 10_000 / ingreso),
                unidades_sin_costo: f.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovimientoKardex {
    pub fecha_hora: String,
    pub tipo: String,
    pub lote: String,
    pub ubicacion: String,
    /// Con signo: positivo entra, negativo sale.
    pub cantidad: i64,
    pub saldo: i64,
    /// Valor del movimiento con signo: el costo registrado en las entradas con costo, y si no, el costo
    /// unitario del lote por la cantidad. `None` si el lote no tiene costo.
    pub valor_centavos: Option<i64>,
    pub saldo_valor_centavos: i64,
    pub motivo: Option<String>,
    pub usuario: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Kardex {
    pub producto: String,
    pub unidad_base: String,
    pub saldo_inicial: i64,
    pub saldo_inicial_valor_centavos: i64,
    pub movimientos: Vec<MovimientoKardex>,
    /// Hay movimientos de lotes sin costo: el saldo valorizado no los incluye.
    pub incompleto: bool,
}

/// Kardex valorizado de un producto: saldo al empezar el rango y cada movimiento con su saldo acumulado.
pub fn kardex(c: &Connection, producto_id: i64, desde: &str, hasta: &str) -> Resultado<Kardex> {
    validar_rango(c, desde, hasta)?;
    let (producto, unidad_base): (String, String) = c
        .query_row("SELECT nombre_comercial, unidad_base FROM producto WHERE id = ?", [producto_id], |f| Ok((f.get(0)?, f.get(1)?)))
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Producto no encontrado".into()))?;
    const VALOR: &str = "coalesce(m.costo_total_centavos * (CASE WHEN m.cantidad < 0 THEN -1 ELSE 1 END),
                                  CAST(round(cl.costo_unitario_centavos * m.cantidad) AS INTEGER))";
    let (saldo_inicial, valor_inicial, sin_costo_antes): (i64, i64, i64) = c.query_row(
        &format!(
            "SELECT coalesce(sum(m.cantidad), 0), coalesce(sum({VALOR}), 0), count(CASE WHEN {VALOR} IS NULL THEN 1 END)
             FROM movimiento_stock m JOIN lote l ON l.id = m.lote_id LEFT JOIN v_costo_lote cl ON cl.lote_id = l.id
             WHERE l.producto_id = ?1 AND date(m.fecha_hora, '-4 hours') < ?2"
        ),
        params![producto_id, desde],
        |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)),
    )?;
    let mut st = c.prepare(&format!(
        "SELECT m.fecha_hora, m.tipo, l.numero, u.nombre, m.cantidad, {VALOR}, m.motivo, us.nombre
         FROM movimiento_stock m JOIN lote l ON l.id = m.lote_id JOIN ubicacion u ON u.id = m.ubicacion_id JOIN usuario us ON us.id = m.usuario_id
         LEFT JOIN v_costo_lote cl ON cl.lote_id = l.id
         WHERE l.producto_id = ?1 AND date(m.fecha_hora, '-4 hours') BETWEEN ?2 AND ?3
         ORDER BY m.fecha_hora, m.id"
    ))?;
    let (mut saldo, mut saldo_valor, mut incompleto) = (saldo_inicial, valor_inicial, sin_costo_antes > 0);
    let movimientos = st
        .query_map(params![producto_id, desde, hasta], |f| {
            Ok((f.get::<_, String>(0)?, f.get::<_, String>(1)?, f.get::<_, String>(2)?, f.get::<_, String>(3)?, f.get::<_, i64>(4)?, f.get::<_, Option<i64>>(5)?, f.get::<_, Option<String>>(6)?, f.get::<_, String>(7)?))
        })?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|(fecha_hora, tipo, lote, ubicacion, cantidad, valor, motivo, usuario)| {
            saldo += cantidad;
            match valor {
                Some(v) => saldo_valor += v,
                None => incompleto = true,
            }
            MovimientoKardex { fecha_hora, tipo, lote, ubicacion, cantidad, saldo, valor_centavos: valor, saldo_valor_centavos: saldo_valor, motivo, usuario }
        })
        .collect();
    Ok(Kardex { producto, unidad_base, saldo_inicial, saldo_inicial_valor_centavos: valor_inicial, movimientos, incompleto })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaLibroCompras {
    pub compra_id: i64,
    pub doc_fecha: String,
    pub proveedor: String,
    pub nit: Option<String>,
    pub doc_tipo: String,
    pub doc_numero: String,
    pub doc_autorizacion: Option<String>,
    pub total_centavos: i64,
    pub saldo_centavos: i64,
}

/// Compras confirmadas por fecha del documento.
pub fn libro_compras(c: &Connection, desde: &str, hasta: &str) -> Resultado<Vec<FilaLibroCompras>> {
    validar_rango(c, desde, hasta)?;
    let mut st = c.prepare(
        "SELECT c.id, c.doc_fecha, p.nombre, p.nit, c.doc_tipo, c.doc_numero, c.doc_autorizacion, c.total_documento_centavos, s.saldo_centavos
         FROM compra c JOIN proveedor p ON p.id = c.proveedor_id JOIN v_compra_saldo s ON s.compra_id = c.id
         WHERE c.estado = 'CONFIRMADA' AND c.doc_fecha BETWEEN ?1 AND ?2
         ORDER BY c.doc_fecha, c.id",
    )?;
    let filas = st
        .query_map(params![desde, hasta], |f| {
            Ok(FilaLibroCompras {
                compra_id: f.get(0)?,
                doc_fecha: f.get(1)?,
                proveedor: f.get(2)?,
                nit: f.get(3)?,
                doc_tipo: f.get(4)?,
                doc_numero: f.get(5)?,
                doc_autorizacion: f.get(6)?,
                total_centavos: f.get(7)?,
                saldo_centavos: f.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::catalogo::{alta_producto, AltaProducto, NuevoProducto};
    use crate::aplicacion::compras::{self, Cabecera, LineaNueva, LoteRecibido, Recepcion};
    use crate::aplicacion::devoluciones::{self, DevolucionNueva, LineaDevuelta};
    use crate::aplicacion::venta::{self, LineaVenta, NuevaVenta, PagoVenta};
    use crate::aplicacion::{caja, inicio};

    const T1: &str = "2026-12-02 12:00:00"; // 2026-12-02 en Bolivia
    const T2: &str = "2026-12-03 02:00:00"; // todavía 2026-12-02 en Bolivia (22:00)
    const T3: &str = "2026-12-03 15:00:00";

    struct Mundo {
        c: Connection,
        producto: i64,
        presentacion: i64,
    }

    /// Compra de 10 unidades a Bs 1,00 cada una (costo 1000) y precio de venta Bs 3,00.
    fn mundo() -> Mundo {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        let prov = compras::crear_proveedor(&mut c, &compras::DatosProveedor { nombre: "Droguería", nit: Some("123"), telefono: None, email: None }, 1, T1).unwrap();
        let p = alta_producto(
            &mut c,
            &AltaProducto {
                producto: NuevoProducto { codigo_interno: "A", nombre_comercial: "Aspirina", tipo: "OTRO", categoria: "LIBRE", es_antimicrobiano: false, unidad_base: "u", precio_base_centavos: 300 },
                codigo_barras: None,
                entrada: None,
            },
            1,
            "2026-12-01 10:00:00",
        )
        .unwrap();
        let cab = Cabecera {
            proveedor_id: prov, doc_tipo: "NOTA_ENTREGA", doc_numero: "N-1", doc_autorizacion: None, doc_fecha: "2026-12-01", total_documento_centavos: 1000,
            descuento_global_centavos: 0, condicion: "CONTADO", pagar_hasta: None, observacion: None,
        };
        let linea = LineaNueva { presentacion_id: p.presentacion_base_id, cantidad: 10, bonificacion: 0, costo_bruto_centavos: 1000, descuento_centavos: 0, temperatura_dc: None };
        let compra = compras::guardar_borrador(&mut c, None, &cab, &[linea], 1, T1).unwrap();
        let rec = Recepcion { linea: 1, ubicacion_id: 1, lotes: vec![LoteRecibido { numero: "L1", vencimiento: Some("2027-12-31"), cantidad_base: 10 }] };
        compras::confirmar(&mut c, compra, &[rec], None, 1, T1).unwrap();
        caja::abrir_turno(&mut c, 1, 1, 0, T1).unwrap();
        Mundo { c, producto: p.producto_id, presentacion: p.presentacion_base_id }
    }

    fn vender(m: &mut Mundo, cantidad: i64, clave: &str, ahora: &str) -> i64 {
        let efectivo: i64 = m.c.query_row("SELECT id FROM medio_pago WHERE codigo = 'EFECTIVO'", [], |f| f.get(0)).unwrap();
        let turno: i64 = m.c.query_row("SELECT id FROM turno_caja WHERE estado = 'ABIERTO'", [], |f| f.get(0)).unwrap();
        let pedido = NuevaVenta {
            clave_operacion: clave.into(),
            punto_venta_id: 1,
            turno_id: turno,
            usuario_id: 1,
            descuento: None,
            fidelidad: None,
            lineas: vec![LineaVenta { presentacion_id: m.presentacion, cantidad }],
            pagos: vec![PagoVenta { medio_pago_id: efectivo, monto_centavos: 300 * cantidad, entregado_centavos: 300 * cantidad, referencia: None }],
        };
        venta::confirmar_venta(&mut m.c, &pedido, ahora).unwrap().venta_id
    }

    /// Devuelve una unidad de la primera línea de la venta, en efectivo.
    fn devolver_uno(m: &mut Mundo, venta_id: i64, clave: &str, ahora: &str) {
        let detalle = devoluciones::detalle_venta(&m.c, venta_id).unwrap();
        let efectivo: i64 = m.c.query_row("SELECT id FROM medio_pago WHERE codigo = 'EFECTIVO'", [], |f| f.get(0)).unwrap();
        let d = DevolucionNueva {
            clave_operacion: clave, venta_id, tipo: "DEVOLUCION", motivo: "No lo quiso",
            lineas: vec![LineaDevuelta { venta_detalle_id: detalle.lineas[0].venta_detalle_id, cantidad: 1 }],
            medio_pago_id: Some(efectivo), referencia: None, autorizado_por: None,
        };
        devoluciones::registrar(&mut m.c, &d, 1, ahora).unwrap();
    }

    #[test]
    fn ventas_por_dia_usa_la_fecha_de_bolivia_y_resta_lo_devuelto() {
        let mut m = mundo();
        vender(&mut m, 2, "v1", T1);
        let v2 = vender(&mut m, 1, "v2", T2); // 22:00 en Bolivia: sigue siendo el 2
        vender(&mut m, 1, "v3", T3);
        devolver_uno(&mut m, v2, "d1", T3);
        let r = ventas_por_dia(&m.c, "2026-12-01", "2026-12-03").unwrap();
        assert_eq!(r, vec![
            VentasDia { fecha: "2026-12-02".into(), ventas: 2, total_centavos: 900, devuelto_centavos: 0, neto_centavos: 900 },
            VentasDia { fecha: "2026-12-03".into(), ventas: 1, total_centavos: 300, devuelto_centavos: 300, neto_centavos: 0 },
        ]);
        let t = ventas_por_turno(&m.c, "2026-12-02", "2026-12-02").unwrap();
        assert_eq!((t.len(), t[0].ventas, t[0].total_centavos, t[0].devuelto_centavos, t[0].esperado_efectivo_centavos), (1, 3, 1200, 300, 900));
        assert!(ventas_por_dia(&m.c, "2026-12-03", "2026-12-01").is_err());
        assert!(ventas_por_dia(&m.c, "2026-13-01", "2026-12-01").is_err());
    }

    #[test]
    fn utilidad_y_kardex_con_el_costo_del_lote() {
        let mut m = mundo();
        let v = vender(&mut m, 4, "v1", T1);
        devolver_uno(&mut m, v, "d1", T3);
        // 3 unidades netas: ingreso 900, costo 300, utilidad 600 (margen 66,66 %).
        let u = utilidad(&m.c, "2026-12-01", "2026-12-31").unwrap();
        assert_eq!(u, vec![UtilidadProducto {
            producto_id: m.producto, producto: "Aspirina".into(), unidad_base: "u".into(), unidades: 3, ingreso_centavos: 900, costo_centavos: 300,
            utilidad_centavos: 600, margen_pb: Some(6666), unidades_sin_costo: 0,
        }]);
        let k = kardex(&m.c, m.producto, "2026-12-02", "2026-12-31").unwrap();
        assert_eq!((k.saldo_inicial, k.saldo_inicial_valor_centavos), (0, 0));
        let tipos: Vec<&str> = k.movimientos.iter().map(|x| x.tipo.as_str()).collect();
        assert_eq!(tipos, ["COMPRA", "VENTA", "DEVOLUCION_CLIENTE"]);
        let ultimo = k.movimientos.last().unwrap();
        assert_eq!((ultimo.saldo, ultimo.saldo_valor_centavos), (7, 700));
        assert!(!k.incompleto);
        // Desde el día siguiente a la compra, el saldo inicial ya la incluye.
        let k = kardex(&m.c, m.producto, "2026-12-03", "2026-12-31").unwrap();
        assert_eq!((k.saldo_inicial, k.saldo_inicial_valor_centavos, k.movimientos.len()), (6, 600, 1));
    }

    #[test]
    fn libro_de_compras_por_fecha_del_documento() {
        let m = mundo();
        let l = libro_compras(&m.c, "2026-12-01", "2026-12-01").unwrap();
        assert_eq!((l.len(), l[0].nit.as_deref(), l[0].total_centavos, l[0].saldo_centavos), (1, Some("123"), 1000, 1000));
        assert!(libro_compras(&m.c, "2026-12-02", "2026-12-31").unwrap().is_empty());
    }
}
