import { useCallback, useEffect, useState, type FormEvent } from "react";
import { api, aCentavos, bs, mensajeDeError, type FilaPresentacion, type FilaProducto, type UsuarioSesion } from "./api";

type Mensaje = { tipo: "error" | "exito"; texto: string } | null;

export default function Productos({ yo }: { yo: UsuarioSesion }) {
  const puedeEditar = yo.permisos.includes("catalogo.editar");
  const [texto, setTexto] = useState("");
  const [inactivos, setInactivos] = useState(false);
  const [productos, setProductos] = useState<FilaProducto[]>([]);
  const [elegidoId, setElegidoId] = useState<number | null>(null);
  const [nuevo, setNuevo] = useState(false);
  const [error, setError] = useState("");

  const cargar = useCallback(() => {
    api.listarProductos(texto, inactivos).then(setProductos).catch((e) => setError(mensajeDeError(e)));
  }, [texto, inactivos]);
  useEffect(() => { const t = setTimeout(cargar, 200); return () => clearTimeout(t); }, [cargar]);

  const elegido = productos.find((p) => p.productoId === elegidoId) ?? null;

  return (
    <div className="venta">
      <section className="panel">
        <h2>Productos</h2>
        <input value={texto} onChange={(e) => setTexto(e.target.value)} placeholder="Nombre, código o código de barras" />
        <label style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
          <input type="checkbox" checked={inactivos} onChange={(e) => setInactivos(e.target.checked)} /> Ver también los inactivos
        </label>
        {puedeEditar && <button onClick={() => { setNuevo(true); setElegidoId(null); }}>Nuevo producto</button>}
        {error && <p className="error">{error}</p>}
        {productos.length === 0 ? <p className="vacio">No hay productos.</p> : (
          <ul className="resultados">
            {productos.map((p) => (
              <li key={p.productoId}>
                <button className={elegidoId === p.productoId ? "activo" : ""} onClick={() => { setElegidoId(p.productoId); setNuevo(false); }}>
                  <span>{p.nombre}</span>
                  <span>{p.precioBaseCentavos !== null ? bs(p.precioBaseCentavos) : "sin precio"}</span>
                  <small>{p.codigoInterno}{!p.activo && <span className="chip alerta"> inactivo</span>}{p.controlado && <span className="chip"> controlado</span>}</small>
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>

      <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
        {nuevo && puedeEditar && <FormNuevo alCrear={() => { setNuevo(false); cargar(); }} alCerrar={() => setNuevo(false)} />}
        {!nuevo && !elegido && <section className="panel"><p className="vacio">Elija un producto para ver y editar sus datos.</p></section>}
        {!nuevo && elegido && <Detalle key={elegido.productoId} p={elegido} yo={yo} alCambiar={cargar} />}
      </div>
    </div>
  );
}

function Detalle({ p, yo, alCambiar }: { p: FilaProducto; yo: UsuarioSesion; alCambiar: () => void }) {
  const puedeEditar = yo.permisos.includes("catalogo.editar");
  const puedePrecios = yo.permisos.includes("catalogo.precios");
  const [nombre, setNombre] = useState(p.nombre);
  const [minimo, setMinimo] = useState(String(p.stockMinimo));
  const [dias, setDias] = useState(String(p.diasAlertaVenc));
  const [presentaciones, setPresentaciones] = useState<FilaPresentacion[]>([]);
  const [msg, setMsg] = useState<Mensaje>(null);

  const cargarPresentaciones = useCallback(() => {
    api.presentacionesProducto(p.productoId).then(setPresentaciones).catch((e) => setMsg({ tipo: "error", texto: mensajeDeError(e) }));
  }, [p.productoId]);
  useEffect(cargarPresentaciones, [cargarPresentaciones]);

  async function hacer(op: () => Promise<unknown>, exito: string, refrescarLista = false): Promise<boolean> {
    setMsg(null);
    try {
      await op();
      setMsg({ tipo: "exito", texto: exito });
      cargarPresentaciones();
      if (refrescarLista) alCambiar();
      return true;
    } catch (e) { setMsg({ tipo: "error", texto: mensajeDeError(e) }); return false; }
  }

  const nMin = Number(minimo), nDias = Number(dias);
  const datosValidos = nombre.trim() !== "" && Number.isInteger(nMin) && nMin >= 0 && Number.isInteger(nDias) && nDias >= 0;
  const sinCambios = nombre.trim() === p.nombre && nMin === p.stockMinimo && nDias === p.diasAlertaVenc;

  return (
    <>
      <form className="panel" onSubmit={(e: FormEvent) => { e.preventDefault(); void hacer(() => api.editarProducto(p.productoId, p.version, nombre.trim(), nMin, nDias), "Producto guardado", true); }}>
        <h2>{p.nombre}</h2>
        <p className="vacio">{p.codigoInterno} · unidad base: {p.unidadBase} · categoría: {p.categoria}{!p.activo && " · INACTIVO"}</p>
        <label>Nombre<input value={nombre} onChange={(e) => setNombre(e.target.value)} disabled={!puedeEditar} /></label>
        <label>Stock mínimo ({p.unidadBase}; 0 = sin alerta)<input value={minimo} inputMode="numeric" onChange={(e) => setMinimo(e.target.value)} disabled={!puedeEditar} /></label>
        <label>Avisar vencimiento con (días)<input value={dias} inputMode="numeric" onChange={(e) => setDias(e.target.value)} disabled={!puedeEditar} /></label>
        {msg && <p className={msg.tipo}>{msg.texto}</p>}
        {puedeEditar && (
          <>
            <button className="cobrar" disabled={!datosValidos || sinCambios}>Guardar</button>
            <button type="button" onClick={() => void hacer(() => api.cambiarActivoProducto(p.productoId, !p.activo), p.activo ? "Producto desactivado" : "Producto activado", true)}>
              {p.activo ? "Desactivar producto" : "Activar producto"}
            </button>
          </>
        )}
      </form>

      <section className="panel">
        <h3>Presentaciones y precios</h3>
        <table>
          <tbody>
            {presentaciones.map((pr) => (
              <FilaPres key={pr.presentacionId} pr={pr} puedeEditar={puedeEditar} puedePrecios={puedePrecios} hacer={hacer} />
            ))}
          </tbody>
        </table>
        {puedeEditar && <NuevaPresentacion productoId={p.productoId} unidad={p.unidadBase} hacer={hacer} />}
      </section>
    </>
  );
}

type Hacer = (op: () => Promise<unknown>, exito: string, refrescarLista?: boolean) => Promise<boolean>;

function FilaPres({ pr, puedeEditar, puedePrecios, hacer }: { pr: FilaPresentacion; puedeEditar: boolean; puedePrecios: boolean; hacer: Hacer }) {
  const [precio, setPrecio] = useState("");
  const [codigo, setCodigo] = useState("");
  const centavos = aCentavos(precio);
  return (
    <tr>
      <td>
        {pr.nombre}{pr.factor > 1 && <small> (x{pr.factor})</small>}<br />
        <small>{pr.codigos.length ? pr.codigos.join(", ") : "sin código de barras"}</small>
      </td>
      <td className="num">{pr.precioCentavos !== null ? bs(pr.precioCentavos) : "—"}</td>
      <td>
        {puedePrecios && (
          <span style={{ display: "inline-flex", gap: 4 }}>
            <input value={precio} onChange={(e) => setPrecio(e.target.value)} placeholder="Nuevo precio" inputMode="decimal" style={{ width: "7rem" }} />
            <button disabled={!centavos} onClick={async () => { if (centavos && await hacer(() => api.cambiarPrecio(pr.presentacionId, centavos), "Precio actualizado", true)) setPrecio(""); }}>Cambiar</button>
          </span>
        )}
      </td>
      <td>
        {puedeEditar && (
          <span style={{ display: "inline-flex", gap: 4 }}>
            <input value={codigo} onChange={(e) => setCodigo(e.target.value)} placeholder="Código de barras" style={{ width: "9rem" }} />
            <button disabled={!codigo.trim()} onClick={async () => { if (await hacer(() => api.nuevoCodigoBarras(pr.presentacionId, codigo.trim()), "Código agregado", true)) setCodigo(""); }}>Agregar</button>
          </span>
        )}
      </td>
    </tr>
  );
}

function NuevaPresentacion({ productoId, unidad, hacer }: { productoId: number; unidad: string; hacer: Hacer }) {
  const [nombre, setNombre] = useState("");
  const [factor, setFactor] = useState("");
  const [precio, setPrecio] = useState("");
  const n = Number(factor);
  const centavos = aCentavos(precio);
  const valido = nombre.trim() !== "" && Number.isInteger(n) && n >= 2 && !!centavos;

  return (
    <form
      onSubmit={async (e) => { e.preventDefault(); if (centavos && await hacer(() => api.nuevaPresentacion(productoId, nombre.trim(), n, centavos), "Presentación agregada", true)) { setNombre(""); setFactor(""); setPrecio(""); } }}
      style={{ display: "flex", flexDirection: "column", gap: 8 }}
    >
      <h3>Nueva presentación</h3>
      <label>Nombre (por ejemplo, Caja x100)<input value={nombre} onChange={(e) => setNombre(e.target.value)} /></label>
      <label>Contiene ({unidad}; 2 o más)<input value={factor} inputMode="numeric" onChange={(e) => setFactor(e.target.value)} /></label>
      <label>Precio (Bs)<input value={precio} inputMode="decimal" onChange={(e) => setPrecio(e.target.value)} /></label>
      <button disabled={!valido}>Agregar presentación</button>
    </form>
  );
}

const vacio = { codigoInterno: "", nombre: "", unidadBase: "unidad", precio: "", codigoBarras: "", lote: "", vencimiento: "", cantidad: "" };

function FormNuevo({ alCrear, alCerrar }: { alCrear: () => void; alCerrar: () => void }) {
  const [f, setF] = useState(vacio);
  const [msg, setMsg] = useState<Mensaje>(null);
  const cambia = (k: keyof typeof vacio) => (e: React.ChangeEvent<HTMLInputElement>) => setF({ ...f, [k]: e.target.value });

  async function guardar(e: FormEvent) {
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
      alCrear();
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
      <button type="submit" className="cobrar">Guardar</button>
      <button type="button" onClick={alCerrar}>Cancelar</button>
      {msg && <p className={msg.tipo}>{msg.texto}</p>}
    </form>
  );
}
