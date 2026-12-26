//! Consultas de lectura para el punto de venta.

use crate::error::Resultado;
use rusqlite::{named_params, Connection, OptionalExtension};
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemBusqueda {
    pub presentacion_id: i64,
    pub producto_id: i64,
    pub nombre: String,
    pub presentacion: String,
    pub factor: i64,
    pub precio_centavos: Option<i64>,
    /// Stock vendible (lotes disponibles, no vencidos, en ubicaciones de venta) en unidades de esta presentación.
    pub disponible: i64,
    /// Exige receta, libro o es antimicrobiano: todavía no se puede vender (Fase 4).
    pub requiere_receta: bool,
}

/// Busca por nombre, código interno o código de barras exacto.
pub fn buscar(c: &Connection, texto: &str, ahora: &str, limite: i64) -> Resultado<Vec<ItemBusqueda>> {
    let escapado = texto.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    let patron = format!("%{escapado}%");
    let mut st = c.prepare(
        "SELECT p.id, pr.id, pr.nombre_comercial, p.nombre, p.factor,
                (SELECT precio_centavos FROM precio_presentacion
                 WHERE presentacion_id = p.id AND vigente_desde <= :ahora ORDER BY vigente_desde DESC LIMIT 1),
                coalesce((SELECT sum(e.cantidad) FROM lote l
                          JOIN existencia e ON e.lote_id = l.id JOIN ubicacion u ON u.id = e.ubicacion_id
                          WHERE l.producto_id = pr.id AND l.estado = 'DISPONIBLE' AND u.permite_venta = 1 AND u.activo = 1
                            AND (l.fecha_vencimiento IS NULL OR l.fecha_vencimiento >= date(:ahora, '-4 hours'))), 0) / p.factor,
                (cc.codigo <> 'LIBRE' OR pr.es_antimicrobiano)
         FROM presentacion p
         JOIN producto pr ON pr.id = p.producto_id
         JOIN categoria_control cc ON cc.id = pr.categoria_control_id
         WHERE p.activo = 1 AND p.se_vende = 1 AND pr.activo = 1
           AND (pr.nombre_comercial LIKE :patron ESCAPE '\\' OR pr.codigo_interno LIKE :patron ESCAPE '\\'
                OR EXISTS (SELECT 1 FROM codigo_barras cb WHERE cb.presentacion_id = p.id AND cb.codigo = :exacto))
         ORDER BY pr.nombre_comercial, p.factor
         LIMIT :limite",
    )?;
    let filas = st
        .query_map(
            named_params! { ":ahora": ahora, ":patron": patron, ":exacto": texto.trim(), ":limite": limite },
            |f| {
                Ok(ItemBusqueda {
                    presentacion_id: f.get(0)?,
                    producto_id: f.get(1)?,
                    nombre: f.get(2)?,
                    presentacion: f.get(3)?,
                    factor: f.get(4)?,
                    precio_centavos: f.get(5)?,
                    disponible: f.get(6)?,
                    requiere_receta: f.get(7)?,
                })
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnoAbierto {
    pub id: i64,
    pub abierto_en: String,
    pub apertura_centavos: i64,
}

pub fn turno_abierto(c: &Connection, usuario_id: i64) -> Resultado<Option<TurnoAbierto>> {
    Ok(c.query_row(
        "SELECT id, abierto_en, apertura_centavos FROM turno_caja WHERE usuario_id = ? AND estado = 'ABIERTO'",
        [usuario_id],
        |f| Ok(TurnoAbierto { id: f.get(0)?, abierto_en: f.get(1)?, apertura_centavos: f.get(2)? }),
    )
    .optional()?)
}

/// Datos de una venta confirmada para imprimir su ticket. Nombre, leyenda y ancho salen de `config_farmacia`.
pub fn datos_ticket(c: &Connection, venta_id: i64) -> Resultado<crate::dominio::ticket::DatosTicket> {
    use crate::dominio::ticket::{DatosTicket, LineaTicket, PagoTicket};
    let (numero, fecha, cajero, total, descuento, sin_factura): (i64, String, String, i64, i64, bool) = c
        .query_row(
            "SELECT v.numero, datetime(v.fecha_hora, '-4 hours'), u.nombre, v.total_centavos,
                    v.descuento_lineas_centavos + v.descuento_adicional_centavos,
                    EXISTS (SELECT 1 FROM venta_sin_factura s WHERE s.venta_id = v.id)
             FROM venta v JOIN usuario u ON u.id = v.usuario_id WHERE v.id = ?",
            [venta_id],
            |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?, f.get(4)?, f.get(5)?)),
        )
        .optional()?
        .ok_or_else(|| crate::error::ErrorApp::NoEncontrado(format!("venta {venta_id}")))?;
    let mut st = c.prepare("SELECT descripcion, cantidad, precio_unitario_centavos, bruto_centavos FROM venta_detalle WHERE venta_id = ? ORDER BY linea")?;
    let lineas = st
        .query_map([venta_id], |f| Ok(LineaTicket { descripcion: f.get(0)?, cantidad: f.get(1)?, precio_centavos: f.get(2)?, importe_centavos: f.get(3)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut st = c.prepare(
        "SELECT m.nombre, p.monto_centavos, p.entregado_centavos FROM pago p JOIN medio_pago m ON m.id = p.medio_pago_id WHERE p.venta_id = ? ORDER BY p.id",
    )?;
    let pagos = st
        .query_map([venta_id], |f| Ok(PagoTicket { medio: f.get(0)?, monto_centavos: f.get(1)?, entregado_centavos: f.get(2)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    let cfg = super::configuracion::leer(c)?;
    Ok(DatosTicket { farmacia: cfg.nombre_comercial, ancho: crate::dominio::ticket::columnas(cfg.ancho_ticket_mm), leyenda: cfg.leyenda_ticket, sin_factura, numero, fecha_local: fecha, cajero, lineas, descuento_centavos: descuento, total_centavos: total, pagos })
}

#[cfg(test)]
mod pruebas_ticket {
    use super::*;
    use crate::aplicacion::{caja, catalogo, inicio, venta};

    #[test]
    fn el_ticket_sale_de_la_venta_guardada_con_hora_local() {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        let t = caja::abrir_turno(&mut c, 1, 1, 0, "2026-12-01 13:00:00").unwrap();
        let p = catalogo::crear_producto(&mut c, &catalogo::NuevoProducto { codigo_interno: "X", nombre_comercial: "Alcohol", tipo: "OTRO",
            categoria: "LIBRE", es_antimicrobiano: false, unidad_base: "frasco", precio_base_centavos: 850 }, 1, "2026-01-01 00:00:00").unwrap();
        catalogo::registrar_entrada(&mut c, &catalogo::EntradaStock { producto_id: p.producto_id, numero_lote: "L", vencimiento: Some("2027-01-01"),
            ubicacion_id: 1, cantidad_base: 5, tipo: "COMPRA", clave_operacion: "e" }, 1, "2026-12-01 13:00:00").unwrap();
        let r = venta::confirmar_venta(&mut c, &venta::NuevaVenta { clave_operacion: "v".into(), punto_venta_id: 1, turno_id: t, usuario_id: 1, descuento: None, fidelidad: None,
            lineas: vec![venta::LineaVenta { presentacion_id: p.presentacion_base_id, cantidad: 2 }],
            pagos: vec![venta::PagoVenta { medio_pago_id: 1, monto_centavos: 1700, entregado_centavos: 2000, referencia: None }] },
            "2026-12-01 14:30:00").unwrap();
        let d = datos_ticket(&c, r.venta_id).unwrap();
        assert_eq!(d.fecha_local, "2026-12-01 10:30:00");
        assert!(d.sin_factura);
        let texto = crate::dominio::ticket::renderizar(&d);
        assert!(texto.contains("Alcohol frasco") && texto.contains("17.00") && texto.contains("3.00"), "{texto}");
        assert_eq!(datos_ticket(&c, 999).unwrap_err().codigo(), "NO_ENCONTRADO");
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::{catalogo, inicio};

    const AHORA: &str = "2026-12-01 15:00:00";

    #[test]
    fn busca_por_nombre_codigo_y_barras_con_stock_por_presentacion() {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        let p = catalogo::crear_producto(
            &mut c,
            &catalogo::NuevoProducto { codigo_interno: "IBU400", nombre_comercial: "Ibuprofeno 400 mg", tipo: "MEDICAMENTO",
                categoria: "LIBRE", es_antimicrobiano: false, unidad_base: "tableta", precio_base_centavos: 100 },
            1, "2026-01-01 00:00:00",
        ).unwrap();
        catalogo::agregar_presentacion(&mut c, p.producto_id, "Caja x10", 10, 900, 1, "2026-01-01 00:00:00").unwrap();
        catalogo::agregar_codigo_barras(&mut c, p.presentacion_base_id, "7770001").unwrap();
        catalogo::registrar_entrada(&mut c, &catalogo::EntradaStock { producto_id: p.producto_id, numero_lote: "L1",
            vencimiento: Some("2027-05-31"), ubicacion_id: 1, cantidad_base: 25, tipo: "SALDO_INICIAL", clave_operacion: "e1" }, 1, AHORA).unwrap();

        let r = buscar(&c, "ibupro", AHORA, 20).unwrap();
        let v: Vec<_> = r.iter().map(|i| (i.presentacion.as_str(), i.disponible, i.precio_centavos)).collect();
        assert_eq!(v, [("tableta", 25, Some(100)), ("Caja x10", 2, Some(900))]);
        assert_eq!(buscar(&c, "ibu400", AHORA, 20).unwrap().len(), 2);
        let por_barras = buscar(&c, "7770001", AHORA, 20).unwrap();
        assert_eq!(por_barras.len(), 1);
        assert_eq!(por_barras[0].presentacion_id, p.presentacion_base_id);
        assert!(buscar(&c, "100%", AHORA, 20).unwrap().is_empty(), "% no es comodín");
        // Un lote vencido no cuenta como disponible.
        assert_eq!(buscar(&c, "ibu", "2027-06-01 15:00:00", 20).unwrap()[0].disponible, 0);
    }

    #[test]
    fn turno_abierto_del_usuario() {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        assert!(turno_abierto(&c, 1).unwrap().is_none());
        crate::aplicacion::caja::abrir_turno(&mut c, 1, 1, 5_000, AHORA).unwrap();
        assert_eq!(turno_abierto(&c, 1).unwrap().unwrap().apertura_centavos, 5_000);
    }
}
