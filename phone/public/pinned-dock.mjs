const dock = document.querySelector('.dock');

function reserveDockSpace() {
  document.documentElement.style.setProperty('--dock-height', `${dock.offsetHeight}px`);
}

reserveDockSpace();
new ResizeObserver(reserveDockSpace).observe(dock);
