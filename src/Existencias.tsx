import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { Dialogo, Maestro } from "./ui";
import { api, mensajeDeError, type FilaLote, type FilaUbicacion, type ResumenProducto, type TipoAjuste, type UsuarioSesion } from "./api";

type Accion =
  | { tipo: "ajuste"; lote: FilaLote }
  | { tipo: "estado"; lote: FilaLote }
  | { tipo: "traslado"; lote: FilaLote }
  | { tipo: "entrada" };

/** Se vacía desde la revisión de devoluciones, no con traslados (lo exige también el backend). */
const UBICACION_DEVOLUCIONES = "Devoluciones";

const TEXTO_ESTADO: Record<string, string> = { DISPONIBLE: "Disponible", CUARENTENA: "Cuarentena", RETIRADO: "Retirado" };

/** Estados a los que se puede pasar desde el actual (el diagrama de 001; el backend lo vuelve a comprobar). */
const DESTINOS: Record<string, string[]> = {
  DISPONIBLE: ["CUARENTENA", "RETIRADO", "ANULADO"],
  CUARENTENA: ["DISPONIBLE", "RETIRADO", "ANULADO"],
  RETIRADO: ["CUARENTENA", "ANULADO"],
};

function vence(l: FilaLote): string {
  if (!l.vencimiento) return "Sin vencimiento";
  if (l.vencido) return `${l.vencimiento} (vencido)`;
  return `${l.vencimiento} (${l.diasParaVencer} d)`;
}

/** `diasAlerta` es el plazo de aviso configurado en el producto. */
function BadgeVence({ l, diasAlerta }: { l: FilaLote; diasAlerta: number | null }) {
  if (l.vencido) return <span className="badge danger">{vence(l)}</span>;
  if (diasAlerta !== null && l.cantidad > 0 && l.diasParaVencer !== null && l.diasParaVencer <= diasAlerta) return <span className="badge warning">{vence(l)}</span>;
  return <>{vence(l)}</>;
}

function BadgeEstado({ l }: { l: FilaLote }) {
  const texto = TEXTO_ESTADO[l.estado] ?? l.estado;
  if (l.estado === "DISPONIBLE" && l.cantidad <= 0) return <span className="badge danger">Agotado</span>;
  if (l.estado === "DISPONIBLE") return <span className={`badge ${l.vencido ? "" : "success"}`}>{texto}</span>;
  return <span className={`badge ${l.estado === "CUARENTENA" ? "warning" : "danger"}`}>{texto}</span>;
}

export default function Existencias({ yo }: { yo: UsuarioSesion }) {
  const puedeAjustar = yo.permisos.includes("stock.ajustar");
  const puedeEstado = yo.permisos.includes("stock.lote_estado");

  const [texto, setTexto] = useState("");
  const [soloAlertas, setSoloAlertas] = useState(false);
  const [productos, setProductos] = useState<ResumenProducto[]>([]);
  const [elegido, setElegido] = useState<ResumenProducto | null>(null);
  const [lotes, setLotes] = useState<FilaLote[]>([]);
  const [diasAlerta, setDiasAlerta] = useState<number | null>(null);
  const [ubicaciones, setUbicaciones] = useState<FilaUbicacion[]>([]);
  const [accion, setAccion] = useState<Accion | null>(null);
  const [verAgotados, setVerAgotados] = useState(false);
  const [error, setError] = useState("");
  const [aviso, setAviso] = useState("");

  const cargarProductos = useCallback(() => {
    api.listarExistencias(texto, soloAlertas).then(setProductos).catch((e) => setError(mensajeDeError(e)));
  }, [texto, soloAlertas]);
  useEffect(() => { const t = setTimeout(cargarProductos, 200); return () => clearTimeout(t); }, [cargarProductos]);
  useEffect(() => { api.listarUbicaciones().then(setUbicaciones).catch(() => {}); }, []);

  const cargarLotes = useCallback((p: ResumenProducto) => {
    api.lotesProducto(p.productoId).then(setLotes).catch((e) => setError(mensajeDeError(e)));
  }, []);

  function elegir(p: ResumenProducto) {
    setElegido(p); setAccion(null); setError(""); setAviso(""); setLotes([]);
    cargarLotes(p);
    // Solo lectura: trae el plazo de aviso del producto para marcar los lotes por vencer.
    setDiasAlerta(null);
    api.listarProductos(p.codigoInterno, true)
      .then((l) => setDiasAlerta(l.find((x) => x.productoId === p.productoId)?.diasAlertaVenc ?? null))
      .catch(() => {});
  }

  /** Corre una operación, refresca la lista y los lotes, y cierra el formulario si salió bien. */
  async function hacer(op: () => Promise<unknown>, exito: string): Promise<boolean> {
    setError(""); setAviso("");
    try {
      await op();
      setAviso(exito); setAccion(null);
      cargarProductos();
      if (elegido) cargarLotes(elegido);
      return true;
    } catch (e) { setError(mensajeDeError(e)); return false; }
  }

  // El resumen del producto elegido se mantiene al día cuando cambia la lista.
  const actual = elegido ? productos.find((p) => p.productoId === elegido.productoId) ?? elegido : null;
  const visibles = lotes.filter((l) => verAgotados || l.cantidad > 0 || l.estado !== "DISPONIBLE");

  const abrirAccion = (a: Accion) => { setAccion(a); setError(""); setAviso(""); };
  const cerrarAccion = () => { setAccion(null); setError(""); };

  return (
    <>
      <Maestro
        hayDetalle={!!actual}
        alVolver={() => { setElegido(null); setAccion(null); }}
        lista={
          <section className="panel">
            <h2>Existencias</h2>
            <input value={texto} onChange={(e) => setTexto(e.target.value)} aria-label="Buscar producto" placeholder="Buscar por nombre o código" />
            <label className="casilla">
              <input type="checkbox" checked={soloAlertas} onChange={(e) => setSoloAlertas(e.target.checked)} /> Solo con alertas
            </label>
            {error && !elegido && <p className="error" role="alert">{error}</p>}
            {productos.length === 0 ? <p className="vacio">{soloAlertas ? "Sin alertas: no hay nada que revisar." : texto.trim() ? `No encontramos «${texto.trim()}». Pruebe con otra palabra.` : "No hay productos."}</p> : (
              <ul className="resultados">
                {productos.map((p) => (
                  <li key={p.productoId}>
                    <button className={actual?.productoId === p.productoId ? "activo" : ""} onClick={() => elegir(p)}>
                      <span>{p.nombre}</span>
                      <span className="monto">{p.vendible} {p.unidadBase}</span>
                      <small>
                        {p.codigoInterno}
                        {p.vendible <= 0 && <span className="badge danger">Agotado</span>}
                        {p.bajoMinimo && <span className="badge danger">bajo mínimo ({p.stockMinimo})</span>}
                        {p.vencidoConSaldo && <span className="badge danger">vencido con saldo</span>}
                        {p.porVencer && <span className="badge warning">por vencer</span>}
                        {p.controlado && <span className="badge">controlado</span>}
                      </small>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </section>
        }
        detalle={!actual ? <section className="panel"><p className="vacio">Elija un producto para ver sus lotes.</p></section> : (
          <section className="panel">
            <h2>{actual.nombre}</h2>
            <p>
              Vendible: <b>{actual.vendible}</b> · Total: {actual.total} {actual.unidadBase}
              {actual.proximoVencimiento && <> · Vence primero: {actual.proximoVencimiento}</>}
            </p>
            {actual.controlado && <p className="vacio">Producto con libro de control: sus movimientos de stock se habilitan con los libros (Fase 4).</p>}
            {error && !accion && <p className="error" role="alert">{error}</p>}
            {aviso && <p className="exito" role="status">{aviso}</p>}
            <label className="casilla">
              <input type="checkbox" checked={verAgotados} onChange={(e) => setVerAgotados(e.target.checked)} /> Mostrar lotes agotados
            </label>
            {visibles.length === 0 ? <p className="vacio">Sin lotes con saldo.</p> : (
              <div className="tabla">
                <table>
                  <thead><tr><th>Lote y ubicación</th><th>Vence</th><th>Estado</th><th className="num">Saldo</th><th /></tr></thead>
                  <tbody>
                    {visibles.map((l, i) => (
                      <tr key={`${l.loteId}-${l.ubicacionId ?? i}`}>
                        <td>{l.numero}<br /><small>{l.ubicacion ?? "sin ubicación"}</small></td>
                        <td><BadgeVence l={l} diasAlerta={diasAlerta} /></td>
                        <td><BadgeEstado l={l} /></td>
                        <td className="num">{l.cantidad}</td>
                        <td className="num">
                          {puedeAjustar && !actual.controlado && l.ubicacionId !== null && <button className="btn-secondary btn-sm" onClick={() => abrirAccion({ tipo: "ajuste", lote: l })}>Ajustar</button>}
                          {puedeAjustar && !actual.controlado && l.ubicacionId !== null && l.cantidad > 0 && l.ubicacion !== UBICACION_DEVOLUCIONES && ubicaciones.length > 1 && (
                            <button className="btn-secondary btn-sm" onClick={() => abrirAccion({ tipo: "traslado", lote: l })}>Trasladar</button>
                          )}
                          {puedeEstado && <button className="btn-secondary btn-sm" onClick={() => abrirAccion({ tipo: "estado", lote: l })}>Estado</button>}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
            {puedeAjustar && !actual.controlado && <button onClick={() => abrirAccion({ tipo: "entrada" })}>Cargar saldo inicial de un lote</button>}
          </section>
        )}
      />
      {actual && accion && (
        <Dialogo titulo={accion.tipo === "ajuste" ? "Ajustar lote" : accion.tipo === "estado" ? "Estado del lote" : accion.tipo === "traslado" ? "Trasladar lote" : "Saldo inicial"} alCerrar={cerrarAccion}>
          {accion.tipo === "traslado" && <FormTraslado lote={accion.lote} unidad={actual.unidadBase} ubicaciones={ubicaciones} hacer={hacer} alCerrar={cerrarAccion} />}
          {accion.tipo === "ajuste" && <FormAjuste lote={accion.lote} unidad={actual.unidadBase} hacer={hacer} alCerrar={cerrarAccion} />}
          {accion.tipo === "estado" && <FormEstado lote={accion.lote} hacer={hacer} alCerrar={cerrarAccion} />}
          {accion.tipo === "entrada" && <FormEntrada producto={actual} ubicaciones={ubicaciones} hacer={hacer} alCerrar={cerrarAccion} />}
          {error && <p className="error" role="alert">{error}</p>}
        </Dialogo>
      )}
    </>
  );
}

type Hacer = (op: () => Promise<unknown>, exito: string) => Promise<boolean>;

/** Una clave por intento: si el envío se repite (doble clic, reintento) el backend no mueve el stock dos veces. */
function useClave() {
  const clave = useRef(crypto.randomUUID());
  return { actual: () => clave.current, renovar: () => { clave.current = crypto.randomUUID(); } };
}

function FormAjuste({ lote, unidad, hacer, alCerrar }: { lote: FilaLote; unidad: string; hacer: Hacer; alCerrar: () => void }) {
  const [tipo, setTipo] = useState<TipoAjuste>("AJUSTE");
  const [cantidad, setCantidad] = useState("");
  const [motivo, setMotivo] = useState("");
  const clave = useClave();
  const n = Number(cantidad);
  const valido = Number.isInteger(n) && n !== 0 && (tipo === "AJUSTE" || n > 0) && (tipo === "BAJA_VENCIMIENTO" || motivo.trim() !== "");

  async function enviar(e: FormEvent) {
    e.preventDefault();
    const ok = await hacer(
      () => api.ajustarStock({ loteId: lote.loteId, ubicacionId: lote.ubicacionId!, tipo, cantidad: n, motivo: motivo.trim() || undefined, claveOperacion: clave.actual() }),
      tipo === "AJUSTE" ? "Ajuste registrado" : "Baja registrada",
    );
    if (ok) clave.renovar();
  }

  return (
    <form className="panel" onSubmit={enviar}>
      <h3>Lote {lote.numero} · saldo {lote.cantidad} {unidad}</h3>
      <label>Movimiento
        <select value={tipo} onChange={(e) => setTipo(e.target.value as TipoAjuste)}>
          <option value="AJUSTE">Ajuste por conteo (suma o resta)</option>
          <option value="BAJA_DANO">Baja por daño</option>
          <option value="BAJA_VENCIMIENTO">Baja por vencimiento</option>
        </select>
      </label>
      <label>{tipo === "AJUSTE" ? "Diferencia (negativa resta)" : "Cantidad que sale"}
        <input data-autofocus value={cantidad} inputMode="numeric" onChange={(e) => setCantidad(e.target.value)} />
      </label>
      <label>Motivo{tipo === "BAJA_VENCIMIENTO" ? " (opcional)" : ""}
        <input value={motivo} onChange={(e) => setMotivo(e.target.value)} />
      </label>
      <div className="fila">
        <button className="btn-primary" disabled={!valido}>Registrar</button>
        <button type="button" onClick={alCerrar}>Cancelar</button>
      </div>
    </form>
  );
}

function FormTraslado({ lote, unidad, ubicaciones, hacer, alCerrar }: { lote: FilaLote; unidad: string; ubicaciones: FilaUbicacion[]; hacer: Hacer; alCerrar: () => void }) {
  const destinos = ubicaciones.filter((u) => u.id !== lote.ubicacionId && u.nombre !== UBICACION_DEVOLUCIONES);
  const [hacia, setHacia] = useState<number | "">(destinos[0]?.id ?? "");
  const [cantidad, setCantidad] = useState(String(lote.cantidad));
  const [motivo, setMotivo] = useState("");
  const clave = useClave();
  const n = Number(cantidad);
  const valido = hacia !== "" && Number.isInteger(n) && n > 0 && n <= lote.cantidad;
  const destino = destinos.find((u) => u.id === hacia);

  async function enviar(e: FormEvent) {
    e.preventDefault();
    const ok = await hacer(
      () => api.trasladarStock({ loteId: lote.loteId, desdeUbicacionId: lote.ubicacionId!, haciaUbicacionId: Number(hacia), cantidad: n, motivo: motivo.trim() || undefined, claveOperacion: clave.actual() }),
      "Traslado registrado",
    );
    if (ok) clave.renovar();
  }

  return (
    <form className="panel" onSubmit={enviar}>
      <h3>Lote {lote.numero} · {lote.cantidad} {unidad} en {lote.ubicacion}</h3>
      <label>Hacia
        <select data-autofocus value={hacia} onChange={(e) => setHacia(Number(e.target.value))}>
          {destinos.map((u) => <option key={u.id} value={u.id}>{u.nombre}{u.permiteVenta ? "" : " (no se vende desde aquí)"}</option>)}
        </select>
      </label>
      <label>Cantidad ({unidad})<input value={cantidad} inputMode="numeric" onChange={(e) => setCantidad(e.target.value)} /></label>
      <label>Motivo (opcional)<input value={motivo} onChange={(e) => setMotivo(e.target.value)} /></label>
      {destino && !destino.permiteVenta && <p className="vacio">Lo que pase a «{destino.nombre}» deja de contar como vendible hasta que vuelva a una ubicación de venta.</p>}
      <div className="fila">
        <button className="btn-primary" disabled={!valido}>Trasladar</button>
        <button type="button" onClick={alCerrar}>Cancelar</button>
      </div>
    </form>
  );
}

function FormEstado({ lote, hacer, alCerrar }: { lote: FilaLote; hacer: Hacer; alCerrar: () => void }) {
  const destinos = DESTINOS[lote.estado] ?? [];
  const [estado, setEstado] = useState(destinos[0] ?? "");
  const [motivo, setMotivo] = useState("");
  return (
    <form className="panel" onSubmit={(e) => { e.preventDefault(); void hacer(() => api.cambiarEstadoLote(lote.loteId, estado, motivo.trim()), "Estado del lote actualizado"); }}>
      <h3>Lote {lote.numero} · {TEXTO_ESTADO[lote.estado] ?? lote.estado}</h3>
      <label>Nuevo estado
        <select value={estado} onChange={(e) => setEstado(e.target.value)}>
          {destinos.map((d) => <option key={d} value={d}>{d === "ANULADO" ? "Anulado (error de registro, saldo cero)" : TEXTO_ESTADO[d]}</option>)}
        </select>
      </label>
      <label>Motivo<input data-autofocus value={motivo} onChange={(e) => setMotivo(e.target.value)} /></label>
      <div className="fila">
        <button className="btn-primary" disabled={!estado || !motivo.trim()}>Cambiar estado</button>
        <button type="button" onClick={alCerrar}>Cancelar</button>
      </div>
    </form>
  );
}

function FormEntrada({ producto, ubicaciones, hacer, alCerrar }: { producto: ResumenProducto; ubicaciones: FilaUbicacion[]; hacer: Hacer; alCerrar: () => void }) {
  const [numero, setNumero] = useState("");
  const [vencimiento, setVencimiento] = useState("");
  const [cantidad, setCantidad] = useState("");
  const [ubicacionId, setUbicacionId] = useState<number | "">(ubicaciones[0]?.id ?? "");
  const clave = useClave();
  const n = Number(cantidad);
  const valido = numero.trim() !== "" && Number.isInteger(n) && n > 0 && ubicacionId !== "";

  async function enviar(e: FormEvent) {
    e.preventDefault();
    const ok = await hacer(
      () => api.entradaStock({ productoId: producto.productoId, numeroLote: numero.trim(), vencimiento: vencimiento || undefined, ubicacionId: Number(ubicacionId), cantidad: n, claveOperacion: clave.actual() }),
      "Saldo cargado",
    );
    if (ok) clave.renovar();
  }

  return (
    <form className="panel" onSubmit={enviar}>
      <h3>Saldo inicial · {producto.nombre}</h3>
      <label>Número de lote<input data-autofocus value={numero} onChange={(e) => setNumero(e.target.value)} /></label>
      <label>Vencimiento<input type="date" value={vencimiento} onChange={(e) => setVencimiento(e.target.value)} /></label>
      <label>Cantidad ({producto.unidadBase})<input value={cantidad} inputMode="numeric" onChange={(e) => setCantidad(e.target.value)} /></label>
      <label>Ubicación
        <select value={ubicacionId} onChange={(e) => setUbicacionId(Number(e.target.value))}>
          {ubicaciones.map((u) => <option key={u.id} value={u.id}>{u.nombre}</option>)}
        </select>
      </label>
      <p className="vacio">Las compras se registran en el módulo de compras. Esto es para cargar lo que ya hay en el estante.</p>
      <div className="fila">
        <button className="btn-primary" disabled={!valido}>Cargar</button>
        <button type="button" onClick={alCerrar}>Cancelar</button>
      </div>
    </form>
  );
}
