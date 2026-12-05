// Estilos reales en los tests de navegador: axe necesita colores y tamaños de verdad.
import '../lib/design/app.css';

// Sin animaciones: axe mediría el contraste a mitad de un fundido.
const style = document.createElement('style');
style.textContent = '*,*::before,*::after{animation:none!important;transition:none!important}';
document.head.append(style);
