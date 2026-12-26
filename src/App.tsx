import { useCallback, useEffect, useState } from "react";
import Acceso, { CambiarClave } from "./Acceso";
import Apariencia from "./Apariencia";
import Caja from "./Caja";
import Clientes from "./Clientes";
import Compras from "./Compras";
import Devoluciones from "./Devoluciones";
import Configuracion from "./Configuracion";
import Conteos from "./Conteos";
import Existencias from "./Existencias";
import Ubicaciones from "./Ubicaciones";
import Laboratorios from "./Laboratorios";
import Productos from "./Productos";
import Promociones from "./Promociones";
import Reportes from "./Reportes";
import Usuarios from "./Usuarios";
import Venta from "./Venta";
import { api, mensajeDeError, SESION_PERDIDA, type EstadoInicio, type UsuarioSesion } from "./api";
import "./App.css";

type Vista = "venta" | "caja" | "clientes" | "productos" | "laboratorios" | "promociones" | "existencias" | "conteos" | "ubicaciones" | "compras" | "devoluciones" | "reportes" | "usuarios" | "configuracion";

const GRUPOS: { titulo: string; pestanas: { vista: Vista; texto: string; permiso: string }[] }[] = [
  { titulo: "Mostrador", pestanas: [
    { vista: "venta", texto: "Venta", permiso: "venta.vender" },
    { vista: "caja", texto: "Caja", permiso: "caja.turno_propio" },
    { vista: "devoluciones", texto: "Devoluciones", permiso: "venta.devolver" },
    { vista: "clientes", texto: "Clientes", permiso: "venta.vender" },
  ] },
  { titulo: "Inventario", pestanas: [
    { vista: "productos", texto: "Productos", permiso: "catalogo.ver" },
    { vista: "laboratorios", texto: "Laboratorios", permiso: "catalogo.ver" },
    { vista: "promociones", texto: "Promociones", permiso: "catalogo.ver" },
    { vista: "existencias", texto: "Existencias", permiso: "stock.ver" },
    { vista: "conteos", texto: "Conteo físico", permiso: "stock.ver" },
    { vista: "ubicaciones", texto: "Ubicaciones", permiso: "stock.ver" },
    { vista: "compras", texto: "Compras", permiso: "compras.registrar" },
  ] },
  { titulo: "Reportes", pestanas: [
    { vista: "reportes", texto: "Reportes", permiso: "reportes.ver" },
  ] },
  { titulo: "Administración", pestanas: [
    { vista: "usuarios", texto: "Usuarios", permiso: "usuarios.gestionar" },
    { vista: "configuracion", texto: "Configuración", permiso: "config.editar" },
  ] },
];

export default function App() {
  const [inicio, setInicio] = useState<EstadoInicio | null>(null);
  const [usuario, setUsuario] = useState<UsuarioSesion | null>(null);
  const [vista, setVista] = useState<Vista>("venta");
  const [error, setError] = useState("");
  const [verApariencia, setVerApariencia] = useState(false);

  const cargar = useCallback(() => {
    api.estadoInicio()
      .then((e) => { setInicio(e); setUsuario(e.usuario); setError(""); })
      .catch((e) => setError(mensajeDeError(e)));
  }, []);
  useEffect(cargar, [cargar]);

  async function salir() {
    try { await api.cerrarSesion(); } catch { /* la sesión ya no existe: da igual */ }
    setUsuario(null);
    cargar();
  }

  // Un comando que responde "sesión expirada" o "no autenticado" devuelve a la pantalla de acceso.
  useEffect(() => {
    const alPerder = () => { setUsuario(null); cargar(); };
    window.addEventListener(SESION_PERDIDA, alPerder);
    return () => window.removeEventListener(SESION_PERDIDA, alPerder);
  }, [cargar]);

  if (error) return <main className="container"><p className="error" role="alert">{error}</p><button onClick={cargar}>Reintentar</button></main>;
  if (!inicio) return <main className="container"><p className="vacio">Cargando…</p></main>;
  if (!usuario) {
    return <main className="container"><Acceso farmacia={inicio.farmacia} requiereAsistente={inicio.requiereAsistente} alEntrar={setUsuario} /></main>;
  }
  if (usuario.debeCambiarClave) {
    return <main className="container"><CambiarClave alCambiar={setUsuario} alSalir={salir} /></main>;
  }

  const permisos = new Set(usuario.permisos);
  const grupos = GRUPOS.map((g) => ({ ...g, pestanas: g.pestanas.filter((p) => permisos.has(p.permiso)) })).filter((g) => g.pestanas.length > 0);
  const visibles = grupos.flatMap((g) => g.pestanas);
  const actual = visibles.find((p) => p.vista === vista) ?? visibles[0];

  return (
    <div className="app">
      <nav className="lateral" aria-label="Secciones">
        {grupos.map((g) => (
          <div className="grupo" key={g.titulo}>
            <span className="titulo">{g.titulo}</span>
            {g.pestanas.map((p) => (
              <button key={p.vista} aria-current={actual?.vista === p.vista ? "page" : undefined} onClick={() => setVista(p.vista)}>{p.texto}</button>
            ))}
          </div>
        ))}
        <div className="pie">
          <span className="usuario">{usuario.nombre} · {usuario.rol}</span>
          <button onClick={() => setVerApariencia(true)}>Apariencia</button>
          <button onClick={salir}>Cerrar sesión</button>
        </div>
      </nav>
      {verApariencia && <Apariencia alCerrar={() => setVerApariencia(false)} />}
      <main className="contenido">
      {!actual ? <p className="vacio">Su rol no tiene pantallas disponibles.</p>
        : actual.vista === "venta" ? <Venta />
        : actual.vista === "caja" ? <Caja alIrAVenta={permisos.has("venta.vender") ? () => setVista("venta") : undefined} />
        : actual.vista === "clientes" ? <Clientes yo={usuario} />
        : actual.vista === "productos" ? <Productos yo={usuario} />
        : actual.vista === "laboratorios" ? <Laboratorios yo={usuario} />
        : actual.vista === "promociones" ? <Promociones yo={usuario} />
        : actual.vista === "existencias" ? <Existencias yo={usuario} />
        : actual.vista === "conteos" ? <Conteos yo={usuario} />
        : actual.vista === "ubicaciones" ? <Ubicaciones yo={usuario} />
        : actual.vista === "compras" ? <Compras yo={usuario} />
        : actual.vista === "devoluciones" ? <Devoluciones yo={usuario} />
        : actual.vista === "reportes" ? <Reportes yo={usuario} />
        : actual.vista === "usuarios" ? <Usuarios yo={usuario} />
        : <Configuracion yo={usuario} alIrAUsuarios={permisos.has("usuarios.gestionar") ? () => setVista("usuarios") : undefined} />}
      </main>
    </div>
  );
}
