import { useEffect, useRef, type ReactNode } from "react";

/** Diálogo modal nativo: Esc lo cierra y el foco queda dentro. Enfoca el elemento con `data-autofocus`. */
export function Dialogo({ titulo, alCerrar, clase = "", children }: { titulo: string; alCerrar: () => void; clase?: string; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = ref.current;
    if (!d) return;
    const anterior = document.activeElement as HTMLElement | null;
    if (!d.open) d.showModal();
    d.querySelector<HTMLElement>("[data-autofocus]")?.focus();
    return () => { d.close(); anterior?.focus(); };
  }, []);
  return (
    <dialog ref={ref} className={`dialogo ${clase}`} aria-label={titulo} onCancel={(e) => { e.preventDefault(); alCerrar(); }}>
      {children}
    </dialog>
  );
}

/** Lista y detalle: dos columnas si hay ancho; si no, una vista a la vez. */
export function Maestro({ lista, detalle, hayDetalle, alVolver }: { lista: ReactNode; detalle: ReactNode; hayDetalle: boolean; alVolver: () => void }) {
  return (
    <div className={`maestro${hayDetalle ? " con-detalle" : ""}`}>
      <div className="columna lista">{lista}</div>
      <div className="columna detalle">
        {hayDetalle && <button type="button" className="btn-secondary btn-sm volver" onClick={alVolver}>← Volver a la lista</button>}
        {detalle}
      </div>
    </div>
  );
}
