# Plan de UI — Aplicación completa

Ruta `http://localhost:1420/` (webview de Tauri, sin router) · Módulos: acceso y 8 pestañas
Archivos: `src/*.tsx`, `src/App.css`, `src-tauri/tauri.conf.json` · Stack: React 19 + TypeScript, CSS propio, sin librerías

Basado en lectura del código; no se probó en pantalla ni con usuarios.

## Propósito
Cajero, regente y administrador venden, controlan caja y stock en una sola PC. La pantalla principal es Venta.

## Problemas
| Pri | Problema | Evidencia |
|---|---|---|
| 1 | La ventana abre a 800 px y el corte a una columna es `max-width: 800px`: el detalle y el carrito quedan debajo de la lista | `tauri.conf.json`, `App.css` `.venta` |
| 1 | Borrar el número de cantidad para escribir otro elimina la línea del carrito | `Venta.tsx`, `onChange` de `.cant` |
| 1 | 8 pestañas + nombre + Salir en una fila sin ajuste; no caben en 800 px | `App.tsx`, `nav` |
| 1 | Total y «Cobrar» se desplazan al crecer el carrito | `Venta.tsx` |
| 2 | Formularios siempre abiertos que compiten con la tarea (presentaciones con 2 campos por fila, alta de usuario) | `Productos.tsx`, `Usuarios.tsx` |
| 2 | Campos sin etiqueta visible (solo `placeholder` o `title`) | `Caja.tsx`, `Compras.tsx` líneas y lotes |
| 2 | Sin jerarquía de botones: «Desactivar», «Anular», «Dar de baja» y «Cancelar» se ven como «Editar» | `App.css` `button` |
| 2 | Tema oscuro: error 2,6:1 y éxito 3,0:1; borde de controles en claro 2,5:1 | `App.css` |
| 2 | Ticket en un `div`: sin Esc, sin foco atrapado | `.ticket-modal` |
| 3 | Tablas sin encabezados | todas las pantallas |
| 3 | «Sin resultados», «Cambiar», «Aceptar» no dicen qué hacer; fecha en UTC crudo | `Venta.tsx`, `Productos.tsx`, `Caja.tsx`, `Usuarios.tsx` |

## Cambios

### Estructura general
- Ventana 800×600 → 1280×720, mínimo 1024×640, `maximized`.
- Pestañas horizontales → barra lateral de 200 px agrupada: **Mostrador** (Venta, Caja, Devoluciones) · **Inventario** (Productos, Existencias, Compras) · **Administración** (Usuarios, Configuración). Usuario y «Cerrar sesión» al pie. Por debajo de 900 px, barra superior con ajuste de línea. `aria-current="page"` en la activa.
- Lista + detalle: 2 columnas (38/62) desde 900 px, con desplazamiento propio en cada una. En una columna, al elegir se muestra solo el detalle con «← Volver a la lista».

### Base visual (`App.css`)
- Variables de color para claro y oscuro. Neutros + un acento (`#2563eb`, el actual).
- Botones: `primario` (uno por vista), secundario (por defecto), `discreto` y `peligro` (borde y texto rojos, separado, con confirmación donde ya existe).
- Error y éxito: icono + texto sobre fondo tenue, con tonos propios para oscuro; `role="alert"` / `role="status"`.
- Bordes de control ≥ 3:1, `:focus-visible` de 2 px, objetivos ≥ 36 px (44 px bajo 768 px).
- Tablas con `thead`, separadores finos, sin rejilla. Clases en lugar de los `style={{…}}` repetidos.

### Venta — acción principal: Cobrar
- 60/40: búsqueda a la izquierda; carrito a la derecha con total y cobro fijos abajo.
- Cantidad: `−` `[n]` `+` y «Quitar». El campo vacío no borra la línea; se corrige al salir.
- Total a 2 rem. `Cobrar` → `Cobrar Bs 45,50`.
- En efectivo, mostrar «Vuelto» mientras se escribe lo recibido (mismo cálculo, solo visual).
- Medio de pago como botones segmentados si son 4 o menos.
- `Sin resultados` → `No encontramos «x». Pruebe con el nombre o el código.`
- Ticket en `<dialog>` (Esc, foco); primaria «Imprimir».

### Caja — acción principal: Cerrar turno
- Cifras del turno arriba; «Retiro, gasto o ingreso» en un desplegable.
- Etiquetas visibles en tipo, monto y motivo. El error va junto a su formulario.
- `Aceptar` → `Volver a Caja`.

### Productos
- Detalle: nombre y estado arriba; «Guardar cambios» primaria; «Desactivar» al final como `peligro`.
- Presentaciones: tabla de lectura; «Cambiar precio», «Agregar código» y «Nueva presentación» se abren a pedido.
- Alta: bloques «Producto» y «Stock inicial (opcional)», en 2 columnas.

### Existencias
- Fila: nombre + código en gris; cantidad y alerta a la derecha, con icono + texto.
- Ajustar / Estado abren el formulario en un `<dialog>`, no debajo de la tabla.

### Devoluciones
- «Por revisar» sale del panel de ventas a una sub-pestaña con contador.
- «Anular venta completa» como `peligro`, separada de «Registrar devolución».

### Compras
- Sub-pestañas con estilo distinto al de la navegación.
- Líneas con encabezados (Cant. · Regalo · Costo · Desc. · Neto); se quita el párrafo «Columnas: …».
- Formulario en 2 columnas; el formulario y la recepción usan todo el ancho.

### Usuarios, Configuración y Acceso
- Usuarios: «Nuevo usuario» pasa a botón; fecha en hora local.
- Configuración: «Estado de la instalación» arriba; «Seguridad» plegada (se abre si tiene un error).
- Asistente: 2 columnas; botón «Crear y entrar» visible a 720 px de alto. Mostrar el largo mínimo de la contraseña solo si el frontend ya lo conoce.

## Referencias
| URL | Principio | Aplicado como |
|---|---|---|
| https://community.shopify.com/t/how-to-streamline-the-pos-checkout-process-on-shopify/151343 | Escanear sin tener que hacer clic en el buscador (opinión de foro) | El foco vuelve al buscador tras agregar y cobrar |
| https://www.shopify.com/retail/pos-ui | Pantalla sin acciones de más | Total y cobro fijos; secundarias a pedido |
| https://learn.microsoft.com/dual-screen/design/list-detail | Lista y detalle juntos si hay ancho | 2 columnas desde 900 px |
| https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum | Objetivo mínimo 24×24 px | Mínimo 36 px |

## No cambiar
Permisos, pestañas visibles por rol, validaciones, comandos `invoke`, claves de idempotencia, reglas de negocio, términos del negocio, impresión del ticket a 80 mm.

## Aparte (lógica, no es UI)
- `Venta.tsx`: la búsqueda no descarta respuestas viejas y Enter usa los resultados que haya en ese momento. Con un lector rápido podría agregarse otro producto. Corregir antes de usar lector, en un cambio separado.

## Tareas
1. Estructura: ventana y barra lateral (`tauri.conf.json`, `App.tsx`, `App.css`).
2. Base: variables, botones, mensajes, tablas, foco (`App.css`).
3. Venta (`Venta.tsx`).
4. Lista + detalle y diálogo compartidos; aplicar a Productos y Existencias.
5. Caja, Devoluciones, Compras.
6. Usuarios, Configuración, Acceso.
7. Estados vacíos, de carga y de error.
8. Validación: `npm run build`; recorrer cada flujo en 1280×720, 1024×640, 768 y 375 px, en claro y oscuro, y solo con teclado.

## Lista de control
- [ ] Funcionalidad intacta
- [x] Escritorio / tableta / móvil
- [ ] Contraste, foco y teclado
- [ ] Una acción principal por vista; sin elementos repetidos
- [x] Neutros + un acento; verde, naranja y rojo solo con significado, con icono y texto
- [ ] Textos cortos con el paso siguiente; los errores explican cómo corregir
- [ ] Estados vacío, cargando y error

## Preguntas abiertas
Ninguna que bloquee. Supuesto: PC de escritorio con pantalla de 1366×768 o mayor.
