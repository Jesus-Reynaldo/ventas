// Se carga en el <head>, antes de React, para que la app no parpadee con otro tema al abrir.
// Es la única lógica que aplica la apariencia: React la usa a través de window.apariencia.
(function () {
  var CLAVE = "ventas.apariencia";
  var OPCIONES = { tema: ["oscuro", "claro", "sistema"], acento: ["teal", "esmeralda", "indigo"], densidad: ["compacto", "comodo", "grande"] };
  var DEFECTO = { tema: "oscuro", acento: "teal", densidad: "comodo" };
  var sistemaClaro = window.matchMedia("(prefers-color-scheme: light)");

  function leer() {
    var guardado = {};
    try { guardado = JSON.parse(localStorage.getItem(CLAVE)) || {}; } catch (e) { /* valor ilegible: se usan los de por defecto */ }
    var p = {};
    for (var k in DEFECTO) p[k] = OPCIONES[k].indexOf(guardado[k]) >= 0 ? guardado[k] : DEFECTO[k];
    return p;
  }

  var actual = leer();

  function aplicar() {
    var d = document.documentElement.dataset;
    d.theme = actual.tema === "sistema" ? (sistemaClaro.matches ? "claro" : "oscuro") : actual.tema;
    d.accent = actual.acento;
    d.density = actual.densidad;
  }

  window.apariencia = {
    leer: function () { return { tema: actual.tema, acento: actual.acento, densidad: actual.densidad }; },
    guardar: function (p) {
      actual = p;
      try { localStorage.setItem(CLAVE, JSON.stringify(p)); } catch (e) { /* sin almacenamiento: vale solo para esta sesión */ }
      aplicar();
    },
    restablecer: function () {
      try { localStorage.removeItem(CLAVE); } catch (e) { /* nada que borrar */ }
      actual = leer();
      aplicar();
    },
  };

  sistemaClaro.addEventListener("change", aplicar);
  aplicar();
})();
