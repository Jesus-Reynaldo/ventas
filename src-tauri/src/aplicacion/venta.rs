//! Confirmación de una venta simple: líneas de venta libre, FEFO por lote y pagos.
//!
//! Todo ocurre en una transacción `BEGIN IMMEDIATE` (S8): se inserta la venta, sus líneas, un
//! movimiento de stock `VENTA` por tramo, los tramos, los pagos y el registro de "sin factura";
//! al final se consulta `v_venta_descuadre` y, si devuelve filas, se deshace todo.
//!
//! Las promociones de Fase 1 y el descuento manual se calculan antes de insertar (`planificar`), igual
//! que en la cotización que ve quien vende. Con un cliente del programa, el canje de puntos se aplica al
//! final sobre lo elegible y la acumulación sobre lo pagado en lo elegible (pasos 6 y 7 de 002).
//! Fuera de esta rebanada: recetas y libros, facturación en modo FISCAL y elección de un lote distinto al de FEFO.

use super::puntos::{self, Programa};
use super::{escritura, promociones};
use crate::dominio::descuentos::{prorratear, promociones_de_linea, DescuentoGrupo, Grupo};
use crate::dominio::fefo::{self, LoteVendible};
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;
use std::collections::HashMap;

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
    pub descuento: Option<DescuentoPedido>,
    pub fidelidad: Option<Fidelidad>,
}

/// Cliente identificado en la venta y, si participa en el programa, los puntos que quiere canjear.
#[derive(Debug, Clone, Default)]
pub struct Fidelidad {
    pub cliente_id: i64,
    pub canje_puntos: i64,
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

/// Descuento manual pedido por quien vende (paso 4 y 5 de "Combinación y orden de cálculo" en 002).
/// Se usa por línea o al total, no ambos. Sin autorización, en cada línea gana el mayor entre el manual y
/// las promociones; con autorización, el manual reemplaza las promociones de las líneas que toca.
#[derive(Debug, Clone, Default)]
pub struct DescuentoPedido {
    /// (índice de la línea en `NuevaVenta::lineas`, centavos).
    pub por_linea: Vec<(usize, i64)>,
    /// Al total: se reparte entre las líneas en proporción a su bruto.
    pub total_centavos: i64,
    pub motivo: String,
    /// Usuario que autorizó (ya identificado con `seguridad::autorizar_descuento`).
    pub autorizado_por: Option<i64>,
}

struct Producto {
    producto_id: i64,
    presentacion_id: i64,
    descripcion: String,
    factor: i64,
    categoria_id: i64,
    antimicrobiano: bool,
    precio_id: i64,
    precio: i64,
}

struct LineaPlan {
    p: Producto,
    cantidad: i64,
    cantidad_base: i64,
    bruto: i64,
    tramos: Vec<fefo::Tramo>,
    /// Promociones por lote; vacías si el manual las reemplazó.
    promos: Vec<DescuentoGrupo>,
    manual: i64,
    elegible: bool,
    canje: i64,
}

impl LineaPlan {
    fn descuento(&self) -> i64 {
        self.manual + self.promos.iter().filter_map(|g| g.promo.as_ref()).map(|(_, _, m)| m).sum::<i64>()
    }
}

struct Plan {
    lineas: Vec<LineaPlan>,
    bruto: i64,
    descuento: i64,
    /// Algún descuento manual supera el tope del rol de quien vende y no hay autorización.
    falta_autorizacion: bool,
    cliente_id: Option<i64>,
    /// Cuenta y programa si el cliente participa y el programa está encendido.
    programa: Option<(i64, Programa)>,
    puntos_disponibles: Option<i64>,
    max_canje_puntos: i64,
    canje_puntos: i64,
    canje_centavos: i64,
    puntos_a_ganar: i64,
}

/// Elegibilidad de una línea (002): cliente en el programa, categoría que acumula, no antimicrobiano y
/// producto no excluido. La base la vuelve a comprobar al insertar la línea.
fn elegible(c: &Connection, programa_id: i64, p: &Producto) -> Resultado<bool> {
    Ok(c.query_row(
        "SELECT ?3 = 0 AND EXISTS (SELECT 1 FROM programa_categoria_acumula WHERE programa_id = ?1 AND categoria_control_id = ?2)
                AND NOT EXISTS (SELECT 1 FROM programa_producto_excluido WHERE programa_id = ?1 AND producto_id = ?4)",
        params![programa_id, p.categoria_id, p.antimicrobiano, p.producto_id],
        |f| f.get(0),
    )?)
}

/// Precios, lotes FEFO y descuentos de la venta, sin escribir nada. Lo usan la cotización y la confirmación.
fn planificar(c: &Connection, v: &NuevaVenta, ahora: &str) -> Resultado<Plan> {
    if v.lineas.is_empty() {
        return Err(ErrorApp::Validacion("La venta no tiene líneas".into()));
    }
    if v.lineas.iter().any(|l| l.cantidad < 1) {
        return Err(ErrorApp::Validacion("Cada línea debe tener cantidad de al menos 1".into()));
    }
    let hoy_local: String = c.query_row("SELECT date(?, '-4 hours')", [ahora], |f| f.get(0))?;
    let (cliente_id, programa) = match &v.fidelidad {
        None => (None, None),
        Some(f) => {
            let activo: Option<i64> = c.query_row("SELECT activo FROM cliente WHERE id = ?", [f.cliente_id], |r| r.get(0)).optional()?;
            match activo {
                None => return Err(ErrorApp::NoEncontrado("Cliente no encontrado".into())),
                Some(0) => return Err(ErrorApp::Validacion("El cliente está inactivo".into())),
                _ => {}
            }
            let programa = match puntos::cuenta_de_cliente(c, f.cliente_id)? {
                Some(k) => puntos::programa_vigente(c, ahora)?.map(|p| (k, p)),
                None => None,
            };
            (Some(f.cliente_id), programa)
        }
    };
    // Dos líneas del mismo producto comparten los lotes: lo ya asignado se descuenta del disponible.
    let mut usado: HashMap<(i64, i64), i64> = HashMap::new();
    let mut lineas = Vec::with_capacity(v.lineas.len());
    for l in &v.lineas {
        let p = cargar_producto(c, l.presentacion_id, ahora)?;
        let cantidad_base = l.cantidad * p.factor;
        let lotes: Vec<LoteVendible> = lotes_fefo(c, p.producto_id, &hoy_local)?
            .into_iter()
            .map(|x| LoteVendible { disponible: x.disponible - usado.get(&(x.lote_id, x.ubicacion_id)).copied().unwrap_or(0), ..x })
            .filter(|x| x.disponible > 0)
            .collect();
        let tramos = fefo::asignar(&lotes, cantidad_base).map_err(|faltan| ErrorApp::StockInsuficiente { producto: p.descripcion.clone(), faltan })?;
        for t in &tramos {
            *usado.entry((t.lote_id, t.ubicacion_id)).or_default() += t.cantidad_base;
        }
        let mut grupos: Vec<Grupo> = vec![];
        for t in &tramos {
            match grupos.iter_mut().find(|g| g.lote_id == t.lote_id) {
                Some(g) => g.cantidad_base += t.cantidad_base,
                None => grupos.push(Grupo { lote_id: t.lote_id, cantidad_base: t.cantidad_base }),
            }
        }
        let bruto = l.cantidad * p.precio;
        let aplicables = promociones::aplicables(c, l.presentacion_id, l.cantidad, &hoy_local, cliente_id.is_some())?;
        let promos = promociones_de_linea(bruto, p.factor, &grupos, &aplicables);
        let es_elegible = match &programa {
            Some((_, prog)) => elegible(c, prog.id, &p)?,
            None => false,
        };
        lineas.push(LineaPlan { p, cantidad: l.cantidad, cantidad_base, bruto, tramos, promos, manual: 0, elegible: es_elegible, canje: 0 });
    }

    let mut falta_autorizacion = false;
    if let Some(d) = &v.descuento {
        let hay_por_linea = d.por_linea.iter().any(|(_, m)| *m != 0);
        if hay_por_linea && d.total_centavos != 0 {
            return Err(ErrorApp::Validacion("Use un descuento por línea o uno al total, no ambos".into()));
        }
        if d.por_linea.iter().any(|(_, m)| *m < 0) || d.total_centavos < 0 {
            return Err(ErrorApp::Validacion("Un descuento no puede ser negativo".into()));
        }
        let pedidos: Vec<i64> = if d.total_centavos > 0 {
            let bruto_total: i64 = lineas.iter().map(|l| l.bruto).sum();
            if d.total_centavos > bruto_total {
                return Err(ErrorApp::Validacion("El descuento supera el total de la venta".into()));
            }
            // Al total: si gana (o está autorizado) reemplaza las promociones de todas las líneas.
            let promos_total: i64 = lineas.iter().map(LineaPlan::descuento).sum();
            if d.autorizado_por.is_none() && d.total_centavos <= promos_total {
                vec![0; lineas.len()]
            } else {
                prorratear(d.total_centavos, &lineas.iter().map(|l| l.bruto).collect::<Vec<_>>())
            }
        } else {
            let mut v_ = vec![0; lineas.len()];
            for (i, m) in &d.por_linea {
                let l = lineas.get(*i).ok_or_else(|| ErrorApp::Validacion("El descuento apunta a una línea que no existe".into()))?;
                if *m > l.bruto {
                    return Err(ErrorApp::Validacion(format!("El descuento de {} supera su importe", l.p.descripcion)));
                }
                v_[*i] += m;
            }
            // Por línea: sin autorización, solo se usa si supera a las promociones de esa línea.
            v_.iter()
                .zip(&lineas)
                .map(|(m, l)| if d.autorizado_por.is_none() && *m <= l.descuento() { 0 } else { *m })
                .collect()
        };
        if pedidos.iter().any(|m| *m > 0) {
            if d.motivo.trim().is_empty() {
                return Err(ErrorApp::Validacion("Indique el motivo del descuento".into()));
            }
            let tope: i64 = c.query_row(
                "SELECT coalesce((SELECT t.max_manual_pb FROM usuario u JOIN tope_descuento_rol t ON t.rol = u.rol WHERE u.id = ?), 0)",
                [v.usuario_id],
                |f| f.get(0),
            )?;
            for (l, m) in lineas.iter_mut().zip(pedidos) {
                if m > 0 {
                    l.manual = m;
                    l.promos.clear();
                    if d.autorizado_por.is_none() && m * 10_000 > tope * l.bruto {
                        falta_autorizacion = true;
                    }
                }
            }
        }
    }
    let bruto = lineas.iter().map(|l| l.bruto).sum();
    let descuento = lineas.iter().map(LineaPlan::descuento).sum();

    // Canje (paso 6): sobre el neto de lo elegible, con tope; se reparte en proporción al neto.
    let pedido = v.fidelidad.as_ref().map(|f| f.canje_puntos).unwrap_or(0);
    if pedido < 0 {
        return Err(ErrorApp::Validacion("Los puntos a canjear no pueden ser negativos".into()));
    }
    let (mut puntos_disponibles, mut max_canje_puntos, mut canje_centavos, mut puntos_a_ganar) = (None, 0, 0, 0);
    if let Some((cuenta, prog)) = &programa {
        let disponibles = puntos::disponible(c, *cuenta, ahora)?;
        let recibe = |l: &LineaPlan| l.elegible || prog.canje_incluye_excluidos;
        let neto_canjeable: i64 = lineas.iter().filter(|l| recibe(l)).map(|l| l.bruto - l.descuento()).sum();
        let tope_centavos = neto_canjeable * prog.max_canje_pb / 10_000;
        max_canje_puntos = disponibles.max(0).min(tope_centavos / prog.valor_punto_centavos);
        puntos_disponibles = Some(disponibles);
        if pedido > max_canje_puntos {
            return Err(ErrorApp::Validacion(format!("Puede canjear hasta {max_canje_puntos} puntos en esta venta")));
        }
        canje_centavos = pedido * prog.valor_punto_centavos;
        let pesos: Vec<i64> = lineas.iter().map(|l| if recibe(l) { l.bruto - l.descuento() } else { 0 }).collect();
        for (l, parte) in lineas.iter_mut().zip(prorratear(canje_centavos, &pesos)) {
            l.canje = parte;
        }
        // Acumulación (paso 7): lo pagado en lo elegible, una vez por venta.
        let base: i64 = lineas.iter().filter(|l| l.elegible).map(|l| l.bruto - l.descuento() - l.canje).sum();
        puntos_a_ganar = base / prog.centavos_por_punto;
    } else if pedido > 0 {
        return Err(ErrorApp::Validacion("Para canjear puntos el cliente debe participar en el programa".into()));
    }
    Ok(Plan {
        lineas, bruto, descuento, falta_autorizacion, cliente_id, programa, puntos_disponibles, max_canje_puntos,
        canje_puntos: pedido, canje_centavos, puntos_a_ganar,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LineaCotizada {
    pub descripcion: String,
    pub cantidad: i64,
    pub bruto_centavos: i64,
    pub descuento_centavos: i64,
    pub neto_centavos: i64,
    /// Nombres de las promociones aplicadas (una por lote como máximo).
    pub promociones: Vec<String>,
    pub manual: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cotizacion {
    pub lineas: Vec<LineaCotizada>,
    pub bruto_centavos: i64,
    pub descuento_centavos: i64,
    pub total_centavos: i64,
    pub falta_autorizacion: bool,
    /// Canje de puntos (descuento adicional), ya restado del total.
    pub canje_centavos: i64,
    /// `None` si no hay cliente del programa.
    pub puntos_disponibles: Option<i64>,
    pub max_canje_puntos: i64,
    pub puntos_a_ganar: i64,
}

/// Lo que costaría la venta hoy, con promociones y descuentos, para mostrarlo antes de cobrar.
pub fn cotizar(c: &Connection, v: &NuevaVenta, ahora: &str) -> Resultado<Cotizacion> {
    let plan = planificar(c, v, ahora)?;
    Ok(Cotizacion {
        lineas: plan
            .lineas
            .iter()
            .map(|l| LineaCotizada {
                descripcion: l.p.descripcion.clone(),
                cantidad: l.cantidad,
                bruto_centavos: l.bruto,
                descuento_centavos: l.descuento(),
                neto_centavos: l.bruto - l.descuento(),
                promociones: l.promos.iter().filter_map(|g| g.promo.as_ref().map(|(_, n, _)| n.clone())).collect(),
                manual: l.manual > 0,
            })
            .collect(),
        bruto_centavos: plan.bruto,
        descuento_centavos: plan.descuento,
        total_centavos: plan.bruto - plan.descuento - plan.canje_centavos,
        falta_autorizacion: plan.falta_autorizacion,
        canje_centavos: plan.canje_centavos,
        puntos_disponibles: plan.puntos_disponibles,
        max_canje_puntos: plan.max_canje_puntos,
        puntos_a_ganar: plan.puntos_a_ganar,
    })
}

pub fn confirmar_venta(c: &mut Connection, v: &NuevaVenta, ahora: &str) -> Resultado<VentaConfirmada> {
    if v.clave_operacion.trim().is_empty() {
        return Err(ErrorApp::Validacion("Falta la clave de la operación".into()));
    }
    let tx = escritura(c)?;

    // Reintento: la misma clave devuelve la venta ya registrada.
    if let Some(previa) = buscar_por_clave(&tx, &v.clave_operacion)? {
        return Ok(previa);
    }

    // Los vencimientos de la cuenta van antes que el canje (002).
    if let Some(f) = &v.fidelidad {
        if let Some(cuenta) = puntos::cuenta_de_cliente(&tx, f.cliente_id)? {
            puntos::procesar_vencimientos(&tx, cuenta, v.usuario_id, ahora)?;
        }
    }
    // Se resuelve todo (catálogo, lotes, descuentos y puntos) antes de insertar, para fallar rápido con un mensaje claro.
    let plan = planificar(&tx, v, ahora)?;
    if plan.falta_autorizacion {
        return Err(ErrorApp::Validacion("El descuento supera su tope: pida la autorización de un supervisor".into()));
    }
    let total = plan.bruto - plan.descuento - plan.canje_centavos;
    let pagado: i64 = v.pagos.iter().map(|p| p.monto_centavos).sum();
    if pagado != total {
        return Err(ErrorApp::Validacion(format!("Los pagos (Bs {}) no cubren el total (Bs {})", bs(pagado), bs(total))));
    }
    let vuelto: i64 = v.pagos.iter().map(|p| p.entregado_centavos - p.monto_centavos).sum();

    let config_id = config_fiscal_vigente(&tx, ahora)?;

    let numero: i64 = tx.query_row(
        "SELECT coalesce(max(numero),0)+1 FROM venta WHERE punto_venta_id=?",
        [v.punto_venta_id],
        |f| f.get(0),
    )?;
    tx.execute(
        "INSERT INTO venta(punto_venta_id,numero,turno_id,usuario_id,cliente_id,programa_id,fecha_hora,fecha_local,
                           bruto_centavos,descuento_lineas_centavos,descuento_adicional_centavos,total_centavos,clave_operacion)
         VALUES (?,?,?,?,?,?,?,date(?, '-4 hours'),?,?,?,?,?)",
        params![v.punto_venta_id, numero, v.turno_id, v.usuario_id, plan.cliente_id, plan.programa.as_ref().map(|(_, p)| p.id), ahora, ahora,
                plan.bruto, plan.descuento, plan.canje_centavos, total, v.clave_operacion],
    )?;
    let venta_id = tx.last_insert_rowid();

    for (i, l) in plan.lineas.iter().enumerate() {
        let linea = i as i64 + 1;
        let p = &l.p;
        let descuento = l.descuento();
        tx.execute(
            "INSERT INTO venta_detalle(venta_id,linea,presentacion_id,producto_id,precio_presentacion_id,descripcion,factor,
                                      cantidad,cantidad_base,precio_unitario_centavos,bruto_centavos,descuento_centavos,
                                      neto_centavos,categoria_control_id,es_antimicrobiano,elegible_puntos,canje_asignado_centavos)
             VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![venta_id, linea, p.presentacion_id, p.producto_id, p.precio_id, p.descripcion, p.factor,
                    l.cantidad, l.cantidad_base, p.precio, l.bruto, descuento, l.bruto - descuento, p.categoria_id, p.antimicrobiano,
                    l.elegible, l.canje],
        )?;
        let detalle_id = tx.last_insert_rowid();

        for (n, t) in l.tramos.iter().enumerate() {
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

        // Los descuentos quedan por origen: una promoción por lote o un manual por línea (no se acumulan).
        for g in &l.promos {
            if let Some((promo_id, nombre, monto)) = &g.promo {
                tx.execute(
                    "INSERT INTO descuento_aplicado(venta_id,venta_detalle_id,lote_id,origen,promocion_id,descripcion,monto_centavos,usuario_id)
                     VALUES (?,?,?,'PROMOCION',?,?,?,?)",
                    params![venta_id, detalle_id, g.lote_id, promo_id, nombre, monto, v.usuario_id],
                )?;
            }
        }
        if l.manual > 0 {
            let d = v.descuento.as_ref().expect("hay manual solo si se pidió");
            tx.execute(
                "INSERT INTO descuento_aplicado(venta_id,venta_detalle_id,origen,descripcion,monto_centavos,motivo,usuario_id,autorizado_por)
                 VALUES (?,?,'MANUAL','Descuento manual',?,?,?,?)",
                params![venta_id, detalle_id, l.manual, d.motivo.trim(), v.usuario_id, d.autorizado_por],
            )?;
        }
    }

    if let Some((cuenta, prog)) = &plan.programa {
        if plan.canje_puntos > 0 {
            let m = puntos::Movimiento {
                cuenta_id: *cuenta, tipo: "CANJE", puntos: plan.canje_puntos, programa_id: prog.id, venta_id: Some(venta_id), origen_id: None,
                motivo: None, clave_operacion: format!("{}:canje", v.clave_operacion), usuario_id: v.usuario_id,
            };
            let canje = puntos::debitar(&tx, &m, None, ahora)?;
            tx.execute(
                "INSERT INTO descuento_aplicado(venta_id,origen,movimiento_puntos_id,descripcion,monto_centavos,usuario_id) VALUES (?,'PUNTOS',?,?,?,?)",
                params![venta_id, canje, format!("Canje de {} puntos", plan.canje_puntos), plan.canje_centavos, v.usuario_id],
            )?;
        }
        let base: i64 = plan.lineas.iter().filter(|l| l.elegible).map(|l| l.bruto - l.descuento() - l.canje).sum();
        tx.execute(
            "INSERT INTO acumulacion_venta(venta_id,cuenta_id,programa_id,base_elegible_centavos,puntos) VALUES (?,?,?,?,?)",
            params![venta_id, cuenta, prog.id, base, plan.puntos_a_ganar],
        )?;
        if plan.puntos_a_ganar > 0 {
            let m = puntos::Movimiento {
                cuenta_id: *cuenta, tipo: "ACUMULACION", puntos: plan.puntos_a_ganar, programa_id: prog.id, venta_id: Some(venta_id), origen_id: None,
                motivo: None, clave_operacion: format!("{}:acum", v.clave_operacion), usuario_id: v.usuario_id,
            };
            let vence = puntos::vence_el(&tx, prog, ahora)?;
            puntos::acreditar(&tx, &m, vence.as_deref(), ahora)?;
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
    // lotes completos, descuentos, pagos, recetas y facturación.
    let mut st = tx.prepare("SELECT problema FROM v_venta_descuadre WHERE venta_id = ?")?;
    let problemas = st.query_map([venta_id], |f| f.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    drop(st);
    if !problemas.is_empty() {
        return Err(ErrorApp::Descuadre(problemas)); // `tx` se descarta y deshace todo
    }
    tx.commit()?;
    Ok(VentaConfirmada { venta_id, numero, total_centavos: total, vuelto_centavos: vuelto, repetida: false })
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
fn cargar_producto(tx: &Connection, presentacion_id: i64, ahora: &str) -> Resultado<Producto> {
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
    Ok(Producto { producto_id, presentacion_id, descripcion, factor, categoria_id, antimicrobiano, precio_id, precio })
}

/// Consulta FEFO de `001_catalogo_lotes.sql`: lotes disponibles, no vencidos, en ubicaciones de venta.
fn lotes_fefo(tx: &Connection, producto_id: i64, hoy_local: &str) -> Resultado<Vec<LoteVendible>> {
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
    use crate::aplicacion::{caja, catalogo, promociones, puntos};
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
            clave_operacion: clave.into(), punto_venta_id: 1, turno_id: turno, usuario_id: 1, descuento: None, fidelidad: None,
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

    fn promo(m: &mut Mundo, tipo: &str, pb: Option<i64>, monto: Option<i64>, alcance: (&str, i64)) -> i64 {
        let alcances = [promociones::Alcance { tipo: alcance.0.into(), id: alcance.1, descripcion: String::new() }];
        promociones::crear(
            &mut m.c,
            &promociones::NuevaPromocion {
                nombre: tipo, tipo, porcentaje_pb: pb, monto_centavos: monto, cantidad_minima: 1, solo_clientes: false,
                vigente_desde: "2026-12-01", vigente_hasta: None, alcances: &alcances,
            },
            1,
            T0,
        )
        .unwrap()
    }

    fn con_descuento(mut v: NuevaVenta, por_linea: Vec<(usize, i64)>, total: i64, autorizado_por: Option<i64>) -> NuevaVenta {
        v.descuento = Some(DescuentoPedido { por_linea, total_centavos: total, motivo: "Cliente frecuente".into(), autorizado_por });
        v
    }

    fn descuentos(m: &Mundo, venta_id: i64) -> Vec<(String, Option<i64>, i64)> {
        let mut st = m.c.prepare("SELECT origen, lote_id, monto_centavos FROM descuento_aplicado WHERE venta_id = ? ORDER BY id").unwrap();
        st.query_map([venta_id], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?))).unwrap().collect::<Result<Vec<_>, _>>().unwrap()
    }

    #[test]
    fn cada_lote_recibe_su_mejor_promocion() {
        let mut m = mundo();
        let pronto = entrada(&mut m, "A", "2027-01-31", 1, 4, "e1");
        let tarde = entrada(&mut m, "B", "2027-06-30", 1, 100, "e2");
        let producto = m.producto;
        promo(&mut m, "PORCENTAJE", Some(1000), None, ("PRODUCTO", producto));
        promo(&mut m, "VENCIMIENTO_LOTE", Some(5000), None, ("LOTE", pronto));
        // 10 tabletas a 1,50: 4 del lote A (bruto 600, 50 %) y 6 del B (bruto 900, 10 %).
        let pedido = venta(m.turno, "v1", vec![(m.base, 10)], vec![]);
        let cot = cotizar(&m.c, &pedido, T1).unwrap();
        assert_eq!((cot.bruto_centavos, cot.descuento_centavos, cot.total_centavos), (1500, 390, 1110));
        assert_eq!(cot.lineas[0].promociones.len(), 2);
        let r = confirmar_venta(&mut m.c, &NuevaVenta { pagos: vec![efectivo(1110, 1110)], ..pedido }, T1).unwrap();
        assert_eq!(r.total_centavos, 1110);
        assert_eq!(descuentos(&m, r.venta_id), vec![("PROMOCION".into(), Some(pronto), 300), ("PROMOCION".into(), Some(tarde), 90)]);
    }

    #[test]
    fn el_manual_gana_solo_si_supera_a_la_promocion_y_respeta_el_tope() {
        let mut m = mundo();
        entrada(&mut m, "A", "2027-06-30", 1, 100, "e1");
        let producto = m.producto;
        promo(&mut m, "PORCENTAJE", Some(1000), None, ("PRODUCTO", producto)); // 10 %
        m.c.execute("INSERT INTO tope_descuento_rol(rol, max_manual_pb, puede_autorizar) VALUES ('CAJERO', 1500, 0), ('SUPERVISOR', 5000, 1)", []).unwrap();
        m.c.execute("INSERT INTO usuario(id, nombre, rol) VALUES (2, 'supervisora', 'SUPERVISOR')", []).unwrap();
        let base = |clave: &str| venta(m.turno, clave, vec![(m.base, 10)], vec![]);
        // 1,00 de 15,00 es menos que la promoción (1,50): se ignora el manual.
        assert_eq!(cotizar(&m.c, &con_descuento(base("a"), vec![(0, 100)], 0, None), T1).unwrap().descuento_centavos, 150);
        // 2,00 (13,3 %) supera la promoción y cabe en el tope del cajero (15 %): la reemplaza.
        let c2 = cotizar(&m.c, &con_descuento(base("b"), vec![(0, 200)], 0, None), T1).unwrap();
        assert_eq!((c2.descuento_centavos, c2.lineas[0].manual, c2.falta_autorizacion), (200, true, false));
        let r = confirmar_venta(&mut m.c, &NuevaVenta { pagos: vec![efectivo(1300, 1300)], ..con_descuento(base("b"), vec![(0, 200)], 0, None) }, T1).unwrap();
        assert_eq!(descuentos(&m, r.venta_id), vec![("MANUAL".into(), None, 200)]);
        // 5,00 (33 %) supera el tope: sin autorización no se confirma; con la de la supervisora, sí.
        assert!(cotizar(&m.c, &con_descuento(base("c"), vec![(0, 500)], 0, None), T1).unwrap().falta_autorizacion);
        let sin = NuevaVenta { pagos: vec![efectivo(1000, 1000)], ..con_descuento(base("c"), vec![(0, 500)], 0, None) };
        assert!(confirmar_venta(&mut m.c, &sin, T1).is_err());
        let con = NuevaVenta { pagos: vec![efectivo(1000, 1000)], ..con_descuento(base("c"), vec![(0, 500)], 0, Some(2)) };
        confirmar_venta(&mut m.c, &con, T1).unwrap();
        // Sin motivo no hay descuento manual.
        let mut sin_motivo = con_descuento(base("d"), vec![(0, 200)], 0, None);
        sin_motivo.descuento.as_mut().unwrap().motivo = " ".into();
        assert!(cotizar(&m.c, &sin_motivo, T1).is_err());
    }

    #[test]
    fn el_descuento_al_total_se_reparte_y_dos_lineas_comparten_el_stock() {
        let mut m = mundo();
        entrada(&mut m, "A", "2027-06-30", 1, 15, "e1");
        m.c.execute("INSERT INTO tope_descuento_rol(rol, max_manual_pb, puede_autorizar) VALUES ('CAJERO', 2000, 0)", []).unwrap();
        // Caja (12,00) + 5 tabletas (7,50) = 19,50 con 1,95 al total: 1,20 y 0,75.
        let pedido = con_descuento(venta(m.turno, "v1", vec![(m.caja_x10, 1), (m.base, 5)], vec![]), vec![], 195, None);
        let cot = cotizar(&m.c, &pedido, T1).unwrap();
        assert_eq!(cot.lineas.iter().map(|l| l.descuento_centavos).collect::<Vec<_>>(), vec![120, 75]);
        let r = confirmar_venta(&mut m.c, &NuevaVenta { pagos: vec![efectivo(1755, 2000)], ..pedido }, T1).unwrap();
        assert_eq!((r.total_centavos, r.vuelto_centavos), (1755, 245));
        // Quedan 0: una línea más de 1 ya no alcanza aunque la cotización la mire por separado.
        assert!(cotizar(&m.c, &venta(m.turno, "v2", vec![(m.base, 1)], vec![]), T1).is_err());
        assert!(cotizar(&m.c, &con_descuento(venta(m.turno, "v3", vec![(m.base, 1)], vec![]), vec![(0, 10)], 10, None), T1).is_err()); // ambos a la vez
    }

    #[test]
    fn el_cliente_canjea_con_tope_y_acumula_sobre_lo_pagado() {
        let mut m = mundo();
        entrada(&mut m, "A", "2027-06-30", 1, 100, "e1");
        let d = puntos::DatosCliente { tipo_documento: "CI", numero_documento: "1", complemento: "", nombre: "Ana", telefono: None, email: None, acepta_programa: true };
        let ana = puntos::crear_cliente(&mut m.c, &d, 1, T0).unwrap();
        let cuenta = puntos::cuenta_de_cliente(&m.c, ana).unwrap().unwrap();
        let con_cliente = |mut v: NuevaVenta, canje: i64| { v.fidelidad = Some(Fidelidad { cliente_id: ana, canje_puntos: canje }); v };
        // 15 tabletas = 22,50: gana piso(2250 / 1000) = 2 puntos.
        let v1 = con_cliente(venta(m.turno, "v1", vec![(m.base, 15)], vec![efectivo(2250, 2250)]), 0);
        confirmar_venta(&mut m.c, &v1, T1).unwrap();
        assert_eq!(puntos::disponible(&m.c, cuenta, T1).unwrap(), 2);
        puntos::ajustar(&mut m.c, ana, 298, "Prueba", "aj", 1, T1).unwrap();
        // 10 tabletas = 15,00: tope 50 % = 7,50 = 75 puntos aunque tenga 300.
        let cot = cotizar(&m.c, &con_cliente(venta(m.turno, "v2", vec![(m.base, 10)], vec![]), 0), T1).unwrap();
        assert_eq!((cot.puntos_disponibles, cot.max_canje_puntos, cot.puntos_a_ganar), (Some(300), 75, 1));
        assert!(cotizar(&m.c, &con_cliente(venta(m.turno, "v2", vec![(m.base, 10)], vec![]), 76), T1).is_err());
        let v2 = con_cliente(venta(m.turno, "v2", vec![(m.base, 10)], vec![efectivo(750, 750)]), 75);
        let r = confirmar_venta(&mut m.c, &v2, T1).unwrap();
        assert_eq!(r.total_centavos, 750);
        // Pagó 7,50 en lo elegible: no llega a un punto. Quedan 300 - 75.
        assert_eq!(puntos::disponible(&m.c, cuenta, T1).unwrap(), 225);
        let (adicional, programa): (i64, Option<i64>) = m.c.query_row("SELECT descuento_adicional_centavos, programa_id FROM venta WHERE id = ?", [r.venta_id], |f| Ok((f.get(0)?, f.get(1)?))).unwrap();
        assert_eq!((adicional, programa), (750, Some(1)));
        // Sin programa no se canjea.
        let sin = venta(m.turno, "v3", vec![(m.base, 1)], vec![]);
        assert!(cotizar(&m.c, &NuevaVenta { fidelidad: Some(Fidelidad { cliente_id: 999, canje_puntos: 0 }), ..sin }, T1).is_err());
    }
}
