import { useState } from "react";
import { Dialogo } from "./ui";

export interface Preferencias {
  tema: "oscuro" | "claro" | "sistema";
  acento: "teal" | "esmeralda" | "indigo";
  densidad: "compacto" | "comodo" | "grande";
}

declare global {
  interface Window {
    /** Definido en `public/apariencia-init.js`. */
    apariencia: { leer: () => Preferencias; guardar: (p: Preferencias) => void; restablecer: () => void };
  }
}

const GRUPOS: { clave: keyof Preferencias; titulo: string; opciones: [string, string][] }[] = [
  { clave: "tema", titulo: "Tema", opciones: [["oscuro", "Oscuro"], ["claro", "Claro"], ["sistema", "Seguir el sistema"]] },
  { clave: "densidad", titulo: "Tamaño", opciones: [["compacto", "Compacto"], ["comodo", "Cómodo"], ["grande", "Grande"]] },
  { clave: "acento", titulo: "Color de acento", opciones: [["teal", "Teal Clínico"], ["esmeralda", "Esmeralda Botica"], ["indigo", "Azul Índigo"]] },
];

/** Preferencias de este equipo: se aplican al instante y se guardan en el navegador de la app. */
export default function Apariencia({ alCerrar }: { alCerrar: () => void }) {
  const [p, setP] = useState(() => window.apariencia.leer());

  function elegir(clave: keyof Preferencias, valor: string) {
    const nuevo = { ...p, [clave]: valor } as Preferencias;
    window.apariencia.guardar(nuevo);
    setP(nuevo);
  }

  return (
    <Dialogo titulo="Apariencia" clase="apariencia" alCerrar={alCerrar}>
      <div className="panel">
        <h2>Apariencia</h2>
        <p className="vacio">Se aplica al instante y solo en este equipo.</p>
        {GRUPOS.map((g) => (
          <fieldset key={g.clave}>
            <legend>{g.titulo}</legend>
            {g.opciones.map(([valor, texto]) => (
              <label key={valor} className="opcion">
                <input type="radio" name={g.clave} checked={p[g.clave] === valor} data-autofocus={g.clave === "tema" && p.tema === valor ? true : undefined} onChange={() => elegir(g.clave, valor)} />
                {g.clave === "acento" && <span className={`muestra ${valor}`} aria-hidden="true" />}
                {texto}
              </label>
            ))}
          </fieldset>
        ))}

        <fieldset className="vista-previa">
          <legend>Vista previa</legend>
          <div className="fila">
            <button type="button" className="btn-primary">Cobrar Bs 45.50</button>
            <button type="button">Cancelar</button>
          </div>
          <div className="fila">
            <span className="badge success">Disponible</span>
            <span className="badge warning">Por vencer</span>
            <span className="badge danger">Vencido</span>
            <span className="badge info">Borrador</span>
          </div>
          <table>
            <thead><tr><th>Producto</th><th className="num">Saldo</th><th className="num">Precio</th></tr></thead>
            <tbody><tr><td>Paracetamol 500 mg</td><td className="num">198</td><td className="num">Bs 1.50</td></tr></tbody>
          </table>
          <label>Buscar producto<input placeholder="Nombre o código" /></label>
        </fieldset>

        <div className="acciones">
          <button type="button" onClick={() => { window.apariencia.restablecer(); setP(window.apariencia.leer()); }}>Restablecer</button>
          <button type="button" className="btn-primary" onClick={alCerrar}>Cerrar</button>
        </div>
      </div>
    </Dialogo>
  );
}
