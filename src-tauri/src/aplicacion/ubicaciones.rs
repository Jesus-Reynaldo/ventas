//! Ubicaciones (mostrador, bodega, vitrina...) y traslados de un lote entre ellas. Un traslado son dos
//! movimientos `TRASLADO` que suman cero: sale de una ubicación y entra en la otra (S1, el saldo solo
//! cambia con movimientos).
//!
//! Dos ubicaciones son del sistema: el Mostrador (`UBICACION_MOSTRADOR`, destino de las entradas desde
//! Productos) no se desactiva ni deja de vender, y Devoluciones se busca por nombre y se vacía solo con
//! la revisión de devoluciones (reingreso o baja), así que no se edita ni recibe o entrega traslados.
//!
//! El tipo (de `004`) separa lo general de la cuarentena y la destrucción, que nunca venden. Solo cambia
//! si la ubicación está vacía, para no sacar de cuarentena lo que espera una decisión.

use super::auditoria::{self, Evento};
use super::devoluciones::UBICACION_DEVOLUCIONES;
use super::inicio::UBICACION_MOSTRADOR;
use super::stock::exigir_no_controlado;
use super::{escritura, requerir_texto};
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::json;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaUbicacionAdmin {
    pub id: i64,
    pub nombre: String,
    pub permite_venta: bool,
    /// `GENERAL`, `CUARENTENA` o `DESTRUCCION`.
    pub tipo: String,
    pub activo: bool,
    /// Mostrador o Devoluciones: tienen restricciones (ver el comentario del módulo).
    pub sistema: bool,
    /// Unidades base en la ubicación, de lotes no anulados.
    pub unidades: i64,
    pub lotes: i64,
}

pub fn listar(c: &Connection) -> Resultado<Vec<FilaUbicacionAdmin>> {
    let mut st = c.prepare(
        "SELECT u.id, u.nombre, u.permite_venta, u.tipo, u.activo, (u.id = ?1 OR u.nombre = ?2),
                coalesce(sum(e.cantidad), 0), count(CASE WHEN e.cantidad > 0 THEN 1 END)
         FROM ubicacion u
         LEFT JOIN existencia e ON e.ubicacion_id = u.id AND e.lote_id IN (SELECT id FROM lote WHERE estado <> 'ANULADO')
         GROUP BY u.id ORDER BY u.activo DESC, u.nombre COLLATE NOCASE",
    )?;
    let filas = st
        .query_map(params![UBICACION_MOSTRADOR, UBICACION_DEVOLUCIONES], |f| {
            Ok(FilaUbicacionAdmin {
                id: f.get(0)?,
                nombre: f.get(1)?,
                permite_venta: f.get::<_, i64>(2)? != 0,
                tipo: f.get(3)?,
                activo: f.get::<_, i64>(4)? != 0,
                sistema: f.get::<_, i64>(5)? != 0,
                unidades: f.get(6)?,
                lotes: f.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

/// Igual que en laboratorios: `NOCASE` no iguala tildes en mayúscula, así que se compara en Rust.
fn nombre_libre(c: &Connection, nombre: &str, excepto: Option<i64>) -> Resultado<()> {
    let buscado = nombre.trim().to_lowercase();
    if buscado == UBICACION_DEVOLUCIONES.to_lowercase() {
        return Err(ErrorApp::Validacion(format!("«{UBICACION_DEVOLUCIONES}» está reservado para las devoluciones de clientes")));
    }
    let mut st = c.prepare("SELECT nombre FROM ubicacion WHERE id IS NOT ?")?;
    let nombres = st.query_map([excepto], |f| f.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    if nombres.iter().any(|n| n.to_lowercase() == buscado) {
        return Err(ErrorApp::Validacion("Ya existe una ubicación con ese nombre".into()));
    }
    Ok(())
}

struct Ubicacion {
    nombre: String,
    permite_venta: bool,
    activo: bool,
    tipo: String,
}

fn leer(c: &Connection, id: i64) -> Resultado<Ubicacion> {
    c.query_row("SELECT nombre, permite_venta, activo, tipo FROM ubicacion WHERE id = ?", [id], |f| {
        Ok(Ubicacion { nombre: f.get(0)?, permite_venta: f.get::<_, i64>(1)? != 0, activo: f.get::<_, i64>(2)? != 0, tipo: f.get(3)? })
    })
    .optional()?
    .ok_or_else(|| ErrorApp::NoEncontrado("Ubicación no encontrada".into()))
}

fn es_devoluciones(nombre: &str) -> bool {
    nombre == UBICACION_DEVOLUCIONES
}

fn validar_tipo(tipo: &str, permite_venta: bool) -> Resultado<()> {
    match tipo {
        "GENERAL" => Ok(()),
        "CUARENTENA" | "DESTRUCCION" if permite_venta => Err(ErrorApp::Validacion("La cuarentena y la destrucción nunca permiten la venta".into())),
        "CUARENTENA" | "DESTRUCCION" => Ok(()),
        _ => Err(ErrorApp::Validacion("Tipo de ubicación no válido".into())),
    }
}

fn saldo_en(c: &Connection, id: i64) -> Resultado<i64> {
    Ok(c.query_row(
        "SELECT coalesce(sum(e.cantidad), 0) FROM existencia e JOIN lote l ON l.id = e.lote_id WHERE e.ubicacion_id = ? AND l.estado <> 'ANULADO'",
        [id],
        |f| f.get(0),
    )?)
}

pub fn crear(c: &mut Connection, nombre: &str, tipo: &str, permite_venta: bool, usuario_id: i64, ahora: &str) -> Resultado<i64> {
    requerir_texto(nombre, "El nombre de la ubicación")?;
    validar_tipo(tipo, permite_venta)?;
    let tx = escritura(c)?;
    nombre_libre(&tx, nombre, None)?;
    tx.execute("INSERT INTO ubicacion(nombre, tipo, permite_venta) VALUES (?, ?, ?)", params![nombre.trim(), tipo, permite_venta as i64])?;
    let id = tx.last_insert_rowid();
    auditoria::registrar(
        &tx,
        &Evento::nuevo(Some(usuario_id), "UBICACION_CREADA").entidad("ubicacion", id).detalle(json!({ "nombre": nombre.trim(), "tipo": tipo, "permiteVenta": permite_venta })),
        ahora,
    )?;
    tx.commit()?;
    Ok(id)
}

pub fn editar(c: &mut Connection, id: i64, nombre: &str, tipo: &str, permite_venta: bool, usuario_id: i64, ahora: &str) -> Resultado<()> {
    requerir_texto(nombre, "El nombre de la ubicación")?;
    validar_tipo(tipo, permite_venta)?;
    let tx = escritura(c)?;
    let antes = leer(&tx, id)?;
    if es_devoluciones(&antes.nombre) {
        return Err(ErrorApp::Validacion("La ubicación de devoluciones no se edita".into()));
    }
    if id == UBICACION_MOSTRADOR && (!permite_venta || tipo != "GENERAL") {
        return Err(ErrorApp::Validacion("El mostrador es donde se vende: no puede dejar de permitir la venta".into()));
    }
    if (antes.nombre.as_str(), antes.permite_venta, antes.tipo.as_str()) == (nombre.trim(), permite_venta, tipo) {
        return Ok(());
    }
    if antes.tipo != tipo && saldo_en(&tx, id)? > 0 {
        return Err(ErrorApp::Validacion("La ubicación tiene stock: vacíela antes de cambiar su tipo".into()));
    }
    nombre_libre(&tx, nombre, Some(id))?;
    tx.execute("UPDATE ubicacion SET nombre = ?, tipo = ?, permite_venta = ? WHERE id = ?", params![nombre.trim(), tipo, permite_venta as i64, id])?;
    auditoria::registrar(
        &tx,
        &Evento::nuevo(Some(usuario_id), "UBICACION_EDITADA").entidad("ubicacion", id).detalle(json!({
            "nombre": { "antes": antes.nombre, "despues": nombre.trim() },
            "tipo": { "antes": antes.tipo, "despues": tipo },
            "permiteVenta": { "antes": antes.permite_venta, "despues": permite_venta },
        })),
        ahora,
    )?;
    tx.commit()?;
    Ok(())
}

/// Una ubicación con saldo no se desactiva: su stock dejaría de verse para la venta sin un movimiento.
pub fn cambiar_activo(c: &mut Connection, id: i64, activo: bool, usuario_id: i64, ahora: &str) -> Resultado<()> {
    let tx = escritura(c)?;
    let u = leer(&tx, id)?;
    if u.activo == activo {
        return Ok(());
    }
    if !activo {
        if id == UBICACION_MOSTRADOR || es_devoluciones(&u.nombre) {
            return Err(ErrorApp::Validacion(format!("«{}» es una ubicación del sistema y no se desactiva", u.nombre)));
        }
        let saldo = saldo_en(&tx, id)?;
        if saldo > 0 {
            return Err(ErrorApp::Validacion(format!("La ubicación tiene {saldo} unidades: trasládelas antes de desactivarla")));
        }
    }
    tx.execute("UPDATE ubicacion SET activo = ? WHERE id = ?", params![activo as i64, id])?;
    let accion = if activo { "UBICACION_ACTIVADA" } else { "UBICACION_DESACTIVADA" };
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), accion).entidad("ubicacion", id), ahora)?;
    tx.commit()?;
    Ok(())
}

pub struct Traslado<'a> {
    pub lote_id: i64,
    pub desde_ubicacion_id: i64,
    pub hacia_ubicacion_id: i64,
    pub cantidad: i64,
    pub motivo: Option<&'a str>,
    pub clave_operacion: &'a str,
}

/// Mueve parte del saldo de un lote a otra ubicación. Repetir la misma `clave_operacion` no vuelve a moverlo.
/// No cambia el estado del lote: un lote vencido o en cuarentena sigue sin venderse aunque llegue al mostrador.
pub fn trasladar(c: &mut Connection, t: &Traslado, usuario_id: i64, ahora: &str) -> Resultado<()> {
    if t.cantidad < 1 {
        return Err(ErrorApp::Validacion("La cantidad debe ser 1 o más".into()));
    }
    if t.desde_ubicacion_id == t.hacia_ubicacion_id {
        return Err(ErrorApp::Validacion("El origen y el destino son la misma ubicación".into()));
    }
    requerir_texto(t.clave_operacion, "La clave de la operación")?;
    let tx = escritura(c)?;
    let clave_salida = format!("{}:sale", t.clave_operacion);
    let repetida: i64 = tx.query_row("SELECT count(*) FROM movimiento_stock WHERE clave_operacion = ?", [&clave_salida], |f| f.get(0))?;
    if repetida > 0 {
        return Ok(());
    }
    let (producto_id, estado): (i64, String) = tx
        .query_row("SELECT producto_id, estado FROM lote WHERE id = ?", [t.lote_id], |f| Ok((f.get(0)?, f.get(1)?)))
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Lote no encontrado".into()))?;
    exigir_no_controlado(&tx, producto_id)?;
    if estado == "ANULADO" {
        return Err(ErrorApp::Validacion("Un lote anulado no admite movimientos".into()));
    }
    let desde = leer(&tx, t.desde_ubicacion_id)?;
    let hacia = leer(&tx, t.hacia_ubicacion_id)?;
    if es_devoluciones(&desde.nombre) || es_devoluciones(&hacia.nombre) {
        return Err(ErrorApp::Validacion("Lo que está en Devoluciones se mueve desde la revisión de devoluciones".into()));
    }
    if !hacia.activo {
        return Err(ErrorApp::Validacion(format!("La ubicación «{}» está inactiva", hacia.nombre)));
    }
    let saldo: i64 = tx
        .query_row("SELECT cantidad FROM existencia WHERE lote_id = ? AND ubicacion_id = ?", params![t.lote_id, t.desde_ubicacion_id], |f| f.get(0))
        .optional()?
        .unwrap_or(0);
    if t.cantidad > saldo {
        return Err(ErrorApp::Validacion(format!("En «{}» solo hay {saldo} de ese lote", desde.nombre)));
    }
    let motivo = t.motivo.map(str::trim).filter(|m| !m.is_empty());
    for (ubicacion, delta, clave) in [
        (t.desde_ubicacion_id, -t.cantidad, clave_salida),
        (t.hacia_ubicacion_id, t.cantidad, format!("{}:entra", t.clave_operacion)),
    ] {
        tx.execute(
            "INSERT INTO movimiento_stock(lote_id, ubicacion_id, tipo, cantidad, motivo, referencia_tipo, clave_operacion, usuario_id, fecha_hora)
             VALUES (?,?,'TRASLADO',?,?,'TRASLADO',?,?,?)",
            params![t.lote_id, ubicacion, delta, motivo, clave, usuario_id, ahora],
        )?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::catalogo::{alta_producto, AltaProducto, EntradaStock, NuevoProducto};
    use crate::aplicacion::inicio;

    const HOY: &str = "2026-12-02 12:00:00";

    fn base() -> Connection {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        c
    }

    /// Producto con 10 unidades en el mostrador; devuelve el lote.
    fn lote(c: &mut Connection, codigo: &str, categoria: &str) -> i64 {
        let p = alta_producto(
            c,
            &AltaProducto {
                producto: NuevoProducto { codigo_interno: codigo, nombre_comercial: codigo, tipo: "OTRO", categoria, es_antimicrobiano: false, unidad_base: "u", precio_base_centavos: 100 },
                codigo_barras: None,
                entrada: Some(EntradaStock { producto_id: 0, numero_lote: "L1", vencimiento: Some("2027-12-31"), ubicacion_id: 1, cantidad_base: 10, tipo: "SALDO_INICIAL", clave_operacion: &format!("ini-{codigo}") }),
            },
            1,
            HOY,
        )
        .unwrap();
        c.query_row("SELECT id FROM lote WHERE producto_id = ?", [p.producto_id], |f| f.get(0)).unwrap()
    }

    fn saldo(c: &Connection, lote: i64, ubicacion: i64) -> i64 {
        c.query_row("SELECT coalesce(sum(cantidad),0) FROM existencia WHERE lote_id = ? AND ubicacion_id = ?", [lote, ubicacion], |f| f.get(0)).unwrap()
    }

    fn traslado(lote_id: i64, desde: i64, hacia: i64, cantidad: i64, clave: &str) -> Traslado<'_> {
        Traslado { lote_id, desde_ubicacion_id: desde, hacia_ubicacion_id: hacia, cantidad, motivo: None, clave_operacion: clave }
    }

    #[test]
    fn traslada_con_dos_movimientos_y_es_idempotente() {
        let mut c = base();
        let l = lote(&mut c, "A", "LIBRE");
        let bodega = crear(&mut c, "Bodega", "GENERAL", false, 1, HOY).unwrap();
        trasladar(&mut c, &traslado(l, 1, bodega, 4, "t1"), 1, HOY).unwrap();
        trasladar(&mut c, &traslado(l, 1, bodega, 4, "t1"), 1, HOY).unwrap(); // reintento
        assert_eq!((saldo(&c, l, 1), saldo(&c, l, bodega)), (6, 4));
        let suma: i64 = c.query_row("SELECT sum(cantidad) FROM movimiento_stock WHERE tipo = 'TRASLADO'", [], |f| f.get(0)).unwrap();
        assert_eq!(suma, 0);
        // Lo que está en una ubicación sin venta no cuenta para vender.
        let vendible: i64 = c.query_row(
            "SELECT sum(e.cantidad) FROM existencia e JOIN ubicacion u ON u.id = e.ubicacion_id WHERE e.lote_id = ? AND u.permite_venta = 1",
            [l],
            |f| f.get(0),
        ).unwrap();
        assert_eq!(vendible, 6);
        let fila = listar(&c).unwrap().into_iter().find(|u| u.id == bodega).unwrap();
        assert_eq!((fila.unidades, fila.lotes, fila.sistema, fila.tipo.as_str()), (4, 1, false, "GENERAL"));
    }

    #[test]
    fn rechaza_traslados_imposibles() {
        let mut c = base();
        let l = lote(&mut c, "A", "LIBRE");
        let bodega = crear(&mut c, "Bodega", "GENERAL", false, 1, HOY).unwrap();
        assert!(trasladar(&mut c, &traslado(l, 1, bodega, 11, "a"), 1, HOY).is_err()); // más que el saldo
        assert!(trasladar(&mut c, &traslado(l, 1, 1, 1, "b"), 1, HOY).is_err());
        assert!(trasladar(&mut c, &traslado(l, 1, bodega, 0, "c"), 1, HOY).is_err());
        c.execute("INSERT INTO ubicacion(nombre, permite_venta) VALUES ('Devoluciones', 0)", []).unwrap();
        let dev: i64 = c.last_insert_rowid();
        assert!(trasladar(&mut c, &traslado(l, 1, dev, 1, "d"), 1, HOY).is_err());
        let vitrina = crear(&mut c, "Vitrina", "GENERAL", true, 1, HOY).unwrap();
        cambiar_activo(&mut c, vitrina, false, 1, HOY).unwrap();
        assert!(trasladar(&mut c, &traslado(l, 1, vitrina, 1, "e"), 1, HOY).is_err());
        let ctrl = lote(&mut c, "C", "PSICOTROPICO");
        assert_eq!(trasladar(&mut c, &traslado(ctrl, 1, bodega, 1, "f"), 1, HOY).unwrap_err().codigo(), "NO_SOPORTADO");
        let n: i64 = c.query_row("SELECT count(*) FROM movimiento_stock WHERE tipo = 'TRASLADO'", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn administra_ubicaciones_y_protege_las_del_sistema() {
        let mut c = base();
        let l = lote(&mut c, "A", "LIBRE");
        let bodega = crear(&mut c, "Bodega", "GENERAL", false, 1, HOY).unwrap();
        assert!(crear(&mut c, "BODEGA", "GENERAL", true, 1, HOY).is_err());
        assert!(crear(&mut c, "devoluciones", "GENERAL", false, 1, HOY).is_err()); // nombre reservado
        assert!(crear(&mut c, "Otra", "BODEGA", false, 1, HOY).is_err());
        assert!(crear(&mut c, "Otra", "CUARENTENA", true, 1, HOY).is_err()); // la cuarentena nunca vende
        editar(&mut c, bodega, "Bodega trasera", "GENERAL", true, 1, HOY).unwrap();
        assert!(editar(&mut c, bodega, "Mostrador", "GENERAL", true, 1, HOY).is_err());
        // El mostrador se puede renombrar pero no deja de vender ni se desactiva.
        editar(&mut c, 1, "Mostrador principal", "GENERAL", true, 1, HOY).unwrap();
        assert!(editar(&mut c, 1, "Mostrador principal", "GENERAL", false, 1, HOY).is_err());
        assert!(cambiar_activo(&mut c, 1, false, 1, HOY).is_err());
        // Con saldo no se desactiva ni cambia de tipo; vacía, sí.
        trasladar(&mut c, &traslado(l, 1, bodega, 3, "t"), 1, HOY).unwrap();
        assert!(cambiar_activo(&mut c, bodega, false, 1, HOY).is_err());
        assert!(editar(&mut c, bodega, "Bodega trasera", "CUARENTENA", false, 1, HOY).is_err());
        trasladar(&mut c, &Traslado { motivo: Some("Vuelve al mostrador"), ..traslado(l, bodega, 1, 3, "t2") }, 1, HOY).unwrap();
        editar(&mut c, bodega, "Cuarentena", "CUARENTENA", false, 1, HOY).unwrap();
        cambiar_activo(&mut c, bodega, false, 1, HOY).unwrap();
        let fila = listar(&c).unwrap().into_iter().find(|u| u.id == bodega).unwrap();
        assert_eq!((fila.activo, fila.tipo.as_str()), (false, "CUARENTENA"));
        let n: i64 = c.query_row("SELECT count(*) FROM auditoria WHERE accion LIKE 'UBICACION_%'", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 5);
    }
}
