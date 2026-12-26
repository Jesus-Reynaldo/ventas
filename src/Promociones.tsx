import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  api, aCentavos, bs, mensajeDeError,
  type AlcancePromocion, type FilaLaboratorio, type FilaLote, type FilaPresentacion, type FilaProducto, type FilaPromocion, type FilaTope, type TipoAlcance, type TipoPromocion, type UsuarioSesion,
} from "./api";

const TEXTO_TIPO: Record<TipoPromocion, string> = { PORCENTAJE: "Porcentaje", MONTO_FIJO: "Monto fijo por unidad", VENCIMIENTO_LOTE: "Por vencimiento de lote" };
const TEXTO_ALCANCE: Record<TipoAlcance, string> = { PRODUCTO: "Producto", PRESENTACION: "Presentación", LABORATORIO: "Laboratorio", CATEGORIA: "Categoría", LOTE: "Lote" };

/** Qué alcances admite cada tipo (lo vuelve a exigir el backend). */
const ALCANCES_DE: Record<TipoPromocion, TipoAlcance[]> = {
  PORCENTAJE: ["PRODUCTO", "PRESENTACION", "LABORATORIO", "LOTE"],
  MONTO_FIJO: ["PRESENTACION"],
  VENCIMIENTO_LOTE: ["LOTE"],
};

const pct = (pb: number) => `${(pb / 100).toFixed(2).replace(".", ",")} %`;

function hoyLocal(): string {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

function beneficio(p: FilaPromocion): string {
  if (p.porcentajePb !== null) return `${pct(p.porcentajePb)} de descuento`;
  if (p.montoCentavos !== null) return p.tipo === "MONTO_FIJO" ? `${bs(p.montoCentavos)} menos por unidad` : `${bs(p.montoCentavos)} menos por unidad base`;
  return "";
}

export default function Promociones({ yo }: { yo: UsuarioSesion }) {
  const puedeEditar = yo.permisos.includes("catalogo.precios");
  const puedeTopes = yo.permisos.includes("roles.gestionar");
  const [seccion, setSeccion] = useState<"promociones" | "topes">("promociones");
  return (
    <>
      {puedeTopes && (
        <div className="subtabs">
          <button aria-pressed={seccion === "promociones"} onClick={() => setSeccion("promociones")}>Promociones</button>
          <button aria-pressed={seccion === "topes"} onClick={() => setSeccion("topes")}>Topes de descuento manual</button>
        </div>
      )}
      {seccion === "topes" && puedeTopes ? <Topes /> : <ListaPromociones puedeEditar={puedeEditar} />}
    </>
  );
}

function ListaPromociones({ puedeEditar }: { puedeEditar: boolean }) {
  const [inactivas, setInactivas] = useState(false);
  const [lista, setLista] = useState<FilaPromocion[]>([]);
  const [nueva, setNueva] = useState(false);
  const [msg, setMsg] = useState<{ tipo: "error" | "exito"; texto: string } | null>(null);

  const cargar = useCallback(() => { api.listarPromociones(inactivas).then(setLista).catch((e) => setMsg({ tipo: "error", texto: mensajeDeError(e) })); }, [inactivas]);
  useEffect(cargar, [cargar]);

  async function alternar(p: FilaPromocion) {
    setMsg(null);
    try { await api.cambiarActivoPromocion(p.promocionId, !p.activo); setMsg({ tipo: "exito", texto: p.activo ? "Promoción desactivada" : "Promoción activada" }); cargar(); }
    catch (e) { setMsg({ tipo: "error", texto: mensajeDeError(e) }); }
  }

  if (nueva) return <FormPromocion alCrear={() => { setNueva(false); setMsg({ tipo: "exito", texto: "Promoción creada" }); cargar(); }} alCerrar={() => setNueva(false)} />;

  const hoy = hoyLocal();
  return (
    <section className="panel">
      <h2>Promociones</h2>
      <p className="vacio">Se aplican solas al vender: en cada lote se usa la de mayor beneficio, y no se suman entre sí ni con un descuento manual.</p>
      <label className="casilla"><input type="checkbox" checked={inactivas} onChange={(e) => setInactivas(e.target.checked)} /> Ver también las inactivas</label>
      {puedeEditar && <div className="acciones"><button className="btn-primary" onClick={() => { setMsg(null); setNueva(true); }}>Nueva promoción</button></div>}
      {msg && <p className={msg.tipo} role={msg.tipo === "error" ? "alert" : "status"}>{msg.texto}</p>}
      {lista.length === 0 ? <p className="vacio">No hay promociones.</p> : (
        <div className="tabla">
          <table>
            <thead><tr><th>Promoción</th><th>Se aplica a</th><th>Vigencia</th><th /></tr></thead>
            <tbody>
              {lista.map((p) => {
                const vigente = p.activo && p.vigenteDesde <= hoy && (!p.vigenteHasta || p.vigenteHasta >= hoy);
                return (
                  <tr key={p.promocionId}>
                    <td>
                      {p.nombre}
                      {vigente ? <span className="badge success">vigente</span> : !p.activo ? <span className="badge danger">inactiva</span> : <span className="badge">fuera de fecha</span>}
                      <br /><small>{beneficio(p)}{p.cantidadMinima > 1 && ` · desde ${p.cantidadMinima} unidades`}{p.soloClientes && " · solo clientes"}</small>
                    </td>
                    <td><small>{p.alcances.map((a) => `${TEXTO_ALCANCE[a.tipo]}: ${a.descripcion}`).join("; ")}</small></td>
                    <td><small>{p.vigenteDesde} → {p.vigenteHasta ?? "sin fin"}</small></td>
                    <td>{puedeEditar && <button className="btn-secondary btn-sm" onClick={() => void alternar(p)}>{p.activo ? "Desactivar" : "Activar"}</button>}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

function FormPromocion({ alCrear, alCerrar }: { alCrear: () => void; alCerrar: () => void }) {
  const [nombre, setNombre] = useState("");
  const [tipo, setTipo] = useState<TipoPromocion>("PORCENTAJE");
  const [usarMonto, setUsarMonto] = useState(false);
  const [valor, setValor] = useState("");
  const [minima, setMinima] = useState("1");
  const [desde, setDesde] = useState(hoyLocal());
  const [hasta, setHasta] = useState("");
  const [alcances, setAlcances] = useState<AlcancePromocion[]>([]);
  const [error, setError] = useState("");
  const [ocupado, setOcupado] = useState(false);

  const porMonto = tipo === "MONTO_FIJO" || (tipo === "VENCIMIENTO_LOTE" && usarMonto);
  const n = aCentavos(valor);
  const nMin = Number(minima);
  const valido = nombre.trim() !== "" && n !== null && n > 0 && (porMonto || n < 10000) && Number.isInteger(nMin) && nMin >= 1 && alcances.length > 0;

  function cambiarTipo(t: TipoPromocion) {
    setTipo(t);
    setAlcances(alcances.filter((a) => ALCANCES_DE[t].includes(a.tipo)));
  }

  async function enviar(e: FormEvent) {
    e.preventDefault();
    if (!valido || n === null) return;
    setOcupado(true); setError("");
    try {
      await api.crearPromocion({
        nombre: nombre.trim(), tipo, porcentajePb: porMonto ? null : n, montoCentavos: porMonto ? n : null, cantidadMinima: nMin, soloClientes: false,
        vigenteDesde: desde, vigenteHasta: hasta || undefined, alcances,
      });
      alCrear();
    } catch (err) { setError(mensajeDeError(err)); } finally { setOcupado(false); }
  }

  return (
    <form className="panel" onSubmit={enviar}>
      <h2>Nueva promoción</h2>
      <div className="dos-campos">
        <label className="fila-completa">Nombre (lo ve quien vende)<input value={nombre} onChange={(e) => setNombre(e.target.value)} /></label>
        <label>Tipo
          <select value={tipo} onChange={(e) => cambiarTipo(e.target.value as TipoPromocion)}>
            {(Object.keys(TEXTO_TIPO) as TipoPromocion[]).map((t) => <option key={t} value={t}>{TEXTO_TIPO[t]}</option>)}
          </select>
        </label>
        {tipo === "VENCIMIENTO_LOTE" && (
          <label className="casilla"><input type="checkbox" checked={usarMonto} onChange={(e) => setUsarMonto(e.target.checked)} /> Monto por unidad en lugar de porcentaje</label>
        )}
        <label>{porMonto ? (tipo === "MONTO_FIJO" ? "Descuento por unidad de la presentación (Bs)" : "Descuento por unidad base (Bs)") : "Porcentaje de descuento"}
          <input value={valor} inputMode="decimal" placeholder={porMonto ? "0,50" : "10"} onChange={(e) => setValor(e.target.value)} />
        </label>
        <label>Desde cuántas unidades<input value={minima} inputMode="numeric" onChange={(e) => setMinima(e.target.value)} /></label>
        <label>Vigente desde<input type="date" value={desde} onChange={(e) => setDesde(e.target.value)} /></label>
        <label>Hasta (opcional)<input type="date" value={hasta} min={desde} onChange={(e) => setHasta(e.target.value)} /></label>
      </div>
      <h3>Se aplica a</h3>
      {alcances.length === 0 ? <p className="vacio">Agregue al menos un {ALCANCES_DE[tipo].map((a) => TEXTO_ALCANCE[a].toLowerCase()).join(", ")}.</p> : (
        <ul className="resultados">
          {alcances.map((a, i) => (
            <li key={`${a.tipo}-${a.id}`} className="fila">
              <span>{TEXTO_ALCANCE[a.tipo]}: {a.descripcion}</span>
              <button type="button" className="btn-secondary btn-sm" onClick={() => setAlcances(alcances.filter((_, j) => j !== i))}>Quitar</button>
            </li>
          ))}
        </ul>
      )}
      <SelectorAlcance permitidos={ALCANCES_DE[tipo]} alElegir={(a) => { if (!alcances.some((x) => x.tipo === a.tipo && x.id === a.id)) setAlcances([...alcances, a]); }} />
      {error && <p className="error" role="alert">{error}</p>}
      <div className="fila">
        <button className="btn-primary" disabled={!valido || ocupado}>Crear promoción</button>
        <button type="button" onClick={alCerrar}>Cancelar</button>
      </div>
    </form>
  );
}

/** Elige un producto, una de sus presentaciones o lotes, o un laboratorio. */
function SelectorAlcance({ permitidos, alElegir }: { permitidos: TipoAlcance[]; alElegir: (a: AlcancePromocion) => void }) {
  const [texto, setTexto] = useState("");
  const [productos, setProductos] = useState<FilaProducto[]>([]);
  const [abierto, setAbierto] = useState<FilaProducto | null>(null);
  const [presentaciones, setPresentaciones] = useState<FilaPresentacion[]>([]);
  const [lotes, setLotes] = useState<FilaLote[]>([]);
  const [labs, setLabs] = useState<FilaLaboratorio[]>([]);

  useEffect(() => { if (permitidos.includes("LABORATORIO")) api.listarLaboratorios(false).then(setLabs).catch(() => {}); }, [permitidos]);
  useEffect(() => {
    if (texto.trim().length < 2) { setProductos([]); return; }
    const t = setTimeout(() => { api.listarProductos(texto, false).then(setProductos).catch(() => {}); }, 250);
    return () => clearTimeout(t);
  }, [texto]);

  async function abrir(p: FilaProducto) {
    setAbierto(p);
    if (permitidos.includes("PRESENTACION")) api.presentacionesProducto(p.productoId).then((x) => setPresentaciones(x.filter((y) => y.activo))).catch(() => setPresentaciones([]));
    if (permitidos.includes("LOTE")) {
      api.lotesProducto(p.productoId).then((x) => {
        const unicos = new Map<number, FilaLote>();
        x.filter((l) => l.estado !== "ANULADO").forEach((l) => unicos.set(l.loteId, l));
        setLotes([...unicos.values()]);
      }).catch(() => setLotes([]));
    }
  }
  const elegir = (a: AlcancePromocion) => { alElegir(a); setAbierto(null); setTexto(""); setProductos([]); };
  const usaProducto = permitidos.some((p) => p === "PRODUCTO" || p === "PRESENTACION" || p === "LOTE");

  return (
    <div className="pila">
      {permitidos.includes("LABORATORIO") && labs.length > 0 && (
        <label>Agregar un laboratorio entero
          <select value="" onChange={(e) => { const l = labs.find((x) => x.laboratorioId === Number(e.target.value)); if (l) alElegir({ tipo: "LABORATORIO", id: l.laboratorioId, descripcion: l.nombre }); }}>
            <option value="">Elija…</option>
            {labs.map((l) => <option key={l.laboratorioId} value={l.laboratorioId}>{l.nombre}</option>)}
          </select>
        </label>
      )}
      {usaProducto && (
        <>
          <input aria-label="Buscar producto" value={texto} placeholder="Buscar producto por nombre o código" onChange={(e) => { setTexto(e.target.value); setAbierto(null); }} />
          {!abierto && productos.length > 0 && (
            <ul className="resultados" style={{ maxHeight: "12rem" }}>
              {productos.map((p) => <li key={p.productoId}><button type="button" onClick={() => void abrir(p)}><span>{p.nombre}</span><span>{p.codigoInterno}</span></button></li>)}
            </ul>
          )}
          {abierto && (
            <div className="fila">
              {permitidos.includes("PRODUCTO") && <button type="button" onClick={() => elegir({ tipo: "PRODUCTO", id: abierto.productoId, descripcion: abierto.nombre })}>Todo {abierto.nombre}</button>}
              {permitidos.includes("PRESENTACION") && presentaciones.map((pr) => (
                <button type="button" key={pr.presentacionId} onClick={() => elegir({ tipo: "PRESENTACION", id: pr.presentacionId, descripcion: `${abierto.nombre} · ${pr.nombre}` })}>{pr.nombre}</button>
              ))}
              {permitidos.includes("LOTE") && lotes.map((l) => (
                <button type="button" key={l.loteId} onClick={() => elegir({ tipo: "LOTE", id: l.loteId, descripcion: `${abierto.nombre} · lote ${l.numero}` })}>
                  Lote {l.numero}{l.vencimiento && ` (vence ${l.vencimiento})`}
                </button>
              ))}
              {permitidos.includes("LOTE") && lotes.length === 0 && !permitidos.includes("PRESENTACION") && <span className="vacio">Este producto no tiene lotes.</span>}
            </div>
          )}
        </>
      )}
    </div>
  );
}

function Topes() {
  const [filas, setFilas] = useState<FilaTope[]>([]);
  const [edicion, setEdicion] = useState<Record<string, { pct: string; autoriza: boolean }>>({});
  const [msg, setMsg] = useState<{ tipo: "error" | "exito"; texto: string } | null>(null);

  const cargar = useCallback(() => {
    api.listarTopesDescuento().then((f) => {
      setFilas(f);
      setEdicion(Object.fromEntries(f.map((t) => [t.rol, { pct: (t.maxManualPb / 100).toFixed(2).replace(".", ","), autoriza: t.puedeAutorizar }])));
    }).catch((e) => setMsg({ tipo: "error", texto: mensajeDeError(e) }));
  }, []);
  useEffect(cargar, [cargar]);

  async function guardar(t: FilaTope) {
    const e = edicion[t.rol];
    const pb = aCentavos(e.pct);
    if (pb === null || pb > 10000) return setMsg({ tipo: "error", texto: "El tope debe ser un porcentaje entre 0 y 100" });
    setMsg(null);
    try { await api.guardarTopeDescuento(t.rol, pb, e.autoriza); setMsg({ tipo: "exito", texto: `Tope de ${t.nombre} guardado` }); cargar(); }
    catch (err) { setMsg({ tipo: "error", texto: mensajeDeError(err) }); }
  }

  return (
    <section className="panel">
      <h2>Topes de descuento manual</h2>
      <p className="vacio">Cuánto puede descontar cada rol sin pedir permiso, como porcentaje del importe de la línea. Por encima de su tope, autoriza otro usuario cuyo rol pueda autorizar y tenga un tope suficiente.</p>
      {msg && <p className={msg.tipo} role={msg.tipo === "error" ? "alert" : "status"}>{msg.texto}</p>}
      <div className="tabla">
        <table>
          <thead><tr><th>Rol</th><th>Tope (%)</th><th>Puede autorizar</th><th /></tr></thead>
          <tbody>
            {filas.map((t) => {
              const e = edicion[t.rol];
              if (!e) return null;
              const cambio = e.pct !== (t.maxManualPb / 100).toFixed(2).replace(".", ",") || e.autoriza !== t.puedeAutorizar;
              return (
                <tr key={t.rol}>
                  <td>{t.nombre}</td>
                  <td><input className="cant" value={e.pct} inputMode="decimal" aria-label={`Tope de ${t.nombre} (%)`} onChange={(x) => setEdicion({ ...edicion, [t.rol]: { ...e, pct: x.target.value } })} /></td>
                  <td><input type="checkbox" checked={e.autoriza} aria-label={`${t.nombre} puede autorizar`} onChange={(x) => setEdicion({ ...edicion, [t.rol]: { ...e, autoriza: x.target.checked } })} /></td>
                  <td><button className="btn-secondary btn-sm" disabled={!cambio} onClick={() => void guardar(t)}>Guardar</button></td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </section>
  );
}
