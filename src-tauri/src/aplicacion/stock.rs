//! Existencias, alertas, ajustes, bajas y estado de los lotes (reglas L y S de `001_catalogo_lotes.md`).
//! El saldo solo cambia con movimientos (S1): aquí nunca se escribe `existencia`.

use super::catalogo::{self, EntradaStock};
use super::{escritura, requerir_texto};
use crate::error::{ErrorApp, Resultado};
use rusqlite::{named_params, params, Connection, OptionalExtension};
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumenProducto {
    pub producto_id: i64,
    pub codigo_interno: String,
    pub nombre: String,
    pub unidad_base: String,
    pub stock_minimo: i64,
    pub controlado: bool,
    /// Lo que realmente se puede vender hoy: disponible, no vencido y en una ubicación de venta.
    pub vendible: i64,
    /// Todo el saldo, incluido lo retenido o vencido.
    pub total: i64,
    pub proximo_vencimiento: Option<String>,
    pub bajo_minimo: bool,
    pub por_vencer: bool,
    pub vencido_con_saldo: bool,
}

/// Productos activos con sus alertas. `solo_alertas` deja únicamente los que tienen alguna.
/// Una alerta de mínimo solo existe si el producto tiene un mínimo configurado mayor que cero.
pub fn resumen(c: &Connection, ahora: &str, texto: &str, solo_alertas: bool) -> Resultado<Vec<ResumenProducto>> {
    let mut st = c.prepare(
        "WITH h AS (SELECT date(:ahora, '-4 hours') AS hoy)
         SELECT p.id, p.codigo_interno, p.nombre_comercial, p.unidad_base, p.stock_minimo, cc.requiere_libro,
                coalesce(sum(CASE WHEN l.estado = 'DISPONIBLE' AND u.permite_venta = 1
                                   AND (l.fecha_vencimiento IS NULL OR l.fecha_vencimiento >= h.hoy) THEN e.cantidad END), 0),
                coalesce(sum(e.cantidad), 0),
                min(CASE WHEN e.cantidad > 0 AND l.estado = 'DISPONIBLE' AND l.fecha_vencimiento >= h.hoy THEN l.fecha_vencimiento END),
                coalesce(max(CASE WHEN e.cantidad > 0 AND l.fecha_vencimiento < h.hoy THEN 1 END), 0),
                coalesce(max(CASE WHEN e.cantidad > 0 AND l.estado = 'DISPONIBLE' AND l.fecha_vencimiento >= h.hoy
                                   AND l.fecha_vencimiento <= date(h.hoy, '+' || p.dias_alerta_venc || ' days') THEN 1 END), 0)
         FROM h, producto p
         JOIN categoria_control cc ON cc.id = p.categoria_control_id
         LEFT JOIN lote l ON l.producto_id = p.id AND l.estado <> 'ANULADO'
         LEFT JOIN existencia e ON e.lote_id = l.id
         LEFT JOIN ubicacion u ON u.id = e.ubicacion_id
         WHERE p.activo = 1
           AND (:q = '' OR instr(lower(p.nombre_comercial), lower(:q)) > 0 OR instr(lower(p.codigo_interno), lower(:q)) > 0)
         GROUP BY p.id
         ORDER BY p.nombre_comercial COLLATE NOCASE",
    )?;
    let filas = st
        .query_map(named_params! { ":ahora": ahora, ":q": texto.trim() }, |f| {
            let (minimo, vendible): (i64, i64) = (f.get(4)?, f.get(6)?);
            Ok(ResumenProducto {
                producto_id: f.get(0)?,
                codigo_interno: f.get(1)?,
                nombre: f.get(2)?,
                unidad_base: f.get(3)?,
                stock_minimo: minimo,
                controlado: f.get::<_, i64>(5)? != 0,
                vendible,
                total: f.get(7)?,
                proximo_vencimiento: f.get(8)?,
                bajo_minimo: minimo > 0 && vendible <= minimo,
                vencido_con_saldo: f.get::<_, i64>(9)? != 0,
                por_vencer: f.get::<_, i64>(10)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(if solo_alertas { filas.into_iter().filter(|p| p.bajo_minimo || p.por_vencer || p.vencido_con_saldo).collect() } else { filas })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaLote {
    pub lote_id: i64,
    pub numero: String,
    pub vencimiento: Option<String>,
    pub estado: String,
    pub ubicacion_id: Option<i64>,
    pub ubicacion: Option<String>,
    pub cantidad: i64,
    pub vencido: bool,
    pub dias_para_vencer: Option<i64>,
}

/// Lotes de un producto (sin los anulados), los que vencen primero arriba.
pub fn lotes(c: &Connection, producto_id: i64, ahora: &str) -> Resultado<Vec<FilaLote>> {
    let mut st = c.prepare(
        "WITH h AS (SELECT date(:ahora, '-4 hours') AS hoy)
         SELECT l.id, l.numero, l.fecha_vencimiento, l.estado, e.ubicacion_id, u.nombre, coalesce(e.cantidad, 0),
                coalesce(l.fecha_vencimiento < h.hoy, 0),
                CAST(julianday(l.fecha_vencimiento) - julianday(h.hoy) AS INTEGER)
         FROM h, lote l
         LEFT JOIN existencia e ON e.lote_id = l.id
         LEFT JOIN ubicacion u ON u.id = e.ubicacion_id
         WHERE l.producto_id = :p AND l.estado <> 'ANULADO'
         ORDER BY l.fecha_vencimiento IS NULL, l.fecha_vencimiento, l.numero, u.nombre",
    )?;
    let filas = st
        .query_map(named_params! { ":ahora": ahora, ":p": producto_id }, |f| {
            Ok(FilaLote {
                lote_id: f.get(0)?,
                numero: f.get(1)?,
                vencimiento: f.get(2)?,
                estado: f.get(3)?,
                ubicacion_id: f.get(4)?,
                ubicacion: f.get(5)?,
                cantidad: f.get(6)?,
                vencido: f.get::<_, i64>(7)? != 0,
                dias_para_vencer: f.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaUbicacion {
    pub id: i64,
    pub nombre: String,
    pub permite_venta: bool,
}

pub fn ubicaciones(c: &Connection) -> Resultado<Vec<FilaUbicacion>> {
    let mut st = c.prepare("SELECT id, nombre, permite_venta FROM ubicacion WHERE activo = 1 ORDER BY nombre COLLATE NOCASE")?;
    let filas = st
        .query_map([], |f| Ok(FilaUbicacion { id: f.get(0)?, nombre: f.get(1)?, permite_venta: f.get::<_, i64>(2)? != 0 }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

/// ¿El producto lleva libro de control? Sus movimientos de stock requieren asiento en el libro (Fase 4).
pub(crate) fn exigir_no_controlado(c: &Connection, producto_id: i64) -> Resultado<()> {
    let libro: Option<i64> = c
        .query_row(
            "SELECT cc.requiere_libro FROM producto p JOIN categoria_control cc ON cc.id = p.categoria_control_id WHERE p.id = ?",
            [producto_id],
            |f| f.get(0),
        )
        .optional()?;
    match libro {
        None => Err(ErrorApp::NoEncontrado("Producto no encontrado".into())),
        Some(0) => Ok(()),
        Some(_) => Err(ErrorApp::NoSoportado("El stock de productos con libro de control se registra con los libros (Fase 4)".into())),
    }
}

/// Carga de saldo inicial de un producto ya creado. Las compras llegan en la Fase 3.
pub fn entrada_saldo_inicial(c: &mut Connection, e: &EntradaStock, usuario_id: i64, ahora: &str) -> Resultado<i64> {
    if e.tipo != "SALDO_INICIAL" {
        return Err(ErrorApp::Validacion("Solo se admite el saldo inicial; las compras se registran en el módulo de compras".into()));
    }
    exigir_no_controlado(c, e.producto_id)?;
    catalogo::registrar_entrada(c, e, usuario_id, ahora)
}

pub struct Ajuste<'a> {
    pub lote_id: i64,
    pub ubicacion_id: i64,
    /// `AJUSTE`, `BAJA_VENCIMIENTO` o `BAJA_DANO`.
    pub tipo: &'a str,
    /// En `AJUSTE`, con signo (positivo suma, negativo resta). En las bajas, la cantidad que sale, positiva.
    pub cantidad: i64,
    pub motivo: Option<&'a str>,
    pub clave_operacion: &'a str,
}

/// Ajuste o baja de un lote. Repetir la misma `clave_operacion` no vuelve a mover el stock.
pub fn ajustar(c: &mut Connection, a: &Ajuste, usuario_id: i64, ahora: &str) -> Resultado<()> {
    if !matches!(a.tipo, "AJUSTE" | "BAJA_VENCIMIENTO" | "BAJA_DANO") {
        return Err(ErrorApp::Validacion("Tipo de movimiento no permitido aquí".into()));
    }
    if a.cantidad == 0 {
        return Err(ErrorApp::Validacion("La cantidad no puede ser cero".into()));
    }
    let es_baja = a.tipo != "AJUSTE";
    if es_baja && a.cantidad < 0 {
        return Err(ErrorApp::Validacion("En una baja, indique la cantidad que sale como número positivo".into()));
    }
    let motivo = a.motivo.map(str::trim).filter(|m| !m.is_empty());
    if a.tipo != "BAJA_VENCIMIENTO" && motivo.is_none() {
        return Err(ErrorApp::Validacion("El motivo es obligatorio".into()));
    }
    requerir_texto(a.clave_operacion, "La clave de la operación")?;
    let delta = if es_baja { -a.cantidad } else { a.cantidad };

    let tx = escritura(c)?;
    let repetida: i64 = tx.query_row("SELECT count(*) FROM movimiento_stock WHERE clave_operacion = ?", [a.clave_operacion], |f| f.get(0))?;
    if repetida > 0 {
        return Ok(());
    }
    let (producto_id, estado, vencimiento): (i64, String, Option<String>) = tx
        .query_row("SELECT producto_id, estado, fecha_vencimiento FROM lote WHERE id = ?", [a.lote_id], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Lote no encontrado".into()))?;
    exigir_no_controlado(&tx, producto_id)?;
    if estado == "ANULADO" {
        return Err(ErrorApp::Validacion("Un lote anulado no admite movimientos".into()));
    }
    if a.tipo == "BAJA_VENCIMIENTO" {
        let vencido: i64 = tx.query_row("SELECT coalesce(? < date(?, '-4 hours'), 0)", params![vencimiento, ahora], |f| f.get(0))?;
        if vencido == 0 {
            return Err(ErrorApp::Validacion("El lote aún no está vencido; use baja por daño o un ajuste con su motivo".into()));
        }
    }
    let saldo: i64 = tx
        .query_row("SELECT cantidad FROM existencia WHERE lote_id = ? AND ubicacion_id = ?", params![a.lote_id, a.ubicacion_id], |f| f.get(0))
        .optional()?
        .unwrap_or(0);
    if saldo + delta < 0 {
        return Err(ErrorApp::Validacion(format!("No hay stock suficiente en ese lote: el saldo es {saldo}")));
    }
    tx.execute(
        "INSERT INTO movimiento_stock(lote_id, ubicacion_id, tipo, cantidad, motivo, clave_operacion, usuario_id, fecha_hora)
         VALUES (?,?,?,?,?,?,?,?)",
        params![a.lote_id, a.ubicacion_id, a.tipo, delta, motivo, a.clave_operacion, usuario_id, ahora],
    )?;
    tx.commit()?;
    Ok(())
}

/// Transiciones de estado que controla la aplicación (el diagrama de estados de 001).
fn transicion_valida(de: &str, a: &str) -> bool {
    matches!(
        (de, a),
        ("DISPONIBLE", "CUARENTENA") | ("DISPONIBLE", "RETIRADO") | ("CUARENTENA", "DISPONIBLE") | ("CUARENTENA", "RETIRADO") | ("RETIRADO", "CUARENTENA")
    ) || (a == "ANULADO" && de != "ANULADO")
}

/// Cambia el estado de un lote y deja el historial con su motivo. Sacar un lote de RETIRADO
/// exige el permiso especial `stock.reactivar_retirado` (`puede_reactivar`).
pub fn cambiar_estado_lote(c: &mut Connection, lote_id: i64, nuevo: &str, motivo: &str, puede_reactivar: bool, usuario_id: i64, ahora: &str) -> Resultado<()> {
    requerir_texto(motivo, "El motivo")?;
    let tx = escritura(c)?;
    let actual: String = tx
        .query_row("SELECT estado FROM lote WHERE id = ?", [lote_id], |f| f.get(0))
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Lote no encontrado".into()))?;
    if !transicion_valida(&actual, nuevo) {
        return Err(ErrorApp::Validacion(format!("No se puede pasar un lote de {actual} a {nuevo}")));
    }
    if actual == "RETIRADO" && !puede_reactivar {
        return Err(ErrorApp::SinPermiso { permiso: "stock.reactivar_retirado".into() });
    }
    tx.execute("UPDATE lote SET estado = ? WHERE id = ?", params![nuevo, lote_id])?;
    tx.execute(
        "INSERT INTO lote_estado_historial(lote_id, estado_anterior, estado_nuevo, motivo, usuario_id, fecha_hora) VALUES (?,?,?,?,?,?)",
        params![lote_id, actual, nuevo, motivo.trim(), usuario_id, ahora],
    )?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::catalogo::{alta_producto, AltaProducto, NuevoProducto};
    use crate::aplicacion::inicio;

    const HOY: &str = "2026-12-02 12:00:00";

    fn base() -> Connection {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        c
    }

    /// Crea un producto con un lote inicial; devuelve (producto, lote).
    fn producto(c: &mut Connection, codigo: &str, categoria: &str, lote: &str, venc: &str, cantidad: i64) -> (i64, i64) {
        let p = alta_producto(
            c,
            &AltaProducto {
                producto: NuevoProducto { codigo_interno: codigo, nombre_comercial: codigo, tipo: "OTRO", categoria, es_antimicrobiano: false, unidad_base: "u", precio_base_centavos: 100 },
                codigo_barras: None,
                entrada: Some(EntradaStock { producto_id: 0, numero_lote: lote, vencimiento: Some(venc), ubicacion_id: 1, cantidad_base: cantidad, tipo: "SALDO_INICIAL", clave_operacion: &format!("ini-{codigo}") }),
            },
            1,
            HOY,
        )
        .unwrap();
        let lote: i64 = c.query_row("SELECT id FROM lote WHERE producto_id = ?", [p.producto_id], |f| f.get(0)).unwrap();
        (p.producto_id, lote)
    }

    fn saldo(c: &Connection, lote: i64) -> i64 {
        c.query_row("SELECT coalesce(sum(cantidad),0) FROM existencia WHERE lote_id = ?", [lote], |f| f.get(0)).unwrap()
    }

    fn ajuste<'a>(lote: i64, tipo: &'a str, cantidad: i64, motivo: Option<&'a str>, clave: &'a str) -> Ajuste<'a> {
        Ajuste { lote_id: lote, ubicacion_id: 1, tipo, cantidad, motivo, clave_operacion: clave }
    }

    #[test]
    fn el_resumen_distingue_vendible_vencido_y_por_vencer() {
        let mut c = base();
        producto(&mut c, "SANO", "LIBRE", "A", "2027-12-31", 50);
        producto(&mut c, "PRONTO", "LIBRE", "B", "2027-01-15", 10); // dentro de 90 días de 2026-12-02
        producto(&mut c, "VENCIDO", "LIBRE", "C", "2026-11-30", 7);
        let r = resumen(&c, HOY, "", false).unwrap();
        let g = |n: &str| r.iter().find(|p| p.codigo_interno == n).unwrap();
        assert_eq!((g("SANO").vendible, g("SANO").por_vencer, g("SANO").vencido_con_saldo), (50, false, false));
        assert_eq!((g("PRONTO").vendible, g("PRONTO").por_vencer), (10, true));
        // Vencido: hay saldo, pero no es vendible.
        assert_eq!((g("VENCIDO").vendible, g("VENCIDO").total, g("VENCIDO").vencido_con_saldo), (0, 7, true));
        assert_eq!(resumen(&c, HOY, "", true).unwrap().len(), 2);
        assert_eq!(resumen(&c, HOY, "prON", false).unwrap().len(), 1);
    }

    #[test]
    fn el_vencimiento_se_mide_con_la_fecha_de_bolivia() {
        let mut c = base();
        producto(&mut c, "HOYVENCE", "LIBRE", "A", "2026-12-02", 5);
        // 2026-12-03 02:00 UTC todavía es 2 de diciembre en Bolivia: se puede vender hasta su fecha inclusive.
        assert_eq!(resumen(&c, "2026-12-03 02:00:00", "", false).unwrap()[0].vendible, 5);
        assert_eq!(resumen(&c, "2026-12-03 05:00:00", "", false).unwrap()[0].vendible, 0);
    }

    #[test]
    fn el_minimo_solo_alerta_si_esta_configurado() {
        let mut c = base();
        let (p, _) = producto(&mut c, "MIN", "LIBRE", "A", "2027-12-31", 3);
        assert!(!resumen(&c, HOY, "", false).unwrap()[0].bajo_minimo);
        c.execute("UPDATE producto SET stock_minimo = 5 WHERE id = ?", [p]).unwrap();
        assert!(resumen(&c, HOY, "", false).unwrap()[0].bajo_minimo);
        c.execute("UPDATE producto SET stock_minimo = 2 WHERE id = ?", [p]).unwrap();
        assert!(!resumen(&c, HOY, "", false).unwrap()[0].bajo_minimo);
    }

    #[test]
    fn lo_en_cuarentena_no_es_vendible() {
        let mut c = base();
        let (_, l) = producto(&mut c, "CUA", "LIBRE", "A", "2027-12-31", 20);
        cambiar_estado_lote(&mut c, l, "CUARENTENA", "Revisión de calidad", false, 1, HOY).unwrap();
        let r = &resumen(&c, HOY, "", false).unwrap()[0];
        assert_eq!((r.vendible, r.total), (0, 20));
        let fila = &lotes(&c, r.producto_id, HOY).unwrap()[0];
        assert_eq!((fila.estado.as_str(), fila.cantidad, fila.dias_para_vencer), ("CUARENTENA", 20, Some(394)));
    }

    #[test]
    fn ajuste_y_bajas_mueven_el_saldo_y_exigen_lo_que_corresponde() {
        let mut c = base();
        let (_, l) = producto(&mut c, "AJ", "LIBRE", "A", "2027-12-31", 10);
        ajustar(&mut c, &ajuste(l, "AJUSTE", -3, Some("Conteo físico"), "k1"), 1, HOY).unwrap();
        assert_eq!(saldo(&c, l), 7);
        ajustar(&mut c, &ajuste(l, "AJUSTE", 2, Some("Conteo físico"), "k2"), 1, HOY).unwrap();
        assert_eq!(saldo(&c, l), 9);
        ajustar(&mut c, &ajuste(l, "BAJA_DANO", 4, Some("Se mojó la caja"), "k3"), 1, HOY).unwrap();
        assert_eq!(saldo(&c, l), 5);
        // Sin motivo, cero, baja negativa y saldo insuficiente se rechazan sin mover nada.
        assert!(ajustar(&mut c, &ajuste(l, "AJUSTE", 1, None, "k4"), 1, HOY).is_err());
        assert!(ajustar(&mut c, &ajuste(l, "AJUSTE", 0, Some("x"), "k5"), 1, HOY).is_err());
        assert!(ajustar(&mut c, &ajuste(l, "BAJA_DANO", -1, Some("x"), "k6"), 1, HOY).is_err());
        let e = ajustar(&mut c, &ajuste(l, "BAJA_DANO", 6, Some("x"), "k7"), 1, HOY).unwrap_err();
        assert!(e.to_string().contains("saldo es 5") || format!("{e:?}").contains("saldo es 5"));
        assert_eq!(saldo(&c, l), 5);
    }

    #[test]
    fn repetir_la_clave_no_vuelve_a_mover_el_stock() {
        let mut c = base();
        let (_, l) = producto(&mut c, "IDEM", "LIBRE", "A", "2027-12-31", 10);
        for _ in 0..3 {
            ajustar(&mut c, &ajuste(l, "BAJA_DANO", 2, Some("Roto"), "misma"), 1, HOY).unwrap();
        }
        assert_eq!(saldo(&c, l), 8);
    }

    #[test]
    fn la_baja_por_vencimiento_solo_vale_para_lotes_vencidos() {
        let mut c = base();
        let (_, vivo) = producto(&mut c, "VIVO", "LIBRE", "A", "2027-12-31", 10);
        let (_, muerto) = producto(&mut c, "MUERTO", "LIBRE", "B", "2026-11-01", 10);
        assert!(ajustar(&mut c, &ajuste(vivo, "BAJA_VENCIMIENTO", 1, None, "v1"), 1, HOY).is_err());
        ajustar(&mut c, &ajuste(muerto, "BAJA_VENCIMIENTO", 10, None, "v2"), 1, HOY).unwrap();
        assert_eq!(saldo(&c, muerto), 0);
        assert!(!resumen(&c, HOY, "MUERTO", false).unwrap()[0].vencido_con_saldo);
    }

    #[test]
    fn los_productos_con_libro_de_control_no_se_mueven_aqui() {
        let mut c = base();
        let (p, l) = producto(&mut c, "PSI", "PSICOTROPICO", "A", "2027-12-31", 10);
        assert!(matches!(ajustar(&mut c, &ajuste(l, "AJUSTE", -1, Some("x"), "c1"), 1, HOY), Err(ErrorApp::NoSoportado(_))));
        let e = EntradaStock { producto_id: p, numero_lote: "B", vencimiento: Some("2027-12-31"), ubicacion_id: 1, cantidad_base: 5, tipo: "SALDO_INICIAL", clave_operacion: "c2" };
        assert!(matches!(entrada_saldo_inicial(&mut c, &e, 1, HOY), Err(ErrorApp::NoSoportado(_))));
        assert_eq!(saldo(&c, l), 10);
    }

    #[test]
    fn la_entrada_manual_solo_acepta_saldo_inicial() {
        let mut c = base();
        let (p, _) = producto(&mut c, "ENT", "LIBRE", "A", "2027-12-31", 10);
        let mut e = EntradaStock { producto_id: p, numero_lote: "B", vencimiento: Some("2027-12-31"), ubicacion_id: 1, cantidad_base: 5, tipo: "COMPRA", clave_operacion: "e1" };
        assert!(entrada_saldo_inicial(&mut c, &e, 1, HOY).is_err());
        e.tipo = "SALDO_INICIAL";
        entrada_saldo_inicial(&mut c, &e, 1, HOY).unwrap();
        assert_eq!(resumen(&c, HOY, "", false).unwrap()[0].total, 15);
    }

    #[test]
    fn estados_de_lote_siguen_el_diagrama() {
        let mut c = base();
        let (_, l) = producto(&mut c, "EST", "LIBRE", "A", "2027-12-31", 10);
        assert!(cambiar_estado_lote(&mut c, l, "CUARENTENA", "  ", false, 1, HOY).is_err()); // sin motivo
        assert!(cambiar_estado_lote(&mut c, l, "DISPONIBLE", "x", false, 1, HOY).is_err()); // ya lo está
        cambiar_estado_lote(&mut c, l, "RETIRADO", "Retiro del fabricante", false, 1, HOY).unwrap();
        // Sacarlo de RETIRADO exige el permiso especial.
        assert!(matches!(cambiar_estado_lote(&mut c, l, "CUARENTENA", "x", false, 1, HOY), Err(ErrorApp::SinPermiso { .. })));
        assert!(cambiar_estado_lote(&mut c, l, "DISPONIBLE", "x", true, 1, HOY).is_err()); // RETIRADO no vuelve directo
        cambiar_estado_lote(&mut c, l, "CUARENTENA", "Aclarado con el laboratorio", true, 1, HOY).unwrap();
        let n: i64 = c.query_row("SELECT count(*) FROM lote_estado_historial WHERE lote_id = ?", [l], |f| f.get(0)).unwrap();
        assert_eq!(n, 2);
    }

    #[test]
    fn anular_un_lote_exige_saldo_cero_y_no_tiene_vuelta() {
        let mut c = base();
        let (p, l) = producto(&mut c, "ANU", "LIBRE", "A", "2027-12-31", 4);
        assert!(cambiar_estado_lote(&mut c, l, "ANULADO", "Error de registro", false, 1, HOY).is_err()); // con saldo
        ajustar(&mut c, &ajuste(l, "AJUSTE", -4, Some("Lote mal registrado"), "z1"), 1, HOY).unwrap();
        cambiar_estado_lote(&mut c, l, "ANULADO", "Error de registro", false, 1, HOY).unwrap();
        assert!(lotes(&c, p, HOY).unwrap().is_empty());
        assert!(cambiar_estado_lote(&mut c, l, "DISPONIBLE", "x", true, 1, HOY).is_err());
    }
}
