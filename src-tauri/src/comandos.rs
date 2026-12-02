//! Comandos de Tauri: validan la entrada, toman la conexión y delegan en los casos de uso.
//! Sin reglas de negocio aquí. El usuario y el punto de venta son provisionales hasta la Fase 1.

use crate::aplicacion::inicio::{PUNTO_VENTA_PROVISIONAL, UBICACION_MOSTRADOR, USUARIO_PROVISIONAL};
use crate::aplicacion::{caja, catalogo, consulta, venta};
use crate::error::{ErrorApp, Resultado};
use crate::{Bd, Rutas};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use time::{format_description::FormatItem, macros::format_description, OffsetDateTime};

const FORMATO: &[FormatItem<'static>] = format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");

/// Instante actual en UTC, como lo guarda el esquema.
pub fn ahora_utc() -> String {
    OffsetDateTime::now_utc().format(FORMATO).expect("formato válido")
}

fn con<T>(bd: &tauri::State<Bd>, f: impl FnOnce(&mut Connection) -> Resultado<T>) -> Resultado<T> {
    let mut c = bd.0.lock().map_err(|_| ErrorApp::Bd("candado envenenado".into()))?;
    f(&mut c)
}

/// Crea un respaldo del día ahora si todavía no existe uno. Devuelve su ruta.
#[tauri::command]
pub fn respaldar_ahora(bd: tauri::State<Bd>, rutas: tauri::State<Rutas>) -> Resultado<Option<String>> {
    con(&bd, |c| {
        let r = crate::bd::respaldo::respaldar_si_falta(c, &rutas.respaldos, &crate::bd::respaldo::fecha_hoy(), crate::bd::respaldo::CONSERVAR)?;
        Ok(r.map(|p| p.to_string_lossy().into_owned()))
    })
}

#[tauri::command]
pub fn turno_actual(bd: tauri::State<Bd>) -> Resultado<Option<consulta::TurnoAbierto>> {
    con(&bd, |c| consulta::turno_abierto(c, USUARIO_PROVISIONAL))
}

#[tauri::command]
pub fn abrir_turno(bd: tauri::State<Bd>, apertura_centavos: i64) -> Resultado<i64> {
    con(&bd, |c| caja::abrir_turno(c, PUNTO_VENTA_PROVISIONAL, USUARIO_PROVISIONAL, apertura_centavos, &ahora_utc()))
}

#[tauri::command]
pub fn buscar_productos(bd: tauri::State<Bd>, texto: String) -> Resultado<Vec<consulta::ItemBusqueda>> {
    con(&bd, |c| consulta::buscar(c, &texto, &ahora_utc(), 30))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductoNuevo {
    pub codigo_interno: String,
    pub nombre: String,
    pub unidad_base: String,
    pub precio_centavos: i64,
    pub codigo_barras: Option<String>,
    /// Entrada inicial opcional: lote, vencimiento (`AAAA-MM-DD`) y cantidad en unidad base.
    pub lote: Option<String>,
    pub vencimiento: Option<String>,
    pub cantidad_inicial: Option<i64>,
    /// Clave estable de esta operación (la genera la pantalla) para tolerar reintentos.
    pub clave_operacion: String,
}

/// Crea un producto de venta libre con su presentación base y, si se indica, su primer lote.
#[tauri::command]
pub fn crear_producto(bd: tauri::State<Bd>, producto: ProductoNuevo) -> Resultado<i64> {
    con(&bd, |c| {
        let vacio = |s: &Option<String>| s.as_deref().map(str::trim).filter(|t| !t.is_empty()).is_none();
        let entrada = match (&producto.lote, producto.cantidad_inicial) {
            (l, Some(cant)) if !vacio(l) => Some(catalogo::EntradaStock {
                producto_id: 0,
                numero_lote: l.as_deref().unwrap_or_default(),
                vencimiento: producto.vencimiento.as_deref().filter(|s| !s.is_empty()),
                ubicacion_id: UBICACION_MOSTRADOR,
                cantidad_base: cant,
                tipo: "SALDO_INICIAL",
                clave_operacion: &producto.clave_operacion,
            }),
            _ => None,
        };
        let p = catalogo::alta_producto(
            c,
            &catalogo::AltaProducto {
                producto: catalogo::NuevoProducto {
                    codigo_interno: &producto.codigo_interno,
                    nombre_comercial: &producto.nombre,
                    tipo: "OTRO",
                    categoria: "LIBRE",
                    es_antimicrobiano: false,
                    unidad_base: &producto.unidad_base,
                    precio_base_centavos: producto.precio_centavos,
                },
                codigo_barras: producto.codigo_barras.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                entrada,
            },
            USUARIO_PROVISIONAL,
            &ahora_utc(),
        )?;
        Ok(p.producto_id)
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineaDto {
    pub presentacion_id: i64,
    pub cantidad: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagoDto {
    pub medio_pago_id: i64,
    pub monto_centavos: i64,
    pub entregado_centavos: i64,
    pub referencia: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VentaDto {
    pub clave_operacion: String,
    pub lineas: Vec<LineaDto>,
    pub pagos: Vec<PagoDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VentaOk {
    pub venta_id: i64,
    pub numero: i64,
    pub total_centavos: i64,
    pub vuelto_centavos: i64,
    pub repetida: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MedioPago {
    pub id: i64,
    pub codigo: String,
    pub nombre: String,
    pub es_efectivo: bool,
}

#[tauri::command]
pub fn medios_de_pago(bd: tauri::State<Bd>) -> Resultado<Vec<MedioPago>> {
    con(&bd, |c| {
        let mut st = c.prepare("SELECT id, codigo, nombre, es_efectivo FROM medio_pago WHERE activo = 1 ORDER BY id")?;
        let v = st
            .query_map([], |f| Ok(MedioPago { id: f.get(0)?, codigo: f.get(1)?, nombre: f.get(2)?, es_efectivo: f.get(3)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    })
}

#[tauri::command]
pub fn confirmar_venta(bd: tauri::State<Bd>, venta: VentaDto) -> Resultado<VentaOk> {
    con(&bd, |c| {
        let turno = consulta::turno_abierto(c, USUARIO_PROVISIONAL)?
            .ok_or_else(|| ErrorApp::Validacion("Abra un turno de caja antes de vender".into()))?;
        let r = venta::confirmar_venta(
            c,
            &venta::NuevaVenta {
                clave_operacion: venta.clave_operacion,
                punto_venta_id: PUNTO_VENTA_PROVISIONAL,
                turno_id: turno.id,
                usuario_id: USUARIO_PROVISIONAL,
                lineas: venta.lineas.into_iter().map(|l| venta::LineaVenta { presentacion_id: l.presentacion_id, cantidad: l.cantidad }).collect(),
                pagos: venta
                    .pagos
                    .into_iter()
                    .map(|p| venta::PagoVenta { medio_pago_id: p.medio_pago_id, monto_centavos: p.monto_centavos, entregado_centavos: p.entregado_centavos, referencia: p.referencia })
                    .collect(),
            },
            &ahora_utc(),
        )?;
        Ok(VentaOk { venta_id: r.venta_id, numero: r.numero, total_centavos: r.total_centavos, vuelto_centavos: r.vuelto_centavos, repetida: r.repetida })
    })
}

#[tauri::command]
pub fn resumen_turno_actual(bd: tauri::State<Bd>) -> Resultado<Option<caja::ResumenTurno>> {
    con(&bd, |c| match consulta::turno_abierto(c, USUARIO_PROVISIONAL)? {
        Some(t) => Ok(Some(caja::resumen_turno(c, t.id)?)),
        None => Ok(None),
    })
}

#[tauri::command]
pub fn registrar_movimiento_caja(bd: tauri::State<Bd>, tipo: String, monto_centavos: i64, motivo: String) -> Resultado<()> {
    con(&bd, |c| {
        let t = consulta::turno_abierto(c, USUARIO_PROVISIONAL)?.ok_or_else(|| ErrorApp::Validacion("No hay un turno abierto".into()))?;
        caja::registrar_movimiento(c, t.id, &tipo, monto_centavos, &motivo, USUARIO_PROVISIONAL, &ahora_utc())
    })
}

#[tauri::command]
pub fn cerrar_turno(bd: tauri::State<Bd>, contado_centavos: i64, observacion: Option<String>) -> Resultado<caja::CierreTurno> {
    con(&bd, |c| {
        let t = consulta::turno_abierto(c, USUARIO_PROVISIONAL)?.ok_or_else(|| ErrorApp::Validacion("No hay un turno abierto".into()))?;
        caja::cerrar_turno(c, t.id, USUARIO_PROVISIONAL, contado_centavos, observacion.as_deref(), &ahora_utc())
    })
}

/// Texto del ticket de 80 mm de una venta ya confirmada.
#[tauri::command]
pub fn ticket_venta(bd: tauri::State<Bd>, venta_id: i64) -> Resultado<String> {
    con(&bd, |c| Ok(crate::dominio::ticket::renderizar(&consulta::datos_ticket(c, venta_id)?)))
}
