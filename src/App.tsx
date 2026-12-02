import { useCallback, useEffect, useState } from "react";
import Acceso, { CambiarClave } from "./Acceso";
import Caja from "./Caja";
import Configuracion from "./Configuracion";
import Productos from "./Productos";
import Usuarios from "./Usuarios";
import Venta from "./Venta";
import { api, mensajeDeError, type EstadoInicio, type UsuarioSesion } from "./api";
import "./App.css";

type Vista = "venta" | "caja" | "productos" | "usuarios" | "configuracion";

const PESTANAS: { vista: Vista; texto: string; permiso: string }[] = [
  { vista: "venta", texto: "Venta", permiso: "venta.vender" },
  { vista: "caja", texto: "Caja", permiso: "caja.turno_propio" },
  { vista: "productos", texto: "Productos", permiso: "catalogo.editar" },
  { vista: "usuarios", texto: "Usuarios", permiso: "usuarios.gestionar" },
  { vista: "configuracion", texto: "Configuración", permiso: "config.editar" },
];

export default function App() {
  const [inicio, setInicio] = useState<EstadoInicio | null>(null);
  const [usuario, setUsuario] = useState<UsuarioSesion | null>(null);
  const [vista, setVista] = useState<Vista>("venta");
  const [error, setError] = useState("");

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
    if (!usuario) return;
    const alRechazar = (ev: PromiseRejectionEvent) => {
      const codigo = (ev.reason as { codigo?: string } | undefined)?.codigo;
      if (codigo === "SESION_EXPIRADA" || codigo === "NO_AUTENTICADO") { setUsuario(null); cargar(); }
    };
    window.addEventListener("unhandledrejection", alRechazar);
    return () => window.removeEventListener("unhandledrejection", alRechazar);
  }, [usuario, cargar]);

  if (error) return <main className="container"><p className="error">{error}</p><button onClick={cargar}>Reintentar</button></main>;
  if (!inicio) return <main className="container"><p className="vacio">Cargando…</p></main>;
  if (!usuario) {
    return <main className="container"><Acceso farmacia={inicio.farmacia} requiereAsistente={inicio.requiereAsistente} alEntrar={setUsuario} /></main>;
  }
  if (usuario.debeCambiarClave) {
    return <main className="container"><CambiarClave alCambiar={setUsuario} alSalir={salir} /></main>;
  }

  const permisos = new Set(usuario.permisos);
  const visibles = PESTANAS.filter((p) => permisos.has(p.permiso));
  const actual = visibles.find((p) => p.vista === vista) ?? visibles[0];

  return (
    <main className="container">
      <nav>
        {visibles.map((p) => (
          <button key={p.vista} className={actual?.vista === p.vista ? "activo" : ""} onClick={() => setVista(p.vista)}>{p.texto}</button>
        ))}
        <span className="usuario">{usuario.nombre} · {usuario.rol}</span>
        <button onClick={salir}>Salir</button>
      </nav>
      {!actual ? <p className="vacio">Su rol no tiene pantallas disponibles.</p>
        : actual.vista === "venta" ? <Venta />
        : actual.vista === "caja" ? <Caja />
        : actual.vista === "productos" ? <Productos />
        : actual.vista === "usuarios" ? <Usuarios yo={usuario} />
        : <Configuracion yo={usuario} />}
    </main>
  );
}
