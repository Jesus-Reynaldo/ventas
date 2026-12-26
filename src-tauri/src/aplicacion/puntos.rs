//! Clientes y puntos de fidelidad (`002_promociones_fidelidad.md`, "Puntos: historial y FIFO").
//!
//! Cada débito se asigna a los créditos que consume (`asignacion_puntos`), del más antiguo al más nuevo;
//! lo que no alcanza queda como deuda y lo cubre el próximo crédito. Antes de operar una cuenta se
//! registran sus vencimientos pendientes. Las funciones que reciben `&Connection` escriben dentro de la
//! transacción de quien las llama (venta, devolución o ajuste).

use super::auditoria::{self, Evento};
use super::{escritura, requerir_texto};
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::json;

#[derive(Debug, Clone)]
pub struct Programa {
    pub id: i64,
    pub activo: bool,
    pub centavos_por_punto: i64,
    pub valor_punto_centavos: i64,
    pub max_canje_pb: i64,
    pub dias_vencimiento: Option<i64>,
    pub permite_saldo_negativo: bool,
    pub canje_incluye_excluidos: bool,
}

const SELECT_PROGRAMA: &str = "SELECT id, activo, centavos_por_punto, valor_punto_centavos, max_canje_pb, dias_vencimiento, permite_saldo_negativo, canje_incluye_excluidos FROM programa_puntos";

fn fila_programa(f: &rusqlite::Row) -> rusqlite::Result<Programa> {
    Ok(Programa {
        id: f.get(0)?,
        activo: f.get::<_, i64>(1)? != 0,
        centavos_por_punto: f.get(2)?,
        valor_punto_centavos: f.get(3)?,
        max_canje_pb: f.get(4)?,
        dias_vencimiento: f.get(5)?,
        permite_saldo_negativo: f.get::<_, i64>(6)? != 0,
        canje_incluye_excluidos: f.get::<_, i64>(7)? != 0,
    })
}

/// La versión que rige en `ahora` (la última con `vigente_desde` anterior o igual); `None` si está apagado.
pub fn programa_vigente(c: &Connection, ahora: &str) -> Resultado<Option<Programa>> {
    let p = c.query_row(&format!("{SELECT_PROGRAMA} WHERE vigente_desde <= ? ORDER BY vigente_desde DESC LIMIT 1"), [ahora], fila_programa).optional()?;
    Ok(p.filter(|p| p.activo))
}

pub fn programa(c: &Connection, id: i64) -> Resultado<Programa> {
    Ok(c.query_row(&format!("{SELECT_PROGRAMA} WHERE id = ?"), [id], fila_programa)?)
}

/// Cuenta de puntos de un cliente que aceptó el programa y está activo.
pub fn cuenta_de_cliente(c: &Connection, cliente_id: i64) -> Resultado<Option<i64>> {
    Ok(c
        .query_row(
            "SELECT k.id FROM cuenta_puntos k JOIN cliente cl ON cl.id = k.cliente_id WHERE k.cliente_id = ? AND cl.acepta_programa = 1 AND cl.activo = 1",
            [cliente_id],
            |f| f.get(0),
        )
        .optional()?)
}

fn hoy(c: &Connection, ahora: &str) -> Resultado<String> {
    Ok(c.query_row("SELECT date(?, '-4 hours')", [ahora], |f| f.get(0))?)
}

/// Créditos no vencidos menos la deuda. Negativo si el cliente debe puntos.
pub fn disponible(c: &Connection, cuenta_id: i64, ahora: &str) -> Resultado<i64> {
    let hoy = hoy(c, ahora)?;
    Ok(c.query_row(
        "SELECT coalesce((SELECT sum(restante) FROM v_credito_puntos WHERE cuenta_id = ?1 AND (vence_el IS NULL OR vence_el >= ?2)), 0)
              - coalesce((SELECT sum(pendiente) FROM v_debito_pendiente WHERE cuenta_id = ?1), 0)",
        params![cuenta_id, hoy],
        |f| f.get(0),
    )?)
}

/// Débito por el restante de cada crédito ya vencido, asignado a ese crédito.
pub fn procesar_vencimientos(c: &Connection, cuenta_id: i64, usuario_id: i64, ahora: &str) -> Resultado<()> {
    let hoy = hoy(c, ahora)?;
    let vencidos: Vec<(i64, i64, i64)> = c
        .prepare(
            "SELECT v.id, v.restante, m.programa_id FROM v_credito_puntos v JOIN movimiento_puntos m ON m.id = v.id
             WHERE v.cuenta_id = ? AND v.vence_el < ? AND v.restante > 0 ORDER BY v.fecha_hora, v.id",
        )?
        .query_map(params![cuenta_id, hoy], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    for (credito, restante, programa_id) in vencidos {
        c.execute(
            "INSERT INTO movimiento_puntos(cuenta_id, tipo, puntos, programa_id, origen_id, clave_operacion, usuario_id, fecha_hora)
             VALUES (?, 'VENCIMIENTO', ?, ?, ?, ?, ?, ?)",
            params![cuenta_id, -restante, programa_id, credito, format!("venc-{credito}"), usuario_id, ahora],
        )?;
        let debito = c.last_insert_rowid();
        c.execute("INSERT INTO asignacion_puntos(credito_id, debito_id, puntos) VALUES (?,?,?)", params![credito, debito, restante])?;
    }
    Ok(())
}

pub struct Movimiento<'a> {
    pub cuenta_id: i64,
    pub tipo: &'a str,
    /// Siempre positivo: el signo lo pone el tipo de operación.
    pub puntos: i64,
    pub programa_id: i64,
    pub venta_id: Option<i64>,
    pub origen_id: Option<i64>,
    pub motivo: Option<&'a str>,
    pub clave_operacion: String,
    pub usuario_id: i64,
}

/// Débito: consume créditos no vencidos, primero `preferido` (la acumulación de la venta en una reversión)
/// y después del más antiguo al más nuevo. Lo que no alcanza queda como deuda.
pub fn debitar(c: &Connection, m: &Movimiento, preferido: Option<i64>, ahora: &str) -> Resultado<i64> {
    let hoy = hoy(c, ahora)?;
    c.execute(
        "INSERT INTO movimiento_puntos(cuenta_id, tipo, puntos, programa_id, venta_id, origen_id, motivo, clave_operacion, usuario_id, fecha_hora)
         VALUES (?,?,?,?,?,?,?,?,?,?)",
        params![m.cuenta_id, m.tipo, -m.puntos, m.programa_id, m.venta_id, m.origen_id, m.motivo, m.clave_operacion, m.usuario_id, ahora],
    )?;
    let debito = c.last_insert_rowid();
    let creditos: Vec<(i64, i64)> = c
        .prepare(
            "SELECT id, restante FROM v_credito_puntos WHERE cuenta_id = ?1 AND restante > 0 AND (vence_el IS NULL OR vence_el >= ?2)
             ORDER BY id IS NOT ?3, fecha_hora, id",
        )?
        .query_map(params![m.cuenta_id, hoy, preferido], |f| Ok((f.get(0)?, f.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut falta = m.puntos;
    for (credito, restante) in creditos {
        if falta == 0 {
            break;
        }
        let toma = falta.min(restante);
        c.execute("INSERT INTO asignacion_puntos(credito_id, debito_id, puntos) VALUES (?,?,?)", params![credito, debito, toma])?;
        falta -= toma;
    }
    Ok(debito)
}

/// Crédito: si la cuenta tiene deuda, primero cubre los débitos pendientes, del más antiguo al más nuevo.
pub fn acreditar(c: &Connection, m: &Movimiento, vence_el: Option<&str>, ahora: &str) -> Resultado<i64> {
    c.execute(
        "INSERT INTO movimiento_puntos(cuenta_id, tipo, puntos, vence_el, programa_id, venta_id, origen_id, motivo, clave_operacion, usuario_id, fecha_hora)
         VALUES (?,?,?,?,?,?,?,?,?,?,?)",
        params![m.cuenta_id, m.tipo, m.puntos, vence_el, m.programa_id, m.venta_id, m.origen_id, m.motivo, m.clave_operacion, m.usuario_id, ahora],
    )?;
    let credito = c.last_insert_rowid();
    let pendientes: Vec<(i64, i64)> = c
        .prepare("SELECT id, pendiente FROM v_debito_pendiente WHERE cuenta_id = ? AND pendiente > 0 ORDER BY fecha_hora, id")?
        .query_map([m.cuenta_id], |f| Ok((f.get(0)?, f.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut queda = m.puntos;
    for (debito, pendiente) in pendientes {
        if queda == 0 {
            break;
        }
        let toma = queda.min(pendiente);
        c.execute("INSERT INTO asignacion_puntos(credito_id, debito_id, puntos) VALUES (?,?,?)", params![credito, debito, toma])?;
        queda -= toma;
    }
    Ok(credito)
}

/// Vencimiento de un crédito nuevo: la fecha local de `ahora` más los días del programa (inclusive).
pub fn vence_el(c: &Connection, p: &Programa, ahora: &str) -> Resultado<Option<String>> {
    match p.dias_vencimiento {
        None => Ok(None),
        Some(d) => Ok(Some(c.query_row("SELECT date(?, '-4 hours', '+' || ? || ' days')", params![ahora, d], |f| f.get(0))?)),
    }
}

/// Restituye `puntos` de un canje con el vencimiento original de los créditos que consumió: un crédito
/// por cada fecha, empezando por los que se consumieron primero y sin pasar de lo ya restituido.
pub fn restituir_canje(c: &Connection, canje_id: i64, puntos: i64, venta_id: i64, clave: &str, usuario_id: i64, ahora: &str) -> Resultado<()> {
    let (cuenta_id, programa_id): (i64, i64) = c.query_row("SELECT cuenta_id, programa_id FROM movimiento_puntos WHERE id = ?", [canje_id], |f| Ok((f.get(0)?, f.get(1)?)))?;
    // Por fecha de vencimiento: lo que consumió el canje y lo ya restituido de esa fecha.
    let grupos: Vec<(Option<String>, i64)> = c
        .prepare(
            "SELECT cr.vence_el, sum(a.puntos) - coalesce((SELECT sum(r.puntos) FROM movimiento_puntos r
                                                            WHERE r.origen_id = ?1 AND r.tipo = 'RESTITUCION_CANJE' AND r.vence_el IS cr.vence_el), 0)
             FROM asignacion_puntos a JOIN movimiento_puntos cr ON cr.id = a.credito_id
             WHERE a.debito_id = ?1 GROUP BY cr.vence_el ORDER BY min(cr.fecha_hora), min(cr.id)",
        )?
        .query_map([canje_id], |f| Ok((f.get(0)?, f.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut falta = puntos;
    for (n, (vence, libre)) in grupos.into_iter().filter(|g| g.1 > 0).enumerate() {
        if falta == 0 {
            break;
        }
        let toma = falta.min(libre);
        let m = Movimiento {
            cuenta_id, tipo: "RESTITUCION_CANJE", puntos: toma, programa_id, venta_id: Some(venta_id), origen_id: Some(canje_id), motivo: None,
            clave_operacion: format!("{clave}:rest{}", n + 1), usuario_id,
        };
        acreditar(c, &m, vence.as_deref(), ahora)?;
        falta -= toma;
    }
    if falta > 0 {
        return Err(ErrorApp::Validacion("No se pueden restituir más puntos de los canjeados".into()));
    }
    Ok(())
}

// ---------------------------------------------------------------- Clientes

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaCliente {
    pub cliente_id: i64,
    pub tipo_documento: String,
    pub numero_documento: String,
    pub complemento: String,
    pub nombre: String,
    pub telefono: Option<String>,
    pub email: Option<String>,
    pub acepta_programa: bool,
    pub activo: bool,
    /// `None` si no participa en el programa.
    pub puntos_disponibles: Option<i64>,
}

/// Por nombre o número de documento. Los puntos se muestran sin procesar vencimientos (lectura).
pub fn buscar_clientes(c: &Connection, texto: &str, ahora: &str) -> Resultado<Vec<FilaCliente>> {
    let mut st = c.prepare(
        "SELECT cl.id, cl.tipo_documento, cl.numero_documento, cl.complemento, cl.nombre, cl.telefono, cl.email, cl.acepta_programa, cl.activo, k.id
         FROM cliente cl LEFT JOIN cuenta_puntos k ON k.cliente_id = cl.id
         WHERE ?1 = '' OR instr(lower(cl.nombre), lower(?1)) > 0 OR cl.numero_documento = ?1
         ORDER BY cl.activo DESC, cl.nombre COLLATE NOCASE LIMIT 50",
    )?;
    let filas = st
        .query_map([texto.trim()], |f| {
            Ok((
                FilaCliente {
                    cliente_id: f.get(0)?,
                    tipo_documento: f.get(1)?,
                    numero_documento: f.get(2)?,
                    complemento: f.get(3)?,
                    nombre: f.get(4)?,
                    telefono: f.get(5)?,
                    email: f.get(6)?,
                    acepta_programa: f.get::<_, i64>(7)? != 0,
                    activo: f.get::<_, i64>(8)? != 0,
                    puntos_disponibles: None,
                },
                f.get::<_, Option<i64>>(9)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    filas
        .into_iter()
        .map(|(mut cl, cuenta)| {
            if let (Some(k), true) = (cuenta, cl.acepta_programa) {
                cl.puntos_disponibles = Some(disponible(c, k, ahora)?);
            }
            Ok(cl)
        })
        .collect()
}

pub struct DatosCliente<'a> {
    /// `CI`, `NIT`, `PASAPORTE` u `OTRO`.
    pub tipo_documento: &'a str,
    pub numero_documento: &'a str,
    pub complemento: &'a str,
    pub nombre: &'a str,
    pub telefono: Option<&'a str>,
    pub email: Option<&'a str>,
    /// Aceptó participar en el programa de puntos (privacidad, 002).
    pub acepta_programa: bool,
}

fn limpio(o: Option<&str>) -> Option<String> {
    o.map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn validar_cliente(d: &DatosCliente) -> Resultado<()> {
    requerir_texto(d.nombre, "El nombre")?;
    requerir_texto(d.numero_documento, "El número de documento")?;
    if !matches!(d.tipo_documento, "CI" | "NIT" | "PASAPORTE" | "OTRO") {
        return Err(ErrorApp::Validacion("Tipo de documento no válido".into()));
    }
    Ok(())
}

pub fn crear_cliente(c: &mut Connection, d: &DatosCliente, usuario_id: i64, ahora: &str) -> Resultado<i64> {
    validar_cliente(d)?;
    let tx = escritura(c)?;
    let repetido: Option<String> = tx
        .query_row(
            "SELECT nombre FROM cliente WHERE tipo_documento = ? AND numero_documento = ? AND complemento = ?",
            params![d.tipo_documento, d.numero_documento.trim(), d.complemento.trim()],
            |f| f.get(0),
        )
        .optional()?;
    if let Some(n) = repetido {
        return Err(ErrorApp::Validacion(format!("Ese documento ya está registrado a nombre de {n}")));
    }
    tx.execute(
        "INSERT INTO cliente(tipo_documento, numero_documento, complemento, nombre, telefono, email, acepta_programa) VALUES (?,?,?,?,?,?,?)",
        params![d.tipo_documento, d.numero_documento.trim(), d.complemento.trim(), d.nombre.trim(), limpio(d.telefono), limpio(d.email), d.acepta_programa as i64],
    )?;
    let id = tx.last_insert_rowid();
    if d.acepta_programa {
        tx.execute("INSERT INTO cuenta_puntos(cliente_id, creada_en) VALUES (?, ?)", params![id, ahora])?;
    }
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), "CLIENTE_CREADO").entidad("cliente", id).detalle(json!({ "aceptaPrograma": d.acepta_programa })), ahora)?;
    tx.commit()?;
    Ok(id)
}

/// Cambia nombre, contacto y participación. El documento no cambia: es la identidad del cliente.
pub fn editar_cliente(c: &mut Connection, cliente_id: i64, d: &DatosCliente, usuario_id: i64, ahora: &str) -> Resultado<()> {
    validar_cliente(d)?;
    let tx = escritura(c)?;
    let n = tx.execute(
        "UPDATE cliente SET nombre = ?, telefono = ?, email = ?, acepta_programa = ? WHERE id = ?",
        params![d.nombre.trim(), limpio(d.telefono), limpio(d.email), d.acepta_programa as i64, cliente_id],
    )?;
    if n == 0 {
        return Err(ErrorApp::NoEncontrado("Cliente no encontrado".into()));
    }
    if d.acepta_programa {
        tx.execute("INSERT INTO cuenta_puntos(cliente_id, creada_en) SELECT ?1, ?2 WHERE NOT EXISTS (SELECT 1 FROM cuenta_puntos WHERE cliente_id = ?1)", params![cliente_id, ahora])?;
    }
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), "CLIENTE_EDITADO").entidad("cliente", cliente_id).detalle(json!({ "aceptaPrograma": d.acepta_programa })), ahora)?;
    tx.commit()?;
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaMovimientoPuntos {
    pub fecha_hora: String,
    pub tipo: String,
    pub puntos: i64,
    pub vence_el: Option<String>,
    pub venta_numero: Option<i64>,
    pub motivo: Option<String>,
    pub usuario: String,
}

pub fn movimientos(c: &Connection, cliente_id: i64) -> Resultado<Vec<FilaMovimientoPuntos>> {
    let mut st = c.prepare(
        "SELECT m.fecha_hora, m.tipo, m.puntos, m.vence_el, v.numero, m.motivo, u.nombre
         FROM movimiento_puntos m JOIN cuenta_puntos k ON k.id = m.cuenta_id JOIN usuario u ON u.id = m.usuario_id
         LEFT JOIN venta v ON v.id = m.venta_id
         WHERE k.cliente_id = ? ORDER BY m.fecha_hora DESC, m.id DESC LIMIT 200",
    )?;
    let filas = st
        .query_map([cliente_id], |f| {
            Ok(FilaMovimientoPuntos { fecha_hora: f.get(0)?, tipo: f.get(1)?, puntos: f.get(2)?, vence_el: f.get(3)?, venta_numero: f.get(4)?, motivo: f.get(5)?, usuario: f.get(6)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

/// Ajuste manual con motivo (permiso `fidelidad.ajustar`): positivo acredita, negativo debita.
pub fn ajustar(c: &mut Connection, cliente_id: i64, puntos: i64, motivo: &str, clave_operacion: &str, usuario_id: i64, ahora: &str) -> Resultado<()> {
    requerir_texto(motivo, "El motivo")?;
    requerir_texto(clave_operacion, "La clave de la operación")?;
    if puntos == 0 {
        return Err(ErrorApp::Validacion("Indique cuántos puntos suma o resta".into()));
    }
    let tx = escritura(c)?;
    let repetida: i64 = tx.query_row("SELECT count(*) FROM movimiento_puntos WHERE clave_operacion = ?", [clave_operacion], |f| f.get(0))?;
    if repetida > 0 {
        return Ok(());
    }
    let cuenta = cuenta_de_cliente(&tx, cliente_id)?.ok_or_else(|| ErrorApp::Validacion("El cliente no participa en el programa de puntos".into()))?;
    let p = programa_vigente(&tx, ahora)?.ok_or_else(|| ErrorApp::Validacion("El programa de puntos está apagado".into()))?;
    procesar_vencimientos(&tx, cuenta, usuario_id, ahora)?;
    let m = Movimiento {
        cuenta_id: cuenta, tipo: "AJUSTE", puntos: puntos.abs(), programa_id: p.id, venta_id: None, origen_id: None, motivo: Some(motivo.trim()),
        clave_operacion: clave_operacion.into(), usuario_id,
    };
    let id = if puntos > 0 {
        let vence = vence_el(&tx, &p, ahora)?;
        acreditar(&tx, &m, vence.as_deref(), ahora)?
    } else {
        if !p.permite_saldo_negativo && -puntos > disponible(&tx, cuenta, ahora)? {
            return Err(ErrorApp::Validacion("El cliente no tiene tantos puntos".into()));
        }
        debitar(&tx, &m, None, ahora)?
    };
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), "PUNTOS_AJUSTADOS").entidad("movimiento_puntos", id).detalle(json!({ "clienteId": cliente_id, "puntos": puntos })), ahora)?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::inicio;

    const T0: &str = "2026-01-10 12:00:00";

    fn base() -> (Connection, i64) {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        let d = DatosCliente { tipo_documento: "CI", numero_documento: "123", complemento: "", nombre: "Ana", telefono: None, email: None, acepta_programa: true };
        let cl = crear_cliente(&mut c, &d, 1, T0).unwrap();
        (c, cl)
    }

    fn cuenta(c: &Connection, cliente: i64) -> i64 {
        cuenta_de_cliente(c, cliente).unwrap().unwrap()
    }

    #[test]
    fn clientes_sin_documento_repetido_y_con_cuenta_si_aceptan() {
        let (mut c, ana) = base();
        let d = DatosCliente { tipo_documento: "CI", numero_documento: "123", complemento: "", nombre: "Otra", telefono: None, email: None, acepta_programa: false };
        assert!(crear_cliente(&mut c, &d, 1, T0).is_err());
        let beto = crear_cliente(&mut c, &DatosCliente { numero_documento: "456", nombre: "Beto", ..d }, 1, T0).unwrap();
        assert!(cuenta_de_cliente(&c, beto).unwrap().is_none());
        editar_cliente(&mut c, beto, &DatosCliente { tipo_documento: "CI", numero_documento: "456", complemento: "", nombre: "Beto", telefono: Some("777"), email: None, acepta_programa: true }, 1, T0).unwrap();
        assert!(cuenta_de_cliente(&c, beto).unwrap().is_some());
        let r = buscar_clientes(&c, "an", T0).unwrap();
        assert_eq!((r.len(), r[0].cliente_id, r[0].puntos_disponibles), (1, ana, Some(0)));
        assert_eq!(buscar_clientes(&c, "456", T0).unwrap()[0].nombre, "Beto");
    }

    #[test]
    fn ajustes_fifo_deuda_y_vencimiento() {
        let (mut c, ana) = base();
        let k = cuenta(&c, ana);
        ajustar(&mut c, ana, 100, "Bienvenida", "a1", 1, T0).unwrap(); // vence 2027-01-10
        ajustar(&mut c, ana, 50, "Promoción", "a2", 1, "2026-06-01 12:00:00").unwrap(); // vence 2027-06-01
        ajustar(&mut c, ana, 50, "Promoción", "a2", 1, "2026-06-01 12:00:00").unwrap(); // reintento: nada
        ajustar(&mut c, ana, -120, "Corrección", "a3", 1, "2026-07-01 12:00:00").unwrap();
        // Consumió los 100 del primero y 20 del segundo.
        assert_eq!(disponible(&c, k, "2026-07-01 12:00:00").unwrap(), 30);
        // Tras el 2027-06-01 vence lo que quedaba del segundo crédito.
        ajustar(&mut c, ana, 10, "Regalo", "a4", 1, "2027-06-02 12:00:00").unwrap();
        assert_eq!(disponible(&c, k, "2027-06-02 12:00:00").unwrap(), 10);
        let venc: i64 = c.query_row("SELECT -sum(puntos) FROM movimiento_puntos WHERE tipo = 'VENCIMIENTO'", [], |f| f.get(0)).unwrap();
        assert_eq!(venc, 30);
        // Un débito mayor deja deuda; el crédito siguiente la cubre primero.
        ajustar(&mut c, ana, -25, "Corrección", "a5", 1, "2027-06-02 12:00:00").unwrap();
        assert_eq!(disponible(&c, k, "2027-06-02 12:00:00").unwrap(), -15);
        ajustar(&mut c, ana, 20, "Regalo", "a6", 1, "2027-06-03 12:00:00").unwrap();
        assert_eq!(disponible(&c, k, "2027-06-03 12:00:00").unwrap(), 5);
        assert_eq!(movimientos(&c, ana).unwrap().len(), 7); // el primer crédito se consumió entero: solo vence el segundo
        assert!(ajustar(&mut c, ana, 5, " ", "a7", 1, T0).is_err());
    }
}
