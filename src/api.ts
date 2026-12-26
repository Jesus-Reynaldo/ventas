import { invoke } from "@tauri-apps/api/core";

/** Error tipado que devuelve el backend: el código es estable, el mensaje va en español. */
export interface ErrorApp {
  codigo: string;
  mensaje: string;
}

/** Evento que se emite cuando el backend dice que ya no hay sesión (inactividad o cierre); App vuelve al acceso. */
export const SESION_PERDIDA = "ventas:sesion-perdida";

/** Todas las llamadas al backend pasan por aquí para detectar la sesión perdida en un solo lugar. */
async function llamar<T>(comando: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(comando, args);
  } catch (e) {
    const codigo = (e as Partial<ErrorApp> | null)?.codigo;
    if (codigo === "SESION_EXPIRADA" || codigo === "NO_AUTENTICADO") window.dispatchEvent(new Event(SESION_PERDIDA));
    throw e;
  }
}

export function mensajeDeError(e: unknown): string {
  if (e && typeof e === "object" && "mensaje" in e) return String((e as ErrorApp).mensaje);
  if (!("__TAURI_INTERNALS__" in window)) {
    return "Esta página está abierta en un navegador. Use la ventana de la aplicación (npm run tauri dev), no localhost:1420.";
  }
  const detalle = e instanceof Error ? e.message : typeof e === "string" ? e : "";
  return detalle ? `Ocurrió un error inesperado: ${detalle}` : "Ocurrió un error inesperado";
}

export interface ItemBusqueda {
  presentacionId: number;
  productoId: number;
  nombre: string;
  presentacion: string;
  factor: number;
  precioCentavos: number | null;
  disponible: number;
  requiereReceta: boolean;
}

export interface Turno {
  id: number;
  abiertoEn: string;
  aperturaCentavos: number;
}

export interface MedioPago {
  id: number;
  codigo: string;
  nombre: string;
  esEfectivo: boolean;
}

export interface VentaOk {
  ventaId: number;
  numero: number;
  totalCentavos: number;
  vueltoCentavos: number;
  repetida: boolean;
}

export interface LineaCotizada {
  descripcion: string;
  cantidad: number;
  brutoCentavos: number;
  descuentoCentavos: number;
  netoCentavos: number;
  promociones: string[];
  manual: boolean;
}

export interface Cotizacion {
  lineas: LineaCotizada[];
  brutoCentavos: number;
  descuentoCentavos: number;
  totalCentavos: number;
  faltaAutorizacion: boolean;
  canjeCentavos: number;
  puntosDisponibles: number | null;
  maxCanjePuntos: number;
  puntosAGanar: number;
}

export interface FilaConteo {
  conteoId: number;
  ubicacion: string;
  estado: "ABIERTO" | "CERRADO" | "CANCELADO";
  creadoPor: string;
  creadoEn: string;
  cerradoEn: string | null;
  observacion: string | null;
  lineas: number;
  contadas: number;
  diferenciaNeta: number;
}

export interface LineaConteo {
  loteId: number;
  producto: string;
  unidadBase: string;
  numero: string;
  vencimiento: string | null;
  sistema: number;
  contado: number | null;
  ajustado: boolean;
}

export interface CierreConteo {
  ajustes: number;
  sobrante: number;
  faltante: number;
}

export type TipoDocumento = "CI" | "NIT" | "PASAPORTE" | "OTRO";

export interface FilaCliente {
  clienteId: number;
  tipoDocumento: TipoDocumento;
  numeroDocumento: string;
  complemento: string;
  nombre: string;
  telefono: string | null;
  email: string | null;
  aceptaPrograma: boolean;
  activo: boolean;
  puntosDisponibles: number | null;
}

export interface ClienteNuevo {
  tipoDocumento: TipoDocumento;
  numeroDocumento: string;
  complemento?: string;
  nombre: string;
  telefono?: string;
  email?: string;
  aceptaPrograma: boolean;
}

export interface FilaMovimientoPuntos {
  fechaHora: string;
  tipo: string;
  puntos: number;
  venceEl: string | null;
  ventaNumero: number | null;
  motivo: string | null;
  usuario: string;
}

export interface DescuentoVenta {
  porLinea?: { linea: number; montoCentavos: number }[];
  totalCentavos?: number;
  motivo: string;
  autorizacion?: { login: string; clave: string };
}

export interface PedidoVenta {
  claveOperacion: string;
  lineas: { presentacionId: number; cantidad: number }[];
  pagos: { medioPagoId: number; montoCentavos: number; entregadoCentavos: number; referencia?: string }[];
  descuento?: DescuentoVenta;
  clienteId?: number;
  canjePuntos?: number;
}

export type TipoPromocion = "PORCENTAJE" | "MONTO_FIJO" | "VENCIMIENTO_LOTE";
export type TipoAlcance = "PRODUCTO" | "PRESENTACION" | "LABORATORIO" | "CATEGORIA" | "LOTE";

export interface AlcancePromocion {
  tipo: TipoAlcance;
  id: number;
  descripcion?: string;
}

export interface FilaPromocion {
  promocionId: number;
  nombre: string;
  tipo: TipoPromocion;
  porcentajePb: number | null;
  montoCentavos: number | null;
  cantidadMinima: number;
  soloClientes: boolean;
  vigenteDesde: string;
  vigenteHasta: string | null;
  activo: boolean;
  usada: boolean;
  alcances: AlcancePromocion[];
}

export interface PromocionNueva {
  nombre: string;
  tipo: TipoPromocion;
  porcentajePb: number | null;
  montoCentavos: number | null;
  cantidadMinima: number;
  soloClientes: boolean;
  vigenteDesde: string;
  vigenteHasta?: string;
  alcances: AlcancePromocion[];
}

export interface FilaTope {
  rol: string;
  nombre: string;
  maxManualPb: number;
  puedeAutorizar: boolean;
}

export interface ProductoNuevo {
  codigoInterno: string;
  nombre: string;
  unidadBase: string;
  precioCentavos: number;
  codigoBarras?: string;
  lote?: string;
  vencimiento?: string;
  cantidadInicial?: number;
  claveOperacion: string;
}

export interface ResumenTurno {
  turnoId: number;
  aperturaCentavos: number;
  ventas: number;
  totalVentasCentavos: number;
  porMedio: { medio: string; cobradoCentavos: number }[];
  esperadoEfectivoCentavos: number;
}

export interface CierreTurno {
  esperadoCentavos: number;
  contadoCentavos: number;
  diferenciaCentavos: number;
}

export interface UsuarioSesion {
  id: number;
  sesionId: number;
  nombre: string;
  login: string;
  rol: string;
  debeCambiarClave: boolean;
  permisos: string[];
}

export interface EstadoInicio {
  requiereAsistente: boolean;
  farmacia: string;
  usuario: UsuarioSesion | null;
}

export interface DatosAsistente {
  nombreAdministrador: string;
  login: string;
  clave: string;
  nombreFarmacia: string;
  direccion?: string;
  ciudad?: string;
  telefono?: string;
}

export interface FilaUsuario {
  id: number;
  nombre: string;
  login: string | null;
  rol: string;
  activo: boolean;
  matriculaProfesional: string | null;
  ultimoAcceso: string | null;
  bloqueado: boolean;
}

export interface FilaRol {
  codigo: string;
  nombre: string;
  esSistema: boolean;
  activo: boolean;
  permisos: string[];
}

export interface UsuarioNuevo {
  nombre: string;
  login: string;
  rol: string;
  claveTemporal: string;
  matriculaProfesional?: string;
}

export interface ConfigFarmacia {
  nombreComercial: string;
  direccion: string | null;
  ciudad: string | null;
  telefono: string | null;
  leyendaTicket: string | null;
  anchoTicketMm: number;
  rutaRespaldos: string | null;
  respaldosConservar: number;
  minutosInactividad: number;
  maxIntentosClave: number;
  minutosBloqueoClave: number;
  largoMinimoClave: number;
}

export interface Problema {
  problema: string;
  nivel: string;
}

export interface ResumenProducto {
  productoId: number;
  codigoInterno: string;
  nombre: string;
  unidadBase: string;
  stockMinimo: number;
  controlado: boolean;
  vendible: number;
  total: number;
  proximoVencimiento: string | null;
  bajoMinimo: boolean;
  porVencer: boolean;
  vencidoConSaldo: boolean;
}

export interface FilaLote {
  loteId: number;
  numero: string;
  vencimiento: string | null;
  estado: "DISPONIBLE" | "CUARENTENA" | "RETIRADO" | "ANULADO";
  ubicacionId: number | null;
  ubicacion: string | null;
  cantidad: number;
  vencido: boolean;
  diasParaVencer: number | null;
}

export interface FilaUbicacion {
  id: number;
  nombre: string;
  permiteVenta: boolean;
}

export type TipoUbicacion = "GENERAL" | "CUARENTENA" | "DESTRUCCION";

export interface FilaUbicacionAdmin {
  id: number;
  nombre: string;
  permiteVenta: boolean;
  tipo: TipoUbicacion;
  activo: boolean;
  sistema: boolean;
  unidades: number;
  lotes: number;
}

export type TipoAjuste = "AJUSTE" | "BAJA_VENCIMIENTO" | "BAJA_DANO";

export interface FilaProducto {
  productoId: number;
  codigoInterno: string;
  nombre: string;
  unidadBase: string;
  categoria: string;
  controlado: boolean;
  stockMinimo: number;
  diasAlertaVenc: number;
  activo: boolean;
  version: number;
  precioBaseCentavos: number | null;
  laboratorioId: number | null;
  laboratorio: string | null;
  lineaId: number | null;
  linea: string | null;
  cadenaFrio: boolean;
}

export interface FilaLinea {
  lineaId: number;
  nombre: string;
  activo: boolean;
  productos: number;
}

export interface FilaLaboratorio {
  laboratorioId: number;
  nombre: string;
  activo: boolean;
  productos: number;
  lineas: FilaLinea[];
}

export interface FilaPresentacion {
  presentacionId: number;
  nombre: string;
  factor: number;
  activo: boolean;
  precioCentavos: number | null;
  codigos: string[];
}

export interface FilaProveedor {
  proveedorId: number;
  nombre: string;
  nit: string | null;
  telefono: string | null;
  email: string | null;
  activo: boolean;
}

export interface FilaCompra {
  compraId: number;
  proveedorId: number;
  proveedor: string;
  docTipo: "FACTURA" | "NOTA_ENTREGA" | "OTRO";
  docNumero: string;
  docAutorizacion: string | null;
  docFecha: string;
  totalCentavos: number;
  condicion: "CONTADO" | "CREDITO";
  pagarHasta: string | null;
  estado: "BORRADOR" | "CONFIRMADA" | "CANCELADA";
  observacion: string | null;
  confirmadoEn: string | null;
}

export interface LoteDeLinea {
  numero: string;
  vencimiento: string | null;
  ubicacion: string;
  cantidadBase: number;
  costoCentavos: number;
}

export interface LineaCompra {
  linea: number;
  productoId: number;
  producto: string;
  unidadBase: string;
  presentacionId: number;
  presentacion: string;
  factor: number;
  cantidad: number;
  bonificacion: number;
  cantidadBase: number;
  costoBrutoCentavos: number;
  descuentoCentavos: number;
  costoNetoCentavos: number;
  costoRefCentavos: number | null;
  manejaVencimiento: boolean;
  cadenaFrio: boolean;
  temperaturaDc: number | null;
  excepcionMotivo: string | null;
  lotes: LoteDeLinea[];
}

export interface DetalleCompra {
  cabecera: FilaCompra;
  lineas: LineaCompra[];
}

export interface CompraNueva {
  proveedorId: number;
  docTipo: string;
  docNumero: string;
  docAutorizacion?: string;
  docFecha: string;
  totalDocumentoCentavos: number;
  descuentoGlobalCentavos: number;
  condicion: string;
  pagarHasta?: string;
  observacion?: string;
  lineas: { presentacionId: number; cantidad: number; bonificacion: number; costoBrutoCentavos: number; descuentoCentavos: number; temperaturaDc: number | null }[];
}

export interface VentasDia {
  fecha: string;
  ventas: number;
  totalCentavos: number;
  devueltoCentavos: number;
  netoCentavos: number;
}

export interface VentasTurno {
  turnoId: number;
  usuario: string;
  abiertoEn: string;
  cerradoEn: string | null;
  estado: "ABIERTO" | "CERRADO";
  ventas: number;
  totalCentavos: number;
  devueltoCentavos: number;
  esperadoEfectivoCentavos: number;
  contadoEfectivoCentavos: number | null;
  diferenciaCentavos: number | null;
}

export interface UtilidadProducto {
  productoId: number;
  producto: string;
  unidadBase: string;
  unidades: number;
  ingresoCentavos: number;
  costoCentavos: number;
  utilidadCentavos: number;
  margenPb: number | null;
  unidadesSinCosto: number;
}

export interface MovimientoKardex {
  fechaHora: string;
  tipo: string;
  lote: string;
  ubicacion: string;
  cantidad: number;
  saldo: number;
  valorCentavos: number | null;
  saldoValorCentavos: number;
  motivo: string | null;
  usuario: string;
}

export interface Kardex {
  producto: string;
  unidadBase: string;
  saldoInicial: number;
  saldoInicialValorCentavos: number;
  movimientos: MovimientoKardex[];
  incompleto: boolean;
}

export interface FilaLibroCompras {
  compraId: number;
  docFecha: string;
  proveedor: string;
  nit: string | null;
  docTipo: string;
  docNumero: string;
  docAutorizacion: string | null;
  totalCentavos: number;
  saldoCentavos: number;
}

export interface FilaPorPagar {
  compraId: number;
  proveedorId: number;
  proveedor: string;
  documento: string;
  docFecha: string;
  condicion: string;
  pagarHasta: string | null;
  totalCentavos: number;
  pagadoCentavos: number;
  creditoCentavos: number;
  saldoCentavos: number;
  situacion: "PAGADA" | "POR_PAGAR" | "VENCIDA" | "CONTADO_SIN_PAGAR";
}

export interface FilaPago {
  pagoId: number;
  fechaHora: string;
  montoCentavos: number;
  medio: string;
  referencia: string | null;
  usuario: string;
  observacion: string | null;
}

export interface LoteDevolvible {
  loteId: number;
  producto: string;
  unidadBase: string;
  numero: string;
  vencimiento: string | null;
  estado: string;
  ubicacionId: number;
  ubicacion: string;
  saldo: number;
  maximo: number;
}

export type MotivoDevolucionProveedor = "VENCIDO" | "DANADO" | "ERROR_ENTREGA" | "RETIRO_SANITARIO" | "OTRO";

export interface FilaDevolucionProveedor {
  devolucionId: number;
  fechaHora: string;
  proveedor: string;
  compra: string | null;
  motivo: MotivoDevolucionProveedor;
  documento: string;
  creditoCentavos: number;
  unidades: number;
  usuario: string;
}

export interface RecepcionLinea {
  linea: number;
  ubicacionId: number;
  lotes: { numero: string; vencimiento?: string; cantidadBase: number }[];
}

export interface FilaVentaDia {
  ventaId: number;
  numero: number;
  fechaHora: string;
  usuario: string;
  totalCentavos: number;
  estado: "COMPLETADA" | "ANULADA";
  devueltoCentavos: number;
}

export interface LineaVentaDetalle {
  ventaDetalleId: number;
  descripcion: string;
  cantidad: number;
  devuelta: number;
  precioUnitarioCentavos: number;
  netoCentavos: number;
}

export interface DevolucionPrevia {
  tipo: "DEVOLUCION" | "ANULACION";
  fechaHora: string;
  motivo: string;
  reembolsoCentavos: number;
  usuario: string;
}

export interface DetalleVenta {
  cabecera: FilaVentaDia;
  conPuntosODescuento: boolean;
  lineas: LineaVentaDetalle[];
  devoluciones: DevolucionPrevia[];
}

export interface DevolucionPedida {
  claveOperacion: string;
  ventaId: number;
  motivo: string;
  lineas: { ventaDetalleId: number; cantidad: number }[];
  medioPagoId?: number;
  referencia?: string;
}

export interface DevolucionRegistrada {
  devolucionId: number;
  reembolsoCentavos: number;
  repetida: boolean;
}

export interface PendienteRevision {
  loteId: number;
  ubicacionId: number;
  producto: string;
  unidadBase: string;
  lote: string;
  vencimiento: string | null;
  cantidad: number;
  impedimento: string | null;
}

export const api = {
  pendientesDevolucion: () => llamar<PendienteRevision[]>("pendientes_devolucion"),
  reingresarDevolucion: (loteId: number, haciaUbicacionId: number, cantidad: number, claveOperacion: string) =>
    llamar<void>("reingresar_devolucion", { loteId, haciaUbicacionId, cantidad, claveOperacion }),
  listarVentasDia: (fechaLocal: string) => llamar<FilaVentaDia[]>("listar_ventas_dia", { fechaLocal }),
  detalleVenta: (ventaId: number) => llamar<DetalleVenta>("detalle_venta", { ventaId }),
  registrarDevolucion: (devolucion: DevolucionPedida) => llamar<DevolucionRegistrada>("registrar_devolucion", { devolucion }),
  anularVenta: (devolucion: DevolucionPedida) => llamar<DevolucionRegistrada>("anular_venta", { devolucion }),
  listarProveedores: (incluirInactivos: boolean) => llamar<FilaProveedor[]>("listar_proveedores", { incluirInactivos }),
  crearProveedor: (proveedor: { nombre: string; nit?: string; telefono?: string; email?: string }) => llamar<number>("crear_proveedor", { proveedor }),
  editarProveedor: (proveedorId: number, proveedor: { nombre: string; nit?: string; telefono?: string; email?: string }) =>
    llamar<void>("editar_proveedor", { proveedorId, proveedor }),
  cambiarActivoProveedor: (proveedorId: number, activo: boolean) => llamar<void>("cambiar_activo_proveedor", { proveedorId, activo }),
  reporteVentasDia: (desde: string, hasta: string) => llamar<VentasDia[]>("reporte_ventas_dia", { desde, hasta }),
  reporteVentasTurno: (desde: string, hasta: string) => llamar<VentasTurno[]>("reporte_ventas_turno", { desde, hasta }),
  reporteUtilidad: (desde: string, hasta: string) => llamar<UtilidadProducto[]>("reporte_utilidad", { desde, hasta }),
  reporteKardex: (productoId: number, desde: string, hasta: string) => llamar<Kardex>("reporte_kardex", { productoId, desde, hasta }),
  reporteLibroCompras: (desde: string, hasta: string) => llamar<FilaLibroCompras[]>("reporte_libro_compras", { desde, hasta }),
  listarPorPagar: (soloPendientes: boolean) => llamar<FilaPorPagar[]>("listar_por_pagar", { soloPendientes }),
  pagosCompra: (compraId: number) => llamar<FilaPago[]>("pagos_compra", { compraId }),
  registrarPagoProveedor: (pago: { compraId: number; montoCentavos: number; medioPagoId: number; referencia?: string; observacion?: string }) =>
    llamar<number>("registrar_pago_proveedor", { pago }),
  lotesDevolviblesProveedor: (proveedorId: number, compraId: number | null) => llamar<LoteDevolvible[]>("lotes_devolvibles_proveedor", { proveedorId, compraId }),
  registrarDevolucionProveedor: (devolucion: {
    proveedorId: number; compraId: number | null; motivo: MotivoDevolucionProveedor; documento: string; creditoCentavos: number; observacion?: string;
    lotes: { loteId: number; ubicacionId: number; cantidad: number }[]; claveOperacion: string;
  }) => llamar<number>("registrar_devolucion_proveedor", { devolucion }),
  listarDevolucionesProveedor: (proveedorId: number | null) => llamar<FilaDevolucionProveedor[]>("listar_devoluciones_proveedor", { proveedorId }),
  listarCompras: (estado?: string) => llamar<FilaCompra[]>("listar_compras", { estado: estado ?? null }),
  detalleCompra: (compraId: number) => llamar<DetalleCompra>("detalle_compra", { compraId }),
  guardarCompraBorrador: (compraId: number | null, compra: CompraNueva) => llamar<number>("guardar_compra_borrador", { compraId, compra }),
  cancelarCompra: (compraId: number) => llamar<void>("cancelar_compra", { compraId }),
  confirmarCompra: (compraId: number, recepcion: RecepcionLinea[], excepcionMotivo?: string) =>
    llamar<void>("confirmar_compra", { compraId, recepcion, excepcionMotivo: excepcionMotivo ?? null }),
  listarProductos: (texto: string, incluirInactivos: boolean) => llamar<FilaProducto[]>("listar_productos", { texto, incluirInactivos }),
  presentacionesProducto: (productoId: number) => llamar<FilaPresentacion[]>("presentaciones_producto", { productoId }),
  editarProducto: (productoId: number, version: number, nombre: string, stockMinimo: number, diasAlertaVenc: number, laboratorioId: number | null, lineaId: number | null) =>
    llamar<void>("editar_producto", { productoId, version, nombre, stockMinimo, diasAlertaVenc, laboratorioId, lineaId }),
  listarLaboratorios: (incluirInactivos: boolean) => llamar<FilaLaboratorio[]>("listar_laboratorios", { incluirInactivos }),
  crearLaboratorio: (nombre: string) => llamar<number>("crear_laboratorio", { nombre }),
  renombrarLaboratorio: (laboratorioId: number, nombre: string) => llamar<void>("renombrar_laboratorio", { laboratorioId, nombre }),
  cambiarActivoLaboratorio: (laboratorioId: number, activo: boolean) => llamar<void>("cambiar_activo_laboratorio", { laboratorioId, activo }),
  crearLinea: (laboratorioId: number, nombre: string) => llamar<number>("crear_linea", { laboratorioId, nombre }),
  renombrarLinea: (lineaId: number, nombre: string) => llamar<void>("renombrar_linea", { lineaId, nombre }),
  cambiarActivoLinea: (lineaId: number, activo: boolean) => llamar<void>("cambiar_activo_linea", { lineaId, activo }),
  cambiarActivoProducto: (productoId: number, activo: boolean) => llamar<void>("cambiar_activo_producto", { productoId, activo }),
  nuevaPresentacion: (productoId: number, nombre: string, factor: number, precioCentavos: number) =>
    llamar<number>("nueva_presentacion", { productoId, nombre, factor, precioCentavos }),
  nuevoCodigoBarras: (presentacionId: number, codigo: string) => llamar<void>("nuevo_codigo_barras", { presentacionId, codigo }),
  cambiarPrecio: (presentacionId: number, precioCentavos: number) => llamar<void>("cambiar_precio", { presentacionId, precioCentavos }),
  listarExistencias: (texto: string, soloAlertas: boolean) => llamar<ResumenProducto[]>("listar_existencias", { texto, soloAlertas }),
  lotesProducto: (productoId: number) => llamar<FilaLote[]>("lotes_producto", { productoId }),
  listarUbicaciones: () => llamar<FilaUbicacion[]>("listar_ubicaciones"),
  entradaStock: (entrada: { productoId: number; numeroLote: string; vencimiento?: string; ubicacionId: number; cantidad: number; claveOperacion: string }) =>
    llamar<number>("entrada_stock", { entrada }),
  ajustarStock: (ajuste: { loteId: number; ubicacionId: number; tipo: TipoAjuste; cantidad: number; motivo?: string; claveOperacion: string }) =>
    llamar<void>("ajustar_stock", { ajuste }),
  cambiarEstadoLote: (loteId: number, estado: string, motivo: string) => llamar<void>("cambiar_estado_lote", { loteId, estado, motivo }),
  listarUbicacionesAdmin: () => llamar<FilaUbicacionAdmin[]>("listar_ubicaciones_admin"),
  crearUbicacion: (nombre: string, tipo: TipoUbicacion, permiteVenta: boolean) => llamar<number>("crear_ubicacion", { nombre, tipo, permiteVenta }),
  editarUbicacion: (ubicacionId: number, nombre: string, tipo: TipoUbicacion, permiteVenta: boolean) => llamar<void>("editar_ubicacion", { ubicacionId, nombre, tipo, permiteVenta }),
  cambiarActivoUbicacion: (ubicacionId: number, activo: boolean) => llamar<void>("cambiar_activo_ubicacion", { ubicacionId, activo }),
  trasladarStock: (traslado: { loteId: number; desdeUbicacionId: number; haciaUbicacionId: number; cantidad: number; motivo?: string; claveOperacion: string }) =>
    llamar<void>("trasladar_stock", { traslado }),
  leerConfig: () => llamar<ConfigFarmacia>("leer_config"),
  guardarConfig: (config: ConfigFarmacia) => llamar<void>("guardar_config", { config }),
  preparacion: () => llamar<Problema[]>("preparacion"),
  respaldarAhora: () => llamar<string | null>("respaldar_ahora"),
  listarUsuarios: () => llamar<FilaUsuario[]>("listar_usuarios"),
  listarRoles: () => llamar<FilaRol[]>("listar_roles"),
  crearUsuario: (usuario: UsuarioNuevo) => llamar<number>("crear_usuario", { usuario }),
  cambiarRolUsuario: (id: number, rol: string, matricula?: string) => llamar<void>("cambiar_rol_usuario", { id, rol, matricula }),
  cambiarEstadoUsuario: (id: number, activo: boolean) => llamar<void>("cambiar_estado_usuario", { id, activo }),
  restablecerClaveUsuario: (id: number, temporal: string) => llamar<void>("restablecer_clave_usuario", { id, temporal }),
  estadoInicio: () => llamar<EstadoInicio>("estado_inicio"),
  asistenteInicial: (datos: DatosAsistente) => llamar<UsuarioSesion>("asistente_inicial", { datos }),
  iniciarSesion: (login: string, clave: string) => llamar<UsuarioSesion>("iniciar_sesion", { login, clave }),
  cerrarSesion: () => llamar<void>("cerrar_sesion"),
  cambiarClave: (actual: string, nueva: string) => llamar<UsuarioSesion>("cambiar_clave", { actual, nueva }),
  resumenTurno: () => llamar<ResumenTurno | null>("resumen_turno_actual"),
  registrarMovimientoCaja: (tipo: "INGRESO" | "RETIRO" | "GASTO", montoCentavos: number, motivo: string) =>
    llamar<void>("registrar_movimiento_caja", { tipo, montoCentavos, motivo }),
  cerrarTurno: (contadoCentavos: number, observacion?: string) =>
    llamar<CierreTurno>("cerrar_turno", { contadoCentavos, observacion }),
  ticketVenta: (ventaId: number) => llamar<string>("ticket_venta", { ventaId }),
  turnoActual: () => llamar<Turno | null>("turno_actual"),
  abrirTurno: (aperturaCentavos: number) => llamar<number>("abrir_turno", { aperturaCentavos }),
  buscarProductos: (texto: string) => llamar<ItemBusqueda[]>("buscar_productos", { texto }),
  mediosDePago: () => llamar<MedioPago[]>("medios_de_pago"),
  crearProducto: (producto: ProductoNuevo) => llamar<number>("crear_producto", { producto }),
  cotizarVenta: (venta: Omit<PedidoVenta, "pagos">) => llamar<Cotizacion>("cotizar_venta", { venta: { ...venta, pagos: [] } }),
  confirmarVenta: (venta: PedidoVenta) => llamar<VentaOk>("confirmar_venta", { venta }),
  listarConteos: () => llamar<FilaConteo[]>("listar_conteos"),
  detalleConteo: (conteoId: number) => llamar<{ conteo: FilaConteo; lineas: LineaConteo[] }>("detalle_conteo", { conteoId }),
  abrirConteo: (ubicacionId: number) => llamar<number>("abrir_conteo", { ubicacionId }),
  anotarConteo: (conteoId: number, loteId: number, contado: number | null) => llamar<void>("anotar_conteo", { conteoId, loteId, contado }),
  cerrarConteo: (conteoId: number, motivo: string) => llamar<CierreConteo>("cerrar_conteo", { conteoId, motivo }),
  cancelarConteo: (conteoId: number) => llamar<void>("cancelar_conteo", { conteoId }),
  buscarClientes: (texto: string) => llamar<FilaCliente[]>("buscar_clientes", { texto }),
  crearCliente: (cliente: ClienteNuevo) => llamar<number>("crear_cliente", { cliente }),
  editarCliente: (clienteId: number, cliente: ClienteNuevo) => llamar<void>("editar_cliente", { clienteId, cliente }),
  movimientosPuntos: (clienteId: number) => llamar<FilaMovimientoPuntos[]>("movimientos_puntos", { clienteId }),
  ajustarPuntos: (clienteId: number, puntos: number, motivo: string, claveOperacion: string) => llamar<void>("ajustar_puntos", { clienteId, puntos, motivo, claveOperacion }),
  listarPromociones: (incluirInactivas: boolean) => llamar<FilaPromocion[]>("listar_promociones", { incluirInactivas }),
  crearPromocion: (promocion: PromocionNueva) => llamar<number>("crear_promocion", { promocion }),
  cambiarActivoPromocion: (promocionId: number, activo: boolean) => llamar<void>("cambiar_activo_promocion", { promocionId, activo }),
  listarTopesDescuento: () => llamar<FilaTope[]>("listar_topes_descuento"),
  guardarTopeDescuento: (rol: string, maxManualPb: number, puedeAutorizar: boolean) => llamar<void>("guardar_tope_descuento", { rol, maxManualPb, puedeAutorizar }),
};

/** Dinero: siempre enteros de centavos; solo se formatea al mostrar. */
export const bs = (centavos: number) => `Bs ${(centavos / 100).toFixed(2)}`;

/** Convierte "12,50" o "12.5" a centavos sin pasar por coma flotante; null si no es válido. */
export function aCentavos(texto: string): number | null {
  const m = texto.trim().replace(",", ".").match(/^(\d+)(?:\.(\d{1,2}))?$/);
  if (!m) return null;
  return Number(m[1]) * 100 + Number((m[2] ?? "").padEnd(2, "0") || 0);
}
