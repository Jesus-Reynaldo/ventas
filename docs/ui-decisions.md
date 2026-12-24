# Decisiones de UI

- Color: tokens en `src/App.css`; tema oscuro (por defecto) y claro, acentos teal, esmeralda e índigo, y tres densidades. Se eligen en «Apariencia» (`localStorage`, por equipo). Verde, naranja y rojo solo como significado, con icono y texto.
- Botones: una acción `.btn-primary` por vista; `.btn-secondary` por defecto; `.btn-sm` en tablas; `.btn-danger` solo en la zona de peligro.
- Tablas: con `thead`, separadores finos, sin rejilla; nombre + segunda línea en gris.
- Lista + detalle: 2 columnas desde 900 px; debajo, una vista a la vez con «Volver».
- Formularios poco usados: se abren a pedido (desplegable o `<dialog>`).
