//! Catálogo mínimo y entrada de stock (rebanada vertical; el catálogo completo es Fase 2).
//! Pendiente respecto al diseño: C3 (principio activo, laboratorio y forma de los medicamentos),
//! C6 (versión al editar) y C8 (cambio de categoría de control).

use super::{escritura, requerir_texto};
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension};

pub struct NuevoProducto<'a> {
    pub codigo_interno: &'a str,
    pub nombre_comercial: &'a str,
    pub tipo: &'a str,
    /// Código de `categoria_control`: LIBRE, RECETA, PSICOTROPICO o ESTUPEFACIENTE.
    pub categoria: &'a str,
    pub es_antimicrobiano: bool,
    pub unidad_base: &'a str,
    /// Precio de la presentación base (factor 1), en centavos.
    pub precio_base_centavos: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ProductoCreado {
    pub producto_id: i64,
    pub presentacion_base_id: i64,
}

/// P1: el producto nace con su presentación base activa (factor 1) y su primer precio.
#[allow(dead_code)] // se expone en la pantalla de catálogo (Fase 2)
pub fn crear_producto(c: &mut Connection, p: &NuevoProducto, usuario_id: i64, ahora: &str) -> Resultado<ProductoCreado> {
    let tx = escritura(c)?;
    let r = crear_producto_en(&tx, p, usuario_id, ahora)?;
    tx.commit()?;
    Ok(r)
}

fn crear_producto_en(tx: &Connection, p: &NuevoProducto, usuario_id: i64, ahora: &str) -> Resultado<ProductoCreado> {
    requerir_texto(p.codigo_interno, "El código interno")?;
    requerir_texto(p.nombre_comercial, "El nombre")?;
    requerir_texto(p.unidad_base, "La unidad base")?;
    let categoria_id: i64 = tx
        .query_row("SELECT id FROM categoria_control WHERE codigo = ?", [p.categoria], |f| f.get(0))
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado(format!("categoría de control {}", p.categoria)))?;
    tx.execute(
        "INSERT INTO producto(codigo_interno,tipo,nombre_comercial,categoria_control_id,es_antimicrobiano,unidad_base)
         VALUES (?,?,?,?,?,?)",
        params![p.codigo_interno.trim(), p.tipo, p.nombre_comercial.trim(), categoria_id, p.es_antimicrobiano, p.unidad_base.trim()],
    )?;
    let producto_id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO presentacion(producto_id,nombre,factor) VALUES (?,?,1)",
        params![producto_id, p.unidad_base.trim()],
    )?;
    let presentacion_base_id = tx.last_insert_rowid();
    poner_precio(tx, presentacion_base_id, p.precio_base_centavos, usuario_id, ahora)?;
    Ok(ProductoCreado { producto_id, presentacion_base_id })
}

/// P2: un empaque distinto es otra presentación (caja, blíster) con su propio precio (P5).
#[allow(dead_code)] // se expone en la pantalla de catálogo (Fase 2)
pub fn agregar_presentacion(
    c: &mut Connection,
    producto_id: i64,
    nombre: &str,
    factor: i64,
    precio_centavos: i64,
    usuario_id: i64,
    ahora: &str,
) -> Resultado<i64> {
    requerir_texto(nombre, "El nombre de la presentación")?;
    let tx = escritura(c)?;
    tx.execute(
        "INSERT INTO presentacion(producto_id,nombre,factor) VALUES (?,?,?)",
        params![producto_id, nombre.trim(), factor],
    )?;
    let id = tx.last_insert_rowid();
    poner_precio(&tx, id, precio_centavos, usuario_id, ahora)?;
    tx.commit()?;
    Ok(id)
}

/// P4: un código de barras pertenece a una sola presentación; una presentación puede tener varios.
pub fn agregar_codigo_barras(c: &Connection, presentacion_id: i64, codigo: &str) -> Resultado<()> {
    requerir_texto(codigo, "El código de barras")?;
    c.execute("INSERT INTO codigo_barras(codigo,presentacion_id) VALUES (?,?)", params![codigo.trim(), presentacion_id])?;
    Ok(())
}

/// P7: un cambio de precio agrega una fila; las ventas ya hechas conservan el suyo.
#[allow(dead_code)] // se expone en la pantalla de catálogo (Fase 2)
pub fn cambiar_precio(c: &mut Connection, presentacion_id: i64, precio_centavos: i64, usuario_id: i64, ahora: &str) -> Resultado<()> {
    let tx = escritura(c)?;
    poner_precio(&tx, presentacion_id, precio_centavos, usuario_id, ahora)?;
    tx.commit()?;
    Ok(())
}

fn poner_precio(c: &Connection, presentacion_id: i64, centavos: i64, usuario_id: i64, ahora: &str) -> Resultado<()> {
    if centavos <= 0 {
        return Err(ErrorApp::Validacion("El precio debe ser mayor que cero".into()));
    }
    c.execute(
        "INSERT INTO precio_presentacion(presentacion_id,precio_centavos,vigente_desde,usuario_id) VALUES (?,?,?,?)",
        params![presentacion_id, centavos, ahora, usuario_id],
    )?;
    Ok(())
}

#[derive(Clone, Copy)]
pub struct EntradaStock<'a> {
    pub producto_id: i64,
    pub numero_lote: &'a str,
    /// `YYYY-MM-DD`. Si el envase trae solo mes y año, el último día del mes (supuesto por confirmar).
    pub vencimiento: Option<&'a str>,
    pub ubicacion_id: i64,
    pub cantidad_base: i64,
    /// `SALDO_INICIAL` o `COMPRA` (la compra completa llega en la Fase 3).
    pub tipo: &'a str,
    pub clave_operacion: &'a str,
}

/// Registra una entrada de stock. L2: si el lote ya existe con el mismo vencimiento se reutiliza;
/// con otro vencimiento se detiene para revisión. Devuelve el id del lote.
#[allow(dead_code)] // se expone en la pantalla de catálogo (Fase 2)
pub fn registrar_entrada(c: &mut Connection, e: &EntradaStock, usuario_id: i64, ahora: &str) -> Resultado<i64> {
    let tx = escritura(c)?;
    let id = registrar_entrada_en(&tx, e, usuario_id, ahora)?;
    tx.commit()?;
    Ok(id)
}

fn registrar_entrada_en(tx: &Connection, e: &EntradaStock, usuario_id: i64, ahora: &str) -> Resultado<i64> {
    requerir_texto(e.numero_lote, "El número de lote")?;
    if e.cantidad_base <= 0 {
        return Err(ErrorApp::Validacion("La cantidad debe ser mayor que cero".into()));
    }
    let existente: Option<(i64, Option<String>)> = tx
        .query_row(
            "SELECT id, fecha_vencimiento FROM lote WHERE producto_id=? AND numero=? AND estado<>'ANULADO'",
            params![e.producto_id, e.numero_lote.trim()],
            |f| Ok((f.get(0)?, f.get(1)?)),
        )
        .optional()?;
    let lote_id = match existente {
        Some((id, venc)) if venc.as_deref() == e.vencimiento => id,
        Some((_, venc)) => {
            return Err(ErrorApp::Validacion(format!(
                "El lote {} ya existe con otro vencimiento ({}): revise antes de registrar",
                e.numero_lote.trim(),
                venc.unwrap_or_else(|| "sin fecha".into())
            )));
        }
        None => {
            tx.execute(
                "INSERT INTO lote(producto_id,numero,fecha_vencimiento) VALUES (?,?,?)",
                params![e.producto_id, e.numero_lote.trim(), e.vencimiento],
            )?;
            tx.last_insert_rowid()
        }
    };
    tx.execute(
        "INSERT INTO movimiento_stock(lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora)
         VALUES (?,?,?,?,?,?,?)",
        params![lote_id, e.ubicacion_id, e.tipo, e.cantidad_base, e.clave_operacion, usuario_id, ahora],
    )?;
    Ok(lote_id)
}

pub struct AltaProducto<'a> {
    pub producto: NuevoProducto<'a>,
    pub codigo_barras: Option<&'a str>,
    /// Lote inicial opcional; su `producto_id` se ignora y se usa el del producto recién creado.
    pub entrada: Option<EntradaStock<'a>>,
}

/// Alta completa en una sola transacción: producto, presentación base, precio, código de barras y
/// primer lote. Si algo falla no queda nada.
pub fn alta_producto(c: &mut Connection, a: &AltaProducto, usuario_id: i64, ahora: &str) -> Resultado<ProductoCreado> {
    let tx = escritura(c)?;
    let p = crear_producto_en(&tx, &a.producto, usuario_id, ahora)?;
    if let Some(cb) = a.codigo_barras {
        agregar_codigo_barras(&tx, p.presentacion_base_id, cb)?;
    }
    if let Some(e) = &a.entrada {
        let e = EntradaStock { producto_id: p.producto_id, ..*e };
        registrar_entrada_en(&tx, &e, usuario_id, ahora)?;
    }
    tx.commit()?;
    Ok(p)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::inicio;

    fn alta<'a>(codigo: &'a str, lote: &'a str, cantidad: i64) -> AltaProducto<'a> {
        AltaProducto {
            producto: NuevoProducto { codigo_interno: codigo, nombre_comercial: "Demo", tipo: "OTRO", categoria: "LIBRE",
                                      es_antimicrobiano: false, unidad_base: "unidad", precio_base_centavos: 100 },
            codigo_barras: Some("999"),
            entrada: Some(EntradaStock { producto_id: 0, numero_lote: lote, vencimiento: Some("2027-01-31"), ubicacion_id: 1,
                                         cantidad_base: cantidad, tipo: "SALDO_INICIAL", clave_operacion: "k1" }),
        }
    }

    #[test]
    fn el_alta_es_todo_o_nada() {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        // Cantidad inválida: el producto tampoco debe crearse.
        assert!(alta_producto(&mut c, &alta("A1", "L1", 0), 1, "2026-12-01 00:00:00").is_err());
        let n: i64 = c.query_row("SELECT count(*) FROM producto", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 0);
        alta_producto(&mut c, &alta("A1", "L1", 10), 1, "2026-12-01 00:00:00").unwrap();
        let (p, l, cb): (i64, i64, i64) = c
            .query_row("SELECT (SELECT count(*) FROM producto),(SELECT sum(cantidad) FROM existencia),(SELECT count(*) FROM codigo_barras)", [], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))
            .unwrap();
        assert_eq!((p, l, cb), (1, 10, 1));
    }

    #[test]
    fn un_lote_con_otro_vencimiento_se_detiene_para_revision() {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        let p = alta_producto(&mut c, &alta("A1", "L1", 10), 1, "2026-12-01 00:00:00").unwrap();
        let e = |venc, clave| EntradaStock { producto_id: p.producto_id, numero_lote: "l1", vencimiento: Some(venc), ubicacion_id: 1,
                                             cantidad_base: 5, tipo: "COMPRA", clave_operacion: clave };
        registrar_entrada(&mut c, &e("2027-01-31", "k2"), 1, "2026-12-02 00:00:00").unwrap(); // mismo lote, se reutiliza
        let err = registrar_entrada(&mut c, &e("2028-01-31", "k3"), 1, "2026-12-02 00:00:00").unwrap_err();
        assert_eq!(err.codigo(), "VALIDACION");
        let total: i64 = c.query_row("SELECT sum(cantidad) FROM existencia", [], |f| f.get(0)).unwrap();
        assert_eq!(total, 15);
    }
}
