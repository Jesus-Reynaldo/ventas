mod aplicacion;
mod bd;
mod comandos;
mod dominio;
mod error;

use std::path::PathBuf;
use std::sync::Mutex;
use tauri::Manager;

/// Sesión abierta en esta PC (una a la vez). Vive solo en memoria; el historial queda en `sesion`.
pub struct SesionActiva {
    pub usuario_id: i64,
    pub sesion_id: i64,
    pub ultimo: std::time::Instant,
}
pub struct Sesiones(pub Mutex<Option<SesionActiva>>);

/// Conexión de la aplicación. Las escrituras se serializan con este candado.
pub struct Bd(pub Mutex<rusqlite::Connection>);

/// Ubicación de los datos y de los respaldos.
pub struct Rutas {
    pub datos: PathBuf,
    pub respaldos: PathBuf,
}

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // Carpeta de datos de la app; los respaldos van en una subcarpeta hasta que la
            // configuración (Fase 1) permita elegir otra unidad.
            let base = app.path().app_data_dir()?;
            let rutas = Rutas { datos: base.join("ventas.db"), respaldos: base.join("respaldos") };
            let mut conexion = bd::abrir(&rutas.datos)?;
            aplicacion::inicio::sembrar_minimo(&mut conexion, &comandos::ahora_utc())?;
            bd::respaldo::iniciar_diario(rutas.datos.clone(), rutas.respaldos.clone());
            app.manage(Bd(Mutex::new(conexion)));
            app.manage(Sesiones(Mutex::new(None)));
            app.manage(rutas);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            greet,
            comandos::estado_inicio,
            comandos::asistente_inicial,
            comandos::iniciar_sesion,
            comandos::cerrar_sesion,
            comandos::sesion_actual,
            comandos::cambiar_clave,
            comandos::listar_usuarios,
            comandos::listar_roles,
            comandos::crear_usuario,
            comandos::cambiar_rol_usuario,
            comandos::cambiar_estado_usuario,
            comandos::restablecer_clave_usuario,
            comandos::leer_config,
            comandos::guardar_config,
            comandos::preparacion,
            comandos::respaldar_ahora,
            comandos::turno_actual,
            comandos::abrir_turno,
            comandos::buscar_productos,
            comandos::crear_producto,
            comandos::medios_de_pago,
            comandos::cotizar_venta,
            comandos::confirmar_venta,
            comandos::listar_conteos,
            comandos::detalle_conteo,
            comandos::abrir_conteo,
            comandos::anotar_conteo,
            comandos::cerrar_conteo,
            comandos::cancelar_conteo,
            comandos::buscar_clientes,
            comandos::crear_cliente,
            comandos::editar_cliente,
            comandos::movimientos_puntos,
            comandos::ajustar_puntos,
            comandos::listar_promociones,
            comandos::crear_promocion,
            comandos::cambiar_activo_promocion,
            comandos::listar_topes_descuento,
            comandos::guardar_tope_descuento,
            comandos::resumen_turno_actual,
            comandos::registrar_movimiento_caja,
            comandos::cerrar_turno,
            comandos::ticket_venta,
            comandos::listar_existencias,
            comandos::lotes_producto,
            comandos::listar_ubicaciones,
            comandos::entrada_stock,
            comandos::ajustar_stock,
            comandos::cambiar_estado_lote,
            comandos::listar_ubicaciones_admin,
            comandos::crear_ubicacion,
            comandos::editar_ubicacion,
            comandos::cambiar_activo_ubicacion,
            comandos::trasladar_stock,
            comandos::listar_productos,
            comandos::presentaciones_producto,
            comandos::editar_producto,
            comandos::listar_laboratorios,
            comandos::crear_laboratorio,
            comandos::renombrar_laboratorio,
            comandos::cambiar_activo_laboratorio,
            comandos::crear_linea,
            comandos::renombrar_linea,
            comandos::cambiar_activo_linea,
            comandos::cambiar_activo_producto,
            comandos::nueva_presentacion,
            comandos::nuevo_codigo_barras,
            comandos::cambiar_precio,
            comandos::listar_proveedores,
            comandos::crear_proveedor,
            comandos::editar_proveedor,
            comandos::cambiar_activo_proveedor,
            comandos::listar_compras,
            comandos::detalle_compra,
            comandos::guardar_compra_borrador,
            comandos::cancelar_compra,
            comandos::confirmar_compra,
            comandos::reporte_ventas_dia,
            comandos::reporte_ventas_turno,
            comandos::reporte_utilidad,
            comandos::reporte_kardex,
            comandos::reporte_libro_compras,
            comandos::listar_por_pagar,
            comandos::pagos_compra,
            comandos::registrar_pago_proveedor,
            comandos::lotes_devolvibles_proveedor,
            comandos::registrar_devolucion_proveedor,
            comandos::listar_devoluciones_proveedor,
            comandos::listar_ventas_dia,
            comandos::detalle_venta,
            comandos::registrar_devolucion,
            comandos::anular_venta,
            comandos::pendientes_devolucion,
            comandos::reingresar_devolucion
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
