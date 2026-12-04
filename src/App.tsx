import { useCallback, useEffect, useState } from "react";
import Acceso, { CambiarClave } from "./Acceso";
import Caja from "./Caja";
import Compras from "./Compras";
import Devoluciones from "./Devoluciones";
import Configuracion from "./Configuracion";
import Existencias from "./Existencias";
import Productos from "./Productos";
import Usuarios from "./Usuarios";
import Venta from "./Venta";
import { api, mensajeDeError, SESION_PERDIDA, type EstadoInicio, type UsuarioSesion } from "./api";
import "./App.css";

type Vista = "venta" | "caja" | "productos" | "existencias" | "compras" | "devoluciones" | "usuarios" | "configuracion";

const PESTANAS: { vista: Vista; texto: string; permiso: string }[] = [
  { vista: "venta", texto: "Venta", permiso: "venta.vender" },
  { vista: "caja", texto: "Caja", permiso: "caja.turno_propio" },
  { vista: "productos", texto: "Productos", permiso: "catalogo.ver" },
  { vista: "existencias", texto: "Existencias", permiso: "stock.ver" },
  { vista: "devoluciones", texto: "Devoluciones", permiso: "venta.devolver" },
  { vista: "compras", texto: "Compras", permiso: "compras.registrar" },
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
    const alPerder = () => { setUsuario(null); cargar(); };
    window.addEventListener(SESION_PERDIDA, alPerder);
    return () => window.removeEventListener(SESION_PERDIDA, alPerder);
  }, [cargar]);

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
        : actual.vista === "productos" ? <Productos yo={usuario} />
        : actual.vista === "existencias" ? <Existencias yo={usuario} />
        : actual.vista === "compras" ? <Compras yo={usuario} />
        : actual.vista === "devoluciones" ? <Devoluciones yo={usuario} />
        : actual.vista === "usuarios" ? <Usuarios yo={usuario} />
        : <Configuracion yo={usuario} />}
    </main>
  );
}
