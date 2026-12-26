import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Maestro } from "./ui";
import { DevolucionesProveedor, PorPagar } from "./CuentasProveedor";
import {
  api, aCentavos, bs, mensajeDeError,
  type DetalleCompra, type FilaCompra, type FilaPresentacion, type FilaProducto, type FilaProveedor, type FilaUbicacion, type UsuarioSesion,
} from "./api";

type Modo = { tipo: "ninguno" } | { tipo: "ver"; id: number } | { tipo: "nueva" } | { tipo: "editar"; id: number } | { tipo: "recibir"; id: number };

const TEXTO_DOC: Record<string, string> = { FACTURA: "Factura", NOTA_ENTREGA: "Nota de entrega", OTRO: "Otro" };
const TEXTO_ESTADO: Record<string, string> = { BORRADOR: "Borrador", CONFIRMADA: "Confirmada", CANCELADA: "Cancelada" };

const BADGE_ESTADO: Record<string, string> = { BORRADOR: "info", CONFIRMADA: "success", CANCELADA: "danger" };

function hoyLocal(): string {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** "5,2" o "-1.5" a décimas de °C; null si no es válido. */
function aDecimas(texto: string): number | null {
  const m = texto.trim().replace(",", ".").match(/^(-?)(\d+)(?:\.(\d))?$/);
  if (!m) return null;
  const v = Number(m[2]) * 10 + Number(m[3] ?? 0);
  return m[1] ? -v : v;
}

const aGrados = (decimas: number) => (decimas / 10).toFixed(1).replace(".", ",");

export default function Compras({ yo }: { yo: UsuarioSesion }) {
  const puedePagos = yo.permisos.includes("compras.pagos");
  const [seccion, setSeccion] = useState<"compras" | "por-pagar" | "devoluciones" | "proveedores">("compras");
  return (
    <>
      <div className="subtabs">
        <button aria-pressed={seccion === "compras"} onClick={() => setSeccion("compras")}>Compras</button>
        {puedePagos && <button aria-pressed={seccion === "por-pagar"} onClick={() => setSeccion("por-pagar")}>Por pagar</button>}
        {puedePagos && <button aria-pressed={seccion === "devoluciones"} onClick={() => setSeccion("devoluciones")}>Devoluciones al proveedor</button>}
        <button aria-pressed={seccion === "proveedores"} onClick={() => setSeccion("proveedores")}>Proveedores</button>
      </div>
      {seccion === "compras" ? <ListaCompras yo={yo} />
        : seccion === "por-pagar" ? <PorPagar />
        : seccion === "devoluciones" ? <DevolucionesProveedor />
        : <Proveedores />}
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

  // Los formularios usan todo el ancho; la lista y el detalle van juntos.
  if (modo.tipo === "nueva") {
    return <FormCompra key="nueva" inicial={null} proveedores={proveedores} alGuardar={(id) => terminado(id, "Borrador guardado")} alCerrar={() => setModo({ tipo: "ninguno" })} />;
  }
  if (modo.tipo === "editar") {
    return <Cargando id={modo.id}>{(d) => <FormCompra key={`e${modo.id}`} inicial={d} proveedores={proveedores} alGuardar={(id) => terminado(id, "Borrador guardado")} alCerrar={() => setModo({ tipo: "ver", id: modo.id })} />}</Cargando>;
  }
  if (modo.tipo === "recibir") {
    return <Cargando id={modo.id}>{(d) => <Recepcion key={`r${modo.id}`} d={d} ubicaciones={ubicaciones} alConfirmar={() => terminado(modo.id, "Compra confirmada: la mercadería ya está en existencias")} alCerrar={() => setModo({ tipo: "ver", id: modo.id })} />}</Cargando>;
  }

  return (
    <Maestro
      hayDetalle={modo.tipo === "ver"}
      alVolver={() => setModo({ tipo: "ninguno" })}
      lista={
        <section className="panel">
          <h2>Compras</h2>
          <button className={modo.tipo === "ninguno" ? "btn-primary" : ""} onClick={() => { setModo({ tipo: "nueva" }); setAviso(""); setError(""); }}>Nueva compra</button>
          {error && <p className="error" role="alert">{error}</p>}
          {aviso && <p className="exito" role="status">{aviso}</p>}
          {compras.length === 0 ? <p className="vacio">Todavía no hay compras. Cree la primera con «Nueva compra».</p> : (
            <ul className="resultados">
              {compras.map((c) => (
                <li key={c.compraId}>
                  <button className={modo.tipo === "ver" && modo.id === c.compraId ? "activo" : ""} onClick={() => { setModo({ tipo: "ver", id: c.compraId }); setAviso(""); setError(""); }}>
                    <span>{c.proveedor} · {TEXTO_DOC[c.docTipo]} {c.docNumero}</span>
                    <span className="monto">{bs(c.totalCentavos)}</span>
                    <small>{c.docFecha} <span className={`badge ${BADGE_ESTADO[c.estado]}`}>{TEXTO_ESTADO[c.estado]}</span></small>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </section>
      }
      detalle={modo.tipo !== "ver" ? <section className="panel"><p className="vacio">Elija una compra o cree una nueva.</p></section> : (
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
    />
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
        {" "}<span className={`badge ${BADGE_ESTADO[c.estado]}`}>{TEXTO_ESTADO[c.estado]}</span>
      </p>
      {c.observacion && <p className="vacio">{c.observacion}</p>}
      <table>
        <thead><tr><th>Producto</th><th className="num">Costo neto</th></tr></thead>
        <tbody>
          {d.lineas.map((l) => (
            <tr key={l.linea}>
              <td>
                {l.producto}<br />
                <small>
                  {l.cantidad} × {l.presentacion}{l.bonificacion > 0 && ` + ${l.bonificacion} de regalo`} = {l.cantidadBase} {l.unidadBase}
                  {l.descuentoCentavos > 0 && ` · descuento ${bs(l.descuentoCentavos)}`}
                  {l.cadenaFrio && l.temperaturaDc !== null && <> · <span className="badge info">{aGrados(l.temperaturaDc)} °C</span></>}
                  {l.lotes.map((x) => <span key={x.numero}><br />Lote {x.numero}{x.vencimiento && ` (vence ${x.vencimiento})`}: {x.cantidadBase} · {bs(x.costoCentavos)} · {x.ubicacion}</span>)}
                  {l.excepcionMotivo && <><br /><span className="badge warning">Excepción</span> {l.excepcionMotivo}</>}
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
          {puedeConfirmar && <button className="btn-primary" onClick={alRecibir}>Recibir y confirmar</button>}
          <button className="btn-danger separado" onClick={alCancelar}>Cancelar borrador</button>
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
  cadenaFrio: boolean;
  /** En °C, como lo escribe la persona ("5,2"). */
  temperatura: string;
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
  // Al guardar, el descuento global ya quedó repartido en las líneas: al editar se ve dentro de cada descuento.
  const [descGlobal, setDescGlobal] = useState("");
  const [lineas, setLineas] = useState<LineaForm[]>(
    inicial?.lineas.map((l) => ({
      presentacionId: l.presentacionId, etiqueta: `${l.producto} · ${l.presentacion}`, cantidad: String(l.cantidad), bonificacion: String(l.bonificacion),
      bruto: aBs(l.costoBrutoCentavos), descuento: aBs(l.descuentoCentavos), cadenaFrio: l.cadenaFrio,
      temperatura: l.temperaturaDc !== null ? aGrados(l.temperaturaDc) : "",
    })) ?? [],
  );
  const [error, setError] = useState("");
  const [ocupado, setOcupado] = useState(false);

  const cambia = (i: number, k: keyof LineaForm, v: string) => setLineas(lineas.map((l, j) => (j === i ? { ...l, [k]: v } : l)));
  const neto = (l: LineaForm) => (aCentavos(l.bruto) ?? 0) - (aCentavos(l.descuento || "0") ?? 0);
  const sumaLineas = lineas.reduce((a, l) => a + neto(l), 0);
  const descuentoGlobal = descGlobal.trim() === "" ? 0 : aCentavos(descGlobal);
  const suma = sumaLineas - (descuentoGlobal ?? 0);

  async function enviar(e: FormEvent) {
    e.preventDefault();
    setError("");
    if (!proveedorId) return setError("Elija un proveedor");
    if (lineas.length === 0) return setError("Agregue al menos una línea");
    const total = totalDoc.trim() === "" ? suma : aCentavos(totalDoc);
    if (total === null) return setError("El total del documento no es válido");
    if (descuentoGlobal === null) return setError("El descuento global no es válido");
    const ls = [];
    for (const [i, l] of lineas.entries()) {
      const cantidad = Number(l.cantidad), bonificacion = Number(l.bonificacion || "0");
      const bruto = aCentavos(l.bruto), descuento = aCentavos(l.descuento || "0");
      if (!Number.isInteger(cantidad) || cantidad < 1) return setError(`Línea ${i + 1}: la cantidad debe ser 1 o más`);
      if (!Number.isInteger(bonificacion) || bonificacion < 0) return setError(`Línea ${i + 1}: la bonificación no es válida`);
      if (bruto === null || descuento === null) return setError(`Línea ${i + 1}: el costo o el descuento no es válido`);
      const temperaturaDc = l.cadenaFrio ? aDecimas(l.temperatura) : null;
      if (l.cadenaFrio && temperaturaDc === null) return setError(`Línea ${i + 1}: anote la temperatura al recibir (cadena de frío), por ejemplo 5,2`);
      ls.push({ presentacionId: l.presentacionId, cantidad, bonificacion, costoBrutoCentavos: bruto, descuentoCentavos: descuento, temperaturaDc });
    }
    setOcupado(true);
    try {
      const id = await api.guardarCompraBorrador(c?.compraId ?? null, {
        proveedorId, docTipo, docNumero: docNumero.trim(), docAutorizacion: docAut.trim() || undefined, docFecha, totalDocumentoCentavos: total, descuentoGlobalCentavos: descuentoGlobal,
        condicion, pagarHasta: condicion === "CREDITO" ? pagarHasta || undefined : undefined, observacion: observacion.trim() || undefined, lineas: ls,
      });
      alGuardar(id);
    } catch (err) { setError(mensajeDeError(err)); } finally { setOcupado(false); }
  }

  return (
    <form className="panel" onSubmit={enviar}>
      <h2>{c ? "Editar borrador" : "Nueva compra"}</h2>
      <div className="dos-campos">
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
      </div>

      <h3>Productos</h3>
      <SelectorPresentacion alElegir={(pr, p) => setLineas([...lineas, { presentacionId: pr.presentacionId, etiqueta: `${p.nombre} · ${pr.nombre}`, cantidad: "1", bonificacion: "0", bruto: "", descuento: "0", cadenaFrio: p.cadenaFrio, temperatura: "" }])} />
      {lineas.length === 0 ? <p className="vacio">Busque un producto para agregarlo.</p> : (
        <div className="tabla">
        <table>
          <thead><tr><th>Producto</th><th>Cant.</th><th>Regalo</th><th>Costo (Bs)</th><th>Desc. (Bs)</th><th className="num">Neto</th><th /></tr></thead>
          <tbody>
            {lineas.map((l, i) => (
              <tr key={i}>
                <td>
                  {l.etiqueta}
                  {l.cadenaFrio && (
                    <label className="fila">
                      <small>Cadena de frío: temperatura al recibir (°C)</small>
                      <input className="cant" value={l.temperatura} inputMode="decimal" placeholder="5,0" onChange={(e) => cambia(i, "temperatura", e.target.value)} aria-label={`Temperatura al recibir (°C): ${l.etiqueta}`} />
                    </label>
                  )}
                </td>
                <td><input className="cant" value={l.cantidad} inputMode="numeric" onChange={(e) => cambia(i, "cantidad", e.target.value)} title="Cantidad" aria-label={`Cantidad: ${l.etiqueta}`} /></td>
                <td><input className="cant" value={l.bonificacion} inputMode="numeric" onChange={(e) => cambia(i, "bonificacion", e.target.value)} title="Bonificadas (regalo)" aria-label={`Bonificadas (regalo): ${l.etiqueta}`} /></td>
                <td><input className="cant" value={l.bruto} inputMode="decimal" placeholder="Costo" onChange={(e) => cambia(i, "bruto", e.target.value)} title="Costo total de la línea (Bs)" aria-label={`Costo total de la línea (Bs): ${l.etiqueta}`} /></td>
                <td><input className="cant" value={l.descuento} inputMode="decimal" onChange={(e) => cambia(i, "descuento", e.target.value)} title="Descuento (Bs)" aria-label={`Descuento (Bs): ${l.etiqueta}`} /></td>
                <td className="num">{bs(neto(l))}</td>
                <td><button type="button" className="btn-secondary btn-sm" onClick={() => setLineas(lineas.filter((_, j) => j !== i))}>Quitar</button></td>
              </tr>
            ))}
          </tbody>
        </table>
        </div>
      )}
      <div className="dos-campos">
        <label>Descuento global del documento (Bs; opcional)<input value={descGlobal} inputMode="decimal" onChange={(e) => setDescGlobal(e.target.value)} placeholder="0,00" /></label>
        <label>Total que dice el documento (Bs; vacío = la suma)<input value={totalDoc} inputMode="decimal" onChange={(e) => setTotalDoc(e.target.value)} placeholder={aBs(suma)} /></label>
      </div>
      {(descuentoGlobal ?? 0) > 0 && <p className="vacio">El descuento global se reparte entre las líneas según su neto, para que el costo de cada lote ya lo incluya.</p>}
      <p className="total">{(descuentoGlobal ?? 0) > 0 ? `Suma de líneas ${bs(sumaLineas)} − descuento ${bs(descuentoGlobal ?? 0)} = ${bs(suma)}` : `Suma de líneas ${bs(suma)}`}</p>
      {error && <p className="error">{error}</p>}
      <div className="fila">
        <button className="btn-primary" disabled={ocupado || !docNumero.trim() || lineas.length === 0}>Guardar borrador</button>
        <button type="button" onClick={alCerrar}>Cancelar</button>
      </div>
    </form>
  );
}

/** Busca un producto y deja elegir una de sus presentaciones. */
function SelectorPresentacion({ alElegir }: { alElegir: (p: FilaPresentacion, producto: FilaProducto) => void }) {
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
      <input aria-label="Buscar producto" value={texto} onChange={(e) => { setTexto(e.target.value); setAbierto(null); }} placeholder="Buscar producto por nombre, código o código de barras" />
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
              <button type="button" key={pr.presentacionId} onClick={() => { alElegir(pr, abierto); setAbierto(null); setTexto(""); setProductos([]); }}>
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
          <div key={l.linea} className="pila">
            <hr />
            <b>{l.producto}</b>
            <small>{l.cantidad} × {l.presentacion}{l.bonificacion > 0 && ` + ${l.bonificacion} de regalo`} = {l.cantidadBase} {l.unidadBase} · {bs(l.costoNetoCentavos)}</small>
            {l.cadenaFrio && l.temperaturaDc !== null && <small>Cadena de frío: llegó a {aGrados(l.temperaturaDc)} °C. Si está fuera del rango permitido, recíbala en una ubicación de cuarentena.</small>}
            <label>Ubicación
              <select value={ubic[l.linea]} onChange={(e) => setUbic({ ...ubic, [l.linea]: Number(e.target.value) })}>
                {ubicaciones.map((u) => <option key={u.id} value={u.id}>{u.nombre}</option>)}
              </select>
            </label>
            {lista.map((x, i) => (
              <div key={i} className="fila fin">
                <label>Lote<input value={x.numero} onChange={(e) => cambia(l.linea, i, "numero", e.target.value)} /></label>
                <label>{l.manejaVencimiento ? "Vencimiento (obligatorio)" : "Vencimiento"}<input type="date" value={x.vencimiento} onChange={(e) => cambia(l.linea, i, "vencimiento", e.target.value)} /></label>
                <label>Cantidad ({l.unidadBase})<input className="cant" value={x.cantidad} inputMode="numeric" onChange={(e) => cambia(l.linea, i, "cantidad", e.target.value)} /></label>
                {lista.length > 1 && <button type="button" onClick={() => setLotes({ ...lotes, [l.linea]: lista.filter((_, j) => j !== i) })}>Quitar</button>}
              </div>
            ))}
            <div className="fila">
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
      <div className="fila">
        <button className="btn-primary" disabled={ocupado || ubicaciones.length === 0}>Confirmar y recibir</button>
        <button type="button" onClick={alCerrar}>Volver</button>
      </div>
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
    <div className="dos">
      <section className="panel">
        <h2>Proveedores</h2>
        <label className="casilla">
          <input type="checkbox" checked={inactivos} onChange={(e) => setInactivos(e.target.checked)} /> Ver también los inactivos
        </label>
        {lista.length === 0 ? <p className="vacio">No hay proveedores.</p> : (
          <table>
            <thead><tr><th>Proveedor</th><th /></tr></thead>
            <tbody>
              {lista.map((p) => (
                <tr key={p.proveedorId} className={p.activo ? undefined : "inactivo"}>
                  <td>{p.nombre}{!p.activo && <span className="badge danger">inactivo</span>}<br /><small>{[p.nit && `NIT ${p.nit}`, p.telefono, p.email].filter(Boolean).join(" · ") || "sin datos de contacto"}</small></td>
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
        <button className="btn-primary" disabled={!f.nombre.trim()}>{editando ? "Guardar" : "Crear proveedor"}</button>
        {editando && <button type="button" onClick={() => editar(null)}>Cancelar</button>}
      </form>
    </div>
  );
}
