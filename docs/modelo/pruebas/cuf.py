"""Implementación de referencia del CUF del SIAT, solo para comprobar el algoritmo documentado.

Fuente: páginas 'Generación CUF', 'Algoritmo Módulo 11' y 'Base 16' de siatinfo.impuestos.gob.bo.
No es código de la aplicación. La página de Módulo 11 y la de CUF difieren en qué campos entran
(la de Módulo 11 omite el punto de venta); aquí se sigue la de CUF. Falta confirmarlo en el ambiente de pruebas del SIN.
"""


def modulo11(cadena: str) -> int:
    """Pesos 2..9 repetidos desde el dígito de la derecha; resto 10 -> 1; resto 11 -> 0."""
    suma, peso = 0, 2
    for ch in reversed(cadena):
        suma += int(ch) * peso
        peso = 2 if peso == 9 else peso + 1
    resto = suma % 11
    return 1 if resto == 10 else 0 if resto == 11 else resto


def generar_cuf(nit, fecha_hora, sucursal, modalidad, tipo_emision, tipo_factura, sector, numero, punto_venta, codigo_control):
    """fecha_hora con formato yyyyMMddHHmmssSSS (17 dígitos)."""
    cadena = (f"{int(nit):013d}{fecha_hora:>017}{int(sucursal):04d}{int(modalidad):01d}{int(tipo_emision):01d}"
              f"{int(tipo_factura):01d}{int(sector):02d}{int(numero):010d}{int(punto_venta):04d}")
    assert len(cadena) == 53 and cadena.isdigit(), cadena
    cadena += str(modulo11(cadena))
    return format(int(cadena), "X") + codigo_control
