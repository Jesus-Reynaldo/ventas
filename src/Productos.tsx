import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Dialogo, Maestro } from "./ui";
import { api, aCentavos, bs, mensajeDeError, type FilaLaboratorio, type FilaPresentacion, type FilaProducto, type UsuarioSesion } from "./api";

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
    <Maestro
      hayDetalle={nuevo || !!elegido}
      alVolver={() => { setNuevo(false); setElegidoId(null); }}
      lista={
        <section className="panel">
          <h2>Productos</h2>
          <input value={texto} onChange={(e) => setTexto(e.target.value)} aria-label="Buscar producto" placeholder="Nombre, código o código de barras" />
          <label className="casilla">
            <input type="checkbox" checked={inactivos} onChange={(e) => setInactivos(e.target.checked)} /> Ver también los inactivos
          </label>
          {puedeEditar && <button className={!nuevo && !elegido ? "btn-primary" : ""} onClick={() => { setNuevo(true); setElegidoId(null); }}>Nuevo producto</button>}
          {error && <p className="error" role="alert">{error}</p>}
          {productos.length === 0 ? <p className="vacio">{texto.trim() ? `No encontramos «${texto.trim()}». Pruebe con otra palabra.` : "No hay productos."}</p> : (
            <ul className="resultados">
              {productos.map((p) => (
                <li key={p.productoId}>
                  <button className={elegidoId === p.productoId ? "activo" : ""} onClick={() => { setElegidoId(p.productoId); setNuevo(false); }}>
                    <span>{p.nombre}</span>
                    <span className="monto">{p.precioBaseCentavos !== null ? bs(p.precioBaseCentavos) : "sin precio"}</span>
                    <small>{p.codigoInterno}{!p.activo && <span className="badge danger">inactivo</span>}{p.controlado && <span className="badge">controlado</span>}</small>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </section>
      }
      detalle={
        nuevo && puedeEditar ? <FormNuevo alCrear={() => { setNuevo(false); cargar(); }} alCerrar={() => setNuevo(false)} />
          : elegido ? <Detalle key={elegido.productoId} p={elegido} yo={yo} alCambiar={cargar} />
          : <section className="panel"><p className="vacio">Elija un producto para ver y editar sus datos.</p></section>
      }
    />
  );
}

function Detalle({ p, yo, alCambiar }: { p: FilaProducto; yo: UsuarioSesion; alCambiar: () => void }) {
  const puedeEditar = yo.permisos.includes("catalogo.editar");
  const puedePrecios = yo.permisos.includes("catalogo.precios");
  const [nombre, setNombre] = useState(p.nombre);
  const [minimo, setMinimo] = useState(String(p.stockMinimo));
  const [dias, setDias] = useState(String(p.diasAlertaVenc));
  const [labId, setLabId] = useState<number | null>(p.laboratorioId);
  const [lineaId, setLineaId] = useState<number | null>(p.lineaId);
  const [labs, setLabs] = useState<FilaLaboratorio[]>([]);
  const [presentaciones, setPresentaciones] = useState<FilaPresentacion[]>([]);
  const [msg, setMsg] = useState<Mensaje>(null);
  const [dialogo, setDialogo] = useState<{ tipo: "precio" | "codigo"; pr: FilaPresentacion } | { tipo: "presentacion" } | null>(null);
  const abrir = (d: NonNullable<typeof dialogo>) => { setMsg(null); setDialogo(d); };
  const cerrar = () => { setMsg(null); setDialogo(null); };

  const cargarPresentaciones = useCallback(() => {
    api.presentacionesProducto(p.productoId).then(setPresentaciones).catch((e) => setMsg({ tipo: "error", texto: mensajeDeError(e) }));
  }, [p.productoId]);
  useEffect(cargarPresentaciones, [cargarPresentaciones]);
  useEffect(() => { api.listarLaboratorios(true).then(setLabs).catch(() => setLabs([])); }, []);

  // Lo inactivo se ofrece solo si el producto ya lo tiene: se conserva, pero no se asigna de nuevo.
  const labsOfrecidos = labs.filter((l) => l.activo || l.laboratorioId === p.laboratorioId);
  const lineasOfrecidas = (labs.find((l) => l.laboratorioId === labId)?.lineas ?? []).filter((li) => li.activo || li.lineaId === p.lineaId);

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
  const sinCambios = nombre.trim() === p.nombre && nMin === p.stockMinimo && nDias === p.diasAlertaVenc && labId === p.laboratorioId && lineaId === p.lineaId;

  return (
    <>
      <form className="panel" onSubmit={(e: FormEvent) => { e.preventDefault(); void hacer(() => api.editarProducto(p.productoId, p.version, nombre.trim(), nMin, nDias, labId, lineaId), "Producto guardado", true); }}>
        <h2>{p.nombre}{!p.activo && <span className="badge danger">inactivo</span>}</h2>
        <p className="vacio">{p.codigoInterno} · unidad base: {p.unidadBase} · categoría: {p.categoria}{p.laboratorio && ` · ${p.laboratorio}${p.linea ? ` / ${p.linea}` : ""}`}</p>
        <div className="dos-campos">
        <label className="fila-completa">Nombre<input value={nombre} onChange={(e) => setNombre(e.target.value)} disabled={!puedeEditar} /></label>
        <label>Stock mínimo ({p.unidadBase}; 0 = sin alerta)<input value={minimo} inputMode="numeric" onChange={(e) => setMinimo(e.target.value)} disabled={!puedeEditar} /></label>
        <label>Avisar vencimiento con (días)<input value={dias} inputMode="numeric" onChange={(e) => setDias(e.target.value)} disabled={!puedeEditar} /></label>
        <label>Laboratorio
          <select value={labId ?? ""} disabled={!puedeEditar} onChange={(e) => { setLabId(e.target.value ? Number(e.target.value) : null); setLineaId(null); }}>
            <option value="">Sin laboratorio</option>
            {labsOfrecidos.map((l) => <option key={l.laboratorioId} value={l.laboratorioId}>{l.nombre}{l.activo ? "" : " (inactivo)"}</option>)}
          </select>
        </label>
        <label>Línea (opcional)
          <select value={lineaId ?? ""} disabled={!puedeEditar || labId === null} onChange={(e) => setLineaId(e.target.value ? Number(e.target.value) : null)}>
            <option value="">Sin línea</option>
            {lineasOfrecidas.map((li) => <option key={li.lineaId} value={li.lineaId}>{li.nombre}{li.activo ? "" : " (inactiva)"}</option>)}
          </select>
        </label>
        </div>
        {msg && !dialogo && <p className={msg.tipo} role={msg.tipo === "error" ? "alert" : "status"}>{msg.texto}</p>}
        {puedeEditar && <div className="acciones"><button className="btn-primary" disabled={!datosValidos || sinCambios}>Guardar cambios</button></div>}
      </form>

      <section className="panel">
        <h3>Presentaciones y precios</h3>
        <div className="tabla">
          <table>
            <thead><tr><th>Presentación</th><th className="num">Precio</th><th /></tr></thead>
            <tbody>
              {presentaciones.map((pr) => (
                <tr key={pr.presentacionId}>
                  <td>
                    {pr.nombre}{pr.factor > 1 && <small> (x{pr.factor})</small>}<br />
                    <small>{pr.codigos.length ? pr.codigos.join(", ") : "sin código de barras"}</small>
                  </td>
                  <td className="num">{pr.precioCentavos !== null ? bs(pr.precioCentavos) : "—"}</td>
                  <td>
                    <div className="acciones">
                      {puedePrecios && <button className="btn-secondary btn-sm" onClick={() => abrir({ tipo: "precio", pr })}>Cambiar precio</button>}
                      {puedeEditar && <button className="btn-secondary btn-sm" onClick={() => abrir({ tipo: "codigo", pr })}>Agregar código</button>}
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        {puedeEditar && <button onClick={() => abrir({ tipo: "presentacion" })}>Nueva presentación</button>}
      </section>

      {puedeEditar && (
        <section className={`panel ${p.activo ? "zona-peligro" : ""}`}>
          <h3>{p.activo ? "Zona de peligro" : "Producto inactivo"}</h3>
          <p className="vacio">{p.activo ? "Al desactivarlo, el producto deja de usarse sin borrar su historial." : "Actívelo para volver a usarlo."}</p>
          <button className={p.activo ? "btn-danger" : "btn-secondary"} onClick={() => void hacer(() => api.cambiarActivoProducto(p.productoId, !p.activo), p.activo ? "Producto desactivado" : "Producto activado", true)}>
            {p.activo ? "Desactivar producto" : "Activar producto"}
          </button>
        </section>
      )}

      {dialogo?.tipo === "presentacion" && (
        <Dialogo titulo="Nueva presentación" alCerrar={cerrar}>
          <NuevaPresentacion productoId={p.productoId} unidad={p.unidadBase} hacer={hacer} msg={msg} alCerrar={cerrar} alTerminar={() => setDialogo(null)} />
        </Dialogo>
      )}
      {(dialogo?.tipo === "precio" || dialogo?.tipo === "codigo") && (
        <Dialogo titulo={dialogo.tipo === "precio" ? "Cambiar precio" : "Agregar código de barras"} alCerrar={cerrar}>
          <FormDato tipo={dialogo.tipo} pr={dialogo.pr} hacer={hacer} msg={msg} alCerrar={cerrar} alTerminar={() => setDialogo(null)} />
        </Dialogo>
      )}
    </>
  );
}

type Hacer = (op: () => Promise<unknown>, exito: string, refrescarLista?: boolean) => Promise<boolean>;

interface PropsDialogo { hacer: Hacer; msg: Mensaje; alCerrar: () => void; alTerminar: () => void }

function FormDato({ tipo, pr, hacer, msg, alCerrar, alTerminar }: PropsDialogo & { tipo: "precio" | "codigo"; pr: FilaPresentacion }) {
  const [valor, setValor] = useState("");
  const centavos = aCentavos(valor);
  const esPrecio = tipo === "precio";
  const valido = esPrecio ? !!centavos : valor.trim() !== "";

  async function enviar(e: FormEvent) {
    e.preventDefault();
    if (!valido) return;
    const ok = esPrecio
      ? await hacer(() => api.cambiarPrecio(pr.presentacionId, centavos!), "Precio actualizado", true)
      : await hacer(() => api.nuevoCodigoBarras(pr.presentacionId, valor.trim()), "Código agregado", true);
    if (ok) alTerminar();
  }

  return (
    <form className="panel" onSubmit={enviar}>
      <h3>{esPrecio ? "Cambiar precio" : "Agregar código de barras"} · {pr.nombre}</h3>
      <label>{esPrecio ? "Nuevo precio (Bs)" : "Código de barras"}
        <input data-autofocus value={valor} inputMode={esPrecio ? "decimal" : undefined} onChange={(e) => setValor(e.target.value)} />
      </label>
      {msg?.tipo === "error" && <p className="error" role="alert">{msg.texto}</p>}
      <div className="fila">
        <button className="btn-primary" disabled={!valido}>{esPrecio ? "Cambiar precio" : "Agregar código"}</button>
        <button type="button" onClick={alCerrar}>Cancelar</button>
      </div>
    </form>
  );
}

function NuevaPresentacion({ productoId, unidad, hacer, msg, alCerrar, alTerminar }: PropsDialogo & { productoId: number; unidad: string }) {
  const [nombre, setNombre] = useState("");
  const [factor, setFactor] = useState("");
  const [precio, setPrecio] = useState("");
  const n = Number(factor);
  const centavos = aCentavos(precio);
  const valido = nombre.trim() !== "" && Number.isInteger(n) && n >= 2 && !!centavos;

  return (
    <form
      className="panel"
      onSubmit={async (e) => { e.preventDefault(); if (centavos && await hacer(() => api.nuevaPresentacion(productoId, nombre.trim(), n, centavos), "Presentación agregada", true)) alTerminar(); }}
    >
      <h3>Nueva presentación</h3>
      <label>Nombre (por ejemplo, Caja x100)<input data-autofocus value={nombre} onChange={(e) => setNombre(e.target.value)} /></label>
      <label>Contiene ({unidad}; 2 o más)<input value={factor} inputMode="numeric" onChange={(e) => setFactor(e.target.value)} /></label>
      <label>Precio (Bs)<input value={precio} inputMode="decimal" onChange={(e) => setPrecio(e.target.value)} /></label>
      {msg?.tipo === "error" && <p className="error" role="alert">{msg.texto}</p>}
      <div className="fila">
        <button className="btn-primary" disabled={!valido}>Agregar presentación</button>
        <button type="button" onClick={alCerrar}>Cancelar</button>
      </div>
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
      <div className="dos-campos">
        <div className="pila">
          <h3>Producto</h3>
          <label>Código interno<input value={f.codigoInterno} onChange={cambia("codigoInterno")} required /></label>
          <label>Nombre<input value={f.nombre} onChange={cambia("nombre")} required /></label>
          <label>Unidad base<input value={f.unidadBase} onChange={cambia("unidadBase")} required /></label>
          <label>Precio por unidad base (Bs)<input value={f.precio} onChange={cambia("precio")} inputMode="decimal" required /></label>
          <label>Código de barras (opcional)<input value={f.codigoBarras} onChange={cambia("codigoBarras")} /></label>
        </div>
        <div className="pila">
          <h3>Stock inicial (opcional)</h3>
          <label>Lote<input value={f.lote} onChange={cambia("lote")} /></label>
          <label>Vencimiento<input type="date" value={f.vencimiento} onChange={cambia("vencimiento")} /></label>
          <label>Cantidad en unidad base<input type="number" min={1} value={f.cantidad} onChange={cambia("cantidad")} /></label>
        </div>
      </div>
      {msg && <p className={msg.tipo} role="alert">{msg.texto}</p>}
      <div className="fila">
        <button type="submit" className="btn-primary">Guardar</button>
        <button type="button" onClick={alCerrar}>Cancelar</button>
      </div>
    </form>
  );
}
