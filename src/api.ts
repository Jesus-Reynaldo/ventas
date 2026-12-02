import { invoke } from "@tauri-apps/api/core";

/** Error tipado que devuelve el backend: el código es estable, el mensaje va en español. */
export interface ErrorApp {
  codigo: string;
  mensaje: string;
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

export const api = {
  leerConfig: () => invoke<ConfigFarmacia>("leer_config"),
  guardarConfig: (config: ConfigFarmacia) => invoke<void>("guardar_config", { config }),
  preparacion: () => invoke<Problema[]>("preparacion"),
  respaldarAhora: () => invoke<string | null>("respaldar_ahora"),
  listarUsuarios: () => invoke<FilaUsuario[]>("listar_usuarios"),
  listarRoles: () => invoke<FilaRol[]>("listar_roles"),
  crearUsuario: (usuario: UsuarioNuevo) => invoke<number>("crear_usuario", { usuario }),
  cambiarRolUsuario: (id: number, rol: string, matricula?: string) => invoke<void>("cambiar_rol_usuario", { id, rol, matricula }),
  cambiarEstadoUsuario: (id: number, activo: boolean) => invoke<void>("cambiar_estado_usuario", { id, activo }),
  restablecerClaveUsuario: (id: number, temporal: string) => invoke<void>("restablecer_clave_usuario", { id, temporal }),
  estadoInicio: () => invoke<EstadoInicio>("estado_inicio"),
  asistenteInicial: (datos: DatosAsistente) => invoke<UsuarioSesion>("asistente_inicial", { datos }),
  iniciarSesion: (login: string, clave: string) => invoke<UsuarioSesion>("iniciar_sesion", { login, clave }),
  cerrarSesion: () => invoke<void>("cerrar_sesion"),
  cambiarClave: (actual: string, nueva: string) => invoke<UsuarioSesion>("cambiar_clave", { actual, nueva }),
  resumenTurno: () => invoke<ResumenTurno | null>("resumen_turno_actual"),
  registrarMovimientoCaja: (tipo: "INGRESO" | "RETIRO" | "GASTO", montoCentavos: number, motivo: string) =>
    invoke<void>("registrar_movimiento_caja", { tipo, montoCentavos, motivo }),
  cerrarTurno: (contadoCentavos: number, observacion?: string) =>
    invoke<CierreTurno>("cerrar_turno", { contadoCentavos, observacion }),
  ticketVenta: (ventaId: number) => invoke<string>("ticket_venta", { ventaId }),
  turnoActual: () => invoke<Turno | null>("turno_actual"),
  abrirTurno: (aperturaCentavos: number) => invoke<number>("abrir_turno", { aperturaCentavos }),
  buscarProductos: (texto: string) => invoke<ItemBusqueda[]>("buscar_productos", { texto }),
  mediosDePago: () => invoke<MedioPago[]>("medios_de_pago"),
  crearProducto: (producto: ProductoNuevo) => invoke<number>("crear_producto", { producto }),
  confirmarVenta: (venta: {
    claveOperacion: string;
    lineas: { presentacionId: number; cantidad: number }[];
    pagos: { medioPagoId: number; montoCentavos: number; entregadoCentavos: number; referencia?: string }[];
  }) => invoke<VentaOk>("confirmar_venta", { venta }),
};

/** Dinero: siempre enteros de centavos; solo se formatea al mostrar. */
export const bs = (centavos: number) => `Bs ${(centavos / 100).toFixed(2)}`;

/** Convierte "12,50" o "12.5" a centavos sin pasar por coma flotante; null si no es válido. */
export function aCentavos(texto: string): number | null {
  const m = texto.trim().replace(",", ".").match(/^(\d+)(?:\.(\d{1,2}))?$/);
  if (!m) return null;
  return Number(m[1]) * 100 + Number((m[2] ?? "").padEnd(2, "0") || 0);
}
