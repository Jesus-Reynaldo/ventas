//! Confirmación de una venta simple: líneas de venta libre, FEFO por lote y pagos.
//!
//! Todo ocurre en una transacción `BEGIN IMMEDIATE` (S8): se inserta la venta, sus líneas, un
//! movimiento de stock `VENTA` por tramo, los tramos, los pagos y el registro de "sin factura";
//! al final se consulta `v_venta_descuadre` y, si devuelve filas, se deshace todo.
//!
//! Fuera de esta rebanada (Fase 4 y 5): promociones, descuentos, puntos, recetas y libros,
//! facturación en modo FISCAL y elección de un lote distinto al de FEFO.

use super::escritura;
use crate::dominio::fefo::{self, LoteVendible};
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension, Transaction};

pub struct LineaVenta {
    pub presentacion_id: i64,
    /// En unidades de la presentación vendida (P3: la cantidad base es cantidad × factor).
    pub cantidad: i64,
}

pub struct PagoVenta {
    pub medio_pago_id: i64,
    /// Monto aplicado a la venta.
    pub monto_centavos: i64,
    /// Lo recibido; en efectivo puede superar el monto (la diferencia es el vuelto).
    pub entregado_centavos: i64,
    pub referencia: Option<String>,
}

pub struct NuevaVenta {
    /// Estable ante reintentos: repetirla devuelve la venta ya confirmada en lugar de duplicarla.
    pub clave_operacion: String,
    pub punto_venta_id: i64,
    pub turno_id: i64,
    pub usuario_id: i64,
    pub lineas: Vec<LineaVenta>,
    pub pagos: Vec<PagoVenta>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct VentaConfirmada {
    pub venta_id: i64,
    pub numero: i64,
    pub total_centavos: i64,
    pub vuelto_centavos: i64,
    /// `true` si la clave ya existía y se devolvió la venta anterior.
    pub repetida: bool,
}

struct Producto {
    producto_id: i64,
    descripcion: String,
    factor: i64,
    categoria_id: i64,
    categoria: String,
    antimicrobiano: bool,
    precio_id: i64,
    precio: i64,
}

pub fn confirmar_venta(c: &mut Connection, v: &NuevaVenta, ahora: &str) -> Resultado<VentaConfirmada> {
    if v.clave_operacion.trim().is_empty() {
        return Err(ErrorApp::Validacion("Falta la clave de la operación".into()));
    }
    if v.lineas.is_empty() {
        return Err(ErrorApp::Validacion("La venta no tiene líneas".into()));
    }
    if v.lineas.iter().any(|l| l.cantidad < 1) {
        return Err(ErrorApp::Validacion("Cada línea debe tener cantidad de al menos 1".into()));
    }
    let tx = escritura(c)?;

    // Reintento: la misma clave devuelve la venta ya registrada.
    if let Some(previa) = buscar_por_clave(&tx, &v.clave_operacion)? {
        return Ok(previa);
    }

    // Se resuelve todo el catálogo antes de insertar, para fallar rápido con un mensaje claro.
    let mut productos = Vec::new();
    for l in &v.lineas {
        productos.push(cargar_producto(&tx, l.presentacion_id, ahora)?);
    }
    let bruto: i64 = v.lineas.iter().zip(&productos).map(|(l, p)| l.cantidad * p.precio).sum();

    let pagado: i64 = v.pagos.iter().map(|p| p.monto_centavos).sum();
    if pagado != bruto {
        return Err(ErrorApp::Validacion(format!(
            "Los pagos (Bs {}) no cubren el total (Bs {})",
            bs(pagado),
            bs(bruto)
        )));
    }
    let vuelto: i64 = v.pagos.iter().map(|p| p.entregado_centavos - p.monto_centavos).sum();

    let config_id = config_fiscal_vigente(&tx, ahora)?;

    let numero: i64 = tx.query_row(
        "SELECT coalesce(max(numero),0)+1 FROM venta WHERE punto_venta_id=?",
        [v.punto_venta_id],
        |f| f.get(0),
    )?;
    tx.execute(
        "INSERT INTO venta(punto_venta_id,numero,turno_id,usuario_id,fecha_hora,fecha_local,
                           bruto_centavos,descuento_lineas_centavos,descuento_adicional_centavos,total_centavos,clave_operacion)
         VALUES (?,?,?,?,?,date(?, '-4 hours'),?,0,0,?,?)",
        params![v.punto_venta_id, numero, v.turno_id, v.usuario_id, ahora, ahora, bruto, bruto, v.clave_operacion],
    )?;
    let venta_id = tx.last_insert_rowid();
    let hoy_local: String = tx.query_row("SELECT date(?, '-4 hours')", [ahora], |f| f.get(0))?;

    for (i, (l, p)) in v.lineas.iter().zip(&productos).enumerate() {
        let linea = i as i64 + 1;
        let cantidad_base = l.cantidad * p.factor;
        let bruto_linea = l.cantidad * p.precio;
        tx.execute(
            "INSERT INTO venta_detalle(venta_id,linea,presentacion_id,producto_id,precio_presentacion_id,descripcion,factor,
                                      cantidad,cantidad_base,precio_unitario_centavos,bruto_centavos,descuento_centavos,
                                      neto_centavos,categoria_control_id,es_antimicrobiano,elegible_puntos)
             VALUES (?,?,?,?,?,?,?,?,?,?,?,0,?,?,?,0)",
            params![venta_id, linea, l.presentacion_id, p.producto_id, p.precio_id, p.descripcion, p.factor,
                    l.cantidad, cantidad_base, p.precio, bruto_linea, bruto_linea, p.categoria_id, p.antimicrobiano],
        )?;
        let detalle_id = tx.last_insert_rowid();

        let lotes = lotes_fefo(&tx, p.producto_id, &hoy_local)?;
        let tramos = fefo::asignar(&lotes, cantidad_base)
            .map_err(|faltan| ErrorApp::StockInsuficiente { producto: p.descripcion.clone(), faltan })?;
        for (n, t) in tramos.iter().enumerate() {
            // Clave distinta y estable por movimiento (S4).
            let clave = format!("{}:L{}:T{}", v.clave_operacion, linea, n + 1);
            tx.execute(
                "INSERT INTO movimiento_stock(lote_id,ubicacion_id,tipo,cantidad,referencia_tipo,referencia_id,
                                              clave_operacion,usuario_id,fecha_hora)
                 VALUES (?,?,'VENTA',?,'VENTA_DETALLE',?,?,?,?)",
                params![t.lote_id, t.ubicacion_id, -t.cantidad_base, detalle_id, clave, v.usuario_id, ahora],
            )?;
            let mov_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO venta_detalle_lote(venta_detalle_id,lote_id,ubicacion_id,cantidad_base,movimiento_stock_id)
                 VALUES (?,?,?,?,?)",
                params![detalle_id, t.lote_id, t.ubicacion_id, t.cantidad_base, mov_id],
            )?;
        }
    }

    for p in &v.pagos {
        tx.execute(
            "INSERT INTO pago(venta_id,medio_pago_id,monto_centavos,entregado_centavos,referencia) VALUES (?,?,?,?,?)",
            params![venta_id, p.medio_pago_id, p.monto_centavos, p.entregado_centavos, p.referencia],
        )?;
    }

    tx.execute(
        "INSERT INTO venta_sin_factura(venta_id,config_id,motivo) VALUES (?,?,?)",
        params![venta_id, config_id, "Instalación en modo SIN_FACTURA"],
    )?;

    // La base es la última barrera, pero la vista detecta lo que los triggers no pueden: totales,
    // lotes completos, pagos, recetas y facturación.
    let mut st = tx.prepare("SELECT problema FROM v_venta_descuadre WHERE venta_id = ?")?;
    let problemas = st.query_map([venta_id], |f| f.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    drop(st);
    if !problemas.is_empty() {
        return Err(ErrorApp::Descuadre(problemas)); // `tx` se descarta y deshace todo
    }
    tx.commit()?;
    Ok(VentaConfirmada { venta_id, numero, total_centavos: bruto, vuelto_centavos: vuelto, repetida: false })
}

fn bs(centavos: i64) -> String {
    format!("{}.{:02}", centavos / 100, centavos % 100)
}

fn buscar_por_clave(tx: &Transaction, clave: &str) -> Resultado<Option<VentaConfirmada>> {
    Ok(tx
        .query_row(
            "SELECT v.id, v.numero, v.total_centavos,
                    coalesce((SELECT sum(entregado_centavos - monto_centavos) FROM pago WHERE venta_id = v.id), 0)
             FROM venta v WHERE v.clave_operacion = ?",
            [clave],
            |f| Ok(VentaConfirmada { venta_id: f.get(0)?, numero: f.get(1)?, total_centavos: f.get(2)?, vuelto_centavos: f.get(3)?, repetida: true }),
        )
        .optional()?)
}

/// V4, P6 y P8: presentación vendible, con precio vigente al momento de la venta.
fn cargar_producto(tx: &Transaction, presentacion_id: i64, ahora: &str) -> Resultado<Producto> {
    let fila = tx
        .query_row(
            "SELECT pr.id, pr.nombre_comercial || ' ' || p.nombre, p.factor, c.id, c.codigo, pr.es_antimicrobiano,
                    p.se_vende AND p.activo AND pr.activo
             FROM presentacion p JOIN producto pr ON pr.id = p.producto_id
             JOIN categoria_control c ON c.id = pr.categoria_control_id
             WHERE p.id = ?",
            [presentacion_id],
            |f| Ok((f.get::<_, i64>(0)?, f.get::<_, String>(1)?, f.get::<_, i64>(2)?, f.get::<_, i64>(3)?,
                     f.get::<_, String>(4)?, f.get::<_, bool>(5)?, f.get::<_, bool>(6)?)),
        )
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado(format!("presentación {presentacion_id}")))?;
    let (producto_id, descripcion, factor, categoria_id, categoria, antimicrobiano, vendible) = fila;
    if !vendible {
        return Err(ErrorApp::Validacion(format!("{descripcion} no está disponible para la venta")));
    }
    if categoria != "LIBRE" || antimicrobiano {
        return Err(ErrorApp::NoSoportado(format!(
            "{descripcion} exige receta o libro de control: la venta con receta llega en la Fase 4"
        )));
    }
    let (precio_id, precio) = tx
        .query_row(
            "SELECT id, precio_centavos FROM precio_presentacion
             WHERE presentacion_id = ? AND vigente_desde <= ? ORDER BY vigente_desde DESC LIMIT 1",
            params![presentacion_id, ahora],
            |f| Ok((f.get::<_, i64>(0)?, f.get::<_, i64>(1)?)),
        )
        .optional()?
        .ok_or_else(|| ErrorApp::Validacion(format!("{descripcion} no tiene precio vigente")))?;
    Ok(Producto { producto_id, descripcion, factor, categoria_id, categoria, antimicrobiano, precio_id, precio })
}

/// Consulta FEFO de `001_catalogo_lotes.sql`: lotes disponibles, no vencidos, en ubicaciones de venta.
fn lotes_fefo(tx: &Transaction, producto_id: i64, hoy_local: &str) -> Resultado<Vec<LoteVendible>> {
    let mut st = tx.prepare(
        "SELECT l.id, e.ubicacion_id, e.cantidad
         FROM lote l JOIN existencia e ON e.lote_id = l.id JOIN ubicacion u ON u.id = e.ubicacion_id
         WHERE l.producto_id = ? AND l.estado = 'DISPONIBLE' AND u.permite_venta = 1 AND u.activo = 1
           AND e.cantidad > 0 AND (l.fecha_vencimiento IS NULL OR l.fecha_vencimiento >= ?)
         ORDER BY l.fecha_vencimiento NULLS LAST, l.id, e.ubicacion_id",
    )?;
    let filas = st
        .query_map(params![producto_id, hoy_local], |f| {
            Ok(LoteVendible { lote_id: f.get(0)?, ubicacion_id: f.get(1)?, disponible: f.get(2)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

/// Solo se vende en modo SIN_FACTURA hasta tener la Fase 5; en FISCAL se rechaza (M5 y 005).
fn config_fiscal_vigente(tx: &Transaction, ahora: &str) -> Resultado<i64> {
    let (id, modo): (i64, String) = tx
        .query_row(
            "SELECT id, modo_facturacion FROM config_fiscal WHERE vigente_desde <= ? ORDER BY vigente_desde DESC LIMIT 1",
            [ahora],
            |f| Ok((f.get(0)?, f.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| ErrorApp::Validacion("Falta la configuración fiscal: elija el modo de facturación antes de vender".into()))?;
    if modo != "SIN_FACTURA" {
        return Err(ErrorApp::NoSoportado("La venta con factura SIAT llega en la Fase 5".into()));
    }
    Ok(id)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::{caja, catalogo};
    use crate::bd;

    const T0: &str = "2026-12-01 15:00:00"; // 11:00 en Bolivia
    const T1: &str = "2026-12-01 16:00:00";

    struct Mundo {
        c: Connection,
        turno: i64,
        producto: i64,
        base: i64,
        caja_x10: i64,
    }

    fn mundo() -> Mundo {
        let mut c = bd::en_memoria().unwrap();
        c.execute_batch(
            "INSERT INTO usuario(id,nombre) VALUES (1,'cajero');
             INSERT INTO ubicacion(id,nombre) VALUES (1,'Mostrador');
             INSERT INTO ubicacion(id,nombre,permite_venta) VALUES (2,'Bodega cerrada',0);
             INSERT INTO punto_venta(id,nombre) VALUES (1,'Caja 1');
             INSERT INTO config_fiscal(vigente_desde,modo_facturacion,creado_por) VALUES ('2026-01-01 00:00:00','SIN_FACTURA',1);",
        )
        .unwrap();
        let turno = caja::abrir_turno(&mut c, 1, 1, 10_000, T0).unwrap();
        let p = catalogo::crear_producto(
            &mut c,
            &catalogo::NuevoProducto {
                codigo_interno: "PARA500", nombre_comercial: "Paracetamol 500 mg", tipo: "MEDICAMENTO",
                categoria: "LIBRE", es_antimicrobiano: false, unidad_base: "tableta", precio_base_centavos: 150,
            },
            1, "2026-01-01 00:00:00",
        )
        .unwrap();
        let caja_x10 = catalogo::agregar_presentacion(&mut c, p.producto_id, "Caja x10", 10, 1_200, 1, "2026-01-01 00:00:00").unwrap();
        Mundo { c, turno, producto: p.producto_id, base: p.presentacion_base_id, caja_x10 }
    }

    fn entrada(m: &mut Mundo, lote: &str, venc: &str, ubicacion: i64, cant: i64, clave: &str) -> i64 {
        catalogo::registrar_entrada(
            &mut m.c,
            &catalogo::EntradaStock { producto_id: m.producto, numero_lote: lote, vencimiento: Some(venc), ubicacion_id: ubicacion,
                                      cantidad_base: cant, tipo: "COMPRA", clave_operacion: clave },
            1, T0,
        )
        .unwrap()
    }

    fn efectivo(monto: i64, entregado: i64) -> PagoVenta {
        PagoVenta { medio_pago_id: 1, monto_centavos: monto, entregado_centavos: entregado, referencia: None }
    }

    fn venta(turno: i64, clave: &str, lineas: Vec<(i64, i64)>, pagos: Vec<PagoVenta>) -> NuevaVenta {
        NuevaVenta {
            clave_operacion: clave.into(), punto_venta_id: 1, turno_id: turno, usuario_id: 1,
            lineas: lineas.into_iter().map(|(presentacion_id, cantidad)| LineaVenta { presentacion_id, cantidad }).collect(),
            pagos,
        }
    }

    fn saldo(m: &Mundo, lote: i64) -> i64 {
        m.c.query_row("SELECT coalesce(sum(cantidad),0) FROM existencia WHERE lote_id=?", [lote], |f| f.get(0)).unwrap()
    }

    #[test]
    fn vende_con_fefo_y_una_linea_usa_dos_lotes() {
        let mut m = mundo();
        let tarde = entrada(&mut m, "B", "2027-06-30", 1, 100, "e1");
        let pronto = entrada(&mut m, "A", "2027-01-31", 1, 20, "e2"); // vence antes aunque se registró después
        // 1 caja (10) + 15 tabletas = 25 base: 20 del lote A y 5 del B.
        let v = venta(m.turno, "v1", vec![(m.caja_x10, 1), (m.base, 15)], vec![efectivo(1_200 + 15 * 150, 5_000)]);
        let r = confirmar_venta(&mut m.c, &v, T1).unwrap();
        assert_eq!((r.numero, r.total_centavos, r.vuelto_centavos), (1, 3_450, 1_550));
        assert_eq!(saldo(&m, pronto), 0);
        assert_eq!(saldo(&m, tarde), 95);
        let tramos: i64 = m.c.query_row("SELECT count(*) FROM venta_detalle_lote", [], |f| f.get(0)).unwrap();
        assert_eq!(tramos, 3, "caja: 10 del lote A; tabletas: 10 del A y 5 del B");
    }

    #[test]
    fn la_venta_guarda_el_precio_usado_aunque_cambie_despues() {
        let mut m = mundo();
        entrada(&mut m, "A", "2027-01-31", 1, 100, "e1");
        confirmar_venta(&mut m.c, &venta(m.turno, "v1", vec![(m.base, 2)], vec![efectivo(300, 300)]), T1).unwrap();
        catalogo::cambiar_precio(&mut m.c, m.base, 200, 1, "2026-12-01 17:00:00").unwrap();
        let guardado: i64 = m.c.query_row("SELECT precio_unitario_centavos FROM venta_detalle", [], |f| f.get(0)).unwrap();
        assert_eq!(guardado, 150);
        // Una venta posterior usa el precio nuevo.
        let r = confirmar_venta(&mut m.c, &venta(m.turno, "v2", vec![(m.base, 1)], vec![efectivo(200, 200)]), "2026-12-01 18:00:00").unwrap();
        assert_eq!((r.numero, r.total_centavos), (2, 200));
    }

    #[test]
    fn stock_insuficiente_rechaza_todo_sin_dejar_rastro() {
        let mut m = mundo();
        let l = entrada(&mut m, "A", "2027-01-31", 1, 5, "e1");
        let v = venta(m.turno, "v1", vec![(m.base, 3), (m.base, 3)], vec![efectivo(900, 900)]);
        let e = confirmar_venta(&mut m.c, &v, T1).unwrap_err();
        assert!(matches!(e, ErrorApp::StockInsuficiente { faltan: 1, .. }), "{e:?}");
        assert_eq!(saldo(&m, l), 5);
        for tabla in ["venta", "venta_detalle", "venta_detalle_lote", "pago", "venta_sin_factura"] {
            let n: i64 = m.c.query_row(&format!("SELECT count(*) FROM {tabla}"), [], |f| f.get(0)).unwrap();
            assert_eq!(n, 0, "{tabla}");
        }
        let salidas: i64 = m.c.query_row("SELECT count(*) FROM movimiento_stock WHERE tipo='VENTA'", [], |f| f.get(0)).unwrap();
        assert_eq!(salidas, 0);
    }

    #[test]
    fn no_vende_lotes_vencidos_bloqueados_ni_en_ubicaciones_sin_venta() {
        let mut m = mundo();
        entrada(&mut m, "VIEJO", "2026-11-30", 1, 50, "e1"); // venció ayer (hora local)
        entrada(&mut m, "BODEGA", "2027-06-30", 2, 50, "e2"); // ubicación sin venta
        let cuarentena = entrada(&mut m, "CUAR", "2027-06-30", 1, 50, "e3");
        m.c.execute("UPDATE lote SET estado='CUARENTENA' WHERE id=?", [cuarentena]).unwrap();
        let e = confirmar_venta(&mut m.c, &venta(m.turno, "v1", vec![(m.base, 1)], vec![efectivo(150, 150)]), T1).unwrap_err();
        assert_eq!(e.codigo(), "STOCK_INSUFICIENTE");
        // El día del vencimiento todavía se vende (supuesto por confirmar con el regente).
        let mut m2 = mundo();
        entrada(&mut m2, "HOY", "2026-12-01", 1, 5, "e1");
        confirmar_venta(&mut m2.c, &venta(m2.turno, "v1", vec![(m2.base, 1)], vec![efectivo(150, 150)]), T1).unwrap();
    }

    #[test]
    fn un_reintento_con_la_misma_clave_no_duplica_la_venta() {
        let mut m = mundo();
        let l = entrada(&mut m, "A", "2027-01-31", 1, 100, "e1");
        let v = venta(m.turno, "v1", vec![(m.base, 4)], vec![efectivo(600, 1_000)]);
        let a = confirmar_venta(&mut m.c, &v, T1).unwrap();
        let b = confirmar_venta(&mut m.c, &v, "2026-12-01 16:05:00").unwrap();
        assert!(!a.repetida && b.repetida);
        assert_eq!((a.venta_id, a.numero, a.vuelto_centavos), (b.venta_id, b.numero, b.vuelto_centavos));
        assert_eq!(saldo(&m, l), 96);
    }

    #[test]
    fn los_pagos_deben_cubrir_el_total_y_los_digitales_exigen_referencia() {
        let mut m = mundo();
        entrada(&mut m, "A", "2027-01-31", 1, 100, "e1");
        let e = confirmar_venta(&mut m.c, &venta(m.turno, "v1", vec![(m.base, 2)], vec![efectivo(200, 200)]), T1).unwrap_err();
        assert_eq!(e.codigo(), "VALIDACION");
        let qr_sin_ref = PagoVenta { medio_pago_id: 3, monto_centavos: 300, entregado_centavos: 300, referencia: None };
        let e = confirmar_venta(&mut m.c, &venta(m.turno, "v2", vec![(m.base, 2)], vec![qr_sin_ref]), T1).unwrap_err();
        assert_eq!(e.codigo(), "REGLA_NEGOCIO");
        let qr = PagoVenta { medio_pago_id: 3, monto_centavos: 100, entregado_centavos: 100, referencia: Some("QR-123".into()) };
        confirmar_venta(&mut m.c, &venta(m.turno, "v3", vec![(m.base, 2)], vec![efectivo(200, 200), qr]), T1).unwrap();
    }

    #[test]
    fn rechaza_productos_con_receta_y_antimicrobianos_hasta_la_fase_4() {
        let mut m = mundo();
        let p = catalogo::crear_producto(
            &mut m.c,
            &catalogo::NuevoProducto { codigo_interno: "AMOX", nombre_comercial: "Amoxicilina", tipo: "MEDICAMENTO",
                categoria: "LIBRE", es_antimicrobiano: true, unidad_base: "capsula", precio_base_centavos: 100 },
            1, "2026-01-01 00:00:00",
        )
        .unwrap();
        let e = confirmar_venta(&mut m.c, &venta(m.turno, "v1", vec![(p.presentacion_base_id, 1)], vec![efectivo(100, 100)]), T1).unwrap_err();
        assert_eq!(e.codigo(), "NO_SOPORTADO");
    }

    #[test]
    fn exige_turno_abierto_y_configuracion_fiscal() {
        let mut m = mundo();
        entrada(&mut m, "A", "2027-01-31", 1, 10, "e1");
        let mut v = venta(m.turno, "v1", vec![(m.base, 1)], vec![efectivo(150, 150)]);
        v.turno_id = 999;
        assert!(confirmar_venta(&mut m.c, &v, T1).is_err());

        // Sin ninguna configuración fiscal vigente no se vende.
        let mut n = bd::en_memoria().unwrap();
        n.execute_batch("INSERT INTO usuario(id,nombre) VALUES (1,'x');").unwrap();
        let tx = n.transaction().unwrap();
        assert_eq!(config_fiscal_vigente(&tx, T1).unwrap_err().codigo(), "VALIDACION");
    }

    #[test]
    fn el_modo_fiscal_se_rechaza_hasta_la_fase_5() {
        let mut m = mundo();
        m.c.execute(
            "INSERT INTO config_fiscal(vigente_desde,modo_facturacion,nit,razon_social,codigo_ambiente,codigo_modalidad,codigo_sistema,referencia_token,referencia_certificado,creado_por)
             VALUES ('2026-06-01 00:00:00','FISCAL','1','X',2,1,'S','t','c',1)", [],
        ).unwrap();
        entrada(&mut m, "A", "2027-01-31", 1, 10, "e1");
        let e = confirmar_venta(&mut m.c, &venta(m.turno, "v1", vec![(m.base, 1)], vec![efectivo(150, 150)]), T1).unwrap_err();
        assert_eq!(e.codigo(), "NO_SOPORTADO");
    }

    #[test]
    fn el_numero_es_correlativo_por_punto_de_venta() {
        let mut m = mundo();
        entrada(&mut m, "A", "2027-01-31", 1, 100, "e1");
        let a = confirmar_venta(&mut m.c, &venta(m.turno, "v1", vec![(m.base, 1)], vec![efectivo(150, 150)]), T1).unwrap();
        let b = confirmar_venta(&mut m.c, &venta(m.turno, "v2", vec![(m.base, 1)], vec![efectivo(150, 150)]), T1).unwrap();
        assert_eq!((a.numero, b.numero), (1, 2));
    }
}
