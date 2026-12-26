import { useEffect, useState } from "react";
import {
  api, bs, mensajeDeError,
  type FilaLibroCompras, type FilaProducto, type Kardex, type UsuarioSesion, type UtilidadProducto, type VentasDia, type VentasTurno,
} from "./api";

type Seccion = "dia" | "turno" | "utilidad" | "kardex" | "compras";

const TEXTO_TIPO: Record<string, string> = {
  SALDO_INICIAL: "Saldo inicial", COMPRA: "Compra", VENTA: "Venta", DEVOLUCION_CLIENTE: "Devolución de cliente", DEVOLUCION_PROVEEDOR: "Devolución al proveedor",
  AJUSTE: "Ajuste", BAJA_VENCIMIENTO: "Baja por vencimiento", BAJA_DANO: "Baja por daño", TRASLADO: "Traslado",
};

function fechaLocal(d: Date): string {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

const porcentaje = (pb: number | null) => (pb === null ? "—" : `${(pb / 100).toFixed(1).replace(".", ",")} %`);

export default function Reportes({ yo }: { yo: UsuarioSesion }) {
  const costos = yo.permisos.includes("reportes.costos");
  const hoy = new Date();
  const [seccion, setSeccion] = useState<Seccion>("dia");
  const [desde, setDesde] = useState(fechaLocal(new Date(hoy.getFullYear(), hoy.getMonth(), 1)));
  const [hasta, setHasta] = useState(fechaLocal(hoy));

  const pestanas: { s: Seccion; texto: string; costo: boolean }[] = [
    { s: "dia", texto: "Ventas por día", costo: false },
    { s: "turno", texto: "Ventas por turno", costo: false },
    { s: "utilidad", texto: "Utilidad", costo: true },
    { s: "kardex", texto: "Kardex", costo: true },
    { s: "compras", texto: "Libro de compras", costo: true },
  ];

  return (
    <>
      <div className="subtabs">
        {pestanas.filter((p) => costos || !p.costo).map((p) => (
          <button key={p.s} aria-pressed={seccion === p.s} onClick={() => setSeccion(p.s)}>{p.texto}</button>
        ))}
      </div>
      <section className="panel">
        <div className="fila fin">
          <label>Desde<input type="date" value={desde} max={hasta} onChange={(e) => setDesde(e.target.value)} /></label>
          <label>Hasta<input type="date" value={hasta} min={desde} onChange={(e) => setHasta(e.target.value)} /></label>
        </div>
        {desde && hasta && (
          seccion === "dia" ? <PorDia desde={desde} hasta={hasta} />
            : seccion === "turno" ? <PorTurno desde={desde} hasta={hasta} />
            : seccion === "utilidad" ? <Utilidad desde={desde} hasta={hasta} />
            : seccion === "kardex" ? <KardexProducto desde={desde} hasta={hasta} />
            : <LibroCompras desde={desde} hasta={hasta} />
        )}
      </section>
    </>
  );
}

/** Carga los datos cuando cambia el rango; `cargar` debe ser estable para las mismas fechas. */
function useDatos<T>(cargar: () => Promise<T>, deps: unknown[]): { datos: T | null; error: string } {
  const [datos, setDatos] = useState<T | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let vivo = true;
    setError("");
    cargar().then((d) => vivo && setDatos(d)).catch((e) => vivo && setError(mensajeDeError(e)));
    return () => { vivo = false; };
  }, deps);
  return { datos, error };
}

function PorDia({ desde, hasta }: { desde: string; hasta: string }) {
  const { datos, error } = useDatos<VentasDia[]>(() => api.reporteVentasDia(desde, hasta), [desde, hasta]);
  if (error) return <p className="error" role="alert">{error}</p>;
  if (!datos) return <p className="vacio">Cargando…</p>;
  if (datos.length === 0) return <p className="vacio">No hubo ventas en esas fechas.</p>;
  const suma = (k: keyof Omit<VentasDia, "fecha">) => datos.reduce((a, d) => a + d[k], 0);
  return (
    <div className="tabla">
      <table>
        <thead><tr><th>Día</th><th className="num">Ventas</th><th className="num">Vendido</th><th className="num">Devuelto</th><th className="num">Neto</th></tr></thead>
        <tbody>
          {datos.map((d) => (
            <tr key={d.fecha}><td>{d.fecha}</td><td className="num">{d.ventas}</td><td className="num">{bs(d.totalCentavos)}</td><td className="num">{bs(d.devueltoCentavos)}</td><td className="num">{bs(d.netoCentavos)}</td></tr>
          ))}
        </tbody>
        <tfoot>
          <tr><th>Total</th><th className="num">{suma("ventas")}</th><th className="num">{bs(suma("totalCentavos"))}</th><th className="num">{bs(suma("devueltoCentavos"))}</th><th className="num">{bs(suma("netoCentavos"))}</th></tr>
        </tfoot>
      </table>
    </div>
  );
}

function PorTurno({ desde, hasta }: { desde: string; hasta: string }) {
  const { datos, error } = useDatos<VentasTurno[]>(() => api.reporteVentasTurno(desde, hasta), [desde, hasta]);
  if (error) return <p className="error" role="alert">{error}</p>;
  if (!datos) return <p className="vacio">Cargando…</p>;
  if (datos.length === 0) return <p className="vacio">No se abrieron turnos en esas fechas.</p>;
  return (
    <div className="tabla">
      <table>
        <thead><tr><th>Turno</th><th className="num">Ventas</th><th className="num">Vendido</th><th className="num">Devuelto</th><th className="num">Efectivo esperado</th><th className="num">Contado</th><th className="num">Diferencia</th></tr></thead>
        <tbody>
          {datos.map((t) => (
            <tr key={t.turnoId}>
              <td>{t.usuario}<br /><small>{t.abiertoEn}{t.cerradoEn ? ` → ${t.cerradoEn}` : ""} {t.estado === "ABIERTO" && <span className="badge info">abierto</span>}</small></td>
              <td className="num">{t.ventas}</td>
              <td className="num">{bs(t.totalCentavos)}</td>
              <td className="num">{bs(t.devueltoCentavos)}</td>
              <td className="num">{bs(t.esperadoEfectivoCentavos)}</td>
              <td className="num">{t.contadoEfectivoCentavos !== null ? bs(t.contadoEfectivoCentavos) : "—"}</td>
              <td className="num">
                {t.diferenciaCentavos === null ? "—" : t.diferenciaCentavos === 0 ? bs(0)
                  : <span className={`badge ${t.diferenciaCentavos < 0 ? "danger" : "warning"}`}>{t.diferenciaCentavos < 0 ? "faltan " : "sobran "}{bs(Math.abs(t.diferenciaCentavos))}</span>}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Utilidad({ desde, hasta }: { desde: string; hasta: string }) {
  const { datos, error } = useDatos<UtilidadProducto[]>(() => api.reporteUtilidad(desde, hasta), [desde, hasta]);
  if (error) return <p className="error" role="alert">{error}</p>;
  if (!datos) return <p className="vacio">Cargando…</p>;
  if (datos.length === 0) return <p className="vacio">No hubo ventas en esas fechas.</p>;
  const ingreso = datos.reduce((a, d) => a + d.ingresoCentavos, 0);
  const costo = datos.reduce((a, d) => a + d.costoCentavos, 0);
  const sinCosto = datos.filter((d) => d.unidadesSinCosto > 0);
  return (
    <>
      <p>Ingreso {bs(ingreso)} · Costo {bs(costo)} · Utilidad <b>{bs(ingreso - costo)}</b> · Margen {porcentaje(ingreso > 0 ? Math.trunc(((ingreso - costo) * 10000) / ingreso) : null)}</p>
      {sinCosto.length > 0 && <p className="vacio"><span className="badge warning">Sin costo</span> {sinCosto.length} producto(s) tienen unidades de lotes sin costo registrado (saldos iniciales): su utilidad aparece más alta de lo real.</p>}
      <div className="tabla">
        <table>
          <thead><tr><th>Producto</th><th className="num">Unidades</th><th className="num">Ingreso</th><th className="num">Costo</th><th className="num">Utilidad</th><th className="num">Margen</th></tr></thead>
          <tbody>
            {datos.map((d) => (
              <tr key={d.productoId}>
                <td>{d.producto}{d.unidadesSinCosto > 0 && <><br /><small>{d.unidadesSinCosto} {d.unidadBase} sin costo</small></>}</td>
                <td className="num">{d.unidades}</td>
                <td className="num">{bs(d.ingresoCentavos)}</td>
                <td className="num">{bs(d.costoCentavos)}</td>
                <td className="num">{bs(d.utilidadCentavos)}</td>
                <td className="num">{porcentaje(d.margenPb)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </>
  );
}

function KardexProducto({ desde, hasta }: { desde: string; hasta: string }) {
  const [texto, setTexto] = useState("");
  const [encontrados, setEncontrados] = useState<FilaProducto[]>([]);
  const [producto, setProducto] = useState<FilaProducto | null>(null);
  const [kardex, setKardex] = useState<Kardex | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    if (producto || texto.trim().length < 2) { setEncontrados([]); return; }
    const t = setTimeout(() => { api.listarProductos(texto, true).then(setEncontrados).catch(() => {}); }, 250);
    return () => clearTimeout(t);
  }, [texto, producto]);
  useEffect(() => {
    if (!producto) { setKardex(null); return; }
    let vivo = true;
    setError("");
    api.reporteKardex(producto.productoId, desde, hasta).then((k) => vivo && setKardex(k)).catch((e) => vivo && setError(mensajeDeError(e)));
    return () => { vivo = false; };
  }, [producto, desde, hasta]);

  return (
    <>
      <input aria-label="Buscar producto" value={producto ? producto.nombre : texto} placeholder="Producto: nombre, código o código de barras"
        onChange={(e) => { setProducto(null); setTexto(e.target.value); }} />
      {encontrados.length > 0 && (
        <ul className="resultados" style={{ maxHeight: "12rem" }}>
          {encontrados.map((p) => <li key={p.productoId}><button type="button" onClick={() => { setProducto(p); setTexto(""); }}><span>{p.nombre}</span><span>{p.codigoInterno}</span></button></li>)}
        </ul>
      )}
      {error && <p className="error" role="alert">{error}</p>}
      {!producto ? <p className="vacio">Busque un producto para ver sus movimientos.</p> : kardex && (
        <>
          <p>Saldo al {desde}: <b>{kardex.saldoInicial} {kardex.unidadBase}</b> · {bs(kardex.saldoInicialValorCentavos)}</p>
          {kardex.incompleto && <p className="vacio"><span className="badge warning">Sin costo</span> Algunos lotes no tienen costo registrado: el saldo valorizado no los incluye.</p>}
          {kardex.movimientos.length === 0 ? <p className="vacio">Sin movimientos en esas fechas.</p> : (
            <div className="tabla">
              <table>
                <thead><tr><th>Fecha y movimiento</th><th>Lote · ubicación</th><th className="num">Entra</th><th className="num">Sale</th><th className="num">Saldo</th><th className="num">Valor</th><th className="num">Saldo valorizado</th></tr></thead>
                <tbody>
                  {kardex.movimientos.map((m, i) => (
                    <tr key={i}>
                      <td>{TEXTO_TIPO[m.tipo] ?? m.tipo}<br /><small>{m.fechaHora} · {m.usuario}{m.motivo && ` · ${m.motivo}`}</small></td>
                      <td>{m.lote}<br /><small>{m.ubicacion}</small></td>
                      <td className="num">{m.cantidad > 0 ? m.cantidad : ""}</td>
                      <td className="num">{m.cantidad < 0 ? -m.cantidad : ""}</td>
                      <td className="num">{m.saldo}</td>
                      <td className="num">{m.valorCentavos === null ? "—" : bs(m.valorCentavos)}</td>
                      <td className="num">{bs(m.saldoValorCentavos)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </>
      )}
    </>
  );
}

function LibroCompras({ desde, hasta }: { desde: string; hasta: string }) {
  const { datos, error } = useDatos<FilaLibroCompras[]>(() => api.reporteLibroCompras(desde, hasta), [desde, hasta]);
  if (error) return <p className="error" role="alert">{error}</p>;
  if (!datos) return <p className="vacio">Cargando…</p>;
  if (datos.length === 0) return <p className="vacio">No hay compras confirmadas con documento en esas fechas.</p>;
  const total = datos.reduce((a, d) => a + d.totalCentavos, 0);
  const saldo = datos.reduce((a, d) => a + d.saldoCentavos, 0);
  return (
    <div className="tabla">
      <table>
        <thead><tr><th>Fecha</th><th>Proveedor</th><th>Documento</th><th className="num">Total</th><th className="num">Saldo</th></tr></thead>
        <tbody>
          {datos.map((d) => (
            <tr key={d.compraId}>
              <td>{d.docFecha}</td>
              <td>{d.proveedor}{d.nit && <><br /><small>NIT {d.nit}</small></>}</td>
              <td>{d.docTipo === "FACTURA" ? "Factura" : d.docTipo === "NOTA_ENTREGA" ? "Nota de entrega" : "Otro"} {d.docNumero}{d.docAutorizacion && <><br /><small>Aut. {d.docAutorizacion}</small></>}</td>
              <td className="num">{bs(d.totalCentavos)}</td>
              <td className="num">{d.saldoCentavos > 0 ? bs(d.saldoCentavos) : "Pagada"}</td>
            </tr>
          ))}
        </tbody>
        <tfoot><tr><th colSpan={3}>Total</th><th className="num">{bs(total)}</th><th className="num">{bs(saldo)}</th></tr></tfoot>
      </table>
    </div>
  );
}
