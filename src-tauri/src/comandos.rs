//! Comandos de Tauri: validan la entrada, toman la conexión y delegan en los casos de uso.
//! Sin reglas de negocio aquí. El usuario y el punto de venta son provisionales hasta la Fase 1.

use crate::aplicacion::inicio::{PUNTO_VENTA_PROVISIONAL, UBICACION_MOSTRADOR};
use crate::aplicacion::seguridad::{self, UsuarioSesion};
use crate::aplicacion::{caja, catalogo, compras, configuracion, consulta, conteos, cuentas_proveedor, devoluciones, laboratorios, productos, promociones, puntos, reportes, stock, ubicaciones, usuarios, venta};
use crate::error::{ErrorApp, Resultado};
use crate::{Bd, Rutas, SesionActiva, Sesiones};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use time::{format_description::FormatItem, macros::format_description, OffsetDateTime};

const FORMATO: &[FormatItem<'static>] = format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");

/// Instante actual en UTC, como lo guarda el esquema.
pub fn ahora_utc() -> String {
    OffsetDateTime::now_utc().format(FORMATO).expect("formato válido")
}

enum Requisito<'a> {
    /// Cualquier usuario con sesión; también el que debe cambiar su contraseña.
    Sesion,
    Permiso(&'a str),
}

/// Punto único de entrada de los comandos protegidos: exige sesión vigente, aplica el cierre por
/// inactividad (S2), obliga a cambiar la contraseña pendiente (U8) y comprueba el permiso (P1).
fn con_sesion<T>(
    bd: &tauri::State<Bd>,
    ses: &tauri::State<Sesiones>,
    req: Requisito,
    f: impl FnOnce(&mut Connection, &UsuarioSesion, &str) -> Resultado<T>,
) -> Resultado<T> {
    let mut c = bd.0.lock().map_err(|_| ErrorApp::Bd("candado envenenado".into()))?;
    let mut guardia = ses.0.lock().map_err(|_| ErrorApp::Bd("candado envenenado".into()))?;
    let ahora = ahora_utc();
    let activa = guardia.as_mut().ok_or(ErrorApp::NoAutenticado)?;
    let limite = Duration::from_secs(seguridad::politica(&c)?.minutos_inactividad as u64 * 60);
    if activa.ultimo.elapsed() > limite {
        seguridad::cerrar_sesion(&c, activa.sesion_id, "INACTIVIDAD", &ahora)?;
        *guardia = None;
        return Err(ErrorApp::SesionExpirada);
    }
    activa.ultimo = Instant::now();
    let (usuario_id, sesion_id) = (activa.usuario_id, activa.sesion_id);
    let usuario = seguridad::recargar(&c, usuario_id, sesion_id).inspect_err(|_| {
        let _ = seguridad::cerrar_sesion(&c, sesion_id, "CAMBIO_USUARIO", &ahora);
        *guardia = None;
    })?;
    match req {
        Requisito::Sesion => {}
        Requisito::Permiso(p) => {
            if usuario.debe_cambiar_clave {
                return Err(ErrorApp::ClavePorCambiar);
            }
            seguridad::exigir(&c, usuario_id, p, &ahora)?;
        }
    }
    f(&mut c, &usuario, &ahora)
}

fn iniciar(guardia: &mut Option<SesionActiva>, c: &Connection, u: &UsuarioSesion, ahora: &str) -> Resultado<()> {
    if let Some(previa) = guardia.take() {
        seguridad::cerrar_sesion(c, previa.sesion_id, "CAMBIO_USUARIO", ahora)?;
    }
    *guardia = Some(SesionActiva { usuario_id: u.id, sesion_id: u.sesion_id, ultimo: Instant::now() });
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EstadoInicio {
    pub requiere_asistente: bool,
    pub farmacia: String,
    pub usuario: Option<UsuarioSesion>,
}

/// Lo primero que pregunta la pantalla: ¿hay que configurar la instalación, iniciar sesión o ya hay sesión?
#[tauri::command]
pub fn estado_inicio(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<EstadoInicio> {
    let c = bd.0.lock().map_err(|_| ErrorApp::Bd("candado envenenado".into()))?;
    let guardia = ses.0.lock().map_err(|_| ErrorApp::Bd("candado envenenado".into()))?;
    let usuario = match &*guardia {
        Some(a) => seguridad::recargar(&c, a.usuario_id, a.sesion_id).ok(),
        None => None,
    };
    Ok(EstadoInicio { requiere_asistente: configuracion::requiere_asistente(&c)?, farmacia: configuracion::leer(&c)?.nombre_comercial, usuario })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AsistenteDto {
    pub nombre_administrador: String,
    pub login: String,
    pub clave: String,
    pub nombre_farmacia: String,
    pub direccion: Option<String>,
    pub ciudad: Option<String>,
    pub telefono: Option<String>,
}

#[tauri::command]
pub fn asistente_inicial(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, datos: AsistenteDto) -> Resultado<UsuarioSesion> {
    let mut c = bd.0.lock().map_err(|_| ErrorApp::Bd("candado envenenado".into()))?;
    let mut guardia = ses.0.lock().map_err(|_| ErrorApp::Bd("candado envenenado".into()))?;
    let ahora = ahora_utc();
    configuracion::asistente_inicial(
        &mut c,
        &configuracion::DatosAsistente {
            nombre_administrador: &datos.nombre_administrador, login: &datos.login, clave: &datos.clave,
            nombre_farmacia: &datos.nombre_farmacia, direccion: datos.direccion.as_deref(), ciudad: datos.ciudad.as_deref(),
            telefono: datos.telefono.as_deref(),
        },
        &ahora,
    )?;
    let u = seguridad::iniciar_sesion(&mut c, &datos.login, &datos.clave, &ahora)?;
    iniciar(&mut guardia, &c, &u, &ahora)?;
    Ok(u)
}

#[tauri::command]
pub fn iniciar_sesion(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, login: String, clave: String) -> Resultado<UsuarioSesion> {
    let mut c = bd.0.lock().map_err(|_| ErrorApp::Bd("candado envenenado".into()))?;
    let mut guardia = ses.0.lock().map_err(|_| ErrorApp::Bd("candado envenenado".into()))?;
    let ahora = ahora_utc();
    let u = seguridad::iniciar_sesion(&mut c, &login, &clave, &ahora)?;
    iniciar(&mut guardia, &c, &u, &ahora)?;
    Ok(u)
}

#[tauri::command]
pub fn cerrar_sesion(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<()> {
    let c = bd.0.lock().map_err(|_| ErrorApp::Bd("candado envenenado".into()))?;
    let mut guardia = ses.0.lock().map_err(|_| ErrorApp::Bd("candado envenenado".into()))?;
    if let Some(a) = guardia.take() {
        seguridad::cerrar_sesion(&c, a.sesion_id, "CIERRE", &ahora_utc())?;
    }
    Ok(())
}

#[tauri::command]
pub fn sesion_actual(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<UsuarioSesion> {
    con_sesion(&bd, &ses, Requisito::Sesion, |_, u, _| Ok(u.clone()))
}

#[tauri::command]
pub fn cambiar_clave(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, actual: String, nueva: String) -> Resultado<UsuarioSesion> {
    con_sesion(&bd, &ses, Requisito::Sesion, |c, u, ahora| {
        seguridad::cambiar_clave(c, u.id, &actual, &nueva, ahora)?;
        seguridad::recargar(c, u.id, u.sesion_id)
    })
}

// ---------------------------------------------------------------- Administración

#[tauri::command]
pub fn listar_usuarios(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<Vec<usuarios::FilaUsuario>> {
    con_sesion(&bd, &ses, Requisito::Permiso("usuarios.gestionar"), |c, _, ahora| usuarios::listar(c, ahora))
}

#[tauri::command]
pub fn listar_roles(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<Vec<usuarios::FilaRol>> {
    con_sesion(&bd, &ses, Requisito::Permiso("usuarios.gestionar"), |c, _, _| usuarios::listar_roles(c))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsuarioNuevoDto {
    pub nombre: String,
    pub login: String,
    pub rol: String,
    pub clave_temporal: String,
    pub matricula_profesional: Option<String>,
}

#[tauri::command]
pub fn crear_usuario(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, usuario: UsuarioNuevoDto) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("usuarios.gestionar"), |c, u, ahora| {
        usuarios::crear(
            c,
            u.id,
            &usuarios::NuevoUsuario { nombre: &usuario.nombre, login: &usuario.login, rol: &usuario.rol, clave_temporal: &usuario.clave_temporal,
                                      matricula_profesional: usuario.matricula_profesional.as_deref() },
            ahora,
        )
    })
}

#[tauri::command]
pub fn cambiar_rol_usuario(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, id: i64, rol: String, matricula: Option<String>) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("usuarios.gestionar"), |c, u, ahora| usuarios::cambiar_rol(c, u.id, id, &rol, matricula.as_deref(), ahora))
}

#[tauri::command]
pub fn cambiar_estado_usuario(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, id: i64, activo: bool) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("usuarios.gestionar"), |c, u, ahora| usuarios::cambiar_estado(c, u.id, id, activo, ahora))
}

#[tauri::command]
pub fn restablecer_clave_usuario(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, id: i64, temporal: String) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("usuarios.restablecer_clave"), |c, u, ahora| usuarios::restablecer_clave(c, u.id, id, &temporal, ahora))
}

#[tauri::command]
pub fn leer_config(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<configuracion::ConfigFarmacia> {
    con_sesion(&bd, &ses, Requisito::Permiso("config.editar"), |c, _, _| configuracion::leer(c))
}

#[tauri::command]
pub fn guardar_config(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, config: configuracion::ConfigFarmacia) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("config.editar"), |c, u, ahora| configuracion::guardar(c, u.id, &config, ahora))
}

#[tauri::command]
pub fn preparacion(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<Vec<configuracion::Problema>> {
    con_sesion(&bd, &ses, Requisito::Permiso("config.editar"), |c, _, _| configuracion::preparacion(c))
}

// ---------------------------------------------------------------- Operación

/// Crea un respaldo del día ahora si todavía no existe uno. Devuelve su ruta.
#[tauri::command]
pub fn respaldar_ahora(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, rutas: tauri::State<Rutas>) -> Resultado<Option<String>> {
    con_sesion(&bd, &ses, Requisito::Permiso("respaldo.ver"), |c, _, _| {
        let (dir, conservar) = crate::bd::respaldo::destino(c, &rutas.respaldos);
        let r = crate::bd::respaldo::respaldar_si_falta(c, &dir, &crate::bd::respaldo::fecha_hoy(), conservar)?;
        Ok(r.map(|p| p.to_string_lossy().into_owned()))
    })
}

#[tauri::command]
pub fn turno_actual(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<Option<consulta::TurnoAbierto>> {
    con_sesion(&bd, &ses, Requisito::Permiso("caja.turno_propio"), |c, u, _| consulta::turno_abierto(c, u.id))
}

#[tauri::command]
pub fn abrir_turno(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, apertura_centavos: i64) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("caja.turno_propio"), |c, u, ahora| {
        caja::abrir_turno(c, PUNTO_VENTA_PROVISIONAL, u.id, apertura_centavos, ahora)
    })
}

#[tauri::command]
pub fn buscar_productos(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, texto: String) -> Resultado<Vec<consulta::ItemBusqueda>> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.ver"), |c, _, ahora| consulta::buscar(c, &texto, ahora, 30))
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
pub fn crear_producto(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, producto: ProductoNuevo) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.editar"), |c, u, ahora| {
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
        if entrada.is_some() {
            seguridad::exigir(c, u.id, "stock.ajustar", ahora)?; // el stock inicial es una entrada de inventario
        }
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
            u.id,
            ahora,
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
    #[serde(default)]
    pub pagos: Vec<PagoDto>,
    pub descuento: Option<DescuentoDto>,
    pub cliente_id: Option<i64>,
    #[serde(default)]
    pub canje_puntos: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DescuentoLineaDto {
    /// Índice de la línea en `lineas`.
    pub linea: usize,
    pub monto_centavos: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutorizacionDto {
    pub login: String,
    pub clave: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DescuentoDto {
    #[serde(default)]
    pub por_linea: Vec<DescuentoLineaDto>,
    #[serde(default)]
    pub total_centavos: i64,
    pub motivo: String,
    /// Credenciales de quien autoriza un descuento sobre el tope; se verifican en el mismo comando.
    pub autorizacion: Option<AutorizacionDto>,
}

/// Arma la venta del dominio. `autorizado_por` ya viene verificado (o es un marcador en la cotización).
fn nueva_venta(venta: VentaDto, turno_id: i64, usuario_id: i64, autorizado_por: Option<i64>) -> venta::NuevaVenta {
    venta::NuevaVenta {
        clave_operacion: venta.clave_operacion,
        punto_venta_id: PUNTO_VENTA_PROVISIONAL,
        turno_id,
        usuario_id,
        fidelidad: venta.cliente_id.map(|cliente_id| venta::Fidelidad { cliente_id, canje_puntos: venta.canje_puntos }),
        descuento: venta.descuento.map(|d| venta::DescuentoPedido {
            por_linea: d.por_linea.iter().map(|l| (l.linea, l.monto_centavos)).collect(),
            total_centavos: d.total_centavos,
            motivo: d.motivo,
            autorizado_por,
        }),
        lineas: venta.lineas.into_iter().map(|l| venta::LineaVenta { presentacion_id: l.presentacion_id, cantidad: l.cantidad }).collect(),
        pagos: venta
            .pagos
            .into_iter()
            .map(|p| venta::PagoVenta { medio_pago_id: p.medio_pago_id, monto_centavos: p.monto_centavos, entregado_centavos: p.entregado_centavos, referencia: p.referencia })
            .collect(),
    }
}

/// Precio con promociones y descuentos, antes de cobrar. Con credenciales de autorización, cotiza como si
/// el descuento estuviera autorizado; la verificación real ocurre al confirmar.
#[tauri::command]
pub fn cotizar_venta(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, venta: VentaDto) -> Resultado<venta::Cotizacion> {
    con_sesion(&bd, &ses, Requisito::Permiso("venta.vender"), |c, u, ahora| {
        let marcador = venta.descuento.as_ref().and_then(|d| d.autorizacion.as_ref()).map(|_| -1);
        venta::cotizar(c, &nueva_venta(venta, 0, u.id, marcador), ahora)
    })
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
pub fn medios_de_pago(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<Vec<MedioPago>> {
    con_sesion(&bd, &ses, Requisito::Permiso("venta.vender"), |c, _, _| {
        let mut st = c.prepare("SELECT id, codigo, nombre, es_efectivo FROM medio_pago WHERE activo = 1 ORDER BY id")?;
        let v = st
            .query_map([], |f| Ok(MedioPago { id: f.get(0)?, codigo: f.get(1)?, nombre: f.get(2)?, es_efectivo: f.get(3)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    })
}

#[tauri::command]
pub fn confirmar_venta(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, venta: VentaDto) -> Resultado<VentaOk> {
    con_sesion(&bd, &ses, Requisito::Permiso("venta.vender"), |c, u, ahora| {
        let turno = consulta::turno_abierto(c, u.id)?
            .ok_or_else(|| ErrorApp::Validacion("Abra un turno de caja antes de vender".into()))?;
        let autorizado_por = match venta.descuento.as_ref().and_then(|d| d.autorizacion.as_ref()) {
            Some(a) => Some(seguridad::autorizar_descuento(c, u.id, &a.login, &a.clave, ahora)?),
            None => None,
        };
        let r = venta::confirmar_venta(c, &nueva_venta(venta, turno.id, u.id, autorizado_por), ahora)?;
        Ok(VentaOk { venta_id: r.venta_id, numero: r.numero, total_centavos: r.total_centavos, vuelto_centavos: r.vuelto_centavos, repetida: r.repetida })
    })
}

#[tauri::command]
pub fn resumen_turno_actual(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<Option<caja::ResumenTurno>> {
    con_sesion(&bd, &ses, Requisito::Permiso("caja.turno_propio"), |c, u, _| match consulta::turno_abierto(c, u.id)? {
        Some(t) => Ok(Some(caja::resumen_turno(c, t.id)?)),
        None => Ok(None),
    })
}

#[tauri::command]
pub fn registrar_movimiento_caja(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, tipo: String, monto_centavos: i64, motivo: String) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("caja.movimiento"), |c, u, ahora| {
        let t = consulta::turno_abierto(c, u.id)?.ok_or_else(|| ErrorApp::Validacion("No hay un turno abierto".into()))?;
        caja::registrar_movimiento(c, t.id, &tipo, monto_centavos, &motivo, u.id, ahora)
    })
}

#[tauri::command]
pub fn cerrar_turno(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, contado_centavos: i64, observacion: Option<String>) -> Resultado<caja::CierreTurno> {
    con_sesion(&bd, &ses, Requisito::Permiso("caja.turno_propio"), |c, u, ahora| {
        let t = consulta::turno_abierto(c, u.id)?.ok_or_else(|| ErrorApp::Validacion("No hay un turno abierto".into()))?;
        caja::cerrar_turno(c, t.id, u.id, contado_centavos, observacion.as_deref(), ahora)
    })
}

/// Texto del ticket de 80 mm de una venta ya confirmada.
#[tauri::command]
pub fn ticket_venta(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, venta_id: i64) -> Resultado<String> {
    con_sesion(&bd, &ses, Requisito::Permiso("venta.vender"), |c, _, _| Ok(crate::dominio::ticket::renderizar(&consulta::datos_ticket(c, venta_id)?)))
}

#[cfg(test)]
mod pruebas {
    //! Prueban la capa de comandos con una aplicación Tauri simulada: sesión, inactividad, permisos y
    //! el recorrido completo desde el primer arranque hasta una venta.
    use super::*;
    use crate::aplicacion::inicio;
    use tauri::test::{mock_app, MockRuntime};
    use tauri::{App, Manager};

    fn app() -> App<MockRuntime> {
        let app = mock_app();
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        app.manage(Bd(std::sync::Mutex::new(c)));
        app.manage(Sesiones(std::sync::Mutex::new(None)));
        app
    }

    fn asistente(app: &App<MockRuntime>) -> UsuarioSesion {
        asistente_inicial(
            app.state(), app.state(),
            AsistenteDto { nombre_administrador: "Dueño".into(), login: "dueno".into(), clave: "clave-dueno".into(), nombre_farmacia: "Farmacia Sol".into(),
                           direccion: None, ciudad: None, telefono: None },
        )
        .unwrap()
    }

    #[test]
    fn sin_sesion_no_se_puede_hacer_nada() {
        let app = app();
        assert_eq!(buscar_productos(app.state(), app.state(), "x".into()).unwrap_err().codigo(), "NO_AUTENTICADO");
        assert_eq!(listar_usuarios(app.state(), app.state()).unwrap_err().codigo(), "NO_AUTENTICADO");
        let e = estado_inicio(app.state(), app.state()).unwrap();
        assert!(e.requiere_asistente && e.usuario.is_none());
    }

    #[test]
    fn el_asistente_deja_una_sesion_de_administrador_y_no_se_repite() {
        let app = app();
        let u = asistente(&app);
        assert_eq!(u.rol, "ADMINISTRADOR");
        let e = estado_inicio(app.state(), app.state()).unwrap();
        assert!(!e.requiere_asistente && e.usuario.is_some() && e.farmacia == "Farmacia Sol");
        assert_eq!(listar_usuarios(app.state(), app.state()).unwrap().len(), 1);
        let otra = asistente_inicial(app.state(), app.state(), AsistenteDto { nombre_administrador: "X".into(), login: "x1".into(), clave: "otra-clave".into(),
            nombre_farmacia: "X".into(), direccion: None, ciudad: None, telefono: None });
        assert_eq!(otra.unwrap_err().codigo(), "VALIDACION");
    }

    #[test]
    fn cada_rol_solo_hace_lo_que_su_permiso_permite() {
        let app = app();
        asistente(&app);
        crear_usuario(app.state(), app.state(), UsuarioNuevoDto { nombre: "Ana".into(), login: "ana".into(), rol: "CAJERO".into(),
            clave_temporal: "temporal1".into(), matricula_profesional: None }).unwrap();
        cerrar_sesion(app.state(), app.state()).unwrap();
        iniciar_sesion(app.state(), app.state(), "ana".into(), "temporal1".into()).unwrap();
        // Con la contraseña temporal solo puede cambiarla.
        assert_eq!(buscar_productos(app.state(), app.state(), "".into()).unwrap_err().codigo(), "CLAVE_POR_CAMBIAR");
        let u = cambiar_clave(app.state(), app.state(), "temporal1".into(), "mi-clave-nueva".into()).unwrap();
        assert!(!u.debe_cambiar_clave);
        assert!(buscar_productos(app.state(), app.state(), "".into()).is_ok());
        assert_eq!(listar_usuarios(app.state(), app.state()).unwrap_err().codigo(), "SIN_PERMISO");
        assert_eq!(leer_config(app.state(), app.state()).unwrap_err().codigo(), "SIN_PERMISO");
        assert_eq!(registrar_movimiento_caja(app.state(), app.state(), "RETIRO".into(), 100, "x".into()).unwrap_err().codigo(), "SIN_PERMISO");
        assert_eq!(crear_producto(app.state(), app.state(), ProductoNuevo { codigo_interno: "A".into(), nombre: "A".into(), unidad_base: "u".into(),
            precio_centavos: 100, codigo_barras: None, lote: None, vencimiento: None, cantidad_inicial: None, clave_operacion: "k".into() }).unwrap_err().codigo(), "SIN_PERMISO");
        let denegadas: i64 = app.state::<Bd>().0.lock().unwrap().query_row("SELECT count(*) FROM auditoria WHERE resultado='DENEGADO' AND permiso IS NOT NULL", [], |f| f.get(0)).unwrap();
        assert_eq!(denegadas, 4);
    }

    #[test]
    fn la_inactividad_cierra_la_sesion_y_la_registra() {
        let app = app();
        asistente(&app);
        assert!(preparacion(app.state(), app.state()).is_ok());
        // Se simula que pasó más tiempo que el permitido (10 minutos).
        {
            let ses = app.state::<Sesiones>();
            let mut g = ses.0.lock().unwrap();
            g.as_mut().unwrap().ultimo = Instant::now() - Duration::from_secs(11 * 60);
        }
        assert_eq!(preparacion(app.state(), app.state()).unwrap_err().codigo(), "SESION_EXPIRADA");
        assert_eq!(preparacion(app.state(), app.state()).unwrap_err().codigo(), "NO_AUTENTICADO");
        let motivo: String = app.state::<Bd>().0.lock().unwrap().query_row("SELECT motivo_fin FROM sesion ORDER BY id DESC LIMIT 1", [], |f| f.get(0)).unwrap();
        assert_eq!(motivo, "INACTIVIDAD");
        iniciar_sesion(app.state(), app.state(), "dueno".into(), "clave-dueno".into()).unwrap();
        assert!(preparacion(app.state(), app.state()).is_ok());
    }

    #[test]
    fn un_usuario_desactivado_pierde_su_sesion_abierta_en_el_acto() {
        let app = app();
        asistente(&app);
        crear_usuario(app.state(), app.state(), UsuarioNuevoDto { nombre: "Beto".into(), login: "beto".into(), rol: "CAJERO".into(),
            clave_temporal: "temporal1".into(), matricula_profesional: None }).unwrap();
        cerrar_sesion(app.state(), app.state()).unwrap();
        iniciar_sesion(app.state(), app.state(), "beto".into(), "temporal1".into()).unwrap();
        cambiar_clave(app.state(), app.state(), "temporal1".into(), "clave-beto".into()).unwrap();
        assert!(buscar_productos(app.state(), app.state(), "".into()).is_ok());
        app.state::<Bd>().0.lock().unwrap().execute("UPDATE usuario SET activo=0 WHERE login='beto'", []).unwrap();
        assert_eq!(buscar_productos(app.state(), app.state(), "".into()).unwrap_err().codigo(), "NO_AUTENTICADO");
        assert!(app.state::<Sesiones>().0.lock().unwrap().is_none());
        let motivo: String = app.state::<Bd>().0.lock().unwrap().query_row("SELECT motivo_fin FROM sesion ORDER BY id DESC LIMIT 1", [], |f| f.get(0)).unwrap();
        assert_eq!(motivo, "CAMBIO_USUARIO");
    }

    #[test]
    fn recorrido_completo_del_primer_arranque_a_la_venta_y_al_ticket() {
        let app = app();
        asistente(&app);
        assert_eq!(turno_actual(app.state(), app.state()).unwrap().map(|t| t.id), None);
        abrir_turno(app.state(), app.state(), 5_000).unwrap();
        crear_producto(app.state(), app.state(), ProductoNuevo { codigo_interno: "AL1".into(), nombre: "Alcohol".into(), unidad_base: "frasco".into(),
            precio_centavos: 850, codigo_barras: Some("7771".into()), lote: Some("L1".into()), vencimiento: Some("2099-01-01".into()),
            cantidad_inicial: Some(10), clave_operacion: "alta-1".into() }).unwrap();
        let hallado = buscar_productos(app.state(), app.state(), "7771".into()).unwrap();
        assert_eq!((hallado.len(), hallado[0].disponible), (1, 10));
        let medios = medios_de_pago(app.state(), app.state()).unwrap();
        let v = confirmar_venta(app.state(), app.state(), VentaDto { clave_operacion: "v-1".into(),
            lineas: vec![LineaDto { presentacion_id: hallado[0].presentacion_id, cantidad: 2 }],
            pagos: vec![PagoDto { medio_pago_id: medios[0].id, monto_centavos: 1_700, entregado_centavos: 2_000, referencia: None }], descuento: None, cliente_id: None, canje_puntos: 0 }).unwrap();
        assert_eq!((v.total_centavos, v.vuelto_centavos), (1_700, 300));
        let t = ticket_venta(app.state(), app.state(), v.venta_id).unwrap();
        assert!(t.contains("Farmacia Sol") && t.contains("Alcohol") && t.contains("Cajero: Dueño"), "{t}");
        let r = resumen_turno_actual(app.state(), app.state()).unwrap().unwrap();
        assert_eq!(r.esperado_efectivo_centavos, 6_700);
        let c = cerrar_turno(app.state(), app.state(), 6_700, None).unwrap();
        assert_eq!(c.diferencia_centavos, 0);
        let sesiones: i64 = app.state::<Bd>().0.lock().unwrap().query_row("SELECT count(*) FROM sesion WHERE fin IS NULL", [], |f| f.get(0)).unwrap();
        assert_eq!(sesiones, 1);
    }
}

// ---------------------------------------------------------------- Existencias y lotes

#[tauri::command]
pub fn listar_existencias(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, texto: String, solo_alertas: bool) -> Resultado<Vec<stock::ResumenProducto>> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ver"), |c, _, ahora| stock::resumen(c, ahora, &texto, solo_alertas))
}

#[tauri::command]
pub fn lotes_producto(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, producto_id: i64) -> Resultado<Vec<stock::FilaLote>> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ver"), |c, _, ahora| stock::lotes(c, producto_id, ahora))
}

#[tauri::command]
pub fn listar_ubicaciones(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<Vec<stock::FilaUbicacion>> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ver"), |c, _, _| stock::ubicaciones(c))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntradaDto {
    pub producto_id: i64,
    pub numero_lote: String,
    pub vencimiento: Option<String>,
    pub ubicacion_id: i64,
    pub cantidad: i64,
    pub clave_operacion: String,
}

/// Carga de saldo inicial de un producto existente. Devuelve el id del lote.
#[tauri::command]
pub fn entrada_stock(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, entrada: EntradaDto) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ajustar"), |c, u, ahora| {
        stock::entrada_saldo_inicial(
            c,
            &catalogo::EntradaStock {
                producto_id: entrada.producto_id,
                numero_lote: &entrada.numero_lote,
                vencimiento: entrada.vencimiento.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                ubicacion_id: entrada.ubicacion_id,
                cantidad_base: entrada.cantidad,
                tipo: "SALDO_INICIAL",
                clave_operacion: &entrada.clave_operacion,
            },
            u.id,
            ahora,
        )
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AjusteDto {
    pub lote_id: i64,
    pub ubicacion_id: i64,
    pub tipo: String,
    pub cantidad: i64,
    pub motivo: Option<String>,
    pub clave_operacion: String,
}

#[tauri::command]
pub fn ajustar_stock(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, ajuste: AjusteDto) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ajustar"), |c, u, ahora| {
        stock::ajustar(
            c,
            &stock::Ajuste {
                lote_id: ajuste.lote_id,
                ubicacion_id: ajuste.ubicacion_id,
                tipo: &ajuste.tipo,
                cantidad: ajuste.cantidad,
                motivo: ajuste.motivo.as_deref(),
                clave_operacion: &ajuste.clave_operacion,
            },
            u.id,
            ahora,
        )
    })
}

#[tauri::command]
pub fn cambiar_estado_lote(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, lote_id: i64, estado: String, motivo: String) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.lote_estado"), |c, u, ahora| {
        let puede_reactivar = seguridad::permisos_de(c, u.id)?.contains("stock.reactivar_retirado");
        stock::cambiar_estado_lote(c, lote_id, &estado, &motivo, puede_reactivar, u.id, ahora)
    })
}

#[tauri::command]
pub fn listar_ubicaciones_admin(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<Vec<ubicaciones::FilaUbicacionAdmin>> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ver"), |c, _, _| ubicaciones::listar(c))
}

#[tauri::command]
pub fn crear_ubicacion(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, nombre: String, tipo: String, permite_venta: bool) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ajustar"), |c, u, ahora| ubicaciones::crear(c, &nombre, &tipo, permite_venta, u.id, ahora))
}

#[tauri::command]
pub fn editar_ubicacion(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, ubicacion_id: i64, nombre: String, tipo: String, permite_venta: bool) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ajustar"), |c, u, ahora| ubicaciones::editar(c, ubicacion_id, &nombre, &tipo, permite_venta, u.id, ahora))
}

#[tauri::command]
pub fn cambiar_activo_ubicacion(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, ubicacion_id: i64, activo: bool) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ajustar"), |c, u, ahora| ubicaciones::cambiar_activo(c, ubicacion_id, activo, u.id, ahora))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrasladoDto {
    pub lote_id: i64,
    pub desde_ubicacion_id: i64,
    pub hacia_ubicacion_id: i64,
    pub cantidad: i64,
    pub motivo: Option<String>,
    pub clave_operacion: String,
}

#[tauri::command]
pub fn trasladar_stock(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, traslado: TrasladoDto) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ajustar"), |c, u, ahora| {
        ubicaciones::trasladar(
            c,
            &ubicaciones::Traslado {
                lote_id: traslado.lote_id,
                desde_ubicacion_id: traslado.desde_ubicacion_id,
                hacia_ubicacion_id: traslado.hacia_ubicacion_id,
                cantidad: traslado.cantidad,
                motivo: traslado.motivo.as_deref(),
                clave_operacion: &traslado.clave_operacion,
            },
            u.id,
            ahora,
        )
    })
}

// ---------------------------------------------------------------- Catálogo: consulta y edición

#[tauri::command]
pub fn listar_productos(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, texto: String, incluir_inactivos: bool) -> Resultado<Vec<productos::FilaProducto>> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.ver"), |c, _, ahora| productos::listar(c, ahora, &texto, incluir_inactivos))
}

#[tauri::command]
pub fn presentaciones_producto(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, producto_id: i64) -> Resultado<Vec<productos::FilaPresentacion>> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.ver"), |c, _, ahora| productos::presentaciones(c, producto_id, ahora))
}

#[tauri::command]
pub fn editar_producto(
    bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, producto_id: i64, version: i64, nombre: String, stock_minimo: i64, dias_alerta_venc: i64,
    laboratorio_id: Option<i64>, linea_id: Option<i64>,
) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.editar"), |c, u, ahora| {
        productos::editar(c, producto_id, version, &productos::Cambios { nombre: &nombre, stock_minimo, dias_alerta_venc, laboratorio_id, linea_id }, u.id, ahora)
    })
}

#[tauri::command]
pub fn listar_laboratorios(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, incluir_inactivos: bool) -> Resultado<Vec<laboratorios::FilaLaboratorio>> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.ver"), |c, _, _| laboratorios::listar(c, incluir_inactivos))
}

#[tauri::command]
pub fn crear_laboratorio(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, nombre: String) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.editar"), |c, u, ahora| laboratorios::crear_laboratorio(c, &nombre, u.id, ahora))
}

#[tauri::command]
pub fn renombrar_laboratorio(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, laboratorio_id: i64, nombre: String) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.editar"), |c, u, ahora| laboratorios::renombrar_laboratorio(c, laboratorio_id, &nombre, u.id, ahora))
}

#[tauri::command]
pub fn cambiar_activo_laboratorio(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, laboratorio_id: i64, activo: bool) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.editar"), |c, u, ahora| laboratorios::cambiar_activo_laboratorio(c, laboratorio_id, activo, u.id, ahora))
}

#[tauri::command]
pub fn crear_linea(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, laboratorio_id: i64, nombre: String) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.editar"), |c, u, ahora| laboratorios::crear_linea(c, laboratorio_id, &nombre, u.id, ahora))
}

#[tauri::command]
pub fn renombrar_linea(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, linea_id: i64, nombre: String) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.editar"), |c, u, ahora| laboratorios::renombrar_linea(c, linea_id, &nombre, u.id, ahora))
}

#[tauri::command]
pub fn cambiar_activo_linea(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, linea_id: i64, activo: bool) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.editar"), |c, u, ahora| laboratorios::cambiar_activo_linea(c, linea_id, activo, u.id, ahora))
}

#[tauri::command]
pub fn cambiar_activo_producto(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, producto_id: i64, activo: bool) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.editar"), |c, u, ahora| productos::cambiar_activo(c, producto_id, activo, u.id, ahora))
}

#[tauri::command]
pub fn nueva_presentacion(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, producto_id: i64, nombre: String, factor: i64, precio_centavos: i64) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.editar"), |c, u, ahora| {
        productos::nueva_presentacion(c, producto_id, &nombre, factor, precio_centavos, u.id, ahora)
    })
}

#[tauri::command]
pub fn nuevo_codigo_barras(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, presentacion_id: i64, codigo: String) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.editar"), |c, _, _| productos::nuevo_codigo_barras(c, presentacion_id, &codigo))
}

#[tauri::command]
pub fn cambiar_precio(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, presentacion_id: i64, precio_centavos: i64) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.precios"), |c, u, ahora| catalogo::cambiar_precio(c, presentacion_id, precio_centavos, u.id, ahora))
}

// ---------------------------------------------------------------- Proveedores y compras

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProveedorDto {
    pub nombre: String,
    pub nit: Option<String>,
    pub telefono: Option<String>,
    pub email: Option<String>,
}

impl ProveedorDto {
    fn datos(&self) -> compras::DatosProveedor<'_> {
        compras::DatosProveedor { nombre: &self.nombre, nit: self.nit.as_deref(), telefono: self.telefono.as_deref(), email: self.email.as_deref() }
    }
}

#[tauri::command]
pub fn listar_proveedores(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, incluir_inactivos: bool) -> Resultado<Vec<compras::FilaProveedor>> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.registrar"), |c, _, _| compras::listar_proveedores(c, incluir_inactivos))
}

#[tauri::command]
pub fn crear_proveedor(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, proveedor: ProveedorDto) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.registrar"), |c, u, ahora| compras::crear_proveedor(c, &proveedor.datos(), u.id, ahora))
}

#[tauri::command]
pub fn editar_proveedor(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, proveedor_id: i64, proveedor: ProveedorDto) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.registrar"), |c, u, ahora| compras::editar_proveedor(c, proveedor_id, &proveedor.datos(), u.id, ahora))
}

#[tauri::command]
pub fn cambiar_activo_proveedor(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, proveedor_id: i64, activo: bool) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.registrar"), |c, u, ahora| compras::cambiar_activo_proveedor(c, proveedor_id, activo, u.id, ahora))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompraDto {
    pub proveedor_id: i64,
    pub doc_tipo: String,
    pub doc_numero: String,
    pub doc_autorizacion: Option<String>,
    pub doc_fecha: String,
    pub total_documento_centavos: i64,
    #[serde(default)]
    pub descuento_global_centavos: i64,
    pub condicion: String,
    pub pagar_hasta: Option<String>,
    pub observacion: Option<String>,
    pub lineas: Vec<LineaCompraDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineaCompraDto {
    pub presentacion_id: i64,
    pub cantidad: i64,
    pub bonificacion: i64,
    pub costo_bruto_centavos: i64,
    pub descuento_centavos: i64,
    pub temperatura_dc: Option<i64>,
}

// ---------------------------------------------------------------- Conteo físico

#[tauri::command]
pub fn listar_conteos(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<Vec<conteos::FilaConteo>> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ver"), |c, _, _| conteos::listar(c))
}

#[tauri::command]
pub fn detalle_conteo(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, conteo_id: i64) -> Resultado<conteos::DetalleConteo> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ver"), |c, _, _| conteos::detalle(c, conteo_id))
}

#[tauri::command]
pub fn abrir_conteo(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, ubicacion_id: i64) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ajustar"), |c, u, ahora| conteos::abrir(c, ubicacion_id, u.id, ahora))
}

#[tauri::command]
pub fn anotar_conteo(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, conteo_id: i64, lote_id: i64, contado: Option<i64>) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ajustar"), |c, _, _| conteos::anotar(c, conteo_id, lote_id, contado))
}

#[tauri::command]
pub fn cerrar_conteo(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, conteo_id: i64, motivo: String) -> Resultado<conteos::CierreConteo> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ajustar"), |c, u, ahora| conteos::cerrar(c, conteo_id, &motivo, u.id, ahora))
}

#[tauri::command]
pub fn cancelar_conteo(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, conteo_id: i64) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ajustar"), |c, u, ahora| conteos::cancelar(c, conteo_id, u.id, ahora))
}

// ---------------------------------------------------------------- Clientes y puntos

#[tauri::command]
pub fn buscar_clientes(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, texto: String) -> Resultado<Vec<puntos::FilaCliente>> {
    con_sesion(&bd, &ses, Requisito::Permiso("venta.vender"), |c, _, ahora| puntos::buscar_clientes(c, &texto, ahora))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClienteDto {
    pub tipo_documento: String,
    pub numero_documento: String,
    #[serde(default)]
    pub complemento: String,
    pub nombre: String,
    pub telefono: Option<String>,
    pub email: Option<String>,
    pub acepta_programa: bool,
}

impl ClienteDto {
    fn datos(&self) -> puntos::DatosCliente<'_> {
        puntos::DatosCliente {
            tipo_documento: &self.tipo_documento, numero_documento: &self.numero_documento, complemento: &self.complemento, nombre: &self.nombre,
            telefono: self.telefono.as_deref(), email: self.email.as_deref(), acepta_programa: self.acepta_programa,
        }
    }
}

#[tauri::command]
pub fn crear_cliente(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, cliente: ClienteDto) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("venta.vender"), |c, u, ahora| puntos::crear_cliente(c, &cliente.datos(), u.id, ahora))
}

#[tauri::command]
pub fn editar_cliente(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, cliente_id: i64, cliente: ClienteDto) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("venta.vender"), |c, u, ahora| puntos::editar_cliente(c, cliente_id, &cliente.datos(), u.id, ahora))
}

#[tauri::command]
pub fn movimientos_puntos(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, cliente_id: i64) -> Resultado<Vec<puntos::FilaMovimientoPuntos>> {
    con_sesion(&bd, &ses, Requisito::Permiso("venta.vender"), |c, _, _| puntos::movimientos(c, cliente_id))
}

#[tauri::command]
pub fn ajustar_puntos(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, cliente_id: i64, puntos: i64, motivo: String, clave_operacion: String) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("fidelidad.ajustar"), |c, u, ahora| self::puntos::ajustar(c, cliente_id, puntos, &motivo, &clave_operacion, u.id, ahora))
}

// ---------------------------------------------------------------- Promociones y topes de descuento

#[tauri::command]
pub fn listar_promociones(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, incluir_inactivas: bool) -> Resultado<Vec<promociones::FilaPromocion>> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.ver"), |c, _, _| promociones::listar(c, incluir_inactivas))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromocionDto {
    pub nombre: String,
    pub tipo: String,
    pub porcentaje_pb: Option<i64>,
    pub monto_centavos: Option<i64>,
    pub cantidad_minima: i64,
    pub solo_clientes: bool,
    pub vigente_desde: String,
    pub vigente_hasta: Option<String>,
    pub alcances: Vec<promociones::Alcance>,
}

#[tauri::command]
pub fn crear_promocion(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, promocion: PromocionDto) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.precios"), |c, u, ahora| {
        promociones::crear(
            c,
            &promociones::NuevaPromocion {
                nombre: &promocion.nombre,
                tipo: &promocion.tipo,
                porcentaje_pb: promocion.porcentaje_pb,
                monto_centavos: promocion.monto_centavos,
                cantidad_minima: promocion.cantidad_minima,
                solo_clientes: promocion.solo_clientes,
                vigente_desde: &promocion.vigente_desde,
                vigente_hasta: promocion.vigente_hasta.as_deref().filter(|s| !s.is_empty()),
                alcances: &promocion.alcances,
            },
            u.id,
            ahora,
        )
    })
}

#[tauri::command]
pub fn cambiar_activo_promocion(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, promocion_id: i64, activo: bool) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("catalogo.precios"), |c, u, ahora| promociones::cambiar_activo(c, promocion_id, activo, u.id, ahora))
}

#[tauri::command]
pub fn listar_topes_descuento(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<Vec<promociones::FilaTope>> {
    con_sesion(&bd, &ses, Requisito::Permiso("roles.gestionar"), |c, _, _| promociones::topes(c))
}

#[tauri::command]
pub fn guardar_tope_descuento(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, rol: String, max_manual_pb: i64, puede_autorizar: bool) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("roles.gestionar"), |c, u, ahora| promociones::guardar_tope(c, &rol, max_manual_pb, puede_autorizar, u.id, ahora))
}

// ---------------------------------------------------------------- Reportes

#[tauri::command]
pub fn reporte_ventas_dia(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, desde: String, hasta: String) -> Resultado<Vec<reportes::VentasDia>> {
    con_sesion(&bd, &ses, Requisito::Permiso("reportes.ver"), |c, _, _| reportes::ventas_por_dia(c, &desde, &hasta))
}

#[tauri::command]
pub fn reporte_ventas_turno(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, desde: String, hasta: String) -> Resultado<Vec<reportes::VentasTurno>> {
    con_sesion(&bd, &ses, Requisito::Permiso("reportes.ver"), |c, _, _| reportes::ventas_por_turno(c, &desde, &hasta))
}

#[tauri::command]
pub fn reporte_utilidad(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, desde: String, hasta: String) -> Resultado<Vec<reportes::UtilidadProducto>> {
    con_sesion(&bd, &ses, Requisito::Permiso("reportes.costos"), |c, _, _| reportes::utilidad(c, &desde, &hasta))
}

#[tauri::command]
pub fn reporte_kardex(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, producto_id: i64, desde: String, hasta: String) -> Resultado<reportes::Kardex> {
    con_sesion(&bd, &ses, Requisito::Permiso("reportes.costos"), |c, _, _| reportes::kardex(c, producto_id, &desde, &hasta))
}

#[tauri::command]
pub fn reporte_libro_compras(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, desde: String, hasta: String) -> Resultado<Vec<reportes::FilaLibroCompras>> {
    con_sesion(&bd, &ses, Requisito::Permiso("reportes.costos"), |c, _, _| reportes::libro_compras(c, &desde, &hasta))
}

// ---------------------------------------------------------------- Pagos y devoluciones al proveedor

#[tauri::command]
pub fn listar_por_pagar(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, solo_pendientes: bool) -> Resultado<Vec<cuentas_proveedor::FilaPorPagar>> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.pagos"), |c, _, ahora| cuentas_proveedor::por_pagar(c, ahora, solo_pendientes))
}

#[tauri::command]
pub fn pagos_compra(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, compra_id: i64) -> Resultado<Vec<cuentas_proveedor::FilaPago>> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.pagos"), |c, _, _| cuentas_proveedor::pagos(c, compra_id))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagoProveedorDto {
    pub compra_id: i64,
    pub monto_centavos: i64,
    pub medio_pago_id: i64,
    pub referencia: Option<String>,
    pub observacion: Option<String>,
}

#[tauri::command]
pub fn registrar_pago_proveedor(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, pago: PagoProveedorDto) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.pagos"), |c, u, ahora| {
        cuentas_proveedor::registrar_pago(
            c,
            &cuentas_proveedor::NuevoPago {
                compra_id: pago.compra_id,
                monto_centavos: pago.monto_centavos,
                medio_pago_id: pago.medio_pago_id,
                referencia: pago.referencia.as_deref(),
                observacion: pago.observacion.as_deref(),
            },
            u.id,
            ahora,
        )
    })
}

#[tauri::command]
pub fn lotes_devolvibles_proveedor(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, proveedor_id: i64, compra_id: Option<i64>) -> Resultado<Vec<cuentas_proveedor::LoteDevolvible>> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.pagos"), |c, _, _| cuentas_proveedor::lotes_devolvibles(c, proveedor_id, compra_id))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoteADevolverDto {
    pub lote_id: i64,
    pub ubicacion_id: i64,
    pub cantidad: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevolucionProveedorDto {
    pub proveedor_id: i64,
    pub compra_id: Option<i64>,
    pub motivo: String,
    pub documento: String,
    pub credito_centavos: i64,
    pub observacion: Option<String>,
    pub lotes: Vec<LoteADevolverDto>,
    pub clave_operacion: String,
}

#[tauri::command]
pub fn registrar_devolucion_proveedor(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, devolucion: DevolucionProveedorDto) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.pagos"), |c, u, ahora| {
        cuentas_proveedor::registrar_devolucion(
            c,
            &cuentas_proveedor::NuevaDevolucionProveedor {
                proveedor_id: devolucion.proveedor_id,
                compra_id: devolucion.compra_id,
                motivo: &devolucion.motivo,
                documento: &devolucion.documento,
                credito_centavos: devolucion.credito_centavos,
                observacion: devolucion.observacion.as_deref(),
                lotes: devolucion.lotes.iter().map(|l| cuentas_proveedor::LoteADevolver { lote_id: l.lote_id, ubicacion_id: l.ubicacion_id, cantidad: l.cantidad }).collect(),
                clave_operacion: &devolucion.clave_operacion,
            },
            u.id,
            ahora,
        )
    })
}

#[tauri::command]
pub fn listar_devoluciones_proveedor(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, proveedor_id: Option<i64>) -> Resultado<Vec<cuentas_proveedor::FilaDevolucionProveedor>> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.pagos"), |c, _, _| cuentas_proveedor::listar_devoluciones(c, proveedor_id))
}

#[tauri::command]
pub fn listar_compras(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, estado: Option<String>) -> Resultado<Vec<compras::FilaCompra>> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.registrar"), |c, _, _| compras::listar(c, estado.as_deref()))
}

#[tauri::command]
pub fn detalle_compra(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, compra_id: i64) -> Resultado<compras::DetalleCompra> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.registrar"), |c, _, _| compras::detalle(c, compra_id))
}

/// Crea (sin `compra_id`) o reemplaza un borrador de compra. No mueve stock.
#[tauri::command]
pub fn guardar_compra_borrador(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, compra_id: Option<i64>, compra: CompraDto) -> Resultado<i64> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.registrar"), |c, u, ahora| {
        let lineas: Vec<compras::LineaNueva> = compra
            .lineas
            .iter()
            .map(|l| compras::LineaNueva {
                presentacion_id: l.presentacion_id,
                cantidad: l.cantidad,
                bonificacion: l.bonificacion,
                costo_bruto_centavos: l.costo_bruto_centavos,
                descuento_centavos: l.descuento_centavos,
                temperatura_dc: l.temperatura_dc,
            })
            .collect();
        compras::guardar_borrador(
            c,
            compra_id,
            &compras::Cabecera {
                proveedor_id: compra.proveedor_id,
                doc_tipo: &compra.doc_tipo,
                doc_numero: &compra.doc_numero,
                doc_autorizacion: compra.doc_autorizacion.as_deref(),
                doc_fecha: &compra.doc_fecha,
                total_documento_centavos: compra.total_documento_centavos,
                descuento_global_centavos: compra.descuento_global_centavos,
                condicion: &compra.condicion,
                pagar_hasta: compra.pagar_hasta.as_deref(),
                observacion: compra.observacion.as_deref(),
            },
            &lineas,
            u.id,
            ahora,
        )
    })
}

#[tauri::command]
pub fn cancelar_compra(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, compra_id: i64) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.registrar"), |c, u, ahora| compras::cancelar(c, compra_id, u.id, ahora))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecepcionDto {
    pub linea: i64,
    pub ubicacion_id: i64,
    pub lotes: Vec<LoteRecibidoDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoteRecibidoDto {
    pub numero: String,
    pub vencimiento: Option<String>,
    pub cantidad_base: i64,
}

/// Recibe los lotes y confirma la compra. `excepcion_motivo` autoriza vida útil corta o un salto de costo.
#[tauri::command]
pub fn confirmar_compra(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, compra_id: i64, recepcion: Vec<RecepcionDto>, excepcion_motivo: Option<String>) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("compras.confirmar"), |c, u, ahora| {
        let r: Vec<compras::Recepcion> = recepcion
            .iter()
            .map(|r| compras::Recepcion {
                linea: r.linea,
                ubicacion_id: r.ubicacion_id,
                lotes: r.lotes.iter().map(|l| compras::LoteRecibido { numero: &l.numero, vencimiento: l.vencimiento.as_deref(), cantidad_base: l.cantidad_base }).collect(),
            })
            .collect();
        compras::confirmar(c, compra_id, &r, excepcion_motivo.as_deref(), u.id, ahora)
    })
}

// ---------------------------------------------------------------- Devoluciones y anulaciones

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevolucionDto {
    pub clave_operacion: String,
    pub venta_id: i64,
    pub motivo: String,
    pub lineas: Vec<LineaDevolucionDto>,
    pub medio_pago_id: Option<i64>,
    pub referencia: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineaDevolucionDto {
    pub venta_detalle_id: i64,
    pub cantidad: i64,
}

fn registrar_devolucion_como(bd: &tauri::State<Bd>, ses: &tauri::State<Sesiones>, permiso: &'static str, tipo: &'static str, d: DevolucionDto) -> Resultado<devoluciones::DevolucionRegistrada> {
    con_sesion(bd, ses, Requisito::Permiso(permiso), |c, u, ahora| {
        devoluciones::registrar(
            c,
            &devoluciones::DevolucionNueva {
                clave_operacion: &d.clave_operacion,
                venta_id: d.venta_id,
                tipo,
                motivo: &d.motivo,
                lineas: d.lineas.iter().map(|l| devoluciones::LineaDevuelta { venta_detalle_id: l.venta_detalle_id, cantidad: l.cantidad }).collect(),
                medio_pago_id: d.medio_pago_id,
                referencia: d.referencia.as_deref(),
                autorizado_por: None,
            },
            u.id,
            ahora,
        )
    })
}

/// Ventas de un día local, para elegir la que se devuelve o anula.
#[tauri::command]
pub fn listar_ventas_dia(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, fecha_local: String) -> Resultado<Vec<devoluciones::FilaVenta>> {
    con_sesion(&bd, &ses, Requisito::Permiso("venta.devolver"), |c, _, _| devoluciones::listar_ventas(c, &fecha_local))
}

#[tauri::command]
pub fn detalle_venta(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, venta_id: i64) -> Resultado<devoluciones::DetalleVenta> {
    con_sesion(&bd, &ses, Requisito::Permiso("venta.devolver"), |c, _, _| devoluciones::detalle_venta(c, venta_id))
}

/// Devuelve parte o todo lo vendido; reembolsa por el medio indicado y regresa el stock a Devoluciones.
#[tauri::command]
pub fn registrar_devolucion(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, devolucion: DevolucionDto) -> Resultado<devoluciones::DevolucionRegistrada> {
    registrar_devolucion_como(&bd, &ses, "venta.devolver", "DEVOLUCION", devolucion)
}

/// Anula la venta completa (las líneas se ignoran). Pide su propio permiso.
#[tauri::command]
pub fn anular_venta(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, devolucion: DevolucionDto) -> Resultado<devoluciones::DevolucionRegistrada> {
    registrar_devolucion_como(&bd, &ses, "venta.anular", "ANULACION", devolucion)
}

/// Lo devuelto que espera revisión en la ubicación Devoluciones.
#[tauri::command]
pub fn pendientes_devolucion(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>) -> Resultado<Vec<devoluciones::PendienteRevision>> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ajustar"), |c, _, ahora| devoluciones::pendientes_de_revision(c, ahora))
}

/// Pasa lo devuelto y revisado de Devoluciones a una ubicación de venta.
#[tauri::command]
pub fn reingresar_devolucion(bd: tauri::State<Bd>, ses: tauri::State<Sesiones>, lote_id: i64, hacia_ubicacion_id: i64, cantidad: i64, clave_operacion: String) -> Resultado<()> {
    con_sesion(&bd, &ses, Requisito::Permiso("stock.ajustar"), |c, u, ahora| devoluciones::reingresar(c, lote_id, hacia_ubicacion_id, cantidad, &clave_operacion, u.id, ahora))
}
