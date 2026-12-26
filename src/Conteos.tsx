import { useCallback, useEffect, useState } from "react";
import { Maestro } from "./ui";
import { api, mensajeDeError, type FilaConteo, type FilaLote, type FilaProducto, type FilaUbicacion, type LineaConteo, type UsuarioSesion } from "./api";

const TEXTO_ESTADO: Record<FilaConteo["estado"], { texto: string; badge: string }> = {
  ABIERTO: { texto: "Abierto", badge: "info" }, CERRADO: { texto: "Cerrado", badge: "success" }, CANCELADO: { texto: "Cancelado", badge: "danger" },
};

export default function Conteos({ yo }: { yo: UsuarioSesion }) {
  const puedeContar = yo.permisos.includes("stock.ajustar");
  const [lista, setLista] = useState<FilaConteo[]>([]);
  const [ubicaciones, setUbicaciones] = useState<FilaUbicacion[]>([]);
  const [ubicacionId, setUbicacionId] = useState<number | "">("");
  const [elegidoId, setElegidoId] = useState<number | null>(null);
  const [error, setError] = useState("");

  const cargar = useCallback(() => { api.listarConteos().then(setLista).catch((e) => setError(mensajeDeError(e))); }, []);
  useEffect(cargar, [cargar]);
  useEffect(() => {
    api.listarUbicaciones().then((u) => { const sin = u.filter((x) => x.nombre !== "Devoluciones"); setUbicaciones(sin); setUbicacionId(sin[0]?.id ?? ""); }).catch(() => {});
  }, []);

  async function abrir() {
    if (ubicacionId === "") return;
    setError("");
    try { const id = await api.abrirConteo(ubicacionId); cargar(); setElegidoId(id); } catch (e) { setError(mensajeDeError(e)); }
  }

  return (
    <Maestro
      hayDetalle={elegidoId !== null}
      alVolver={() => setElegidoId(null)}
      lista={
        <section className="panel">
          <h2>Conteo físico</h2>
          <p className="vacio">Cuente lo que hay en una ubicación y, al cerrar, las diferencias quedan como ajustes con su acta.</p>
          {puedeContar && (
            <div className="fila fin">
              <label>Ubicación
                <select value={ubicacionId} onChange={(e) => setUbicacionId(Number(e.target.value))}>
                  {ubicaciones.map((u) => <option key={u.id} value={u.id}>{u.nombre}</option>)}
                </select>
              </label>
              <button className="btn-primary" disabled={ubicacionId === ""} onClick={() => void abrir()}>Empezar conteo</button>
            </div>
          )}
          {error && <p className="error" role="alert">{error}</p>}
          {lista.length === 0 ? <p className="vacio">Todavía no hay conteos.</p> : (
            <ul className="resultados">
              {lista.map((k) => (
                <li key={k.conteoId}>
                  <button className={elegidoId === k.conteoId ? "activo" : ""} onClick={() => setElegidoId(k.conteoId)}>
                    <span>N.º {k.conteoId} · {k.ubicacion}</span>
                    <span>{k.contadas}/{k.lineas}</span>
                    <small>{k.creadoEn} · {k.creadoPor} <span className={`badge ${TEXTO_ESTADO[k.estado].badge}`}>{TEXTO_ESTADO[k.estado].texto}</span></small>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </section>
      }
      detalle={elegidoId === null ? <section className="panel"><p className="vacio">Elija un conteo o empiece uno.</p></section>
        : <Detalle key={elegidoId} id={elegidoId} puedeContar={puedeContar} alCambiar={cargar} />}
    />
  );
}

function Detalle({ id, puedeContar, alCambiar }: { id: number; puedeContar: boolean; alCambiar: () => void }) {
  const [conteo, setConteo] = useState<FilaConteo | null>(null);
  const [lineas, setLineas] = useState<LineaConteo[]>([]);
  // Lo que se está escribiendo por lote; se guarda al salir del campo.
  const [textos, setTextos] = useState<Record<number, string>>({});
  const [motivo, setMotivo] = useState("");
  const [msg, setMsg] = useState<{ tipo: "error" | "exito"; texto: string } | null>(null);

  const cargar = useCallback(() => {
    api.detalleConteo(id).then((d) => {
      setConteo(d.conteo); setLineas(d.lineas);
      setTextos(Object.fromEntries(d.lineas.map((l) => [l.loteId, l.contado === null ? "" : String(l.contado)])));
    }).catch((e) => setMsg({ tipo: "error", texto: mensajeDeError(e) }));
  }, [id]);
  useEffect(cargar, [cargar]);

  const abierto = conteo?.estado === "ABIERTO" && puedeContar;

  async function guardar(loteId: number) {
    const t = (textos[loteId] ?? "").trim();
    const n = t === "" ? null : Number(t);
    if (n !== null && (!Number.isInteger(n) || n < 0)) return setMsg({ tipo: "error", texto: "Lo contado debe ser un número entero de 0 o más" });
    const actual = lineas.find((l) => l.loteId === loteId)?.contado ?? null;
    if (n === actual) return;
    try { await api.anotarConteo(id, loteId, n); setMsg(null); cargar(); alCambiar(); } catch (e) { setMsg({ tipo: "error", texto: mensajeDeError(e) }); }
  }

  async function cerrar() {
    setMsg(null);
    try {
      const r = await api.cerrarConteo(id, motivo.trim());
      setMsg({ tipo: "exito", texto: r.ajustes === 0 ? "Conteo cerrado: todo coincidía" : `Conteo cerrado con ${r.ajustes} ajuste(s): sobran ${r.sobrante} y faltan ${r.faltante} unidades` });
      cargar(); alCambiar();
    } catch (e) { setMsg({ tipo: "error", texto: mensajeDeError(e) }); }
  }

  async function cancelar() {
    if (!window.confirm("¿Cancelar este conteo? No se ajusta nada.")) return;
    try { await api.cancelarConteo(id); cargar(); alCambiar(); } catch (e) { setMsg({ tipo: "error", texto: mensajeDeError(e) }); }
  }

  if (!conteo) return <section className="panel"><p className="vacio">Cargando…</p></section>;
  const faltan = lineas.filter((l) => l.contado === null).length;

  return (
    <section className="panel">
      <h2>Conteo N.º {conteo.conteoId} · {conteo.ubicacion} <span className={`badge ${TEXTO_ESTADO[conteo.estado].badge}`}>{TEXTO_ESTADO[conteo.estado].texto}</span></h2>
      <p className="vacio">
        Empezó {conteo.creadoEn} ({conteo.creadoPor}){conteo.cerradoEn && ` · terminó ${conteo.cerradoEn}`}{conteo.observacion && ` · ${conteo.observacion}`}
      </p>
      {abierto && <p className="vacio">La comparación se hace al cerrar, con el saldo de ese momento. Evite vender de esta ubicación mientras cuenta.</p>}
      {lineas.length === 0 ? <p className="vacio">No hay lotes con saldo en esta ubicación. Agregue los que encuentre en el estante.</p> : (
        <div className="tabla">
          <table>
            <thead><tr><th>Producto y lote</th><th className="num">{conteo.estado === "CERRADO" ? "Sistema al cerrar" : "Sistema"}</th><th className="num">Contado</th><th className="num">Diferencia</th></tr></thead>
            <tbody>
              {lineas.map((l) => {
                const dif = l.contado === null ? null : l.contado - l.sistema;
                return (
                  <tr key={l.loteId}>
                    <td>{l.producto}<br /><small>Lote {l.numero}{l.vencimiento && ` · vence ${l.vencimiento}`}</small></td>
                    <td className="num">{l.sistema} {l.unidadBase}</td>
                    <td className="num">
                      {abierto ? (
                        <input className="cant" value={textos[l.loteId] ?? ""} inputMode="numeric" placeholder="—" aria-label={`Contado: ${l.producto}, lote ${l.numero}`}
                          onChange={(e) => setTextos({ ...textos, [l.loteId]: e.target.value })} onBlur={() => void guardar(l.loteId)} />
                      ) : l.contado ?? "—"}
                    </td>
                    <td className="num">{dif === null ? "" : dif === 0 ? "0" : <span className={`badge ${dif < 0 ? "danger" : "warning"}`}>{dif > 0 ? `+${dif}` : dif}</span>}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
      {abierto && <AgregarLote alElegir={async (loteId) => { try { await api.anotarConteo(id, loteId, null); cargar(); } catch (e) { setMsg({ tipo: "error", texto: mensajeDeError(e) }); } }} />}
      {msg && <p className={msg.tipo} role={msg.tipo === "error" ? "alert" : "status"}>{msg.texto}</p>}
      {abierto && (
        <div className="pila">
          <label>Motivo del conteo (queda en el acta y en cada ajuste)<input value={motivo} onChange={(e) => setMotivo(e.target.value)} placeholder="Inventario mensual" /></label>
          {faltan > 0 && <small className="error">Faltan {faltan} lote(s) por contar (anote 0 si no hay).</small>}
          <div className="fila">
            <button className="btn-primary" disabled={faltan > 0 || !motivo.trim() || lineas.length === 0} onClick={() => void cerrar()}>Cerrar y ajustar</button>
            <button className="btn-danger" onClick={() => void cancelar()}>Cancelar conteo</button>
          </div>
        </div>
      )}
    </section>
  );
}

/** Un lote que está en el estante pero no en la lista: se busca el producto y se elige el lote. */
function AgregarLote({ alElegir }: { alElegir: (loteId: number) => void }) {
  const [texto, setTexto] = useState("");
  const [productos, setProductos] = useState<FilaProducto[]>([]);
  const [lotes, setLotes] = useState<FilaLote[] | null>(null);

  useEffect(() => {
    if (texto.trim().length < 2) { setProductos([]); return; }
    const t = setTimeout(() => { api.listarProductos(texto, false).then((p) => setProductos(p.filter((x) => !x.controlado))).catch(() => {}); }, 250);
    return () => clearTimeout(t);
  }, [texto]);

  async function abrir(p: FilaProducto) {
    const l = await api.lotesProducto(p.productoId).catch(() => [] as FilaLote[]);
    const unicos = new Map<number, FilaLote>();
    l.filter((x) => x.estado !== "ANULADO").forEach((x) => unicos.set(x.loteId, x));
    setLotes([...unicos.values()]);
  }

  return (
    <details>
      <summary>Agregar un lote que no está en la lista</summary>
      <input aria-label="Buscar producto" value={texto} placeholder="Producto" onChange={(e) => { setTexto(e.target.value); setLotes(null); }} />
      {lotes === null ? productos.length > 0 && (
        <ul className="resultados" style={{ maxHeight: "10rem" }}>
          {productos.map((p) => <li key={p.productoId}><button type="button" onClick={() => void abrir(p)}><span>{p.nombre}</span><span>{p.codigoInterno}</span></button></li>)}
        </ul>
      ) : (
        <div className="fila">
          {lotes.length === 0 && <span className="vacio">Ese producto no tiene lotes registrados: cárguelo como saldo inicial en Existencias.</span>}
          {lotes.map((l) => <button type="button" key={l.loteId} onClick={() => { alElegir(l.loteId); setTexto(""); setLotes(null); }}>Lote {l.numero}{l.vencimiento && ` (vence ${l.vencimiento})`}</button>)}
        </div>
      )}
    </details>
  );
}
