import { invoke } from "@tauri-apps/api/core";

/** Error tipado que devuelve el backend: el código es estable, el mensaje va en español. */
export interface ErrorApp {
  codigo: string;
  mensaje: string;
}

export function mensajeDeError(e: unknown): string {
  if (e && typeof e === "object" && "mensaje" in e) return String((e as ErrorApp).mensaje);
  return "Ocurrió un error inesperado";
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

export const api = {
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
