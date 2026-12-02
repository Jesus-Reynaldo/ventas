import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  api, aCentavos, bs, mensajeDeError,
  type DetalleCompra, type FilaCompra, type FilaPresentacion, type FilaProducto, type FilaProveedor, type FilaUbicacion, type UsuarioSesion,
} from "./api";

type Modo = { tipo: "ninguno" } | { tipo: "ver"; id: number } | { tipo: "nueva" } | { tipo: "editar"; id: number } | { tipo: "recibir"; id: number };

const TEXTO_DOC: Record<string, string> = { FACTURA: "Factura", NOTA_ENTREGA: "Nota de entrega", OTRO: "Otro" };
const TEXTO_ESTADO: Record<string, string> = { BORRADOR: "Borrador", CONFIRMADA: "Confirmada", CANCELADA: "Cancelada" };

function hoyLocal(): string {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

export default function Compras({ yo }: { yo: UsuarioSesion }) {
  const [seccion, setSeccion] = useState<"compras" | "proveedores">("compras");
  return (
    <>
      <div style={{ display: "flex", gap: 8, marginBottom: 12 }}>
        <button className={seccion === "compras" ? "activo" : ""} onClick={() => setSeccion("compras")}>Compras</button>
        <button className={seccion === "proveedores" ? "activo" : ""} onClick={() => setSeccion("proveedores")}>Proveedores</button>
      </div>
      {seccion === "compras" ? <ListaCompras yo={yo} /> : <Proveedores />}
    </>
  );
}

// ---------------------------------------------------------------- Compras

function ListaCompras({ yo }: { yo: UsuarioSesion }) {
  const puedeConfirmar = yo.permisos.includes("compras.confirmar");
  const [compras, setCompras] = useState<FilaCompra[]>([]);
  const [proveedores, setProveedores] = useState<FilaProveedor[]>([]);
  const [ubicaciones, setUbicaciones] = useState<FilaUbicacion[]>([]);
  const [modo, setModo] = useState<Modo>({ tipo: "ninguno" });
  const [error, setError] = useState("");
  const [aviso, setAviso] = useState("");

  const cargar = useCallback(() => {
    api.listarCompras().then(setCompras).catch((e) => setError(mensajeDeError(e)));
  }, []);
  useEffect(cargar, [cargar]);
  useEffect(() => {
    api.listarProveedores(false).then(setProveedores).catch(() => {});
    api.listarUbicaciones().then(setUbicaciones).catch(() => {});
  }, []);

  const terminado = (id: number, texto: string) => { setAviso(texto); setError(""); cargar(); setModo({ tipo: "ver", id }); };

  return (
    <div className="venta">
      <section className="panel">
        <h2>Compras</h2>
        <button onClick={() => { setModo({ tipo: "nueva" }); setAviso(""); setError(""); }}>Nueva compra</button>
        {error && <p className="error">{error}</p>}
        {aviso && <p className="exito">{aviso}</p>}
        {compras.length === 0 ? <p className="vacio">Todavía no hay compras.</p> : (
          <ul className="resultados">
            {compras.map((c) => (
              <li key={c.compraId}>
                <button onClick={() => { setModo({ tipo: "ver", id: c.compraId }); setAviso(""); setError(""); }}>
                  <span>{c.proveedor} · {TEXTO_DOC[c.docTipo]} {c.docNumero}</span>
                  <span>{bs(c.totalCentavos)}</span>
                  <small>{c.docFecha} <span className={`chip ${c.estado === "BORRADOR" ? "aviso" : c.estado === "CANCELADA" ? "alerta" : ""}`}>{TEXTO_ESTADO[c.estado]}</span></small>
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>

      <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
        {modo.tipo === "ninguno" && <section className="panel"><p className="vacio">Elija una compra o cree una nueva.</p></section>}
        {modo.tipo === "nueva" && (
          <FormCompra key="nueva" inicial={null} proveedores={proveedores} alGuardar={(id) => terminado(id, "Borrador guardado")} alCerrar={() => setModo({ tipo: "ninguno" })} />
        )}
        {modo.tipo === "editar" && (
          <Cargando id={modo.id}>{(d) => <FormCompra key={`e${modo.id}`} inicial={d} proveedores={proveedores} alGuardar={(id) => terminado(id, "Borrador guardado")} alCerrar={() => setModo({ tipo: "ver", id: modo.id })} />}</Cargando>
        )}
        {modo.tipo === "recibir" && (
          <Cargando id={modo.id}>{(d) => <Recepcion key={`r${modo.id}`} d={d} ubicaciones={ubicaciones} alConfirmar={() => terminado(modo.id, "Compra confirmada: la mercadería ya está en existencias")} alCerrar={() => setModo({ tipo: "ver", id: modo.id })} />}</Cargando>
        )}
        {modo.tipo === "ver" && (
          <Cargando id={modo.id} refrescar={compras}>
            {(d) => (
              <Vista
                d={d}
                puedeConfirmar={puedeConfirmar}
                alEditar={() => setModo({ tipo: "editar", id: modo.id })}
                alRecibir={() => setModo({ tipo: "recibir", id: modo.id })}
                alCancelar={async () => {
                  if (!window.confirm("¿Cancelar este borrador?")) return;
                  try { await api.cancelarCompra(modo.id); terminado(modo.id, "Compra cancelada"); } catch (e) { setError(mensajeDeError(e)); }
                }}
              />
            )}
          </Cargando>
        )}
      </div>
    </div>
  );
}

/** Carga el detalle de una compra y se lo pasa a quien lo pinta; se recarga si cambia la lista. */
function Cargando({ id, refrescar, children }: { id: number; refrescar?: unknown; children: (d: DetalleCompra) => React.ReactNode }) {
  const [d, setD] = useState<DetalleCompra | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let vivo = true;
    api.detalleCompra(id).then((x) => vivo && setD(x)).catch((e) => vivo && setError(mensajeDeError(e)));
    return () => { vivo = false; };
  }, [id, refrescar]);
  if (error) return <section className="panel"><p className="error">{error}</p></section>;
  if (!d || d.cabecera.compraId !== id) return <section className="panel"><p className="vacio">Cargando…</p></section>;
  return <>{children(d)}</>;
}

function Vista({ d, puedeConfirmar, alEditar, alRecibir, alCancelar }: { d: DetalleCompra; puedeConfirmar: boolean; alEditar: () => void; alRecibir: () => void; alCancelar: () => void }) {
  const c = d.cabecera;
  return (
    <section className="panel">
      <h2>{c.proveedor}</h2>
      <p>
        {TEXTO_DOC[c.docTipo]} {c.docNumero}{c.docAutorizacion && <> · Aut. {c.docAutorizacion}</>} · {c.docFecha} · {c.condicion === "CREDITO" ? `Crédito hasta ${c.pagarHasta}` : "Contado"}
        {" "}<span className="chip">{TEXTO_ESTADO[c.estado]}</span>
      </p>
      {c.observacion && <p className="vacio">{c.observacion}</p>}
      <table>
        <tbody>
          {d.lineas.map((l) => (
            <tr key={l.linea}>
              <td>
                {l.producto}<br />
                <small>
                  {l.cantidad} × {l.presentacion}{l.bonificacion > 0 && ` + ${l.bonificacion} de regalo`} = {l.cantidadBase} {l.unidadBase}
                  {l.lotes.map((x) => <span key={x.numero}><br />Lote {x.numero}{x.vencimiento && ` (vence ${x.vencimiento})`}: {x.cantidadBase} · {bs(x.costoCentavos)} · {x.ubicacion}</span>)}
                  {l.excepcionMotivo && <><br />Excepción: {l.excepcionMotivo}</>}
                </small>
              </td>
              <td className="num">{bs(l.costoNetoCentavos)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="total">Total {bs(c.totalCentavos)}</p>
      {c.estado === "BORRADOR" && (
        <>
          <button onClick={alEditar}>Editar</button>
          {puedeConfirmar && <button className="cobrar" onClick={alRecibir}>Recibir y confirmar</button>}
          <button onClick={alCancelar}>Cancelar borrador</button>
        </>
      )}
    </section>
  );
}

// ---------------------------------------------------------------- Formulario de compra

interface LineaForm {
  presentacionId: number;
  etiqueta: string;
  cantidad: string;
  bonificacion: string;
  bruto: string;
  descuento: string;
}

const aBs = (centavos: number) => (centavos / 100).toFixed(2);

function FormCompra({ inicial, proveedores, alGuardar, alCerrar }: { inicial: DetalleCompra | null; proveedores: FilaProveedor[]; alGuardar: (id: number) => void; alCerrar: () => void }) {
  const c = inicial?.cabecera;
  const [proveedorId, setProveedorId] = useState<number>(c?.proveedorId ?? proveedores[0]?.proveedorId ?? 0);
  const [docTipo, setDocTipo] = useState(c?.docTipo ?? "NOTA_ENTREGA");
  const [docNumero, setDocNumero] = useState(c?.docNumero ?? "");
  const [docAut, setDocAut] = useState(c?.docAutorizacion ?? "");
  const [docFecha, setDocFecha] = useState(c?.docFecha ?? hoyLocal());
  const [condicion, setCondicion] = useState(c?.condicion ?? "CONTADO");
  const [pagarHasta, setPagarHasta] = useState(c?.pagarHasta ?? "");
  const [observacion, setObservacion] = useState(c?.observacion ?? "");
  const [totalDoc, setTotalDoc] = useState(c ? aBs(c.totalCentavos) : "");
  const [lineas, setLineas] = useState<LineaForm[]>(
    inicial?.lineas.map((l) => ({
      presentacionId: l.presentacionId, etiqueta: `${l.producto} · ${l.presentacion}`, cantidad: String(l.cantidad), bonificacion: String(l.bonificacion),
      bruto: aBs(l.costoBrutoCentavos), descuento: aBs(l.descuentoCentavos),
    })) ?? [],
  );
  const [error, setError] = useState("");
  const [ocupado, setOcupado] = useState(false);

  const cambia = (i: number, k: keyof LineaForm, v: string) => setLineas(lineas.map((l, j) => (j === i ? { ...l, [k]: v } : l)));
  const neto = (l: LineaForm) => (aCentavos(l.bruto) ?? 0) - (aCentavos(l.descuento || "0") ?? 0);
  const suma = lineas.reduce((a, l) => a + neto(l), 0);

  async function enviar(e: FormEvent) {
    e.preventDefault();
    setError("");
    if (!proveedorId) return setError("Elija un proveedor");
    if (lineas.length === 0) return setError("Agregue al menos una línea");
    const total = totalDoc.trim() === "" ? suma : aCentavos(totalDoc);
    if (total === null) return setError("El total del documento no es válido");
    const ls = [];
    for (const [i, l] of lineas.entries()) {
      const cantidad = Number(l.cantidad), bonificacion = Number(l.bonificacion || "0");
      const bruto = aCentavos(l.bruto), descuento = aCentavos(l.descuento || "0");
      if (!Number.isInteger(cantidad) || cantidad < 1) return setError(`Línea ${i + 1}: la cantidad debe ser 1 o más`);
      if (!Number.isInteger(bonificacion) || bonificacion < 0) return setError(`Línea ${i + 1}: la bonificación no es válida`);
      if (bruto === null || descuento === null) return setError(`Línea ${i + 1}: el costo o el descuento no es válido`);
      ls.push({ presentacionId: l.presentacionId, cantidad, bonificacion, costoBrutoCentavos: bruto, descuentoCentavos: descuento });
    }
    setOcupado(true);
    try {
      const id = await api.guardarCompraBorrador(c?.compraId ?? null, {
        proveedorId, docTipo, docNumero: docNumero.trim(), docAutorizacion: docAut.trim() || undefined, docFecha, totalDocumentoCentavos: total,
        condicion, pagarHasta: condicion === "CREDITO" ? pagarHasta || undefined : undefined, observacion: observacion.trim() || undefined, lineas: ls,
      });
      alGuardar(id);
    } catch (err) { setError(mensajeDeError(err)); } finally { setOcupado(false); }
  }

  return (
    <form className="panel" onSubmit={enviar}>
      <h2>{c ? "Editar borrador" : "Nueva compra"}</h2>
      <label>Proveedor
        <select value={proveedorId} onChange={(e) => setProveedorId(Number(e.target.value))}>
          {proveedores.length === 0 && <option value={0}>Primero cree un proveedor</option>}
          {proveedores.map((p) => <option key={p.proveedorId} value={p.proveedorId}>{p.nombre}</option>)}
        </select>
      </label>
      <label>Documento
        <select value={docTipo} onChange={(e) => setDocTipo(e.target.value as typeof docTipo)}>
          <option value="NOTA_ENTREGA">Nota de entrega</option>
          <option value="FACTURA">Factura</option>
          <option value="OTRO">Otro</option>
        </select>
      </label>
      <label>Número<input value={docNumero} onChange={(e) => setDocNumero(e.target.value)} /></label>
      {docTipo === "FACTURA" && <label>CUF o número de autorización<input value={docAut} onChange={(e) => setDocAut(e.target.value)} /></label>}
      <label>Fecha del documento<input type="date" value={docFecha} max={hoyLocal()} onChange={(e) => setDocFecha(e.target.value)} /></label>
      <label>Condición
        <select value={condicion} onChange={(e) => setCondicion(e.target.value as typeof condicion)}>
          <option value="CONTADO">Contado</option>
          <option value="CREDITO">Crédito</option>
        </select>
      </label>
      {condicion === "CREDITO" && <label>Pagar hasta<input type="date" value={pagarHasta} onChange={(e) => setPagarHasta(e.target.value)} /></label>}
      <label>Observación (opcional)<input value={observacion} onChange={(e) => setObservacion(e.target.value)} /></label>

      <h3>Productos</h3>
      <SelectorPresentacion alElegir={(pr, nombre) => setLineas([...lineas, { presentacionId: pr.presentacionId, etiqueta: `${nombre} · ${pr.nombre}`, cantidad: "1", bonificacion: "0", bruto: "", descuento: "0" }])} />
      {lineas.length === 0 ? <p className="vacio">Busque un producto para agregarlo.</p> : (
        <table>
          <tbody>
            {lineas.map((l, i) => (
              <tr key={i}>
                <td>{l.etiqueta}</td>
                <td><input className="cant" value={l.cantidad} inputMode="numeric" onChange={(e) => cambia(i, "cantidad", e.target.value)} title="Cantidad" /></td>
                <td><input className="cant" value={l.bonificacion} inputMode="numeric" onChange={(e) => cambia(i, "bonificacion", e.target.value)} title="Bonificadas (regalo)" /></td>
                <td><input className="cant" value={l.bruto} inputMode="decimal" placeholder="Costo" onChange={(e) => cambia(i, "bruto", e.target.value)} title="Costo total de la línea (Bs)" /></td>
                <td><input className="cant" value={l.descuento} inputMode="decimal" onChange={(e) => cambia(i, "descuento", e.target.value)} title="Descuento (Bs)" /></td>
                <td className="num">{bs(neto(l))}</td>
                <td><button type="button" onClick={() => setLineas(lineas.filter((_, j) => j !== i))}>Quitar</button></td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {lineas.length > 0 && <p className="vacio">Columnas: cantidad · bonificadas (regalo) · costo total de la línea · descuento · neto.</p>}
      <p className="total">Suma de líneas {bs(suma)}</p>
      <label>Total que dice el documento (Bs; vacío = la suma)<input value={totalDoc} inputMode="decimal" onChange={(e) => setTotalDoc(e.target.value)} placeholder={aBs(suma)} /></label>
      {error && <p className="error">{error}</p>}
      <button className="cobrar" disabled={ocupado || !docNumero.trim() || lineas.length === 0}>Guardar borrador</button>
      <button type="button" onClick={alCerrar}>Cancelar</button>
    </form>
  );
}

/** Busca un producto y deja elegir una de sus presentaciones. */
function SelectorPresentacion({ alElegir }: { alElegir: (p: FilaPresentacion, nombreProducto: string) => void }) {
  const [texto, setTexto] = useState("");
  const [productos, setProductos] = useState<FilaProducto[]>([]);
  const [abierto, setAbierto] = useState<FilaProducto | null>(null);
  const [presentaciones, setPresentaciones] = useState<FilaPresentacion[]>([]);

  useEffect(() => {
    if (texto.trim().length < 2) { setProductos([]); return; }
    const t = setTimeout(() => { api.listarProductos(texto, false).then(setProductos).catch(() => {}); }, 250);
    return () => clearTimeout(t);
  }, [texto]);

  async function abrir(p: FilaProducto) {
    setAbierto(p);
    try { setPresentaciones((await api.presentacionesProducto(p.productoId)).filter((x) => x.activo)); } catch { setPresentaciones([]); }
  }

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
      <input value={texto} onChange={(e) => { setTexto(e.target.value); setAbierto(null); }} placeholder="Buscar producto por nombre, código o código de barras" />
      {!abierto && productos.length > 0 && (
        <ul className="resultados" style={{ maxHeight: "12rem" }}>
          {productos.map((p) => <li key={p.productoId}><button type="button" onClick={() => void abrir(p)}><span>{p.nombre}</span><span>{p.codigoInterno}</span></button></li>)}
        </ul>
      )}
      {abierto && (
        <div>
          <p className="vacio">{abierto.nombre}: elija la presentación que viene en el documento</p>
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            {presentaciones.map((pr) => (
              <button type="button" key={pr.presentacionId} onClick={() => { alElegir(pr, abierto.nombre); setAbierto(null); setTexto(""); setProductos([]); }}>
                {pr.nombre}{pr.factor > 1 ? ` (x${pr.factor})` : ""}
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

// ---------------------------------------------------------------- Recepción

interface LoteForm { numero: string; vencimiento: string; cantidad: string }

function Recepcion({ d, ubicaciones, alConfirmar, alCerrar }: { d: DetalleCompra; ubicaciones: FilaUbicacion[]; alConfirmar: () => void; alCerrar: () => void }) {
  const predeterminada = ubicaciones.find((u) => u.permiteVenta)?.id ?? ubicaciones[0]?.id ?? 0;
  const [ubic, setUbic] = useState<Record<number, number>>(Object.fromEntries(d.lineas.map((l) => [l.linea, predeterminada])));
  const [lotes, setLotes] = useState<Record<number, LoteForm[]>>(Object.fromEntries(d.lineas.map((l) => [l.linea, [{ numero: "", vencimiento: "", cantidad: String(l.cantidadBase) }]])));
  const [motivo, setMotivo] = useState("");
  const [error, setError] = useState("");
  const [ocupado, setOcupado] = useState(false);

  const cambia = (linea: number, i: number, k: keyof LoteForm, v: string) =>
    setLotes({ ...lotes, [linea]: lotes[linea].map((x, j) => (j === i ? { ...x, [k]: v } : x)) });

  async function enviar(e: FormEvent) {
    e.preventDefault();
    setError("");
    const recepcion = d.lineas.map((l) => ({
      linea: l.linea,
      ubicacionId: ubic[l.linea],
      lotes: lotes[l.linea].map((x) => ({ numero: x.numero.trim(), vencimiento: x.vencimiento || undefined, cantidadBase: Number(x.cantidad) })),
    }));
    setOcupado(true);
    try { await api.confirmarCompra(d.cabecera.compraId, recepcion, motivo.trim() || undefined); alConfirmar(); }
    catch (err) { setError(mensajeDeError(err)); } finally { setOcupado(false); }
  }

  return (
    <form className="panel" onSubmit={enviar}>
      <h2>Recibir mercadería</h2>
      <p className="vacio">{d.cabecera.proveedor} · {TEXTO_DOC[d.cabecera.docTipo]} {d.cabecera.docNumero}. Anote el lote y el vencimiento que trae cada producto. Si viene en varios lotes, agréguelos.</p>
      {d.lineas.map((l) => {
        const lista = lotes[l.linea];
        const suma = lista.reduce((a, x) => a + (Number(x.cantidad) || 0), 0);
        return (
          <div key={l.linea} style={{ borderTop: "1px solid #d9e2ec", paddingTop: 8, display: "flex", flexDirection: "column", gap: 6 }}>
            <b>{l.producto}</b>
            <small>{l.cantidad} × {l.presentacion}{l.bonificacion > 0 && ` + ${l.bonificacion} de regalo`} = {l.cantidadBase} {l.unidadBase} · {bs(l.costoNetoCentavos)}</small>
            <label>Ubicación
              <select value={ubic[l.linea]} onChange={(e) => setUbic({ ...ubic, [l.linea]: Number(e.target.value) })}>
                {ubicaciones.map((u) => <option key={u.id} value={u.id}>{u.nombre}</option>)}
              </select>
            </label>
            {lista.map((x, i) => (
              <div key={i} style={{ display: "flex", gap: 6 }}>
                <input value={x.numero} placeholder="Lote" onChange={(e) => cambia(l.linea, i, "numero", e.target.value)} />
                <input type="date" value={x.vencimiento} title={l.manejaVencimiento ? "Vencimiento (obligatorio)" : "Vencimiento"} onChange={(e) => cambia(l.linea, i, "vencimiento", e.target.value)} />
                <input className="cant" value={x.cantidad} inputMode="numeric" title={`Cantidad en ${l.unidadBase}`} onChange={(e) => cambia(l.linea, i, "cantidad", e.target.value)} />
                {lista.length > 1 && <button type="button" onClick={() => setLotes({ ...lotes, [l.linea]: lista.filter((_, j) => j !== i) })}>Quitar</button>}
              </div>
            ))}
            <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
              <button type="button" onClick={() => setLotes({ ...lotes, [l.linea]: [...lista, { numero: "", vencimiento: "", cantidad: "" }] })}>Otro lote</button>
              <small className={suma === l.cantidadBase ? "exito" : "error"}>Suman {suma} de {l.cantidadBase} {l.unidadBase}</small>
            </div>
          </div>
        );
      })}
      <label>Motivo de excepción (solo si el sistema lo pide: vida útil corta o costo muy distinto al anterior)
        <input value={motivo} onChange={(e) => setMotivo(e.target.value)} />
      </label>
      {error && <p className="error">{error}</p>}
      <button className="cobrar" disabled={ocupado || ubicaciones.length === 0}>Confirmar y recibir</button>
      <button type="button" onClick={alCerrar}>Volver</button>
    </form>
  );
}

// ---------------------------------------------------------------- Proveedores

function Proveedores() {
  const [lista, setLista] = useState<FilaProveedor[]>([]);
  const [inactivos, setInactivos] = useState(false);
  const [editando, setEditando] = useState<FilaProveedor | null>(null);
  const [f, setF] = useState({ nombre: "", nit: "", telefono: "", email: "" });
  const [error, setError] = useState("");
  const [aviso, setAviso] = useState("");

  const cargar = useCallback(() => { api.listarProveedores(inactivos).then(setLista).catch((e) => setError(mensajeDeError(e))); }, [inactivos]);
  useEffect(cargar, [cargar]);

  function editar(p: FilaProveedor | null) {
    setEditando(p);
    setF({ nombre: p?.nombre ?? "", nit: p?.nit ?? "", telefono: p?.telefono ?? "", email: p?.email ?? "" });
    setError(""); setAviso("");
  }

  async function guardar(e: FormEvent) {
    e.preventDefault();
    setError(""); setAviso("");
    const datos = { nombre: f.nombre.trim(), nit: f.nit.trim() || undefined, telefono: f.telefono.trim() || undefined, email: f.email.trim() || undefined };
    try {
      if (editando) await api.editarProveedor(editando.proveedorId, datos); else await api.crearProveedor(datos);
      const texto = editando ? "Proveedor guardado" : "Proveedor creado";
      editar(null);
      setAviso(texto);
      cargar();
    } catch (err) { setError(mensajeDeError(err)); }
  }

  const campo = (k: keyof typeof f) => ({ value: f[k], onChange: (e: { target: { value: string } }) => setF({ ...f, [k]: e.target.value }) });

  return (
    <div className="venta">
      <section className="panel">
        <h2>Proveedores</h2>
        <label style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
          <input type="checkbox" checked={inactivos} onChange={(e) => setInactivos(e.target.checked)} /> Ver también los inactivos
        </label>
        {lista.length === 0 ? <p className="vacio">No hay proveedores.</p> : (
          <table>
            <tbody>
              {lista.map((p) => (
                <tr key={p.proveedorId} style={p.activo ? undefined : { opacity: 0.55 }}>
                  <td>{p.nombre}<br /><small>{[p.nit && `NIT ${p.nit}`, p.telefono, p.email].filter(Boolean).join(" · ") || "sin datos de contacto"}</small></td>
                  <td>
                    <button onClick={() => editar(p)}>Editar</button>{" "}
                    <button onClick={async () => { try { await api.cambiarActivoProveedor(p.proveedorId, !p.activo); cargar(); } catch (err) { setError(mensajeDeError(err)); } }}>{p.activo ? "Desactivar" : "Activar"}</button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </section>
      <form className="panel" onSubmit={guardar}>
        <h2>{editando ? "Editar proveedor" : "Nuevo proveedor"}</h2>
        <label>Nombre<input {...campo("nombre")} /></label>
        <label>NIT (opcional)<input {...campo("nit")} /></label>
        <label>Teléfono (opcional)<input {...campo("telefono")} /></label>
        <label>Correo (opcional)<input {...campo("email")} /></label>
        {error && <p className="error">{error}</p>}
        {aviso && <p className="exito">{aviso}</p>}
        <button className="cobrar" disabled={!f.nombre.trim()}>{editando ? "Guardar" : "Crear proveedor"}</button>
        {editando && <button type="button" onClick={() => editar(null)}>Cancelar</button>}
      </form>
    </div>
  );
}
