import { useState } from "react";
import { api, aCentavos, mensajeDeError } from "./api";

const vacio = { codigoInterno: "", nombre: "", unidadBase: "unidad", precio: "", codigoBarras: "", lote: "", vencimiento: "", cantidad: "" };

export default function Productos() {
  const [f, setF] = useState(vacio);
  const [msg, setMsg] = useState<{ tipo: "error" | "exito"; texto: string } | null>(null);
  const cambia = (k: keyof typeof vacio) => (e: React.ChangeEvent<HTMLInputElement>) => setF({ ...f, [k]: e.target.value });

  async function guardar(e: React.FormEvent) {
    e.preventDefault();
    const precio = aCentavos(f.precio);
    if (precio === null || precio === 0) return setMsg({ tipo: "error", texto: "Precio no válido" });
    const cantidad = f.cantidad ? Number(f.cantidad) : undefined;
    if (cantidad !== undefined && (!Number.isInteger(cantidad) || cantidad < 1)) return setMsg({ tipo: "error", texto: "Cantidad no válida" });
    if (cantidad && (!f.lote.trim() || !f.vencimiento)) return setMsg({ tipo: "error", texto: "Indique lote y vencimiento" });
    try {
      await api.crearProducto({
        codigoInterno: f.codigoInterno, nombre: f.nombre, unidadBase: f.unidadBase, precioCentavos: precio,
        codigoBarras: f.codigoBarras || undefined, lote: f.lote || undefined, vencimiento: f.vencimiento || undefined,
        cantidadInicial: cantidad, claveOperacion: crypto.randomUUID(),
      });
      setMsg({ tipo: "exito", texto: `Producto "${f.nombre}" creado` });
      setF(vacio);
    } catch (err) { setMsg({ tipo: "error", texto: mensajeDeError(err) }); }
  }

  return (
    <form className="panel" onSubmit={guardar}>
      <h2>Nuevo producto (venta libre)</h2>
      <label>Código interno<input value={f.codigoInterno} onChange={cambia("codigoInterno")} required /></label>
      <label>Nombre<input value={f.nombre} onChange={cambia("nombre")} required /></label>
      <label>Unidad base<input value={f.unidadBase} onChange={cambia("unidadBase")} required /></label>
      <label>Precio por unidad base (Bs)<input value={f.precio} onChange={cambia("precio")} inputMode="decimal" required /></label>
      <label>Código de barras (opcional)<input value={f.codigoBarras} onChange={cambia("codigoBarras")} /></label>
      <h3>Stock inicial (opcional)</h3>
      <label>Lote<input value={f.lote} onChange={cambia("lote")} /></label>
      <label>Vencimiento<input type="date" value={f.vencimiento} onChange={cambia("vencimiento")} /></label>
      <label>Cantidad en unidad base<input type="number" min={1} value={f.cantidad} onChange={cambia("cantidad")} /></label>
      <button type="submit">Guardar</button>
      {msg && <p className={msg.tipo}>{msg.texto}</p>}
    </form>
  );
}
